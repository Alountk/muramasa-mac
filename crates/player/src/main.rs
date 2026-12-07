//! Runs the game in a window. The emulator runs on a worker thread and hands every few presented frames, drawn by
//! the software renderer, to the window; the keyboard is the controller. Usage:
//! `player <eboot.bin.elf> [modules-dir]`, with `MURAMASA_APP0` naming the game's decrypted content and
//! `MURAMASA_PAD` (a pad script, as in the `run` example) and `MURAMASA_PLAYER_DUMP=dir` (every picture handed to the window, as
//! `<n>.png`; the window may show only the newest of two published between its updates) repeat and inspect a session. `MURAMASA_PLAYER_EVERY=N` (default 1) drawing every Nth presented frame. The game's clock is held to the wall
//! clock; `MURAMASA_PLAYER_UNPACED=1` lets it run free and `MURAMASA_PLAYER_STATS=1` prints game time against wall
//! time every five seconds.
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
use std::time::{Duration, Instant};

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
        .unwrap_or(1);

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

/// Keeps the game's virtual clock from running ahead of the wall clock. The kernel jumps its clock forward whenever
/// every thread waits, and the interpreter is faster than the game needs, so without this the game would run at
/// several times its speed.
struct Pacer {
    /// Wall time minus virtual time, in microseconds, at the moment the two were last lined up.
    offset_us: i64,
    /// How far the game was ahead of the wall clock at the last check (negative: behind).
    ahead_us: i64,
}

/// How far behind the wall clock the game may fall before the pacer stops trying to catch up (catching up would
/// run the game too fast for a while).
const MAX_LAG_US: i64 = 50_000;
/// How far behind the wall clock the game must be before pictures are skipped: a sleep overshoots by a little, and
/// that must not close the gate for a game that is keeping pace.
const BEHIND_US: i64 = 20_000;
/// The longest single sleep, so the window stays responsive.
const MAX_SLEEP_US: i64 = 100_000;

impl Pacer {
    fn new() -> Pacer {
        Pacer {
            offset_us: 0,
            ahead_us: 0,
        }
    }

    /// Whether the game is far enough behind the wall clock that drawing a picture would make it worse.
    fn behind(&self) -> bool {
        self.ahead_us < -BEHIND_US
    }

    /// Microseconds to sleep now, given the virtual and wall time elapsed.
    fn delay(&mut self, virtual_us: u64, wall_us: u64) -> u64 {
        let ahead = virtual_us as i64 + self.offset_us - wall_us as i64;
        self.ahead_us = ahead;
        if ahead < -MAX_LAG_US {
            // Behind: forget the debt.
            // `ahead_us` keeps the lag that was measured: the picture gate reads it.
            self.offset_us = wall_us as i64 - virtual_us as i64;
            return 0;
        }
        ahead.clamp(0, MAX_SLEEP_US) as u64
    }
}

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
    // A scripted controller (`MURAMASA_PAD`, as in the `run` example) held in virtual time, to repeat a session.
    if let Some(spec) = std::env::var_os("MURAMASA_PAD") {
        match kernel::parse_pad_script(&spec.to_string_lossy()) {
            Ok(script) => system.kernel.pad_script = script,
            Err(e) => {
                eprintln!("MURAMASA_PAD: {e}");
                quit.store(true, Ordering::Relaxed);
                return;
            }
        }
    }
    // Every picture handed to the window, written as `<dir>/<n>.png` (`MURAMASA_PLAYER_DUMP`); the window may skip
    // one when two are published between its updates.
    let dump = std::env::var_os("MURAMASA_PLAYER_DUMP").map(PathBuf::from);
    if let Some(dir) = &dump {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("MURAMASA_PLAYER_DUMP: {e}");
            quit.store(true, Ordering::Relaxed);
            return;
        }
    }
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
    let started = Instant::now();
    let mut pacer = Pacer::new();
    let paced = std::env::var_os("MURAMASA_PLAYER_UNPACED").is_none();
    let stats = std::env::var_os("MURAMASA_PLAYER_STATS").is_some();
    let mut last_stats = 0u64;
    let mut last_picture = Instant::now();
    let mut tick = 0u32;
    // For the stats: pictures drawn, pictures skipped because the game was behind, microseconds spent drawing.
    let (mut drawn, mut skipped, mut draw_us) = (0u64, 0u64, 0u64);
    let mut capture = |system: &System| {
        tick = tick.wrapping_add(1);
        if tick.is_multiple_of(2048) {
            let wall = started.elapsed().as_micros() as u64;
            if stats && wall / 5_000_000 != last_stats {
                last_stats = wall / 5_000_000;
                eprintln!(
                    "-- stats: game time {:.1} s, wall time {:.1} s, frames {total}, pictures {drawn}, skipped {skipped}, {:.1} ms a picture",
                    system.kernel.now_us() as f64 / 1e6,
                    wall as f64 / 1e6,
                    draw_us as f64 / 1000.0 / drawn.max(1) as f64
                );
            }
            if paced {
                // One sleep is at most a tenth of a second; keep sleeping until the lead is used up, so a game
                // that jumped far ahead does not run on with the rest of it, and stop when the window closes.
                let mut wall = wall;
                loop {
                    let wait = pacer.delay(system.kernel.now_us(), wall);
                    if wait == 0 || quit.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_micros(wait));
                    wall = started.elapsed().as_micros() as u64;
                }
            }
        }
        let now = u64::from(system.kernel.gxm().presented);
        if now == seen {
            return;
        }
        total += now.saturating_sub(if now < seen { 0 } else { seen });
        seen = now;
        if total % every != 0 {
            return;
        }
        // Drawing a picture takes the emulator's time. When the game is behind the wall clock, draw only if the
        // window has not had a new picture for a quarter of a second.
        let lagging =
            paced && pacer.behind() && last_picture.elapsed() < Duration::from_millis(250);
        let draws = system.kernel.draws();
        let Some(scene) = draws
            .scene_for_sync(system.kernel.gxm().last_presented)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if lagging {
            skipped += 1;
            return;
        }
        last_picture = Instant::now();
        let drawing = Instant::now();
        let picture = render::render_scene(scene, &system.memory);
        draw_us += drawing.elapsed().as_micros() as u64;
        drawn += 1;
        let made = {
            let mut s = shared.lock().expect("picture lock");
            s.width = picture.width;
            s.height = picture.height;
            s.pixels = picture
                .rgba
                .chunks_exact(4)
                .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
                .collect();
            s.made += 1;
            s.made
        };
        // Written after the window's lock is released: a slow disk must not freeze the window.
        if let Some(dir) = &dump {
            // Through a temporary name, so closing the window never leaves a truncated `<n>.png`.
            let file = dir.join(format!("{made}.png"));
            let partial = dir.join(format!("{made}.png.part"));
            if let Err(e) = std::fs::write(&partial, picture.to_png())
                .and_then(|()| std::fs::rename(&partial, &file))
            {
                eprintln!("MURAMASA_PLAYER_DUMP: {}: {e}", file.display());
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_ahead_of_the_wall_clock_sleeps_the_difference() {
        let mut p = Pacer::new();
        assert_eq!(p.delay(10_000, 4_000), 6_000);
        // On time or slightly behind: no sleep, and the debt is kept.
        assert_eq!(p.delay(10_000, 10_000), 0);
        assert_eq!(p.delay(10_000, 40_000), 0);
        assert_eq!(p.delay(50_000, 40_000), 10_000);
    }

    #[test]
    fn a_game_far_behind_forgets_the_debt_instead_of_running_fast_to_catch_up() {
        let mut p = Pacer::new();
        // Loading took a second of wall time for 10 ms of game time.
        assert_eq!(p.delay(10_000, 1_000_000), 0);
        // From here the game is lined up again: 20 ms of game time against 10 ms of wall time is 10 ms ahead...
        assert_eq!(p.delay(30_000, 1_010_000), 10_000);
        // ...and once the wall clock has caught up there is nothing to sleep.
        assert_eq!(p.delay(40_000, 1_030_000), 0);
    }

    #[test]
    fn the_measured_lag_is_kept_for_the_picture_gate_even_when_the_debt_is_forgotten() {
        let mut p = Pacer::new();
        assert_eq!(p.delay(10_000, 1_000_000), 0);
        assert!(p.ahead_us < 0, "the lag was {}", p.ahead_us);
    }

    #[test]
    fn a_small_overshoot_after_sleeping_does_not_count_as_behind() {
        let mut p = Pacer::new();
        assert_eq!(p.delay(10_000, 12_000), 0); // 2 ms late
        assert!(!p.behind());
        assert_eq!(p.delay(10_000, 40_000), 0); // 30 ms late
        assert!(p.behind());
        assert_eq!(p.delay(50_000, 40_000), 10_000); // ahead again
        assert!(!p.behind());
    }

    #[test]
    fn one_sleep_is_never_longer_than_a_tenth_of_a_second() {
        let mut p = Pacer::new();
        assert_eq!(p.delay(5_000_000, 0), 100_000);
    }
}
