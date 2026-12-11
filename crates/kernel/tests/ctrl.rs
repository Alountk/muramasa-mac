//! The controller reads: argument checks, the neutral state, and the wait of the blocking read.
use cpu::Cpu;
use kernel::*;

const CODE: u32 = 0x8100_0000;
const DATA: u32 = 0x8100_2000;
const STACK: u32 = 0x7000_0000;
const RET: u32 = CODE + 0x700;
const STUBS: u32 = 0x8200_0000;
const NIDS: &[u32] = &[
    SCE_CTRL_PEEK_BUFFER_POSITIVE,
    SCE_CTRL_READ_BUFFER_POSITIVE,
    SCE_DISPLAY_WAIT_VBLANK_START,
    SCE_KERNEL_DELAY_THREAD,
];

fn stub(nid: u32) -> u32 {
    STUBS + 16 * NIDS.iter().position(|&n| n == nid).unwrap() as u32
}

struct Rig {
    system: System,
    cpu: Cpu,
}

impl Rig {
    fn new() -> Rig {
        let mut system = System::new();
        system.memory.map(CODE, 0x1000).unwrap();
        system.memory.map(DATA, 0x1000).unwrap();
        system.memory.map(STACK, 0x1_0000).unwrap();
        for &nid in NIDS {
            system.register_import(stub(nid), "Test", nid);
        }
        let mut cpu = Cpu::new(CODE);
        cpu.r[13] = STACK + 0x1_0000 - 8;
        Rig { system, cpu }
    }

    fn invoke(&mut self, nid: u32, args: [u32; 3]) -> u32 {
        self.cpu.r[..3].copy_from_slice(&args);
        self.cpu.r[14] = RET | 1;
        self.cpu.r[15] = stub(nid);
        for _ in 0..2_000_000 {
            self.system.step(&mut self.cpu).unwrap();
            if self.cpu.r[15] == RET {
                return self.cpu.r[0];
            }
        }
        panic!("the call did not finish");
    }
}

#[test]
fn a_peek_reports_a_controller_with_nothing_pressed() {
    let mut r = Rig::new();
    r.system.memory.write(DATA, &[0xee; 0x40]).unwrap();
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    let pad = r.system.memory.read(DATA, 0x40).unwrap().to_vec();
    assert_eq!(&pad[8..12], &[0; 4], "no buttons");
    assert_eq!(&pad[12..16], &[0x80; 4], "sticks at rest");
    assert_eq!(
        &pad[16..0x20],
        &[0; 16],
        "no analogue button, nothing reserved"
    );
    assert_eq!(
        &pad[0x20..],
        &[0xee; 0x20],
        "only one SceCtrlData is written"
    );
}

#[test]
fn a_read_takes_the_new_sample_at_once_and_waits_for_the_next_blank_once_it_was_taken() {
    let mut r = Rig::new();
    // The sample of the blank at time 0 has not been read: the first read answers at once.
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 4]), 1);
    let first = r.system.kernel.now_us();
    assert!(first < 1000, "answered at {first} us");
    let stamp = u64::from_le_bytes(r.system.memory.read(DATA, 8).unwrap().try_into().unwrap());
    assert_eq!(stamp, first, "the time stamp is the time of the answer");
    // That sample is taken: the next read waits for the following blank, not another whole frame from now.
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    let second = r.system.kernel.now_us();
    assert!(
        (VBLANK_US..VBLANK_US + 1000).contains(&second),
        "waited until {second} us"
    );
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert!((2 * VBLANK_US..2 * VBLANK_US + 1000).contains(&r.system.kernel.now_us()));
}

#[test]
fn a_game_that_waits_for_a_blank_and_then_reads_the_pad_steps_once_per_blank() {
    // The game's main loop: wait for the vertical blank, read the pad, work. Each step takes one blank, not two:
    // a read that waited again for the next blank made the game run at half speed (postmortem 018).
    let mut r = Rig::new();
    for step in 1..=10u64 {
        assert_eq!(r.invoke(SCE_DISPLAY_WAIT_VBLANK_START, [0, 0, 0]), 0);
        assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
        let now = r.system.kernel.now_us();
        assert!(
            (step * VBLANK_US..step * VBLANK_US + 1000).contains(&now),
            "step {step} ended at {now} us"
        );
    }
}

#[test]
fn bad_arguments_are_refused_before_anything_is_written_or_waited() {
    let mut r = Rig::new();
    r.system.memory.write(DATA, &[0xee; 0x20]).unwrap();
    for args in [[1, DATA, 1], [0, DATA, 0], [0, DATA, 65]] {
        assert_eq!(
            r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, args),
            ERR_CTRL_INVALID_ARG,
            "{args:x?}"
        );
    }
    assert_eq!(r.system.kernel.now_us(), 0, "an invalid call does not wait");
    assert_eq!(r.system.memory.read(DATA, 0x20).unwrap(), &[0xee; 0x20]);
    // An unmapped buffer is a fault of the caller: the call stops with an error and leaves memory alone.
    r.cpu.r[..3].copy_from_slice(&[0, 0x1000_0000, 1]);
    r.cpu.r[14] = RET | 1;
    r.cpu.r[15] = stub(SCE_CTRL_PEEK_BUFFER_POSITIVE);
    assert!(r.system.step(&mut r.cpu).is_err());
}

fn buttons(r: &Rig) -> u32 {
    u32::from_le_bytes(
        r.system
            .memory
            .read(DATA + 8, 4)
            .unwrap()
            .try_into()
            .unwrap(),
    )
}

#[test]
fn scripted_buttons_are_held_only_inside_their_window() {
    let mut r = Rig::new();
    r.system.kernel.pad_script = vec![
        PadPress {
            from_us: 0,
            until_us: VBLANK_US - 1000,
            buttons: button::CROSS,
        },
        PadPress {
            from_us: VBLANK_US - 500,
            until_us: 3 * VBLANK_US,
            buttons: button::START | button::UP,
        },
    ];
    // The first read answers at once, inside the first window; the next one at the first blank, after the first
    // window ended and inside the second.
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::CROSS);
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::START | button::UP);
    // A peek answers at once, at the same time.
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::START | button::UP);
    // Past every window nothing is held.
    r.system.kernel.pad_script[1].until_us = 1;
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), 0);
}

#[test]
fn live_buttons_are_added_to_the_scripted_ones_and_follow_changes() {
    use std::sync::{atomic::AtomicU32, atomic::Ordering, Arc};
    let mut r = Rig::new();
    let live = Arc::new(AtomicU32::new(button::CROSS));
    r.system.kernel.live_buttons = Some(live.clone());
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::CROSS);
    r.system.kernel.pad_script = vec![PadPress {
        from_us: 0,
        until_us: 10,
        buttons: button::START,
    }];
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::CROSS | button::START);
    live.store(0, Ordering::Relaxed);
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(buttons(&r), button::START);
}

fn sticks(r: &Rig) -> [u8; 4] {
    r.system
        .memory
        .read(DATA + 0xc, 4)
        .unwrap()
        .try_into()
        .unwrap()
}

#[test]
fn the_virtual_stick_buttons_move_the_left_stick_and_are_not_reported_as_buttons() {
    let mut r = Rig::new();
    // At rest both sticks are centred.
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(sticks(&r), [0x80; 4]);
    let hold = |r: &mut Rig, buttons| {
        r.system.kernel.pad_script = vec![PadPress {
            from_us: 0,
            until_us: u64::MAX,
            buttons,
        }];
        assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    };
    hold(&mut r, button::STICK_RIGHT | button::CROSS);
    assert_eq!(sticks(&r), [255, 0x80, 0x80, 0x80]);
    assert_eq!(buttons(&r), button::CROSS);
    hold(&mut r, button::STICK_LEFT);
    assert_eq!(sticks(&r), [0, 0x80, 0x80, 0x80]);
    hold(&mut r, button::STICK_UP);
    assert_eq!(sticks(&r), [0x80, 0, 0x80, 0x80]);
    hold(&mut r, button::STICK_DOWN | button::STICK_RIGHT);
    assert_eq!(sticks(&r), [255, 255, 0x80, 0x80]);
    // Opposite directions held together cancel out.
    hold(&mut r, button::STICK_LEFT | button::STICK_RIGHT);
    assert_eq!(sticks(&r), [0x80; 4]);
    assert_eq!(buttons(&r), 0);
}

#[test]
fn a_pad_script_names_buttons_and_the_seconds_they_are_held() {
    let script =
        kernel::parse_pad_script("left@66-66.3,cross@67-67.5,stick_right@110-400").unwrap();
    assert_eq!(
        script,
        vec![
            kernel::PadPress {
                from_us: 66_000_000,
                until_us: 66_300_000,
                buttons: kernel::button::LEFT
            },
            kernel::PadPress {
                from_us: 67_000_000,
                until_us: 67_500_000,
                buttons: kernel::button::CROSS
            },
            kernel::PadPress {
                from_us: 110_000_000,
                until_us: 400_000_000,
                buttons: kernel::button::STICK_RIGHT
            },
        ]
    );
    assert!(kernel::parse_pad_script("").unwrap().is_empty());
}

#[test]
fn a_malformed_pad_script_is_an_error_not_a_panic() {
    for bad in [
        "jump@1-2",
        "cross",
        "cross@1",
        "cross@a-2",
        "cross@1-b",
        "cross@-1-2",
    ] {
        assert!(kernel::parse_pad_script(bad).is_err(), "{bad}");
    }
}

#[test]
fn recording_the_live_buttons_writes_a_pad_script_that_replays_them() {
    use std::sync::{atomic::AtomicU32, atomic::Ordering, Arc};
    let dir = std::env::temp_dir().join(format!("pad-record-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pad.txt");
    let mut r = Rig::new();
    let live = Arc::new(AtomicU32::new(button::CROSS));
    r.system.kernel.live_buttons = Some(live.clone());
    r.system.kernel.pad_record = Some(PadRecorder::new(file.clone()));
    let read = |r: &mut Rig| {
        assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
        r.system.kernel.now_us()
    };
    let t1 = read(&mut r);
    live.store(button::CROSS | button::STICK_LEFT, Ordering::Relaxed);
    let t2 = read(&mut r);
    live.store(0, Ordering::Relaxed);
    let t3 = read(&mut r);
    let script = parse_pad_script(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        script,
        vec![
            PadPress {
                from_us: t1,
                until_us: t3,
                buttons: button::CROSS
            },
            PadPress {
                from_us: t2,
                until_us: t3,
                buttons: button::STICK_LEFT
            },
        ]
    );
    // Replayed, the script holds what was held at each of those reads.
    let mut again = Rig::new();
    again.system.kernel.pad_script = script;
    assert_eq!(again.system.kernel.pad_script.len(), 2);
    // A button the script holds is not recorded: only the live keys are.
    let mut scripted = Rig::new();
    scripted.system.kernel.pad_record = Some(PadRecorder::new(dir.join("none.txt")));
    scripted.system.kernel.pad_script = vec![PadPress {
        from_us: 0,
        until_us: 100 * VBLANK_US,
        buttons: button::START,
    }];
    read(&mut scripted);
    assert!(!dir.join("none.txt").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_recording_keeps_a_button_still_held_and_the_exact_microseconds() {
    use std::sync::{atomic::AtomicU32, Arc};
    let dir = std::env::temp_dir().join(format!("pad-held-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pad.txt");
    let mut r = Rig::new();
    r.system.kernel.live_buttons = Some(Arc::new(AtomicU32::new(button::STICK_LEFT)));
    r.system.kernel.pad_record = Some(PadRecorder::new(file.clone()));
    assert_eq!(r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    let from = r.system.kernel.now_us();
    // Never released: the file still holds the button, from the read that saw it.
    let script = parse_pad_script(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(script.len(), 1);
    assert_eq!(
        (script[0].from_us, script[0].buttons),
        (from, button::STICK_LEFT)
    );
    assert!(script[0].until_us > from);
    // Nothing is left beside the file.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    // A time with an odd microsecond survives the text.
    let odd = parse_pad_script("cross@0.250005-0.250009").unwrap();
    assert_eq!((odd[0].from_us, odd[0].until_us), (250005, 250009));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_recording_leaves_a_sibling_file_alone_and_writes_again_after_a_failure() {
    use std::sync::{atomic::AtomicU32, atomic::Ordering, Arc};
    let dir = std::env::temp_dir().join(format!("pad-sibling-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let missing = dir.join("later");
    let file = missing.join("pad.txt");
    let mut r = Rig::new();
    let live = Arc::new(AtomicU32::new(button::CROSS));
    r.system.kernel.live_buttons = Some(live.clone());
    r.system.kernel.pad_record = Some(PadRecorder::new(file.clone()));
    // The destination's directory does not exist yet: the write fails.
    r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]);
    assert!(!file.exists());
    // It can be written from now on, and a file that shares the old fixed staging name, beside the destination, is
    // not touched.
    std::fs::create_dir_all(&missing).unwrap();
    std::fs::write(missing.join("pad.tmp"), "keep").unwrap();
    // The release comes at once, but the retry waits for its interval: a failing destination does not cost a write
    // at every change.
    live.store(0, Ordering::Relaxed);
    r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]);
    assert!(!file.exists());
    // Once the interval is over the next read publishes everything sampled meanwhile.
    for _ in 0..40 {
        r.invoke(SCE_CTRL_READ_BUFFER_POSITIVE, [0, DATA, 1]);
    }
    let script = parse_pad_script(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(script.len(), 1);
    assert_eq!(script[0].buttons, button::CROSS);
    assert_eq!(
        std::fs::read_to_string(missing.join("pad.tmp")).unwrap(),
        "keep"
    );
    // Only the recording and the sibling: no staging file is left.
    assert_eq!(std::fs::read_dir(&missing).unwrap().count(), 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "not readable by others");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_reading_thread_takes_each_blanks_sample_once() {
    // Three threads read twice from time 0: each takes the sample of blank 0 at once and that of blank 1 when it
    // comes. No reader takes a sample from another, so none is starved by one that reads at every blank.
    let mut r = Rig::new();
    // push {r4, r5, r6, lr}; mov r4, r0; mov r5, r1; mov r6, r2; blx r3; adds r1, r5, #8 (second record after the
    // first); mov r0, r4; mov r2, r6; blx r3; pop {r4, r5, r6, pc}
    let halfwords = [
        0xb570u16, 0x1c04, 0x1c0d, 0x1c16, 0x4798, 0x1c29, 0x3108, 0x1c20, 0x1c32, 0x4798, 0xbd70,
    ];
    let code: Vec<u8> = halfwords.iter().flat_map(|h| h.to_le_bytes()).collect();
    r.system.memory.write(CODE, &code).unwrap();
    let read = stub(SCE_CTRL_READ_BUFFER_POSITIVE);
    let buffers = [DATA, DATA + 0x100, DATA + 0x200];
    for &at in &buffers {
        r.system
            .kernel
            .spawn_thread(CODE | 1, &[0, at, 1, read], &mut r.system.memory)
            .unwrap();
    }
    // The thread run here only sleeps past the readers: push {r4, lr}; blx r3; pop {r4, pc}.
    let sleep: Vec<u8> = [0xb510u16, 0x4798, 0xbd10]
        .iter()
        .flat_map(|h| h.to_le_bytes())
        .collect();
    r.system.memory.write(CODE + 0x100, &sleep).unwrap();
    let delay = stub(SCE_KERNEL_DELAY_THREAD);
    let mut cpu = Cpu::new(CODE);
    r.system
        .run_thread(
            &mut cpu,
            (CODE + 0x100) | 1,
            &[3 * VBLANK_US as u32, 0, 0, delay],
            10_000_000,
            |_, _| {},
        )
        .unwrap();
    let stamp =
        |at: u32| u64::from_le_bytes(r.system.memory.read(at, 8).unwrap().try_into().unwrap());
    for &at in &buffers {
        // The second read wrote 8 bytes further: its own record, after the first's time stamp.
        let (first, second) = (stamp(at), stamp(at + 8));
        assert!(first < 1000, "{at:x}: first read at {first} us");
        assert!(
            (VBLANK_US..VBLANK_US + 1000).contains(&second),
            "{at:x}: second read at {second} us"
        );
    }
}

#[test]
fn a_controller_s_sticks_reach_the_game_as_they_are_unless_a_key_pushes_them() {
    let mut r = Rig::new();
    let at = u32::from_le_bytes([10, 200, 60, 250]);
    r.system.kernel.live_sticks = Some(std::sync::Arc::new(std::sync::atomic::AtomicU32::new(at)));
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(sticks(&r), [10, 200, 60, 250]);
    // A key (or the script) pushing the left stick wins over the controller on that axis.
    r.system.kernel.pad_script = vec![PadPress {
        from_us: 0,
        until_us: u64::MAX,
        buttons: button::STICK_RIGHT,
    }];
    assert_eq!(r.invoke(SCE_CTRL_PEEK_BUFFER_POSITIVE, [0, DATA, 1]), 1);
    assert_eq!(sticks(&r), [255, 200, 60, 250]);
}
