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

const NIDS: &[u32] = &[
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
    SCE_KERNEL_EXIT_DELETE_THREAD,
    SCE_KERNEL_DELETE_THREAD,
    SCE_KERNEL_DELETE_LW_COND,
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
        for &nid in NIDS {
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

/// A routine that locks mutex `argp[0]`, unlocks it and exits with the sum of the two results (0 when both worked).
fn lock_unlock_routine(h: &mut Harness, at: u32) {
    h.write_code(
        at,
        &[
            0xb530, 0x680c, 0x1c20, 0x2101, 0x2200, 0x4b04, 0x4798, 0x1c05, 0x1c20, 0x2101, 0x4b02,
            0x4798, 0x1940, 0xbd30,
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

/// A routine that locks the lightweight mutex `argp[0]`, signals the condition `argp[1]` and unlocks the mutex,
/// exiting with status 0. It can only get the lock if the waiter released it.
fn lock_signal_unlock_routine(h: &mut Harness, at: u32) {
    h.write_code(
        at,
        &[
            0xb530, 0x680c, 0x684d, 0x1c20, 0x2101, 0x2200, 0x4b08, 0x4798, 0x1c28, 0x4b08, 0x4798,
            0x1c20, 0x2101, 0x4b07, 0x4798, 0x2000, 0xbd30,
        ],
    );
    for (offset, nid) in [
        (48, SCE_KERNEL_LOCK_LW_MUTEX),
        (52, SCE_KERNEL_SIGNAL_LW_COND),
        (56, SCE_KERNEL_UNLOCK_LW_MUTEX),
    ] {
        h.system.memory.write_u32(at + offset, stub(nid)).unwrap();
    }
}

/// A routine that counts down from `argp`-independent 6000, then calls `nid(argp[0], argp[1])`: 12000 instructions, long
/// enough to run for more than 10 virtual microseconds (17 at the clock of `STEPS_PER_US`) before it acts, and still
/// within one slice.
fn slow_call_routine(h: &mut Harness, at: u32, nid: u32) {
    h.write_code(
        at,
        &[
            0xb500, 0x6808, 0x6849, 0x4a03, 0x3a01, 0xd1fd, 0x4b03, 0x4798, 0x2000, 0xbd00,
        ],
    );
    h.system.memory.write_u32(at + 20, 6000).unwrap();
    h.system.memory.write_u32(at + 28, stub(nid)).unwrap();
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
fn a_thread_that_outranks_the_running_one_runs_at_once() {
    let mut h = Harness::new();
    for k in 0..3 {
        counter_routine(&mut h, CODE + 0x20 * k);
    }
    // Started in the order a, b, c; priorities 200, 100, 150 (a lower number runs first); main runs at 160.
    let a = h.spawn(CODE, 200, &[]);
    let b = h.spawn(CODE + 0x20, 100, &[]);
    let c = h.spawn(CODE + 0x40, 150, &[]);
    // b and c outrank main, so they have run by the time it goes on, b first; a, on a free core of the console, may
    // have run as well.
    assert_eq!(h.state_of(b), "Dead");
    assert_eq!(h.state_of(c), "Dead");
    let (b, c, a) = (h.join(b), h.join(c), h.join(a));
    assert!(b < c, "b {b}, c {c}");
    let mut order = [a, b, c];
    order.sort_unstable();
    assert_eq!(order, [1, 2, 3]);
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
    // Both the retried lock and the unlock worked: the status is the sum of their results.
    assert_eq!(h.join(t), 0);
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
                                                        // wait: any of bits 0x2, then clear all (mode OR | CLEAR = 0x03)
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x2, 0x03, DATA + 0x20]);
    assert_eq!(r, 0);
    assert_eq!(h.system.memory.read_u32(DATA + 0x20).unwrap(), 0x6);
    assert_eq!(h.join(t), 0);
    // Cleared by the wait: a poll-like wait with a timeout of zero now times out.
    h.system.memory.write_u32(DATA + 0x10, 0).unwrap();
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x2, 0x03, DATA + 0x20]);
    assert_eq!(r, 0x8002_8005);
}

#[test]
fn clear_pat_clears_only_the_awaited_bits_and_and_waits_for_all() {
    let mut h = Harness::new();
    let flag = h.invoke(SCE_KERNEL_CREATE_EVENT_FLAG, [0, 0, 0, 0]);
    let set = |h: &mut Harness, bits: u32| {
        h.invoke(SCE_KERNEL_SET_EVENT_FLAG, [flag, bits, 0, 0]);
    };
    h.system.memory.write_u32(h.cpu.r[13], 0).unwrap(); // no timeout pointer
    set(&mut h, 0x7);
    // Mode 5 is OR | CLEAR_PAT, what the game itself uses: bit 0 is awaited and only bit 0 is cleared.
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x1, 0x5, DATA + 0x20]),
        0
    );
    assert_eq!(
        h.system.memory.read_u32(DATA + 0x20).unwrap(),
        0x7,
        "the value seen"
    );
    // Bit 0 is gone, bits 1 and 2 stay: waiting for bit 0 again would block, waiting for bit 1 does not.
    h.system.memory.write_u32(DATA + 0x10, 0).unwrap();
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x1, 0x5, DATA + 0x20]),
        0x8002_8005
    );
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x2, 0x1, DATA + 0x20]),
        0
    );
    // AND (mode 0) needs every awaited bit: 0x6 is present, 0x9 is not.
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x6, 0x0, DATA + 0x20]),
        0
    );
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x9, 0x0, DATA + 0x20]),
        0x8002_8005
    );
}

#[test]
fn a_condition_releases_its_mutex_while_waiting_and_takes_it_back() {
    let mut h = Harness::new();
    lock_signal_unlock_routine(&mut h, CODE);
    let (mutex, cond) = (DATA + 0x300, DATA + 0x340);
    h.invoke(SCE_KERNEL_CREATE_LW_MUTEX, [mutex, 0, 0, 0]);
    h.invoke(SCE_KERNEL_CREATE_LW_COND, [cond, 0, 0, mutex]);
    assert_eq!(h.invoke(SCE_KERNEL_LOCK_LW_MUTEX, [mutex, 2, 0, 0]), 0);
    let t = h.spawn(CODE, 0xb0, &[mutex, cond]);
    // Waits (releasing the mutex), the thread takes it, signals and unlocks, main wakes holding the mutex with its count of 2 again.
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
    // 0x100000f6 is the default priority minus ten, so it outranks main and runs at once; 0x10000100 is the default
    // itself, main's.
    let priority_of = |h: &Harness, uid: u32| {
        let all = h.system.kernel.thread_summary();
        all.into_iter().find(|t| t.0 == uid).unwrap().2
    };
    let main = priority_of(&h, h.system.kernel.cur_uid_public());
    let urgent = h.spawn(CODE, 0x1000_00f6, &[]);
    assert_eq!(h.state_of(urgent), "Dead");
    assert_eq!(priority_of(&h, urgent), main - 10);
    let equal = h.spawn(CODE + 0x20, 0x1000_0100, &[]);
    assert_eq!(priority_of(&h, equal), main);
    assert_eq!(h.join(equal), 2);
}

#[test]
fn an_exit_delete_thread_is_gone_but_its_joiner_still_gets_the_status() {
    let mut h = Harness::new();
    h.write_code(CODE, &[0x2003, 0x4b01, 0x4798, 0, 0, 0]);
    h.system
        .memory
        .write_u32(CODE + 8, stub(SCE_KERNEL_EXIT_DELETE_THREAD))
        .unwrap();
    // A joiner waiting when the thread ends: the thread has a lower priority than main, so main waits first.
    let t = h.spawn(CODE, 0xb0, &[]);
    assert_eq!(h.join(t), 3);
    // Afterwards the uid is unknown (SCE_KERNEL_ERROR_UNKNOWN_THREAD_ID).
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_THREAD_END, [t, 0, 0, 0]),
        0x8002_8021
    );
    // A thread that outranks main ends and is deleted before anyone can wait for it.
    let u = h.spawn(CODE, 0x50, &[]);
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_THREAD_END, [u, 0, 0, 0]),
        0x8002_8021
    );
}

#[test]
fn a_deadline_that_passed_wins_over_a_notice_that_came_later() {
    let mut h = Harness::new();
    slow_call_routine(&mut h, CODE, SCE_KERNEL_SET_EVENT_FLAG);
    let flag = h.invoke(SCE_KERNEL_CREATE_EVENT_FLAG, [0, 0, 0, 0]);
    // The thread (lower priority) sets the flag after ~17 us of virtual time, within one slice; main gave up at 10.
    h.spawn(CODE, 0xb0, &[flag, 1]);
    h.system.memory.write_u32(DATA + 0x10, 10).unwrap();
    h.system.memory.write_u32(h.cpu.r[13], DATA + 0x10).unwrap();
    let r = h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 1, 1, DATA + 0x20]);
    assert_eq!(r, 0x8002_8005);
}

#[test]
fn a_bad_output_pointer_leaves_the_event_flag_alone() {
    let mut h = Harness::new();
    let flag = h.invoke(SCE_KERNEL_CREATE_EVENT_FLAG, [0, 0, 0x5, 0]);
    h.system.memory.write_u32(h.cpu.r[13], 0).unwrap();
    let bad = h.try_invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x1, 0x03, 0xdead_0000]);
    assert!(matches!(bad, Err(SystemError::Kernel(Error::Memory(_)))));
    // The failed call cleared nothing: the same wait with a valid pointer still sees the pattern.
    h.cpu = Cpu::new(CODE);
    h.cpu.r[13] = STACK + 0x1_0000 - 8;
    h.system.memory.write_u32(h.cpu.r[13], 0).unwrap();
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_EVENT_FLAG, [flag, 0x1, 0x03, DATA + 0x20]),
        0
    );
    assert_eq!(h.system.memory.read_u32(DATA + 0x20).unwrap(), 0x5);
}

#[test]
fn the_exclusive_monitor_does_not_survive_a_thread_switch() {
    let mut h = Harness::new();
    counter_routine(&mut h, CODE);
    h.spawn(CODE, 0xb0, &[]);
    h.cpu.exclusive = Some(DATA);
    // Main sleeps, the other thread runs, main is switched back in.
    h.invoke(SCE_KERNEL_DELAY_THREAD, [100, 0, 0, 0]);
    assert_eq!(h.cpu.exclusive, None);
}

#[test]
fn deleting_a_condition_returns_its_waiters_holding_the_mutex() {
    let mut h = Harness::new();
    call_routine(&mut h, CODE, SCE_KERNEL_DELETE_LW_COND);
    let (mutex, cond) = (DATA + 0x300, DATA + 0x340);
    h.invoke(SCE_KERNEL_CREATE_LW_MUTEX, [mutex, 0, 0, 0]);
    h.invoke(SCE_KERNEL_CREATE_LW_COND, [cond, 0, 0, mutex]);
    h.invoke(SCE_KERNEL_LOCK_LW_MUTEX, [mutex, 1, 0, 0]);
    h.spawn(CODE, 0xb0, &[cond, 0]);
    // SCE_KERNEL_ERROR_WAIT_DELETE_LW_COND, and the mutex is main's again.
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_LW_COND, [cond, 0, 0, 0]),
        0x8002_81c3
    );
    assert_eq!(h.invoke(SCE_KERNEL_UNLOCK_LW_MUTEX, [mutex, 1, 0, 0]), 0);
}

#[test]
fn deleting_a_thread_that_never_started_wakes_those_waiting_for_it() {
    let mut h = Harness::new();
    call_routine(&mut h, CODE, SCE_KERNEL_DELETE_THREAD);
    let dormant = h.invoke(SCE_KERNEL_CREATE_THREAD, [0, CODE | 1, 0xa0, 0x1000]);
    h.spawn(CODE, 0xb0, &[dormant, 0]);
    assert_eq!(
        h.invoke(SCE_KERNEL_WAIT_THREAD_END, [dormant, 0, 0, 0]),
        0x8002_8021
    );
}

#[test]
fn the_stack_of_a_finished_start_thread_is_released_and_reused() {
    let mut h = Harness::new();
    // mov r0, sp; bx lr: the status is the thread's initial stack pointer.
    h.write_code(CODE, &[0x4668, 0x4770]);
    let run = |h: &mut Harness| {
        h.system
            .run_thread(&mut h.cpu, CODE | 1, &[], 1000, |_, _| {})
            .unwrap() as u32
    };
    let first = run(&mut h);
    assert!(
        h.system.memory.read_u8(first - 4).is_err(),
        "unmapped again"
    );
    assert_eq!(run(&mut h), first, "the address range is reused");
}

#[test]
fn a_call_that_returns_exactly_at_the_end_of_a_slice_still_returns_its_value() {
    let mut h = Harness::new();
    // ldr r1, =N; loop: subs r1, #1; bne loop; movs r0, #7; nop; bx lr: 2N + 4 instructions, the last being the
    // 20 000th, where the time slice ends. An equal-priority thread is ready to take the CPU.
    h.write_code(CODE, &[0x4902, 0x3901, 0xd1fd, 0x2007, 0xbf00, 0x4770]);
    h.system.memory.write_u32(CODE + 12, 9998).unwrap();
    counter_routine(&mut h, CODE + 0x40);
    h.spawn(CODE + 0x40, 0xa0, &[]);
    let r = h
        .system
        .call(&mut h.cpu, CODE | 1, &[], 100_000, |_, _| {})
        .unwrap();
    assert_eq!(r, 7);
}

#[test]
fn a_join_status_survives_a_bad_output_pointer_and_a_host_wait_leaves_none_behind() {
    let mut h = Harness::new();
    h.write_code(CODE, &[0x2003, 0x4b01, 0x4798, 0, 0, 0]);
    h.system
        .memory
        .write_u32(CODE + 8, stub(SCE_KERNEL_EXIT_DELETE_THREAD))
        .unwrap();
    let t = h.spawn(CODE, 0xb0, &[]);
    let bad = h.try_invoke(SCE_KERNEL_WAIT_THREAD_END, [t, 0xdead_0000, 0, 0]);
    assert!(matches!(bad, Err(SystemError::Kernel(Error::Memory(_)))));
    // The retry with a valid pointer still gets the status although the thread is gone.
    h.cpu.r[15] = CODE;
    assert_eq!(h.join(t), 3);
    // A host-side run_thread leaves nothing for the next guest join to pick up.
    h.write_code(CODE + 0x40, &[0x2009, 0x4770]);
    h.system
        .run_thread(&mut h.cpu, (CODE + 0x40) | 1, &[], 1000, |_, _| {})
        .unwrap();
    let dormant = h.invoke(SCE_KERNEL_CREATE_THREAD, [0, CODE | 1, 0xa0, 0x1000]);
    let r = h.try_invoke(SCE_KERNEL_WAIT_THREAD_END, [dormant, 0, 0, 0]);
    assert_eq!(r, Err(SystemError::Kernel(Error::Deadlock)));
}

#[test]
fn a_retained_join_status_only_answers_for_its_own_thread() {
    let mut h = Harness::new();
    h.write_code(CODE, &[0x2003, 0x4b01, 0x4798, 0, 0, 0]);
    h.system
        .memory
        .write_u32(CODE + 8, stub(SCE_KERNEL_EXIT_DELETE_THREAD))
        .unwrap();
    let t = h.spawn(CODE, 0xb0, &[]);
    let bad = h.try_invoke(SCE_KERNEL_WAIT_THREAD_END, [t, 0xdead_0000, 0, 0]);
    assert!(bad.is_err());
    // Waiting for a different, never-started thread does not return the retained status.
    let dormant = h.invoke(SCE_KERNEL_CREATE_THREAD, [0, CODE | 1, 0xa0, 0x1000]);
    h.cpu.r[15] = CODE;
    let r = h.try_invoke(SCE_KERNEL_WAIT_THREAD_END, [dormant, 0, 0, 0]);
    assert_eq!(r, Err(SystemError::Kernel(Error::Deadlock)));
}

#[test]
fn a_start_function_that_exits_and_deletes_itself_still_returns_its_status() {
    let mut h = Harness::new();
    // movs r0, #9; ldr r1, [pc, #4]; blx r1; (literal: the ExitDeleteThread stub)
    h.write_code(CODE, &[0x2009, 0x4901, 0x4788, 0xbf00]);
    h.system
        .memory
        .write_u32(CODE + 8, stub(SCE_KERNEL_EXIT_DELETE_THREAD))
        .unwrap();
    let status = h
        .system
        .run_thread(&mut h.cpu, CODE | 1, &[], 1000, |_, _| {})
        .unwrap();
    assert_eq!(status, 9);
}

#[test]
fn reaping_one_thread_keeps_the_retained_status_of_another() {
    let mut h = Harness::new();
    h.write_code(CODE, &[0x2003, 0x4b01, 0x4798, 0, 0, 0]);
    h.system
        .memory
        .write_u32(CODE + 8, stub(SCE_KERNEL_EXIT_DELETE_THREAD))
        .unwrap();
    let t = h.spawn(CODE, 0xb0, &[]);
    assert!(h
        .try_invoke(SCE_KERNEL_WAIT_THREAD_END, [t, 0xdead_0000, 0, 0])
        .is_err());
    h.write_code(CODE + 0x40, &[0x2009, 0x4770]);
    h.system
        .run_thread(&mut h.cpu, (CODE + 0x40) | 1, &[], 1000, |_, _| {})
        .unwrap();
    h.cpu.r[15] = CODE;
    assert_eq!(h.join(t), 3);
}

#[test]
fn a_thread_that_keeps_being_passed_over_still_gets_to_run() {
    let mut h = Harness::new();
    // A thread of higher priority that never blocks: `b .`.
    h.write_code(CODE, &[0xe7fe]);
    h.spawn(CODE, 0x50, &[]);
    // Main (lower priority) only gets the CPU back through the starvation relief: its next call completes.
    let before = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    let after = h.invoke(SCE_KERNEL_GET_PROCESS_TIME_WIDE, [0; 4]);
    assert!(after >= before);
}
