//! Threads, scheduling, time and the synchronisation objects, driven by small hand-assembled Thumb routines that
//! call the kernel through registered import stubs.
use cpu::Cpu;
use kernel::*;

const CODE: u32 = 0x8100_0000;
const DATA: u32 = 0x8100_2000;
const STACK: u32 = 0x7000_0000;
/// Where the main thread's calls return to (a `b .` loop that is never reached: the harness stops first).
const RET: u32 = CODE + 0x700;
const STUBS: u32 = 0x8200_0000;

const NIDS: [u32; 19] = [
    SCE_KERNEL_CREATE_THREAD,
    SCE_KERNEL_START_THREAD,
    SCE_KERNEL_WAIT_THREAD_END,
    SCE_KERNEL_EXIT_THREAD,
    SCE_KERNEL_DELAY_THREAD,
    SCE_KERNEL_CREATE_MUTEX,
    SCE_KERNEL_LOCK_MUTEX,
    SCE_KERNEL_UNLOCK_MUTEX,
    SCE_KERNEL_CREATE_EVENT_FLAG,
    SCE_KERNEL_SET_EVENT_FLAG,
    SCE_KERNEL_WAIT_EVENT_FLAG,
    SCE_KERNEL_CREATE_LW_MUTEX,
    SCE_KERNEL_LOCK_LW_MUTEX,
    SCE_KERNEL_UNLOCK_LW_MUTEX,
    SCE_KERNEL_CREATE_LW_COND,
    SCE_KERNEL_WAIT_LW_COND,
    SCE_KERNEL_SIGNAL_LW_COND,
    SCE_KERNEL_GET_PROCESS_TIME_WIDE,
    SCE_KERNEL_CHANGE_THREAD_PRIORITY,
];

fn stub(nid: u32) -> u32 {
    STUBS
        + 16 * NIDS
            .iter()
            .position(|&n| n == nid)
            .expect("a registered NID") as u32
}

struct Harness {
    system: System,
    cpu: Cpu,
}

impl Harness {
    fn new() -> Harness {
        let mut system = System::new();
        system.memory.map(CODE, 0x1000).unwrap();
        system.memory.map(DATA, 0x1000).unwrap();
        system.memory.map(STACK, 0x1_0000).unwrap();
        for nid in NIDS {
            system.register_import(stub(nid), "Test", nid);
        }
        let mut cpu = Cpu::new(CODE);
        cpu.r[13] = STACK + 0x1_0000 - 8;
        Harness { system, cpu }
    }

    fn write_code(&mut self, at: u32, halfwords: &[u16]) {
        for (i, h) in halfwords.iter().enumerate() {
            self.system.memory.write_u16(at + 2 * i as u32, *h).unwrap();
        }
    }

    /// Calls a kernel function from the main thread and runs until the main thread has its result.
    fn try_invoke(&mut self, nid: u32, args: [u32; 4]) -> Result<u32, SystemError> {
        self.cpu.r[..4].copy_from_slice(&args);
        self.cpu.r[14] = RET | 1;
        self.cpu.r[15] = stub(nid);
        for _ in 0..2_000_000 {
            self.system.step(&mut self.cpu)?;
            if self.cpu.r[15] == RET {
                return Ok(self.cpu.r[0]);
            }
        }
        panic!("the call did not finish");
    }

    fn invoke(&mut self, nid: u32, args: [u32; 4]) -> u32 {
        self.try_invoke(nid, args).unwrap()
    }

    /// Creates a thread at `entry` with `priority` and starts it with the words `args` as its argument block.
    fn spawn(&mut self, entry: u32, priority: u32, args: &[u32]) -> u32 {
        let uid = self.invoke(SCE_KERNEL_CREATE_THREAD, [0, entry | 1, priority, 0x1000]);
        assert_eq!(uid >> 28, 0, "a uid, not an error code: {uid:#x}");
        let block = DATA + 0x800 + 0x40 * (uid & 0xf);
        for (i, a) in args.iter().enumerate() {
            self.system
                .memory
                .write_u32(block + 4 * i as u32, *a)
                .unwrap();
        }
        assert_eq!(
            self.invoke(
                SCE_KERNEL_START_THREAD,
                [uid, 4 * args.len() as u32, block, 0]
            ),
            0
        );
        uid
    }

    /// Waits for the thread and returns its exit status.
    fn join(&mut self, uid: u32) -> u32 {
        assert_eq!(
            self.invoke(SCE_KERNEL_WAIT_THREAD_END, [uid, DATA, 0, 0]),
            0
        );
        self.system.memory.read_u32(DATA).unwrap()
    }

    fn state_of(&self, uid: u32) -> String {
        let all = self.system.kernel.thread_summary();
        all.into_iter().find(|t| t.0 == uid).unwrap().3
    }
}

/// A routine that increments the counter at `DATA + 0x100` and exits with the new value (its position in the order
/// the threads ran). The 32-bit literal is the counter's address.
fn counter_routine(h: &mut Harness, at: u32) {
    h.write_code(at, &[0x4902, 0x680a, 0x3201, 0x600a, 0x1c10, 0x4770]);
    h.system.memory.write_u32(at + 12, DATA + 0x100).unwrap();
}

/// A routine that calls `nid(argp[0], argp[1])` and exits with status 0.
fn call_routine(h: &mut Harness, at: u32, nid: u32) {
    h.write_code(
        at,
        &[0xb500, 0x6808, 0x6849, 0x4b02, 0x4798, 0x2000, 0xbd00],
    );
    h.system.memory.write_u32(at + 16, stub(nid)).unwrap();
}

/// A routine that locks mutex `argp[0]`, unlocks it and exits with status 5.
fn lock_unlock_routine(h: &mut Harness, at: u32) {
    h.write_code(
        at,
        &[
            0xb510, 0x680c, 0x1c20, 0x2101, 0x2200, 0x4b04, 0x4798, 0x1c20, 0x2101, 0x4b03, 0x4798,
            0x2005, 0xbd10,
        ],
    );
    h.system
        .memory
        .write_u32(at + 28, stub(SCE_KERNEL_LOCK_MUTEX))
        .unwrap();
    h.system
        .memory
        .write_u32(at + 32, stub(SCE_KERNEL_UNLOCK_MUTEX))
        .unwrap();
}

#[test]
fn a_thread_runs_and_its_exit_status_reaches_the_waiter() {
    let mut h = Harness::new();
    counter_routine(&mut h, CODE);
    let t = h.spawn(CODE, 0xa0, &[]);
    assert_eq!(h.join(t), 1);
    // The thread's entry function returning is the same as calling sceKernelExitThread with its result.
    h.write_code(CODE + 0x40, &[0x2003, 0x4b01, 0x4798, 0, 0, 0]);
    h.system
        .memory
        .write_u32(CODE + 0x48, stub(SCE_KERNEL_EXIT_THREAD))
        .unwrap();
    let t = h.spawn(CODE + 0x40, 0xa0, &[]);
    assert_eq!(h.join(t), 3);
}

#[test]
fn the_highest_priority_thread_runs_first() {
    let mut h = Harness::new();
    for k in 0..3 {
        counter_routine(&mut h, CODE + 0x20 * k);
    }
    // Started in the order a, b, c; priorities 200, 100, 150 (a lower number runs first); main runs at 160.
    let a = h.spawn(CODE, 200, &[]);
    let b = h.spawn(CODE + 0x20, 100, &[]);
    let c = h.spawn(CODE + 0x40, 150, &[]);
    // b and c outrank main, so they have run; a has not.
    assert_eq!(h.state_of(a), "Ready");
    assert_eq!(h.state_of(b), "Dead");
    assert_eq!(h.state_of(c), "Dead");
    assert_eq!((h.join(b), h.join(c), h.join(a)), (1, 2, 3));
}

#[test]
fn sleeping_advances_virtual_time_without_waiting() {
    let mut h = Harness::new();
    let before = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    h.invoke(SCE_KERNEL_DELAY_THREAD, [50_000, 0, 0, 0]);
    let after = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    assert!(after - before >= 50_000, "{before} -> {after}");
    assert!(after - before < 60_000, "{before} -> {after}");
}

#[test]
fn a_mutex_held_by_another_thread_blocks_until_it_is_unlocked() {
    let mut h = Harness::new();
    lock_unlock_routine(&mut h, CODE);
    let mutex = h.invoke(SCE_KERNEL_CREATE_MUTEX, [0, 0, 0, 0]);
    assert_eq!(h.invoke(SCE_KERNEL_LOCK_MUTEX, [mutex, 1, 0, 0]), 0);
    let t = h.spawn(CODE, 0xa0, &[mutex]);
    // Main sleeps, the thread runs, finds the mutex taken and waits.
    h.invoke(SCE_KERNEL_DELAY_THREAD, [1000, 0, 0, 0]);
    assert_eq!(h.state_of(t), format!("Waiting(Mutex({mutex}))"));
    assert_eq!(h.invoke(SCE_KERNEL_UNLOCK_MUTEX, [mutex, 1, 0, 0]), 0);
    assert_eq!(h.join(t), 5);
    // Unlocking a mutex nobody holds is an error for the guest (SCE_KERNEL_ERROR_MUTEX_NOT_OWNED).
    assert_eq!(
        h.invoke(SCE_KERNEL_UNLOCK_MUTEX, [mutex, 1, 0, 0]),
        0x8002_8146
    );
}

#[test]
fn a_wait_with_a_timeout_gives_up() {
    let mut h = Harness::new();
    let flag = h.invoke(SCE_KERNEL_CREATE_EVENT_FLAG, [0, 0, 0, 0]);
    h.system.memory.write_u32(DATA + 0x10, 500).unwrap();
    // The fifth argument is the first word on the stack: the timeout pointer.
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    let start = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x1, 0x1, DATA + 0x20]);
    assert_eq!(r, 0x8002_8005);
    let end = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    assert!(end - start >= 500);
}

#[test]
fn event_flags_wake_a_waiter_and_clear_what_it_asked_for() {
    let mut h = Harness::new();
    call_routine(&mut h, CODE, SCE_KERNEL_SET_EVENT_FLAG);
    let flag = h.invoke(SCE_KERNEL_CREATE_EVENT_FLAG, [0, 0, 0, 0]);
    // A thread of lower priority than main sets bits 0x6 once main is waiting.
    let t = h.spawn(CODE, 0xb0, &[flag, 0x6]);
    h.system.memory.write_u32(h.cpu.r[13], 0).unwrap(); // no timeout
                                                        // wait: any of bits 0x2, then clear all (mode 0x01 | 0x20)
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x2, 0x21, DATA + 0x20]);
    assert_eq!(r, 0);
    assert_eq!(h.system.memory.read_u32(DATA + 0x20).unwrap(), 0x6);
    assert_eq!(h.join(t), 0);
    // Cleared by the wait: a poll-like wait with a timeout of zero now times out.
    h.system.memory.write_u32(DATA + 0x10, 0).unwrap();
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x2, 0x21, DATA + 0x20]);
    assert_eq!(r, 0x8002_8005);
}

#[test]
fn a_condition_releases_its_mutex_while_waiting_and_takes_it_back() {
    let mut h = Harness::new();
    call_routine(&mut h, CODE, SCE_KERNEL_SIGNAL_LW_COND);
    let (mutex, cond) = (DATA + 0x300, DATA + 0x340);
    h.invoke(SCE_KERNEL_CREATE_LW_MUTEX, [mutex, 0, 0, 0]);
    h.invoke(SCE_KERNEL_CREATE_LW_COND, [cond, 0, 0, mutex]);
    assert_eq!(h.invoke(SCE_KERNEL_LOCK_LW_MUTEX, [mutex, 2, 0, 0]), 0);
    let t = h.spawn(CODE, 0xb0, &[cond, 0]);
    // Waits (releasing the mutex), the thread signals, main wakes holding the mutex with its count of 2 again.
    assert_eq!(h.invoke(SCE_KERNEL_WAIT_LW_COND, [cond, 0, 0, 0]), 0);
    assert_eq!(h.join(t), 0);
    assert_eq!(h.invoke(SCE_KERNEL_UNLOCK_LW_MUTEX, [mutex, 1, 0, 0]), 0);
    assert_eq!(h.invoke(SCE_KERNEL_UNLOCK_LW_MUTEX, [mutex, 1, 0, 0]), 0);
    assert_eq!(
        h.invoke(SCE_KERNEL_UNLOCK_LW_MUTEX, [mutex, 1, 0, 0]),
        0x8002_8186
    );
}

#[test]
fn waiting_for_something_that_can_never_happen_is_a_deadlock() {
    let mut h = Harness::new();
    // A thread that was created and never started cannot end.
    let uid = h.invoke(SCE_KERNEL_CREATE_THREAD, [0, CODE | 1, 0xa0, 0x1000]);
    let r = h.try_invoke(SCE_KERNEL_WAIT_THREAD_END, [uid, 0, 0, 0]);
    assert_eq!(r, Err(SystemError::Kernel(Error::Deadlock)));
}

#[test]
fn a_start_function_runs_as_a_thread_and_its_status_is_the_result() {
    let mut h = Harness::new();
    // movs r0, #9; bx lr
    h.write_code(CODE, &[0x2009, 0x4770]);
    let status = h
        .system
        .run_thread(&mut h.cpu, CODE | 1, &[0, 0], 1000, |_, _| {})
        .unwrap();
    assert_eq!(status, 9);
    // The calling thread's registers are untouched.
    assert_eq!(h.cpu.r[13], STACK + 0x1_0000 - 8);
    assert_eq!(h.cpu.r[15], CODE);
}

#[test]
fn priorities_may_be_given_relative_to_the_default() {
    let mut h = Harness::new();
    counter_routine(&mut h, CODE);
    counter_routine(&mut h, CODE + 0x20);
    // 0x100000f6 is the default priority minus ten, so it outranks main; 0x10000100 is the default itself, which
    // main shares, so it waits its turn.
    let urgent = h.spawn(CODE, 0x1000_00f6, &[]);
    assert_eq!(h.state_of(urgent), "Dead");
    let equal = h.spawn(CODE + 0x20, 0x1000_0100, &[]);
    assert_eq!(h.state_of(equal), "Ready");
    assert_eq!(h.join(equal), 2);
}
