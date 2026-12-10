//! Threads and the scheduler. Every guest thread has its own register state; the CPU the caller owns always holds
//! the running thread's, and a switch swaps it with the saved context of the next one. Scheduling is cooperative and
//! deterministic. The console runs the game's threads on [`CORES`] cores, so the runnable threads of the best three
//! priorities (a lower number is a higher priority) run at once there; here they take turns every [`SLICE_STEPS`]
//! instructions, and the clock counts an instruction as a share of that time. A thread that blocks lets the others run.
//!
//! A blocking call leaves the thread's pc at the import stub, so waking the thread runs the call again and the call
//! re-checks its condition; this keeps every blocking function a plain function of the kernel's tables.
//!
//! Time is virtual: [`STEPS_PER_US`] instructions of one core make a microsecond, and when every thread is waiting the
//! clock jumps to the earliest deadline, so a sleeping game never makes the host wait.

use crate::{Block, Error, Kernel};
use cpu::Cpu;

/// A thread whose entry function returns lands here, and the kernel ends the thread with `r0` as its status.
pub const EXIT_SENTINEL: u32 = 0xffff_ffe0;
/// A guest function the kernel called from inside a kernel call (a library callback) returns here; the thread's
/// registers from before the callback come back and the kernel call runs again.
pub const GUEST_RETURN_SENTINEL: u32 = 0xffff_ffd0;
/// Instructions per virtual microsecond. One Cortex-A9 core at the console's 444 MHz retiring about one instruction a
/// cycle is about 444 a microsecond, and the console runs the game's threads on separate cores, where they share this
/// one clock: a floor of what the console does in a frame. 700 is a compromise measured on the recorded combat session
/// (the game's own loading and heavy frames are 36 % shorter in game time than at 450; longest stall 209 ms down to
/// 133 ms; 1000 gains little more) that the host can still keep up with. (It was 200, then 450; see postmortems 015 and
/// 016.)
pub const STEPS_PER_US: u64 = 700;
/// The console's cores the game's threads run on (the fourth is the system's): the best `CORES` runnable priorities run
/// at once there. Here they take turns a slice at a time, and while `k` of them do, an instruction is `1/k` of an
/// instruction's time (postmortem 020).
pub const CORES: usize = 3;
/// The clock counts in these parts of an instruction, so a share of one, two or three cores is a whole number.
pub(crate) const SHARE_UNIT: u64 = 6;
/// Instructions a thread runs before an equal-priority thread gets its turn.
pub const SLICE_STEPS: u64 = 20_000;
/// A ready thread that was passed over this many times gets a turn whatever its priority. The console has four
/// cores, so a low-priority thread that a spinning high-priority one waits for does run alongside it; with one
/// emulated core a strict order would starve it forever.
pub const STARVATION_SLICES: u32 = 25;
/// The display refresh period used by the vertical-blank waits, in microseconds (60 Hz).
pub const VBLANK_US: u64 = 16_667;

/// What a waiting thread waits for. Waking is by key: every thread waiting on a key is made runnable and re-checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wait {
    /// A sleep or a vertical-blank wait: only the deadline ends it.
    Sleep,
    LwMutex(u32),
    Mutex(u32),
    EventFlag(u32),
    ThreadEnd(u32),
    LwCond(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Created and not started.
    Dormant,
    Ready,
    Running,
    Waiting(Wait),
    Dead,
}

/// Where a thread stands in `sceKernelWaitLwCond`, which spans several runs of the call.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CondWait {
    /// Work area of the lightweight mutex to take again, and the lock count to restore.
    pub mutex: u32,
    pub count: u32,
    pub signaled: bool,
    pub timed_out: bool,
    /// The condition was deleted while the thread waited.
    pub deleted: bool,
}

#[derive(Debug)]
pub(crate) struct Thread {
    pub uid: u32,
    pub name: String,
    pub entry: u32,
    pub priority: i32,
    pub stack: Block,
    /// The memory block holding the stack, released with the thread (the main thread's is not ours).
    pub stack_uid: Option<u32>,
    pub state: State,
    /// The registers while the thread is not the running one.
    pub context: Option<Cpu>,
    pub exit_status: i32,
    /// When the current wait ends, in virtual microseconds.
    pub deadline: Option<u64>,
    /// The deadline passed while the thread waited.
    pub timed_out: bool,
    pub cond: Option<CondWait>,
    /// Set when the thread this one waited for ended (or was ended and deleted): the status to hand back.
    pub joined: Vec<(u32, i32)>,
    /// How many times a scheduling decision passed over this thread while it was ready.
    pub passed_over: u32,
    /// `sceKernelExitDeleteThread`: the record goes as soon as the thread has ended and been switched away from.
    pub delete_on_exit: bool,
}

impl Thread {
    pub(crate) fn new(uid: u32, name: &str, priority: i32, stack: Block, state: State) -> Thread {
        Thread {
            uid,
            name: name.to_string(),
            entry: 0,
            priority,
            stack,
            stack_uid: None,
            state,
            context: None,
            exit_status: 0,
            deadline: None,
            timed_out: false,
            cond: None,
            joined: Vec::new(),
            passed_over: 0,
            delete_on_exit: false,
        }
    }
}

impl Kernel {
    /// Virtual time since the start, in microseconds.
    pub fn now_us(&self) -> u64 {
        (self.clock / u128::from(SHARE_UNIT * STEPS_PER_US)) as u64
    }

    pub(crate) fn cur(&mut self) -> &mut Thread {
        &mut self.threads[self.current]
    }

    #[inline]
    pub(crate) fn cur_uid(&self) -> u32 {
        self.threads[self.current].uid
    }

    pub(crate) fn thread_index(&self, uid: u32) -> Option<usize> {
        self.threads.iter().position(|t| t.uid == uid)
    }

    /// Counts one executed instruction; true when the scheduler should run (a slice ended or something asked).
    #[inline]
    pub fn tick(&mut self) -> bool {
        self.steps += 1;
        self.clock += u128::from(self.share);
        self.need_switch || self.steps - self.slice_start >= SLICE_STEPS
    }

    /// The instructions the running thread may still run before the scheduler must be asked (zero when a switch is due).
    pub fn slice_left(&self) -> u64 {
        if self.need_switch {
            return 0;
        }
        SLICE_STEPS.saturating_sub(self.steps - self.slice_start)
    }

    /// Counts `n` instructions that ran natively; true when the scheduler should run, as for [`Kernel::tick`].
    #[inline]
    pub fn advance(&mut self, n: u64) -> bool {
        self.steps += n;
        self.clock += u128::from(n) * u128::from(self.share);
        self.need_switch || self.steps - self.slice_start >= SLICE_STEPS
    }

    /// Whether the running thread's wait ended by its deadline; reading it clears it.
    pub(crate) fn take_timeout(&mut self) -> bool {
        std::mem::take(&mut self.cur().timed_out)
    }

    /// Ends the current thread's wait bookkeeping once its call returns.
    pub(crate) fn finish_wait(&mut self) {
        let t = self.cur();
        t.deadline = None;
        t.timed_out = false;
    }

    /// Makes every thread waiting on `key` runnable; each re-checks its condition when it runs.
    pub(crate) fn wake_all(&mut self, key: Wait) {
        let now = self.now_us();
        for t in &mut self.threads {
            if t.state == State::Waiting(key) {
                // A wait whose deadline has already passed ended by timeout, even if the notice came first.
                if t.deadline.is_some_and(|d| d <= now) {
                    t.timed_out = true;
                }
                t.state = State::Ready;
            }
        }
        self.check_preempt();
    }

    pub(crate) fn wake_thread(&mut self, index: usize) {
        if matches!(self.threads[index].state, State::Waiting(_)) {
            self.threads[index].state = State::Ready;
        }
        self.check_preempt();
    }

    /// Asks for a reschedule when a runnable thread outranks the running one, or when the threads sharing the cores
    /// are now more or fewer (a free core takes a thread at once, and the clock's rate changes with it).
    pub(crate) fn check_preempt(&mut self) {
        let priority = self.threads[self.current].priority;
        let sharing = self.sharing();
        if self
            .threads
            .iter()
            .any(|t| t.state == State::Ready && t.priority < priority)
            || (sharing > 0 && self.share != SHARE_UNIT / sharing.min(CORES) as u64)
        {
            self.need_switch = true;
        }
    }

    /// The runnable threads of the best [`CORES`] priorities, and all those tied with the last: the ones that share the
    /// cores, and the priority that admits them.
    fn sharing_cut(&self) -> Option<(usize, i32)> {
        let mut runnable: Vec<i32> = self
            .threads
            .iter()
            .filter(|t| matches!(t.state, State::Ready | State::Running))
            .map(|t| t.priority)
            .collect();
        runnable.sort_unstable();
        let cut = *runnable.get(CORES - 1).or(runnable.last())?;
        Some((runnable.iter().filter(|&&p| p <= cut).count(), cut))
    }

    fn sharing(&self) -> usize {
        self.sharing_cut().map_or(0, |(n, _)| n)
    }

    fn wake_expired(&mut self) {
        let now = self.now_us();
        for t in &mut self.threads {
            if matches!(t.state, State::Waiting(_)) && t.deadline.is_some_and(|d| d <= now) {
                t.state = State::Ready;
                t.timed_out = true;
            }
        }
    }

    /// The thread that should run next, and how many threads share the console's cores now: the runnable threads of the
    /// best [`CORES`] priorities (all those tied with the last) take turns, after the current one, which goes last.
    fn pick(&self) -> Option<(usize, usize)> {
        let n = self.threads.len();
        let starved = (0..n)
            .filter(|&i| self.threads[i].state == State::Ready)
            .filter(|&i| self.threads[i].passed_over >= STARVATION_SLICES)
            .max_by_key(|&i| {
                (
                    self.threads[i].passed_over,
                    std::cmp::Reverse(self.threads[i].priority),
                )
            });
        let (sharing, cut) = self.sharing_cut()?;
        if let Some(i) = starved {
            return Some((i, sharing));
        }
        // Among them, the one that waited longest, then the best priority (a thread just woken gets a core at once on
        // the console), then the order after the current one.
        (1..=n)
            .map(|k| (self.current + k) % n)
            .filter(|&i| {
                matches!(self.threads[i].state, State::Ready | State::Running)
                    && self.threads[i].priority <= cut
            })
            .enumerate()
            .min_by_key(|&(order, i)| {
                (
                    std::cmp::Reverse(self.threads[i].passed_over),
                    self.threads[i].priority,
                    order,
                )
            })
            .map(|(_, i)| (i, sharing))
    }

    /// Chooses the thread to run and swaps its registers into `cpu`. When none can run, virtual time jumps to the
    /// earliest deadline; with no deadline at all every thread is stuck and the result is [`Error::Deadlock`].
    pub fn reschedule(&mut self, cpu: &mut Cpu) -> Result<(), Error> {
        self.need_switch = false;
        self.slice_start = self.steps;
        loop {
            self.wake_expired();
            if let Some((next, sharing)) = self.pick() {
                self.share = SHARE_UNIT / sharing.min(CORES) as u64;
                for (i, t) in self.threads.iter_mut().enumerate() {
                    if i == next {
                        t.passed_over = 0;
                    } else if matches!(t.state, State::Ready | State::Running) {
                        t.passed_over += 1;
                    }
                }
                if next != self.current {
                    let out = self.current;
                    if self.threads[out].state == State::Running {
                        self.threads[out].state = State::Ready;
                    }
                    if self.threads[out].state != State::Dead {
                        self.threads[out].context = Some(cpu.clone());
                    }
                    *cpu = self.threads[next]
                        .context
                        .take()
                        .expect("a runnable thread that is not running has a saved context");
                    // The exclusive monitor does not survive a switch: a stale `strex` must fail and retry.
                    cpu.exclusive = None;
                    self.current = next;
                    if self.threads[out].state == State::Dead && self.threads[out].delete_on_exit {
                        self.remove_thread(out);
                    }
                }
                self.threads[self.current].state = State::Running;
                return Ok(());
            }
            let earliest = self
                .threads
                .iter()
                .filter(|t| matches!(t.state, State::Waiting(_)))
                .filter_map(|t| t.deadline)
                .min();
            match earliest {
                Some(deadline) => match steps_at(deadline) {
                    Some(steps) => {
                        self.clock = self.clock.max(u128::from(steps) * u128::from(SHARE_UNIT))
                    }
                    None => return Err(Error::Deadlock),
                },
                None => return Err(Error::Deadlock),
            }
        }
    }

    /// Ends the running thread with `status` and wakes whoever waits for it.
    pub(crate) fn exit_current(&mut self, status: i32, delete: bool) {
        let uid = self.cur_uid();
        self.drop_guest_calls(uid);
        let t = self.cur();
        t.state = State::Dead;
        t.exit_status = status;
        t.delete_on_exit = delete;
        // Joiners get the status handed to them, so it survives the record being deleted.
        for t in &mut self.threads {
            if t.state == State::Waiting(Wait::ThreadEnd(uid)) {
                t.joined.push((uid, status));
            }
        }
        self.wake_all(Wait::ThreadEnd(uid));
        self.need_switch = true;
    }
}

// The thread calls of the threadmgr: creating, starting, ending, sleeping.
use crate::sync::{ERR_NOT_DORMANT, ERR_UNKNOWN_THREAD_ID, ERR_WAIT_TIMEOUT};
use crate::Res;
use loader::Memory;

/// The priority the game's main thread runs at (the console's default user priority).
pub(crate) const MAIN_PRIORITY: i32 = 0xa0;

impl Kernel {
    /// `SceUID sceKernelCreateThread(name, entry, initPriority, stackSize, attr, cpuAffinityMask, option)`: the
    /// thread is created dormant with a stack of its own; attributes, affinity and options are not modelled.
    pub(crate) fn create_thread(
        &mut self,
        nid: u32,
        cpu: &Cpu,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let name = read_cstr(memory, cpu.r[0])?;
        let (entry, priority, size) = (cpu.r[1], user_priority(cpu.r[2]), cpu.r[3]);
        let stack_uid = self.alloc_mem_block(nid, size.max(0x1000), 0, memory)?;
        let stack = self.blocks[&stack_uid];
        let uid = self.new_uid();
        let mut thread = Thread::new(uid, &name, priority, stack, State::Dormant);
        thread.stack_uid = Some(stack_uid);
        thread.entry = entry;
        self.threads.push(thread);
        Ok(Res::Ret(uid))
    }

    /// `int sceKernelStartThread(uid, argSize, argBlock)`: the argument block is copied to the top of the new
    /// thread's stack and `r0`/`r1` carry its size and address; returning from the entry ends the thread.
    pub(crate) fn start_thread(
        &mut self,
        (uid, size, args): (u32, u32, u32),
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let Some(i) = self.thread_index(uid) else {
            return Ok(Res::Ret(ERR_UNKNOWN_THREAD_ID));
        };
        if self.threads[i].state != State::Dormant {
            return Ok(Res::Ret(ERR_NOT_DORMANT));
        }
        let stack = self.threads[i].stack;
        let mut sp = stack.base + stack.size;
        let mut copy = 0;
        if size > 0 {
            if size > stack.size / 2 {
                return Ok(Res::Ret(ERR_UNKNOWN_THREAD_ID)); // an argument block that large does not fit
            }
            let bytes = memory
                .read(args, size as usize)
                .map_err(Error::Memory)?
                .to_vec();
            sp = (sp - size) & !7;
            memory.write(sp, &bytes).map_err(Error::Memory)?;
            copy = sp;
        }
        let entry = self.threads[i].entry;
        let mut context = Cpu::new(entry & !1);
        context.thumb = entry & 1 != 0;
        context.r[0] = size;
        context.r[1] = copy;
        context.r[13] = sp & !7;
        context.r[14] = EXIT_SENTINEL | 1;
        self.threads[i].context = Some(context);
        self.threads[i].state = State::Ready;
        self.check_preempt();
        Ok(Res::Ret(0))
    }

    /// `int sceKernelDeleteThread(uid)`: only a thread that is not running may be deleted.
    pub(crate) fn delete_thread(&mut self, uid: u32) -> Res {
        let Some(i) = self.thread_index(uid) else {
            return Res::Ret(ERR_UNKNOWN_THREAD_ID);
        };
        if !matches!(self.threads[i].state, State::Dormant | State::Dead) {
            return Res::Ret(ERR_NOT_DORMANT);
        }
        self.wake_all(Wait::ThreadEnd(uid)); // joiners find it gone
        self.remove_thread(i);
        Res::Ret(0)
    }

    /// Drops a thread's record and queues its stack and thread-local areas to be released.
    pub(crate) fn remove_thread(&mut self, index: usize) {
        let thread = self.threads.remove(index);
        self.drop_guest_calls(thread.uid);
        if index < self.current {
            self.current -= 1;
        }
        self.to_free.extend(thread.stack_uid);
        // A new thread gets a new uid: the old one's pad-read record would never be used again.
        self.ctrl_read_blank.remove(&thread.uid);
        let keys: Vec<(u32, u32)> = self
            .tls
            .keys()
            .copied()
            .filter(|&(tid, _)| tid == thread.uid)
            .collect();
        for key in keys {
            if let Some(base) = self.tls.remove(&key) {
                let uid = self
                    .blocks
                    .iter()
                    .find(|(_, b)| b.base == base)
                    .map(|(&u, _)| u);
                self.to_free.extend(uid);
            }
        }
    }

    /// `int sceKernelWaitThreadEnd(uid, int *stat, SceUInt *timeout)`.
    pub(crate) fn wait_thread_end(
        &mut self,
        uid: u32,
        stat: u32,
        timeout: Option<u64>,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        let delivered = self
            .cur()
            .joined
            .iter()
            .find(|&&(who, _)| who == uid)
            .map(|&(_, s)| s);
        if let Some(status) = delivered {
            // The thread ended while this one waited (and may be gone already): this is the result. It is kept
            // until the output is written, so a bad pointer can be retried.
            if stat != 0 {
                memory
                    .write_u32(stat, status as u32)
                    .map_err(Error::Memory)?;
            }
            self.cur().joined.retain(|&(who, _)| who != uid);
            return Ok(Res::Ret(0));
        }
        if self.take_timeout() {
            return Ok(Res::Ret(ERR_WAIT_TIMEOUT));
        }
        let Some(i) = self.thread_index(uid) else {
            return Ok(Res::Ret(ERR_UNKNOWN_THREAD_ID));
        };
        if self.threads[i].state != State::Dead {
            return Ok(Res::Block(Wait::ThreadEnd(uid), timeout));
        }
        if stat != 0 {
            let status = self.threads[i].exit_status as u32;
            memory.write_u32(stat, status).map_err(Error::Memory)?;
        }
        Ok(Res::Ret(0))
    }

    /// `int sceKernelDelayThread(us)`: sleeps; the deadline is the only thing that ends it.
    pub(crate) fn delay_thread(&mut self, us: u64) -> Res {
        if self.take_timeout() {
            return Res::Ret(0);
        }
        Res::Block(Wait::Sleep, Some(us))
    }

    /// Sleeps until the next vertical blank of a 60 Hz display.
    pub(crate) fn wait_vblank(&mut self) -> Res {
        if self.take_timeout() {
            return Res::Ret(0);
        }
        let now = self.now_us();
        Res::Block(Wait::Sleep, Some(VBLANK_US - now % VBLANK_US))
    }

    /// `int sceKernelChangeThreadPriority(uid, priority)` (uid 0 is the calling thread).
    pub(crate) fn change_priority(&mut self, uid: u32, priority: u32) -> Res {
        let priority = user_priority(priority);
        let index = if uid == 0 {
            Some(self.current)
        } else {
            self.thread_index(uid)
        };
        let Some(i) = index else {
            return Res::Ret(ERR_UNKNOWN_THREAD_ID);
        };
        self.threads[i].priority = priority;
        self.need_switch = true;
        Res::Ret(0)
    }
}

/// A NUL-terminated string from guest memory, at most 64 bytes of it.
fn read_cstr(memory: &Memory, address: u32) -> Result<String, Error> {
    if address == 0 {
        return Ok(String::new());
    }
    let mut bytes = Vec::new();
    for k in 0..64 {
        match memory
            .read_u8(address.wrapping_add(k))
            .map_err(Error::Memory)?
        {
            0 => break,
            b => bytes.push(b),
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl Kernel {
    /// The uid of the running thread.
    #[inline]
    pub fn cur_uid_public(&self) -> u32 {
        self.cur_uid()
    }

    /// Creates a thread that starts at `entry` with `args` in `r0`-`r3`, ready to run, with a stack of its own.
    pub fn spawn_thread(
        &mut self,
        entry: u32,
        args: &[u32],
        memory: &mut Memory,
    ) -> Result<u32, Error> {
        let stack_uid = self.alloc_mem_block(0, START_STACK_SIZE, 0, memory)?;
        let stack = self.blocks[&stack_uid];
        let uid = self.new_uid();
        let mut thread = Thread::new(uid, "start", MAIN_PRIORITY, stack, State::Ready);
        thread.stack_uid = Some(stack_uid);
        thread.entry = entry;
        let mut context = Cpu::new(entry & !1);
        context.thumb = entry & 1 != 0;
        for (i, a) in args.iter().take(4).enumerate() {
            context.r[i] = *a;
        }
        context.r[13] = stack.base + stack.size;
        context.r[14] = EXIT_SENTINEL | 1;
        thread.context = Some(context);
        self.threads.push(thread);
        Ok(uid)
    }

    /// Parks the running thread until thread `uid` ends. Returns false, without parking, when there is nothing to
    /// wait for: the thread is unknown or has ended already.
    pub fn wait_for_thread(&mut self, uid: u32) -> bool {
        let live = self
            .thread_index(uid)
            .is_some_and(|i| self.threads[i].state != State::Dead);
        if live {
            self.cur().state = State::Waiting(Wait::ThreadEnd(uid));
            self.need_switch = true;
        }
        live
    }

    /// Removes an ended thread and returns its exit status.
    pub fn reap_thread(&mut self, uid: u32) -> i32 {
        // An exit-and-delete child is gone already: its status was handed to this waiter when it ended.
        let joined = &mut self.cur().joined;
        let delivered = joined
            .iter()
            .position(|&(who, _)| who == uid)
            .map(|i| joined.remove(i).1);
        match self.thread_index(uid) {
            Some(i) => {
                let status = self.threads[i].exit_status;
                self.remove_thread(i);
                status
            }
            None => delivered.unwrap_or(0),
        }
    }
}

/// Stack of a thread made by [`Kernel::spawn_thread`] (module start functions and the like).
const START_STACK_SIZE: u32 = 0x4_0000;

/// A priority argument: either a plain number (lower runs first), or `0x10000000 | (0x100 + n)`, which means "the
/// default priority (160) plus `n`" (the public headers' `SCE_KERNEL_DEFAULT_PRIORITY_USER` is `0x10000100`).
fn user_priority(value: u32) -> i32 {
    if value >> 28 == 1 {
        MAIN_PRIORITY + (value & 0xfff) as i32 - 0x100
    } else {
        value as i32
    }
}

/// The step count at which the virtual clock reads `microseconds`, or `None` when the clock cannot count that far: no
/// thread could ever wake at such a deadline, and an idle jump to a saturated count would repeat without progress.
pub(crate) fn steps_at(microseconds: u64) -> Option<u64> {
    microseconds.checked_mul(STEPS_PER_US)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_beyond_the_clocks_range_has_no_step_count() {
        assert_eq!(steps_at(10), Some(10 * STEPS_PER_US));
        assert_eq!(
            steps_at(u64::MAX / STEPS_PER_US),
            Some(u64::MAX / STEPS_PER_US * STEPS_PER_US)
        );
        assert_eq!(steps_at(u64::MAX / STEPS_PER_US + 1), None);
    }

    /// Four runnable threads, the running one at `priorities[0]`.
    fn runnable(priorities: &[i32]) -> (Kernel, Vec<usize>) {
        let (mut kernel, mut memory) = (Kernel::new(), Memory::new());
        let mut indices = Vec::new();
        for _ in priorities {
            let uid = kernel.spawn_thread(0x8100_0001, &[], &mut memory).unwrap();
            indices.push(kernel.thread_index(uid).unwrap());
        }
        // Only these threads exist for the scheduler.
        for t in &mut kernel.threads {
            t.state = State::Dormant;
        }
        for (&i, &p) in indices.iter().zip(priorities) {
            kernel.threads[i].priority = p;
            kernel.threads[i].state = State::Ready;
        }
        kernel.current = indices[0];
        kernel.threads[indices[0]].state = State::Running;
        kernel.threads[indices[0]].context = None;
        for &i in &indices[1..] {
            kernel.threads[i]
                .context
                .get_or_insert_with(|| Cpu::new(0x8100_0000));
        }
        (kernel, indices)
    }

    #[test]
    fn the_best_three_priorities_share_the_cores_and_a_fourth_waits() {
        let (mut kernel, t) = runnable(&[160, 200, 100, 150]);
        let mut cpu = Cpu::new(0x8100_0000);
        let mut ran = Vec::new();
        // Fewer turns than it takes the passed-over thread to starve (`STARVATION_SLICES`).
        for _ in 0..24 {
            kernel.reschedule(&mut cpu).unwrap();
            ran.push(kernel.current);
            assert_eq!(kernel.share, SHARE_UNIT / 3);
        }
        // 100 first (just as good a claim, better priority), then all three in turn; 200 never.
        assert_eq!(ran[0], t[2]);
        for i in [t[0], t[2], t[3]] {
            assert_eq!(ran.iter().filter(|&&r| r == i).count(), 8, "{ran:?}");
        }
        assert!(!ran.contains(&t[1]));
        // Three at once: three instructions make the time of one.
        let before = kernel.now_us();
        kernel.advance(3 * STEPS_PER_US * 10);
        assert_eq!(kernel.now_us() - before, 10);
    }

    #[test]
    fn with_fewer_threads_than_cores_a_low_priority_one_runs_too() {
        let (mut kernel, t) = runnable(&[160, 200]);
        let mut cpu = Cpu::new(0x8100_0000);
        // Turn about: the second core is free for the worse priority.
        let mut ran = Vec::new();
        for _ in 0..4 {
            kernel.reschedule(&mut cpu).unwrap();
            ran.push(kernel.current);
            assert_eq!(kernel.share, SHARE_UNIT / 2);
        }
        assert_eq!(ran, [t[0], t[1], t[0], t[1]]);
        // Alone, an instruction is a whole one again.
        kernel.threads[t[0]].state = State::Waiting(Wait::Sleep);
        kernel.threads[t[0]].deadline = Some(u64::MAX / 2);
        kernel.reschedule(&mut cpu).unwrap();
        assert_eq!((kernel.current, kernel.share), (t[1], SHARE_UNIT));
        let before = kernel.now_us();
        kernel.advance(STEPS_PER_US * 10);
        assert_eq!(kernel.now_us() - before, 10);
    }

    #[test]
    fn a_thread_that_becomes_ready_gets_its_share_of_the_cores_at_once() {
        // Main runs alone, then wakes a worse-priority thread: a free core takes it, so the clock goes at half rate from
        // now on, not from the end of the slice.
        let (mut kernel, t) = runnable(&[160, 200]);
        let mut cpu = Cpu::new(0x8100_0000);
        kernel.threads[t[1]].state = State::Waiting(Wait::Sleep);
        kernel.threads[t[1]].deadline = Some(u64::MAX / 2);
        kernel.reschedule(&mut cpu).unwrap();
        assert_eq!(kernel.share, SHARE_UNIT);
        kernel.wake_thread(t[1]);
        assert!(
            kernel.need_switch,
            "the scheduler is not asked to look again"
        );
        kernel.reschedule(&mut cpu).unwrap();
        assert_eq!(kernel.share, SHARE_UNIT / 2);
    }

    #[test]
    fn the_latest_deadline_the_clock_could_reach_before_still_wakes_its_thread() {
        let (mut kernel, t) = runnable(&[160, 200]);
        let mut cpu = Cpu::new(0x8100_0000);
        for &i in &t {
            kernel.threads[i].state = State::Waiting(Wait::Sleep);
        }
        kernel.threads[t[0]].deadline = Some(u64::MAX / STEPS_PER_US);
        kernel.reschedule(&mut cpu).unwrap();
        assert_eq!(kernel.current, t[0]);
        assert_eq!(kernel.now_us(), u64::MAX / STEPS_PER_US);
    }

    #[test]
    fn a_removed_thread_leaves_no_pad_read_record() {
        let (mut kernel, mut memory) = (Kernel::new(), Memory::new());
        let uid = kernel.spawn_thread(0x8100_0001, &[], &mut memory).unwrap();
        kernel.ctrl_read_blank.insert(uid, 3);
        let index = kernel.thread_index(uid).unwrap();
        kernel.remove_thread(index);
        assert!(!kernel.ctrl_read_blank.contains_key(&uid));
    }

    /// The clock is a measured compromise (postmortem 016): a change of it changes how long the game's loading and heavy
    /// frames are in game time, and invalidates recorded pad scripts, so it must be a decision, not a drift.
    #[test]
    fn the_virtual_clock_is_the_measured_700_instructions_a_microsecond() {
        assert_eq!(STEPS_PER_US, 700);
        // A 20 ms stretch of the console's loading code (about 9 million instructions) is 12.9 ms of game time.
        assert_eq!(9_000_000 / STEPS_PER_US, 12_857);
    }
}
