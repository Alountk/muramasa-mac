//! Runs the game in a window. The emulator runs on a worker thread and hands every few presented frames, drawn by
//! the software renderer, to the window; the keyboard is the controller. Usage:
//! `player <eboot.bin.elf> [modules-dir]`, with `MURAMASA_APP0` naming the game's decrypted content and
//! `MURAMASA_PLAYER_EVERY=N` (default 4) drawing every Nth presented frame.
//!
//! Keys: Enter = Start, Right Shift = Select, arrows = D-pad, X = Cross, Z = Circle, A = Square, S = Triangle,
//! Q = L1, W = R1, Escape = quit.
use cpu::Cpu;
use kernel::{button, System};
use minifb::{Key, Window, WindowOptions};
use sce::Module;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The modules the executable's own loader brings in, in the order we start them.
const MODULES: [&str; 5] = ["libc", "libfios2", "libult", "libface", "libsmart"];
const KEYS: [(Key, u32); 10] = [
    (Key::Enter, button::START),
    (Key::RightShift, button::SELECT),
    (Key::Up, button::UP),
    (Key::Down, button::DOWN),
    (Key::Left, button::LEFT),
    (Key::Right, button::RIGHT),
    (Key::X, button::CROSS),
    (Key::Z, button::CIRCLE),
    (Key::A, button::SQUARE),
    (Key::S, button::TRIANGLE),
];
/// Shoulders, and the left stick on the I/J/K/L cluster (the arrows are the directional buttons).
const SHOULDERS: [(Key, u32); 6] = [
    (Key::Q, button::L1),
    (Key::W, button::R1),
    (Key::I, button::STICK_UP),
    (Key::K, button::STICK_DOWN),
    (Key::J, button::STICK_LEFT),
    (Key::L, button::STICK_RIGHT),
];

/// The picture the window shows, as `0x00RRGGBB` pixels, and how many pictures were made.
struct Shared {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    made: u64,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let eboot = PathBuf::from(
        args.next()
            .expect("usage: player <eboot.bin.elf> [modules-dir]"),
    );
    let modules_dir = args
        .next()
        .map_or_else(|| eboot.with_file_name("modules"), PathBuf::from);
    let every: u64 = std::env::var("MURAMASA_PLAYER_EVERY")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(4);

    let live = Arc::new(AtomicU32::new(0));
    let quit = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(Mutex::new(Shared {
        width: 960,
        height: 544,
        pixels: vec![0; 960 * 544],
        made: 0,
    }));

    let worker = {
        let (live, quit, shared) = (live.clone(), quit.clone(), shared.clone());
        std::thread::Builder::new()
            .name("emulator".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let done = quit.clone();
                // A failure on this thread (a missing module, a bad ELF) must close the window, not leave it black.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    emulate(eboot, modules_dir, every, live, quit, shared)
                }));
                if result.is_err() {
                    eprintln!("-- the emulator stopped on a failure (see above)");
                }
                done.store(true, Ordering::Relaxed);
            })
            .expect("spawn the emulator thread")
    };

    let mut window = Window::new(
        "muramasa-rust",
        960,
        544,
        WindowOptions {
            resize: true,
            scale_mode: minifb::ScaleMode::AspectRatioStretch,
            ..WindowOptions::default()
        },
    )
    .expect("open the window");
    window.set_target_fps(60);
    let (mut shown, mut width, mut height, mut pixels) = (0, 960, 544, vec![0u32; 960 * 544]);
    while window.is_open() && !window.is_key_down(Key::Escape) && !quit.load(Ordering::Relaxed) {
        // A key released while another application is in front is not reported to this window, so it could stay
        // held. `Window::is_active` guards against that, except that in minifb 0.28 on macOS it is inverted
        // (true only when the window is NOT active), so there the keys are read regardless.
        let focused = cfg!(target_os = "macos") || window.is_active();
        let mut held = 0;
        if focused {
            for (key, bit) in KEYS.iter().chain(SHOULDERS.iter()) {
                if window.is_key_down(*key) {
                    held |= bit;
                }
            }
        }
        live.store(held, Ordering::Relaxed);
        // Copy the newest picture and let go of the lock: `update_with_buffer` sleeps to keep 60 frames a second,
        // and the emulator must not wait for that.
        {
            let s = shared.lock().expect("picture lock");
            if s.made != shown {
                shown = s.made;
                (width, height) = (s.width, s.height);
                pixels.clone_from(&s.pixels);
            }
        }
        window
            .update_with_buffer(&pixels, width, height)
            .expect("update the window");
    }
    // The game may be deep in a loop with no way to stop it from here: end the process, workers and all.
    drop(worker);
    std::process::exit(0);
}

/// macOS throttles the threads of a process with a window that is not in front (they ran at a few percent of a
/// core); asking for a user-initiated quality of service keeps the emulator at full speed.
#[cfg(target_os = "macos")]
fn run_at_full_speed() {
    extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    const QOS_CLASS_USER_INITIATED: u32 = 0x19;
    // SAFETY: a plain system call that only changes the calling thread's scheduling class.
    unsafe {
        pthread_set_qos_class_self_np(QOS_CLASS_USER_INITIATED, 0);
    }
}

#[cfg(not(target_os = "macos"))]
fn run_at_full_speed() {}

fn emulate(
    eboot: PathBuf,
    modules_dir: PathBuf,
    every: u64,
    live: Arc<AtomicU32>,
    quit: Arc<AtomicBool>,
    shared: Arc<Mutex<Shared>>,
) {
    run_at_full_speed();
    let mut system = System::new();
    system.lenient = std::env::var_os("MURAMASA_LENIENT").is_some();
    system.kernel.live_buttons = Some(live);
    system.kernel.set_keep_scenes_by_sync(true);
    if let Some(dirs) = std::env::var_os("MURAMASA_APP0") {
        system
            .kernel
            .mount("app0", std::env::split_paths(&dirs).collect());
    }
    let mut cpu = Cpu::new(0);
    let (stack_base, stack_size) = (0x7000_0000u32, 0x10_0000u32);
    system.memory.map(stack_base, stack_size).expect("stack");
    cpu.r[13] = stack_base + stack_size;
    let mut starts = Vec::new();
    for name in MODULES {
        let path = modules_dir.join(format!("{name}.suprx.elf"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let module = Module::parse(&bytes).expect("parse module");
        let loaded = system.load(&module, true).expect("load module");
        starts.push((name.to_string(), loaded.start | 1));
    }
    let bytes = std::fs::read(&eboot).expect("read eboot");
    let module = Module::parse(&bytes).expect("parse eboot");
    let loaded = system.load(&module, false).expect("load eboot");
    starts.push(("eboot".to_string(), loaded.start | 1));

    // Frames presented over the whole run (the kernel's counter restarts when the library is terminated).
    let (mut total, mut seen) = (0u64, 0u64);
    // After every step: draw the frame just presented, when it is one of the Nth.
    let mut capture = |system: &System| {
        let now = u64::from(system.kernel.gxm().presented);
        if now == seen {
            return;
        }
        total += now.saturating_sub(if now < seen { 0 } else { seen });
        seen = now;
        if total % every != 0 {
            return;
        }
        let draws = system.kernel.draws();
        let Some(scene) = draws
            .scene_for_sync(system.kernel.gxm().last_presented)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let picture = render::render_scene(scene, &system.memory);
        let mut s = shared.lock().expect("picture lock");
        s.width = picture.width;
        s.height = picture.height;
        s.pixels = picture
            .rgba
            .chunks_exact(4)
            .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
            .collect();
        s.made += 1;
    };
    let mut failed = false;
    for (name, start) in starts {
        eprintln!("-- {name}: start at {start:#x}");
        let result =
            system.run_thread_observed(&mut cpu, start, &[0, 0], u64::MAX, |_, _| {}, &mut capture);
        if let Err(e) = result {
            eprintln!("-- {name}: stopped: {e:?}");
            failed = true;
            break;
        }
    }
    // The game's main loop runs inside the executable's start routine, so this is only reached when it ends or
    // fails. The bootstrap context the routine returns to is not code (it starts at 0), and the scheduler has no
    // idle state to run the remaining threads from here: stop, and leave the last picture in the window.
    if !failed {
        eprintln!("-- the start routine returned; the last picture stays in the window until it is closed");
        while !quit.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        return;
    }
    quit.store(true, Ordering::Relaxed);
}
