//! Runs the game in a window. The emulator runs on a worker thread and, for every few presented frames, prepares the
//! scene (`render::prepare_scene`) and leaves it in a mailbox; the window (`window.rs`) draws the newest one on the
//! GPU at its own size, so drawing never waits for the emulator nor the emulator for drawing. Usage:
//! `player <eboot.bin.elf> [modules-dir]`, with `MURAMASA_APP0` naming the game's decrypted content and
//! `MURAMASA_SAVEDATA` the directory where the game's save data is kept (default `~/.muramasa-mac/savedata`),
//! `MURAMASA_ADDCONT` the decrypted add-on content the game opens as `addcont0:` (a directory holding
//! `OBOROMURAMASAPK1` to `OBOROMURAMASAPK4`): with it the game offers its add-on selector after the logos, as the
//! reference runtime does; without it the game goes straight to the story. `MURAMASA_TRACE_IO=1` prints every
//! `sceIoOpen` and `sceIoGetstat` (path and result) to stderr.
//!
//! Guest code runs as translated blocks (`docs/decisions/0002-jit.md`), the default; `MURAMASA_JIT=0` runs the interpreter instead, as does
//! `MURAMASA_PLAYER_PCHIST`, which samples instruction-level steps.
//! `MURAMASA_PLAYER_FULLSCREEN=1` opens the window borderless over the whole display (F11 switches either way).
//! `MURAMASA_PLAYER_PCHIST=from-to` prints where the guest spent its instructions between two seconds of game time.
//! `MURAMASA_PLAYER_SCALE=N` (default 2) opens the window at N times 960 x 544 logical pixels: 2 is about 1080p, 4
//! about 4K; the picture keeps its proportions when the window is resized. The game's colour buffers live on the GPU
//! at the window's real pixels (a whole multiple of 960 x 544, at most 8), so what the game draws is rasterised at
//! that size, not stretched from 960 x 544. `MURAMASA_PLAYER_RENDER=cpu` draws them with the CPU renderer at the
//! game's own size instead (the reference the GPU path is tested against; `MURAMASA_PLAYER_DUMP` pictures are then
//! 960 x 544, and with the GPU path they are the size of the buffers).
//! The game's serif text (descriptions, statistics, dialogue) is redrawn at four times its size with the Mac's Times
//! New Roman Bold, and the brush lettering is enlarged with a sharp outline; `MURAMASA_FONT=file.ttf` names another
//! font and `MURAMASA_SHARP_TEXT=0` keeps the game's own text.
//! `--texture-pack=<file.muratex or folder>` names the texture pack to play with (in place of the one the settings choose):
//! a pack file is unpacked once into `cache/texture-packs/` beside the settings, a folder is read where it is. It is for a
//! launcher that keeps the pack where the player keeps it, such as RecompLauncher; without it nothing changes.
//! `--dump-textures=<folder>` writes each texture the game draws there, once, as `<hash>_<w>x<h>.png`: the player's
//! own pictures, to enlarge and make a pack of their own from (`docs/texture-packs.md`).
//! The CPU renderer always keeps it.
//! `MURAMASA_PLAYER_SHOT=file.png` writes what the window draws on its surface once it has been open for
//! `MURAMASA_PLAYER_SHOT_AFTER` seconds (default 60). `MURAMASA_PAD_RECORD=file` writes the keys you press as a
//! pad script in the game's virtual time, to replay with `MURAMASA_PAD`. `MURAMASA_PAD` (a pad script, as in the `run` example) and `MURAMASA_PLAYER_DUMP=dir` (the scenes handed to the
//! window, drawn by the CPU renderer as `<n>.png`; the window may show only the newest of two published between
//! its updates) repeat and inspect a session. `MURAMASA_PLAYER_EVERY=N` (default 1) prepares every Nth presented
//! frame. The game's clock is held to the wall clock; `MURAMASA_PLAYER_UNPACED=1` lets it run free and
//! `MURAMASA_TRACE_NGS=1` prints what the game asks of the audio device (`sceNgs`), one line per new thing.
//! `MURAMASA_PLAYER_STATS=1` prints game time against wall time every five seconds, and the loudest sample the game
//! output in them. The game's sound plays on the
//! default output device; `MURAMASA_PLAYER_MUTE=1` turns it off. `MURAMASA_PLAYER_PCM=file` also writes the sound
//! handed to the device to `file` (when there is a device), as raw 16-bit little-endian samples as the game output them (interleaved, at its
//! port's rate).
//!
//! Keys: Enter = Start, Right Shift = Select, arrows = D-pad, X = Cross, Z = Circle, A = Square, S = Triangle,
//! Q = L1, W = R1, I/J/K/L = left stick, F11 = full screen, F12 = screenshot (a PNG in `screenshots/` beside the settings file), Escape = quit.
//!
//! A game controller (PlayStation, Xbox) works as it is plugged in, with its sticks analogue; both buttons of a
//! shoulder act as the console's one. Its PlayStation or Xbox button, or Start and Select together, opens the menu,
//! where the directions choose and change, Cross (A) confirms and Circle (B) goes back.
//!
//! On macOS an Xbox controller is read through the system's own framework (`native_pad.rs`), as the HID interface
//! `gilrs` reads gives the player nothing from it. `MURAMASA_TRACE_PAD=1` prints what each controller sends, with
//! the time, to see what a controller that does nothing, or is slow, is doing.
//!
//! Those keys and the controller's buttons can be changed in the menu, under Controls (Escape, F1 and F11 stay as
//! they are, and the menu's own keys too, so no mapping locks anybody out of it).
//!
//! F1, or Start and Select together, opens the settings menu (pre-beta) and pauses the game: volume, full screen,
//! resolution, enhanced text, language and controls, remembered in `~/.muramasa-mac/settings.txt` (`MURAMASA_SETTINGS` names another file). In the menu the arrows
//! choose and change, X confirms, and Z, Escape or F1 go back to the game. Spanish can be chosen once the translation
//! is installed with `scripts/install-spanish.sh` (into `lang/es/` beside the settings file); it applies at the next
//! start.
mod audio;
mod dock;
mod drawing;
mod home_button;
use gamedir as install;
mod menu;
mod overlay;
mod pad;
mod window;

use cpu::Cpu;
use kernel::System;
use sce::Module;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use window::Mailbox;

/// The modules the executable's own loader brings in, in the order we start them.
const MODULES: [&str; 5] = ["libc", "libfios2", "libult", "libface", "libsmart"];
/// The exit code when the folder given with `--game=` does not hold a game the player can run.
const NOT_A_GAME: i32 = 3;

/// The folder an argument of the form `--game=<folder>` names; an empty one names no folder, which is no game.
fn game_argument(arg: &str) -> Option<PathBuf> {
    arg.strip_prefix("--game=").map(PathBuf::from)
}

/// The texture pack an argument of the form `--texture-pack=<path>` names; an empty one names none.
fn texture_pack_argument(arg: &str) -> Option<PathBuf> {
    arg.strip_prefix("--texture-pack=")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// Where the game's pictures go when the setting asks for them: `texture-dump` in the data folder, which is nowhere
/// else the player writes. None when the setting is off or there is no data folder.
fn dump_folder(chosen: bool, data: Option<PathBuf>) -> Option<PathBuf> {
    data.filter(|_| chosen).map(|d| d.join("texture-dump"))
}

/// The folder an argument of the form `--dump-textures=<folder>` names; an empty one names none.
fn dump_textures_argument(arg: &str) -> Option<PathBuf> {
    arg.strip_prefix("--dump-textures=")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

/// The game in the folder `--game=` named, or what is wrong with it. An empty path would be looked at as the current
/// folder, so it names no game at all.
fn game_in(folder: &std::path::Path) -> Result<install::Game, String> {
    if folder.as_os_str().is_empty() {
        return Err("--game= names no folder".to_string());
    }
    match install::inspect(folder) {
        install::Found::Ready(game) => Ok(game),
        _ => Err(install::report(folder).1),
    }
}

/// Under RecompLauncher the output of the run goes to `{data}/logs/player-<time>.log`, the last few runs kept, so a
/// player can send it when something breaks. Anywhere else the output stays where it was.
fn keep_log() {
    if !install::managed(std::env::var_os("RECOMPLAUNCHER")) {
        return;
    }
    let Some(data) = data_root() else { return };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let Ok(file) = install::new_log(&data, now, 5) else {
        return;
    };
    let Ok(log) = std::fs::OpenOptions::new().append(true).open(&file) else {
        return;
    };
    use std::os::fd::AsRawFd;
    // SAFETY: both descriptors are open; dup2 copies the log's onto standard output and error.
    unsafe {
        libc::dup2(log.as_raw_fd(), 1);
        libc::dup2(log.as_raw_fd(), 2);
    }
}

fn main() {
    keep_log();
    let mut args = std::env::args().skip(1);
    // `player --check <folder>` says whether the folder holds a game the player can run, and runs nothing.
    if args.next().as_deref() == Some("--check") {
        let folder = args.next().expect("usage: player --check <game folder>");
        let (ready, said) = install::report(std::path::Path::new(&folder));
        println!("{said}");
        std::process::exit(if ready { 0 } else { 1 });
    }
    // The texture pack option is read apart: it is neither the game nor a module folder, whatever its place.
    let texture_pack = std::env::args()
        .skip(1)
        .find_map(|a| texture_pack_argument(&a));
    // `--dump-textures=<folder>` writes the game's own pictures there as they are drawn (see `render::dump_textures_to`).
    if let Some(dir) = std::env::args()
        .skip(1)
        .find_map(|a| dump_textures_argument(&a))
    {
        render::dump_textures_to(&dir);
    }
    let mut args = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with("--texture-pack=") && !a.starts_with("--dump-textures="));
    let settings_file = settings_file(std::env::var_os("MURAMASA_SETTINGS"), data_root());
    // With no arguments the game is the one inside the application or the folder the launcher kept; without one the
    // window says where the game is chosen.
    let (launch, no_game) = match args.next() {
        // `--game=<folder>`: the game folder to play, for a launcher or a shortcut. It is not kept for later runs.
        Some(arg) if game_argument(&arg).is_some() => {
            let folder = game_argument(&arg).unwrap_or_default();
            let found = game_in(&folder);
            if let Ok(game) = found {
                let kept = settings_file
                    .as_deref()
                    .and_then(install::remembered_addcont);
                (
                    Some(Launch::of(
                        game.eboot.clone(),
                        game.modules.clone(),
                        Some(&game),
                        kept,
                    )),
                    false,
                )
            } else {
                eprintln!("-- {}", found.err().unwrap_or_default());
                std::process::exit(NOT_A_GAME);
            }
        }
        Some(eboot) => {
            let eboot = PathBuf::from(eboot);
            let modules_dir = args
                .next()
                .map_or_else(|| eboot.with_file_name("modules"), PathBuf::from);
            (Some(Launch::of(eboot, modules_dir, None, None)), false)
        }
        // The game inside the application wins over the one the launcher kept.
        None => match std::env::current_exe()
            .ok()
            .and_then(|exe| install::bundled(&exe))
            .or_else(|| settings_file.as_deref().and_then(install::remembered))
        {
            Some(game) => (
                Some(Launch::of(
                    game.eboot.clone(),
                    game.modules.clone(),
                    Some(&game),
                    settings_file
                        .as_deref()
                        .and_then(install::remembered_addcont),
                )),
                false,
            ),
            None => (None, true),
        },
    };
    let every: u64 = std::env::var("MURAMASA_PLAYER_EVERY")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(1);

    keep_awake();
    let scale: u32 = std::env::var("MURAMASA_PLAYER_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|&n| (1..=8).contains(&n))
        .unwrap_or(2);

    let saved = settings_file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map_or_else(menu::Settings::default, |t| menu::Settings::parse(&t));
    // The environment forces some of them for this session only.
    let mut settings = saved.clone();
    settings.fullscreen |= std::env::var_os("MURAMASA_PLAYER_FULLSCREEN").is_some();
    // Started in Big Picture mode, a game opens full screen; for this session only, like the line above.
    settings.fullscreen |= install::big_picture(std::env::var_os("RECOMPLAUNCHER_MODE"));
    if std::env::var("MURAMASA_SHARP_TEXT").ok().as_deref() == Some("0") {
        settings.sharp_text = false;
    }
    render::show_sharp_text(settings.sharp_text);
    // The setting only fills in when `--dump-textures=` did not: the first folder named wins.
    if let Some(dir) = dump_folder(settings.dump_textures, data_root()) {
        render::dump_textures_to(&dir);
    }
    // A translation lives beside the settings; the chosen one is read in place of the game's file.
    let spanish = settings_file
        .as_ref()
        .map(|f| f.with_file_name("lang").join("es"))
        .filter(|dir| dir.join("NinPriPatch.cpk").is_file());
    let running = menu::language_in_use(settings.language, spanish.is_some());
    // The menu shows what runs; `saved` keeps the choice, which comes back if the translation does.
    settings.language = running;
    let mut menu = menu::Menu::new(spanish.is_some(), running);
    // The controller RecompLauncher says the player has is drawn until a pad is connected or used.
    if let Some(pad) = std::env::var("RECOMPLAUNCHER_PAD")
        .ok()
        .and_then(|v| settings::Controller::from_launcher(&v))
    {
        menu.controller = pad;
    }
    let controls = Controls {
        translation: spanish.filter(|_| running == menu::Language::Spanish),
        live: Arc::new(AtomicU32::new(0)),
        sticks: Arc::new(AtomicU32::new(pad::Pad::default().sticks())),
        paused: Arc::new(AtomicBool::new(false)),
        volume: Arc::new(AtomicU32::new(settings.volume)),
        audio_device: settings.audio_device.clone(),
    };
    let quit = Arc::new(AtomicBool::new(false));
    let mailbox: Mailbox = Arc::new(Mutex::new(None));
    // The window hands the GPU it opened to the render thread, which keeps the colour buffers on it
    // (`MURAMASA_PLAYER_RENDER=cpu` draws them with the CPU renderer instead, at the game's own size).
    let (gpu_tx, gpu_rx) = std::sync::mpsc::channel();
    let gpu_rx =
        (std::env::var("MURAMASA_PLAYER_RENDER").as_deref() != Ok("cpu")).then_some(gpu_rx);
    // The font is loaded even with enhanced text off, so the menu can switch it on.
    if let Some(file) = text_font(std::env::var_os("MURAMASA_FONT"), gpu_rx.is_none()) {
        sharpen_text(&file);
        sharpen_brush();
    }

    // The player's own larger versions of the game's textures: the folder beside the settings first, so what is put
    // there by hand wins, then the unpacked texture pack the settings choose.
    if let Some(file) = &settings_file {
        let mut dirs = vec![file.with_file_name("textures")];
        match &texture_pack {
            // A pack named on the command line is the one to play with; a pack that cannot be used is said, and the
            // game's own pictures are drawn: a pack is an extra, never a reason not to play.
            Some(pack) => {
                let cache = file.with_file_name("cache").join("texture-packs");
                match provision::texpack::cached(pack, &cache) {
                    Ok(dir) => dirs.push(dir),
                    Err(e) => eprintln!("-- no texture pack: {e}"),
                }
            }
            None => dirs.extend(
                settings
                    .texture_pack
                    .iter()
                    .map(|name| settings::texture_pack_dir(file, name)),
            ),
        }
        render::replace_textures_from_all(&dirs);
    }

    let worker = launch.map(|launch| {
        let (controls, quit, mailbox) = (controls.clone(), quit.clone(), mailbox.clone());
        let render = gpu_rx;
        std::thread::Builder::new()
            .name("emulator".into())
            .stack_size(64 << 20)
            .spawn(move || {
                let done = quit.clone();
                // A failure on this thread (a missing module, a bad ELF) must close the window, not leave it black.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    emulate(launch, every, controls, quit, mailbox, render)
                }));
                if result.is_err() {
                    eprintln!("-- the emulator stopped on a failure (see above)");
                }
                done.store(true, Ordering::Relaxed);
            })
            .expect("spawn the emulator thread")
    });

    let shot = std::env::var_os("MURAMASA_PLAYER_SHOT").map(|file| window::Shot {
        file: PathBuf::from(file),
        after: Duration::from_secs(
            std::env::var("MURAMASA_PLAYER_SHOT_AFTER")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60),
        ),
    });
    let result = window::run(window::Config {
        shot,
        scale,
        settings,
        saved,
        settings_file,
        menu,
        menu_font: menu_font(std::env::var_os("MURAMASA_FONT")),
        controls,
        quit: quit.clone(),
        mailbox,
        gpu: gpu_tx,
        no_game,
    });
    if let Err(e) = &result {
        eprintln!("-- {e}");
    }
    // The game may be deep in a loop with no way to stop it from here: end the process, workers and all.
    quit.store(true, Ordering::Relaxed);
    drop(worker);
    if result == Ok(true) {
        // Started by the launcher: ending is what closes this window, and the launcher starts the next player.
        if let Some(code) = restart_by_exit(std::env::var_os(install::LAUNCHER_ENV).is_some()) {
            std::process::exit(code);
        }
        // Replaces this process, so it only comes back when it could not.
        eprintln!("-- cannot start again: {}", start_again());
        std::process::exit(1);
    }
    std::process::exit(i32::from(result.is_err()));
}

/// The folders the game reads: its content (`app0:`, patch first) and its add-ons (`addcont0:`).
#[derive(Debug, PartialEq)]
struct Mounts {
    app0: Option<Vec<PathBuf>>,
    addcont: Option<PathBuf>,
}

impl Mounts {
    /// What `MURAMASA_APP0` (a list of folders) and `MURAMASA_ADDCONT` (one) name wins; else the add-on folder chosen
    /// by hand (`kept_addcont`) and the folders of the game the launcher kept, taken as they are (a colon in a
    /// folder name is not a separator).
    fn of(
        game: Option<&install::Game>,
        app0: Option<std::ffi::OsString>,
        addcont: Option<std::ffi::OsString>,
        kept_addcont: Option<PathBuf>,
    ) -> Mounts {
        Mounts {
            app0: app0
                .map(|dirs| std::env::split_paths(&dirs).collect())
                .or_else(|| game.map(|g| g.app0.clone())),
            addcont: addcont
                .map(PathBuf::from)
                .or(kept_addcont)
                .or_else(|| game.and_then(|g| g.addcont.clone())),
        }
    }
}

/// What the emulator thread starts: the executable, its modules, and the folders the game reads.
struct Launch {
    eboot: PathBuf,
    modules_dir: PathBuf,
    mounts: Mounts,
}

impl Launch {
    fn of(
        eboot: PathBuf,
        modules_dir: PathBuf,
        game: Option<&install::Game>,
        kept_addcont: Option<PathBuf>,
    ) -> Launch {
        let mounts = Mounts::of(
            game,
            std::env::var_os("MURAMASA_APP0"),
            std::env::var_os("MURAMASA_ADDCONT"),
            kept_addcont,
        );
        Launch {
            eboot,
            modules_dir,
            mounts,
        }
    }
}

/// The player run again with `args`, in the same environment but recording nothing.
fn again(player: &std::path::Path, args: Vec<std::ffi::OsString>) -> std::process::Command {
    let mut command = std::process::Command::new(player);
    command.args(args);
    for name in install::RECORDINGS {
        command.env_remove(name);
    }
    command
}

/// The status to end with so that the launcher that started this player starts a new one; `None` when no launcher did,
/// and the player starts itself again.
fn restart_by_exit(under_launcher: bool) -> Option<i32> {
    under_launcher.then_some(install::RESTART_STATUS)
}

/// Starts the player again in place of this process.
fn start_again() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    match std::env::current_exe() {
        Ok(player) => again(&player, std::env::args_os().skip(1).collect()).exec(),
        Err(e) => e,
    }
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

/// What the window and the emulator share while the game runs.
#[derive(Clone)]
pub struct Controls {
    /// The directory of the chosen translation, whose file is read in place of the game's.
    pub translation: Option<PathBuf>,
    /// The buttons held on the keyboard.
    pub live: Arc<AtomicU32>,
    /// Where the controller's sticks are, as `Kernel::live_sticks` has them.
    pub sticks: Arc<AtomicU32>,
    /// Set while the settings menu is open: the game waits.
    pub paused: Arc<AtomicBool>,
    /// `0..=menu::FULL_VOLUME`.
    pub volume: Arc<AtomicU32>,
    /// The sound output chosen in the launcher, by name; none is the system's default.
    pub audio_device: Option<String>,
}

/// Where the settings are kept.
fn settings_file(named: Option<std::ffi::OsString>, root: Option<PathBuf>) -> Option<PathBuf> {
    named
        .map(PathBuf::from)
        .or_else(|| root.map(|r| r.join("settings.txt")))
}

/// The data folder: the one RecompLauncher gives, else the one in the home folder.
fn data_root() -> Option<PathBuf> {
    install::data_root(
        std::env::var_os("RECOMPLAUNCHER_DATA"),
        std::env::var_os("HOME"),
    )
}

/// The line that opens a run in the log: which player, and how it runs the game. A problem report starts from it.
fn run_line(version: &str, jit_on: bool) -> String {
    format!(
        "-- player {version}: running {}",
        if jit_on {
            "translated blocks"
        } else {
            "the interpreter alone"
        }
    )
}

/// Notices that the game's clock falls behind the wall clock, which is the one sign that the emulator cannot keep up,
/// whatever the cause (the interpreter alone, a slow disk, a busy machine). It looks at windows of five seconds and
/// speaks after two in a row, then not again until the game has caught up.
struct Lag {
    wall_us: u64,
    game_us: u64,
    behind: u32,
    said: bool,
    /// The menu paused the game since the last window closed. Kept here, since a check that comes too early to close a
    /// window must not lose it.
    paused: bool,
}

/// Below this fraction of real time a window counts as behind.
const LAG_RATIO: f64 = 0.85;

impl Lag {
    fn new() -> Lag {
        Lag {
            wall_us: 0,
            game_us: 0,
            behind: 0,
            said: false,
            paused: false,
        }
    }

    /// Looks at the clocks. A window in which the menu paused the game is skipped, since it holds no game time. The
    /// fraction of real time the game ran at, when this is the moment to say so.
    fn look(&mut self, wall_us: u64, game_us: u64, paused: bool) -> Option<f64> {
        self.paused |= paused;
        let window = wall_us.saturating_sub(self.wall_us);
        if window < 5_000_000 {
            return None;
        }
        let ran = game_us.saturating_sub(self.game_us);
        (self.wall_us, self.game_us) = (wall_us, game_us);
        if std::mem::take(&mut self.paused) {
            self.behind = 0;
            return None;
        }
        let ratio = ran as f64 / window as f64;
        if ratio >= LAG_RATIO {
            (self.behind, self.said) = (0, false);
            return None;
        }
        self.behind += 1;
        if self.behind >= 2 && !self.said {
            self.said = true;
            return Some(ratio);
        }
        None
    }
}

/// Whether the game's code runs as translated blocks.
#[derive(Debug, PartialEq, Eq)]
enum Jit {
    On,
    Off,
    /// Asked for, but the program-counter histogram needs one instruction at a time.
    NotWithHistogram,
}

/// Translated blocks are the default: the interpreter alone cannot keep up with the game once the logos end (about
/// 0.6 times real time on an M2 Pro). `MURAMASA_JIT=0` runs the interpreter instead, and the histogram needs it.
fn jit_choice(var: Option<&std::ffi::OsStr>, histogram: bool) -> Jit {
    match var {
        Some(v) if v == "0" => Jit::Off,
        Some(_) if histogram => Jit::NotWithHistogram,
        None if histogram => Jit::Off,
        _ => Jit::On,
    }
}

/// The font the settings menu is written with. Without one there is no menu.
fn menu_font(named: Option<std::ffi::OsString>) -> Option<ab_glyph::FontVec> {
    let file = named.map_or_else(|| PathBuf::from(SYSTEM_SERIF), PathBuf::from);
    let font = std::fs::read(&file)
        .ok()
        .and_then(|bytes| ab_glyph::FontVec::try_from_vec(bytes).ok());
    if font.is_none() {
        eprintln!("-- no settings menu: no font at {}", file.display());
    }
    font
}

/// The serif font every Mac ships, close to the one the game's text was drawn from.
const SYSTEM_SERIF: &str = "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf";

/// The font file the game's text is to be redrawn with, from `MURAMASA_FONT`; `None` when drawing at the game's
/// size on the CPU, which keeps the game's own text.
fn text_font(font: Option<std::ffi::OsString>, on_cpu: bool) -> Option<PathBuf> {
    if on_cpu {
        return None;
    }
    Some(font.map_or_else(|| PathBuf::from(SYSTEM_SERIF), PathBuf::from))
}

/// Yuji Boku (SIL Open Font License, `assets/YujiBoku-OFL.txt`), cut down to its Latin characters: the menus' brush
/// font is redrawn with it.
const BRUSH_FONT: &[u8] = include_bytes!("../assets/YujiBoku-latin.ttf");

fn sharpen_brush() {
    if let Some(font) = render::Font::new(BRUSH_FONT.to_vec()) {
        render::sharpen_brush_with(font);
    }
}

/// Hands the font to the renderer. Without it the game runs with its own text.
fn sharpen_text(file: &std::path::Path) {
    let problem = match std::fs::read(file) {
        Ok(bytes) => match render::Font::new(bytes) {
            Some(font) => return render::sharpen_text_with(font),
            None => "not a TrueType or OpenType font".to_string(),
        },
        Err(e) => e.to_string(),
    };
    eprintln!(
        "-- the game's own text is used: {}: {problem}",
        file.display()
    );
}

/// `MURAMASA_PLAYER_SCENEINFO_TEX=dir` writes every texture the scene's draws sampled, as `<scene>_<n>.png`. It runs
/// on the render thread, after the textures read from colour buffers are resolved.
fn export_textures(number: u64, prepared: &render::PreparedScene) {
    let Some(dir) = std::env::var_os("MURAMASA_PLAYER_SCENEINFO_TEX") else {
        return;
    };
    for (n, t) in prepared.textures.iter().enumerate() {
        let file = std::path::Path::new(&dir).join(format!("{number}_{n}.png"));
        let png = render::encode_png(t.width as u32, t.height as u32, &t.rgba);
        if let Err(e) = std::fs::write(&file, png) {
            eprintln!("MURAMASA_PLAYER_SCENEINFO_TEX: {}: {e}", file.display());
        }
    }
}

/// [`export_textures`] for a scene drawn on the GPU: the textures the scene decoded, and for each one that is a
/// colour buffer the buffer's picture as the GPU resolved it (at the buffers' scale).
fn export_gpu_textures(
    gpu: &gpu::Gpu,
    number: u64,
    prepared: &render::PreparedScene,
    resolved: &[(usize, wgpu::Texture)],
) {
    // Nothing is read back when no directory is asked for.
    if std::env::var_os("MURAMASA_PLAYER_SCENEINFO_TEX").is_none() {
        return;
    }
    let mut scene = render::PreparedScene {
        draws: Vec::new(),
        textures: prepared.textures.clone(),
    };
    for (slot, texture) in resolved {
        if let Ok(image) = gpu.read_image(texture, texture.width(), texture.height()) {
            scene.textures[*slot] = render::Texture {
                width: image.width,
                height: image.height,
                rgba: image.rgba.into(),
                linear: false,
            };
        }
    }
    export_textures(number, &scene);
}

/// Prints every draw of a scene (a texture read from a colour buffer shows as 1x1 here: it is filled in later).
fn describe_scene(number: u64, scene: &[kernel::DrawCall], prepared: &render::PreparedScene) {
    eprintln!("-- scene {number}: {} draws", scene.len());
    // `MURAMASA_PLAYER_SCENEINFO_VP=0x8142580c` keeps only the draws of that vertex program.
    let only = std::env::var("MURAMASA_PLAYER_SCENEINFO_VP")
        .ok()
        .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok());
    for (i, (draw, done)) in scene.iter().zip(&prepared.draws).enumerate() {
        if only.is_some_and(|vp| vp != draw.vertex_program_header) {
            continue;
        }
        let words = draw.state.fragment_textures[0];
        let texture = done.texture.map(|t| {
            let t = &prepared.textures[t];
            format!("{}x{}", t.width, t.height)
        });
        let valid: Vec<_> = done.vertices.iter().flatten().collect();
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for v in &valid {
            lo = [lo[0].min(v.x), lo[1].min(v.y)];
            hi = [hi[0].max(v.x), hi[1].max(v.y)];
        }
        eprintln!(
            "   {i}: vp {:#x} fp {:#x} prim {} idx {} valid {} box {:?}-{:?} tex {:08x?} -> {:?} tint {:?} blend {:?}",
            draw.vertex_program_header,
            draw.fragment_program_header,
            draw.primitive,
            draw.indices.len(),
            valid.len(),
            lo,
            hi,
            words,
            texture,
            done.tint,
            done.blend
        );
        eprintln!(
            "      stencil {:?} first vertices {:?}",
            done.stencil,
            valid.iter().take(3).collect::<Vec<_>>()
        );
        // The raw inputs of the vertex stage, for a draw that lands somewhere unexpected.
        if std::env::var_os("MURAMASA_PLAYER_SCENEINFO_RAW").is_some() {
            let floats = |b: &[u8]| -> Vec<f32> {
                b.chunks_exact(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect()
            };
            eprintln!("      layout {:?}", draw.vertex_layout);
            eprintln!(
                "      fragment uniforms {:?}",
                floats(&draw.fragment_uniforms)
            );
            eprintln!("      uniforms {:?}", floats(&draw.vertex_uniforms));
            for (n, st) in draw.stream_data.iter().enumerate() {
                eprintln!(
                    "      stream {n}: {} bytes, first floats {:?}",
                    st.len(),
                    floats(&st[..st.len().min(64)])
                );
            }
        }
    }
}

/// Sleeps until the wall clock catches up with the game's clock (in chunks of at most a tenth of a second, so a game
/// that jumped far ahead does not run on with the rest of it), stopping early when the window closes.
fn pace(
    pacer: &mut Pacer,
    virtual_us: u64,
    started: &Instant,
    quit: &AtomicBool,
    slept_us: &mut u64,
    asked_us: &mut u64,
) {
    loop {
        let wall = started.elapsed().as_micros() as u64;
        let wait = pacer.delay(virtual_us, wall);
        if wait == 0 || quit.load(Ordering::Relaxed) {
            return;
        }
        let before = Instant::now();
        std::thread::sleep(Duration::from_micros(wait));
        *slept_us += before.elapsed().as_micros() as u64;
        *asked_us += wait;
    }
}

/// macOS "naps" an application whose window is not in front: its timers are held back for up to seconds, and the
/// pacer's short sleeps then stretched until the game crawled (measured: 9.7 s of sleep asked, 28.9 s taken). Asking
/// for a latency-critical, user-initiated activity switches that off for the life of the process.
#[cfg(target_os = "macos")]
fn keep_awake() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
        &NSString::from_str("running the game"),
    );
    // The activity lasts until it is ended or the process exits: keep it.
    std::mem::forget(activity);
}

#[cfg(not(target_os = "macos"))]
fn keep_awake() {}

/// Keeps the game's virtual clock from running ahead of the wall clock. The kernel jumps its clock forward whenever
/// every thread waits, and the interpreter is faster than the game needs, so without this the game would run at
/// several times its speed.
struct Pacer {
    /// Wall time minus virtual time, in microseconds, at the moment the two were last lined up.
    offset_us: i64,
}

/// How far behind the wall clock the game may fall before the pacer stops trying to catch up (catching up would
/// run the game too fast for a while). It is the lead of the sound queue: the device plays on through a stall that
/// the queue covers, and only a game that catches up that time fills the queue again. A smaller bound left the
/// queue short after every such stall, until the next one cut the sound (`docs/postmortems/020-sound-queue-drain.md`).
const MAX_LAG_US: i64 = (audio::LEAD * 1_000_000.0) as i64;
/// The longest single sleep, so the window stays responsive.
const MAX_SLEEP_US: i64 = 100_000;

impl Pacer {
    fn new() -> Pacer {
        Pacer { offset_us: 0 }
    }

    /// Microseconds to sleep now, given the virtual and wall time elapsed.
    fn delay(&mut self, virtual_us: u64, wall_us: u64) -> u64 {
        let ahead = virtual_us as i64 + self.offset_us - wall_us as i64;
        if ahead < -MAX_LAG_US {
            // Behind: forget the debt.
            self.offset_us = wall_us as i64 - virtual_us as i64;
            return 0;
        }
        ahead.clamp(0, MAX_SLEEP_US) as u64
    }
}

/// What the render thread is asked to do, in the order the emulator produced it.
enum Job {
    /// An ended scene, prepared, to draw onto the colour buffer it drew into.
    Scene {
        target: kernel::SceneTarget,
        sync: Option<u32>,
        scene: render::Deferred,
        /// The scene's number, when its textures are to be exported (`MURAMASA_PLAYER_SCENEINFO_TEX`).
        export: Option<u64>,
    },
    /// A scene that drew nothing under this sync object: forget what was shown there.
    Forget { sync: u32 },
    /// Hand the picture last drawn for this sync object to the window.
    Present { sync: u32, row: TimelineRow },
}

/// What the timeline file records about a frame, taken when the emulator submitted it.
struct TimelineRow {
    game_us: u64,
    prepare_us: u64,
    draws: u64,
}

/// What the render thread tells the emulator's statistics.
#[derive(Default)]
struct RenderStats {
    /// Microseconds spent resolving and drawing scenes onto their buffers.
    draw_us: AtomicU64,
    /// Pictures handed over, and the longest gap in wall microseconds between two, and how many were over 50 ms.
    handed: AtomicU64,
    max_gap_us: AtomicU64,
    long_gaps: AtomicU64,
}

/// The newest of what `requests` holds, waiting for one first when `wait`. Only the newest counts: going through
/// the ones it replaced would resample the buffers down and up again, and lose detail on the way.
fn latest<T>(requests: &std::sync::mpsc::Receiver<T>, wait: bool) -> Option<T> {
    let first = wait.then(|| requests.recv().ok()).flatten();
    requests.try_iter().last().or(first)
}

/// The render thread: owns the colour buffers, draws every ended scene onto its buffer (the game's buffers keep what
/// they hold from one scene to the next), and hands the picture of a presented frame to the window, or to the dump.
/// The emulator prepares the scenes, which needs the game's memory, and goes on while this draws them.
fn render_thread(
    jobs: std::sync::mpsc::Receiver<Job>,
    mailbox: Mailbox,
    dump: Option<PathBuf>,
    started: Instant,
    stats: Arc<RenderStats>,
    mut timeline: Option<std::fs::File>,
    gpu_rx: Option<std::sync::mpsc::Receiver<(Arc<gpu::Gpu>, u32)>>,
) {
    // The GPU the window opened and the multiple of the game's size its pixels make, once it has (waited for at the
    // first scene): with it the colour buffers live on the GPU at that size. Without it (`MURAMASA_PLAYER_RENDER=cpu`, or no window) the CPU draws them.
    let mut gpu: Option<Arc<gpu::Gpu>> = None;
    let mut scale = 1;
    let mut gpu_rx = gpu_rx;
    let mut gbuffers: HashMap<u32, (gpu::GpuBuffer, render::BufferShape)> = HashMap::new();
    let mut warned_sizes = std::collections::HashSet::new();
    // Each colour buffer's picture as the scenes drawn into it have left it, and the buffer each fragment sync
    // object's scene drew into.
    let mut buffers: HashMap<u32, render::BufferImage> = HashMap::new();
    let mut shown: HashMap<u32, u32> = HashMap::new();
    let (mut handed, mut last_hand) = (0u64, 0u64);
    for job in jobs {
        match job {
            Job::Forget { sync } => {
                shown.remove(&sync);
            }
            Job::Scene {
                target,
                sync,
                scene,
                export,
            } => {
                if let Some(rx) = &gpu_rx {
                    // The first scene waits for the window to open; after that, a window that grew or a resolution
                    // chosen in the menu sends another scale, and what the buffers hold is carried over to it.
                    if let Some((opened, at)) = latest(rx, gpu.is_none()) {
                        // A scale is adopted only when every buffer could be carried over to it: the buffers
                        // stay at one scale, the last one all of them reached.
                        let mut adopt = true;
                        if gpu.is_some() && at != scale {
                            let carried: Vec<_> = gbuffers
                                .values()
                                .map(|(buffer, _)| opened.rescaled(buffer, at))
                                .collect();
                            if let Some(Err(e)) = carried.iter().find(|r| r.is_err()) {
                                eprintln!("-- cannot enlarge the buffers: {e}");
                                adopt = false;
                            } else {
                                for ((buffer, _), bigger) in gbuffers.values_mut().zip(carried) {
                                    if let Ok(bigger) = bigger {
                                        *buffer = bigger;
                                    }
                                }
                            }
                        }
                        gpu = Some(opened);
                        if adopt {
                            scale = at;
                        }
                    }
                    if gpu.is_none() {
                        gpu_rx = None;
                    }
                }
                if let Some(gpu) = &gpu {
                    let shape = render::BufferShape::of(&target);
                    let began = Instant::now();
                    let buffer = match gbuffers.remove(&target.data) {
                        Some((b, s)) if s == shape => Some(b),
                        _ => gpu
                            .new_buffer(target.width, target.height, scale)
                            .map_err(|e| {
                                if warned_sizes.insert((target.width, target.height)) {
                                    eprintln!("-- {e}: its scenes are not drawn");
                                }
                            })
                            .ok(),
                    };
                    if let Some(buffer) = buffer {
                        let reads = scene.buffer_reads(&|at| {
                            if at == target.data {
                                Some(shape)
                            } else {
                                gbuffers.get(&at).map(|(_, s)| *s)
                            }
                        });
                        // What each texture that is a colour buffer reads, taken before this scene draws into it.
                        let textures: Vec<(usize, wgpu::Texture)> = reads
                            .iter()
                            .filter_map(|(slot, read)| {
                                let from = if read.address == target.data {
                                    &buffer
                                } else {
                                    &gbuffers.get(&read.address)?.0
                                };
                                gpu.resolve(from, read.width, read.height)
                                    .ok()
                                    .map(|t| (*slot, t))
                            })
                            .collect();
                        let views: Vec<(usize, wgpu::TextureView)> = textures
                            .iter()
                            .map(|(slot, t)| {
                                (
                                    *slot,
                                    t.create_view(&wgpu::TextureViewDescriptor::default()),
                                )
                            })
                            .collect();
                        let sources: Vec<(usize, &wgpu::TextureView)> =
                            views.iter().map(|(slot, v)| (*slot, v)).collect();
                        let prepared = scene.into_unresolved();
                        if let Some(number) = export {
                            export_gpu_textures(gpu, number, &prepared, &textures);
                        }
                        let drawn = gpu.draw_onto(&buffer, &prepared, &sources);
                        if let Err(e) = &drawn {
                            eprintln!("-- cannot draw a scene onto its buffer: {e}");
                        }
                        gbuffers.insert(target.data, (buffer, shape));
                        match (sync, drawn) {
                            (Some(sync), Ok(())) => {
                                shown.insert(sync, target.data);
                            }
                            // A scene that was not drawn is not a picture to show: forget what the sync showed.
                            (Some(sync), Err(_)) => {
                                shown.remove(&sync);
                            }
                            (None, _) => {}
                        }
                    } else if let Some(sync) = sync {
                        shown.remove(&sync);
                    }
                    stats
                        .draw_us
                        .fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                    continue;
                }
                let mut image = buffers
                    .remove(&target.data)
                    .filter(|b| b.shape() == render::BufferShape::of(&target))
                    .unwrap_or_else(|| render::BufferImage::new(&target));
                let began = Instant::now();
                // A scene that samples the buffer it draws into reads what the buffer held before it.
                let prepared = scene.resolve(&|at| {
                    if at == target.data {
                        Some(&image)
                    } else {
                        buffers.get(&at)
                    }
                });
                if let Some(number) = export {
                    export_textures(number, &prepared);
                }
                image.draw(&prepared);
                stats
                    .draw_us
                    .fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                buffers.insert(target.data, image);
                if let Some(sync) = sync {
                    shown.insert(sync, target.data);
                }
            }
            Job::Present { sync, row } => {
                // The picture for the dump, as PNG bytes, and what the window is handed.
                let (png, frame) = if let Some(gpu) = &gpu {
                    let Some((buffer, _)) = shown.get(&sync).and_then(|data| gbuffers.get(data))
                    else {
                        continue;
                    };
                    let texture = gpu.snapshot(buffer);
                    let (w, h) = buffer.size();
                    let png = dump.as_ref().and_then(|_| {
                        let mut image = gpu.read_image(&texture, w, h).ok()?;
                        // Shown over the black screen: opaque.
                        image.rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                        Some(render::encode_png(w, h, &image.rgba))
                    });
                    (png, window::Frame::Picture(texture))
                } else {
                    let Some(image) = shown.get(&sync).and_then(|data| buffers.get(data)) else {
                        continue;
                    };
                    let prepared = render::display_of(image);
                    // For the dump, the CPU renderer draws the scene before it is handed over.
                    let png = dump
                        .as_ref()
                        .map(|_| render::rasterise_scene(&prepared).to_png());
                    (png, window::Frame::Scene(prepared))
                };
                *mailbox.lock().expect("scene mailbox") = Some(frame);
                handed += 1;
                stats.handed.store(handed, Ordering::Relaxed);
                // The gap is measured where the picture reaches the window, after any dump work.
                let at = started.elapsed().as_micros() as u64;
                if last_hand != 0 {
                    stats
                        .max_gap_us
                        .fetch_max(at - last_hand, Ordering::Relaxed);
                    if at - last_hand > 50_000 {
                        stats.long_gaps.fetch_add(1, Ordering::Relaxed);
                    }
                }
                last_hand = at;
                if let Some(file) = timeline.as_mut() {
                    use std::io::Write;
                    // Unbuffered, so a process that ends without joining this thread leaves every row written.
                    let _ = writeln!(
                        file,
                        "{handed},{at},{},{},{}",
                        row.game_us, row.prepare_us, row.draws
                    );
                }
                if let (Some(dir), Some(png)) = (&dump, png) {
                    // Through a temporary name, so closing the window never leaves a truncated `<n>.png`.
                    let file = dir.join(format!("{handed}.png"));
                    let partial = dir.join(format!("{handed}.png.part"));
                    if let Err(e) = std::fs::write(&partial, png)
                        .and_then(|()| std::fs::rename(&partial, &file))
                    {
                        let _ = std::fs::remove_file(&partial);
                        eprintln!("MURAMASA_PLAYER_DUMP: {}: {e}", file.display());
                    }
                }
            }
        }
    }
}

fn emulate(
    launch: Launch,
    every: u64,
    controls: Controls,
    quit: Arc<AtomicBool>,
    mailbox: Mailbox,
    render: Option<std::sync::mpsc::Receiver<(Arc<gpu::Gpu>, u32)>>,
) {
    run_at_full_speed();
    let Launch {
        eboot,
        modules_dir,
        mounts,
    } = launch;
    let mut system = System::new();
    system.lenient = std::env::var_os("MURAMASA_LENIENT").is_some();
    let mut jit_on = false;
    match jit_choice(
        std::env::var_os("MURAMASA_JIT").as_deref(),
        std::env::var_os("MURAMASA_PLAYER_PCHIST").is_some(),
    ) {
        Jit::Off => {}
        // The histogram samples once per step, and a translated block is one step: it would profile blocks.
        Jit::NotWithHistogram => {
            eprintln!("MURAMASA_JIT ignored: MURAMASA_PLAYER_PCHIST needs instruction-level steps");
        }
        Jit::On => {
            jit_on = system.enable_jit();
            if !jit_on {
                eprintln!("-- no executable memory: running the interpreter, which is slower");
            }
        }
    }
    eprintln!("{}", run_line(env!("CARGO_PKG_VERSION"), jit_on));
    // MURAMASA_TRACE_IO=1 prints every sceIoOpen and sceIoGetstat (path and result) to stderr.
    system.kernel.trace_io = std::env::var_os("MURAMASA_TRACE_IO").is_some();
    system.kernel.live_buttons = Some(controls.live.clone());
    system.kernel.live_sticks = Some(controls.sticks.clone());
    // MURAMASA_PLAYER_CALLS=1 counts the calls of each import and prints the counts with every scene described.
    if std::env::var_os("MURAMASA_PLAYER_CALLS").is_some() {
        system.kernel.call_counts = Some(HashMap::new());
    }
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
    // `MURAMASA_PAD_RECORD=file` writes the keys held in the window as a pad script (virtual time) that
    // `MURAMASA_PAD` replays.
    if let Some(path) = std::env::var_os("MURAMASA_PAD_RECORD") {
        system.kernel.pad_record = Some(kernel::PadRecorder::new(PathBuf::from(path)));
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
    // MURAMASA_ADDCONT names the directory of the game's add-on content, which the game opens as `addcont0:`.
    // It is one directory, taken as it is: a path with a colon in it is not a list of roots.
    if let Some(dir) = mounts.addcont {
        system.kernel.mount("addcont0", vec![dir]);
    }
    // The game's save data (`savedata0:`) lives on the host: `MURAMASA_SAVEDATA` names the directory, else
    // `~/.muramasa-mac/savedata`. Without a usable one the game's saves fail with "not mounted".
    let save_dir = install::savedata_dir(std::env::var_os("MURAMASA_SAVEDATA"), data_root());
    if let Some(dir) = save_dir {
        match system.kernel.set_save_root(dir.clone()) {
            Ok(()) => eprintln!("-- save data in {}", dir.display()),
            Err(e) => eprintln!("-- save data not available ({}): {e}", dir.display()),
        }
    }
    if let Some(dirs) = mounts.app0 {
        system.kernel.mount("app0", dirs);
    }
    // A translation replaces the one file it translates, nothing else of the game.
    if let Some(dir) = &controls.translation {
        system
            .kernel
            .replace_file("app0:NinPriPatch.cpk", dir.join("NinPriPatch.cpk"));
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
    // After every step: prepare the frame just presented, when it is one of the Nth.
    let started = Instant::now();
    let mut pacer = Pacer::new();
    let paced = std::env::var_os("MURAMASA_PLAYER_UNPACED").is_none();
    let stats = std::env::var_os("MURAMASA_PLAYER_STATS").is_some();
    let mut last_stats = 0u64;
    let mut lag = Lag::new();
    let mut paused_lately = false;
    let mut tick = 0u32;
    // For the stats: microseconds the emulator spent preparing scenes, and the time it slept to keep to the wall clock.
    let (mut prepare_us, mut slept_us, mut asked_us) = (0u64, 0u64, 0u64);
    // `MURAMASA_PLAYER_TIMELINE=file.csv`: one line per frame handed over (index, wall us, game us, prepare us so
    // far, draws so far), for finding where a session stutters.
    let timeline =
        std::env::var_os("MURAMASA_PLAYER_TIMELINE").and_then(|f| std::fs::File::create(f).ok());
    let mut px_draws = 0u64;
    // MURAMASA_TRACE_NGS=1 prints what the game asks of the audio device (sceNgs), one line per new thing.
    system
        .kernel
        .trace_ngs(std::env::var_os("MURAMASA_TRACE_NGS").is_some());
    // The game's sound on the default output device, unless `MURAMASA_PLAYER_MUTE` is set or there is none.
    // The loudest sample handed to the speaker since the last stats line.
    let mut loudest: u16 = 0;
    let mut speaker = if std::env::var_os("MURAMASA_PLAYER_MUTE").is_some() {
        None
    } else {
        match audio::Speaker::open(controls.volume.clone(), controls.audio_device.as_deref()) {
            Ok(s) => {
                system.kernel.listen_audio(true);
                Some(s)
            }
            Err(e) => {
                eprintln!("-- no sound: {e}");
                None
            }
        }
    };
    // The file of `MURAMASA_PLAYER_PCM`, opened only when there is sound to write; unbuffered, so that what was
    // written is there however the player ends. A file that cannot be created only turns the recording off.
    let mut pcm_file = match (&speaker, std::env::var_os("MURAMASA_PLAYER_PCM")) {
        (Some(_), Some(path)) => match std::fs::File::create(&path) {
            Ok(file) => Some(file),
            Err(e) => {
                eprintln!("-- MURAMASA_PLAYER_PCM: cannot create the file ({e}); the sound is not recorded");
                None
            }
        },
        (None, Some(_)) => {
            eprintln!("-- MURAMASA_PLAYER_PCM: there is no sound to record");
            None
        }
        _ => None,
    };
    // `MURAMASA_PLAYER_SCENEINFO=5,40` prints what the 5th and the 40th scenes handed to the window are made of.
    let scene_info: Vec<u64> = std::env::var("MURAMASA_PLAYER_SCENEINFO")
        .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_default();
    // The scenes go to the render thread, a few at a time so that the emulator waits for it when it falls behind.
    let render_stats = Arc::new(RenderStats::default());
    let (jobs, render_jobs) = std::sync::mpsc::sync_channel::<Job>(6);
    let render_handle;
    {
        let (mailbox, dump, stats, quit) = (
            mailbox.clone(),
            dump.clone(),
            render_stats.clone(),
            quit.clone(),
        );
        render_handle = Some(
            std::thread::Builder::new()
                .name("render".into())
                .spawn(move || {
                    // A failure here must close the window as one on the emulator thread does, not leave the last
                    // picture up while the game goes on unseen.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        render_thread(render_jobs, mailbox, dump, started, stats, timeline, render)
                    }));
                    if result.is_err() {
                        eprintln!("-- the render thread stopped on a failure (see above)");
                        quit.store(true, Ordering::Relaxed);
                    }
                })
                .expect("spawn the render thread"),
        );
    }
    // The shape of each colour buffer as the scenes drawn into it have left it: all the emulator needs of a buffer
    // to prepare a scene that samples it.
    let mut shapes: HashMap<u32, render::BufferShape> = HashMap::new();
    let (mut ended_seen, mut ended_n) = (0u64, 0u64);
    // A render thread that is gone (it failed) ends the session, as a failure of the emulator does.
    let send = |job: Job| {
        if jobs.send(job).is_err() {
            quit.store(true, Ordering::Relaxed);
        }
    };
    let mut capture = |system: &System| {
        tick = tick.wrapping_add(1);
        if tick.is_multiple_of(2048) {
            // The settings menu is open: the game waits where it is. The pacer forgets the time spent here.
            while controls.paused.load(Ordering::Relaxed) && !quit.load(Ordering::Relaxed) {
                paused_lately = true;
                std::thread::sleep(Duration::from_millis(10));
            }
            let wall = started.elapsed().as_micros() as u64;
            if let Some(ratio) = lag.look(
                wall,
                system.kernel.now_us(),
                std::mem::take(&mut paused_lately),
            ) {
                eprintln!(
                    "-- the game falls behind real time ({:.2} times): the emulator cannot keep up, running {}",
                    ratio,
                    if jit_on { "translated blocks" } else { "the interpreter alone" }
                );
            }
            if stats && wall / 5_000_000 != last_stats {
                last_stats = wall / 5_000_000;
                let handed = render_stats.handed.load(Ordering::Relaxed);
                eprintln!(
                    "-- split: prepare {:.1} s, render thread {:.1} s, draws {px_draws}",
                    prepare_us as f64 / 1e6,
                    render_stats.draw_us.load(Ordering::Relaxed) as f64 / 1e6,
                );
                eprintln!(
                    "-- stats: game time {:.1} s, wall time {:.1} s, frames {total}, scenes {handed}, {:.1} ms to prepare one, slept {:.1} s of {:.1} s asked, longest gap {:.0} ms, {} over 50 ms",
                    system.kernel.now_us() as f64 / 1e6,
                    wall as f64 / 1e6,
                    prepare_us as f64 / 1000.0 / handed.max(1) as f64,
                    slept_us as f64 / 1e6,
                    asked_us as f64 / 1e6,
                    render_stats.max_gap_us.load(Ordering::Relaxed) as f64 / 1000.0,
                    render_stats.long_gaps.load(Ordering::Relaxed)
                );
                if let Some(jit) = system.jit_stats() {
                    eprintln!("-- {jit}");
                }
                if let Some(speaker) = &speaker {
                    eprintln!(
                        "-- audio: {:.2} s dropped, {:.2} s of gaps, loudest sample {loudest}",
                        speaker.dropped_s(),
                        speaker.starved_s()
                    );
                    loudest = 0;
                }
            }
            if paced {
                pace(
                    &mut pacer,
                    system.kernel.now_us(),
                    &started,
                    &quit,
                    &mut slept_us,
                    &mut asked_us,
                );
            }
        }
        // Every scene that ended since the last look is prepared here, while the game's memory still holds what the
        // scene drew with, and drawn by the render thread onto its colour buffer's present contents: the game's
        // buffers keep what they hold from one scene to the next.
        for line in system.kernel.take_ngs_trace() {
            eprintln!("-- ngs {line}");
        }
        if speaker.as_ref().is_some_and(|s| s.failed()) {
            // The device stopped (unplugged, or its stream failed): go on without sound, as when it never opened.
            eprintln!("-- no sound from here on: the audio device stopped");
            speaker = None;
            system.kernel.listen_audio(false);
        }
        if let Some(speaker) = &mut speaker {
            let blocks = system.kernel.take_audio();
            if !blocks.is_empty() {
                let peak = blocks
                    .iter()
                    .flat_map(|b| &b.samples)
                    .map(|s| s.unsigned_abs())
                    .max();
                loudest = loudest.max(peak.unwrap_or(0));
                if let Some(file) = &mut pcm_file {
                    use std::io::Write;
                    let bytes: Vec<u8> = blocks
                        .iter()
                        .flat_map(|b| &b.samples)
                        .flat_map(|s| s.to_le_bytes())
                        .collect();
                    if file.write_all(&bytes).is_err() {
                        eprintln!("-- MURAMASA_PLAYER_PCM: the file could not be written; no more is written");
                        pcm_file = None;
                    }
                }
                speaker.play(&blocks);
                // The audio thread's waits may run the virtual clock ahead between two periodic paces, and the
                // device plays in wall time: line the two up as each block is handed over, so blocks reach the
                // device no faster than it plays them.
                if paced {
                    pace(
                        &mut pacer,
                        system.kernel.now_us(),
                        &started,
                        &quit,
                        &mut slept_us,
                        &mut asked_us,
                    );
                }
            }
        }
        let draws = system.kernel.draws();
        if draws.ended_total() > ended_seen {
            let preparing = Instant::now();
            let mut queued = Duration::ZERO;
            for ended in draws.ended_scenes_after(ended_seen) {
                ended_seen = ended.seq;
                let Some(target) = ended.target else { continue };
                if target.width == 0 || target.height == 0 {
                    // Nothing was drawn for this sync object: what an earlier scene left under it is not this.
                    if let Some(sync) = ended.sync {
                        send(Job::Forget { sync });
                    }
                    continue;
                }
                // MURAMASA_PLAYER_ONLY_DRAWS=0,1 draws only those draws of every scene (a diagnostic aid).
                let kept: Vec<_> = match std::env::var("MURAMASA_PLAYER_ONLY_DRAWS") {
                    Ok(list) => {
                        let list: Vec<usize> =
                            list.split(',').filter_map(|n| n.parse().ok()).collect();
                        ended
                            .draws
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| list.contains(i))
                            .map(|(_, d)| d.clone())
                            .collect()
                    }
                    Err(_) => ended.draws.clone(),
                };
                px_draws += kept.len() as u64;
                // The scene's own buffer counts as it is now: a scene that samples the buffer it draws into reads
                // what the buffer held before it.
                let shape = render::BufferShape::of(&target);
                let prepared = render::prepare_scene_deferred(&kept, &system.memory, &|at| {
                    if at == target.data {
                        Some(shape)
                    } else {
                        shapes.get(&at).copied()
                    }
                });
                ended_n += 1;
                if scene_info.contains(&ended_n) {
                    if let Some(counts) = &system.kernel.call_counts {
                        let mut all: Vec<_> = counts.iter().collect();
                        all.sort();
                        let line: Vec<_> =
                            all.iter().map(|(n, c)| format!("{n:08x}={c}")).collect();
                        eprintln!("-- calls at scene {ended_n}: {}", line.join(" "));
                    }
                    describe_scene(ended_n, &kept, prepared.scene());
                }
                shapes.insert(target.data, shape);
                // A full queue makes this wait for the render thread: that is not preparation time.
                let queueing = Instant::now();
                send(Job::Scene {
                    target,
                    sync: ended.sync,
                    scene: prepared,
                    export: scene_info.contains(&ended_n).then_some(ended_n),
                });
                queued += queueing.elapsed();
            }
            prepare_us += preparing.elapsed().saturating_sub(queued).as_micros() as u64;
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
        // Hand the picture over at its own moment of game time, not in a burst with the frames around it.
        if paced {
            pace(
                &mut pacer,
                system.kernel.now_us(),
                &started,
                &quit,
                &mut slept_us,
                &mut asked_us,
            );
        }
        send(Job::Present {
            sync: system.kernel.gxm().last_presented,
            row: TimelineRow {
                game_us: system.kernel.now_us(),
                prepare_us,
                draws: px_draws,
            },
        });
    };
    // `MURAMASA_PLAYER_PCHIST=from-to` (seconds of game time) samples the program counter during that window and
    // prints where the guest spent its instructions (64-byte blocks, with their share) when the window ends.
    let pc_window = std::env::var("MURAMASA_PLAYER_PCHIST").ok().and_then(|v| {
        let (a, b) = v.split_once('-')?;
        Some((
            (a.parse::<f64>().ok()? * 1e6) as u64,
            (b.parse::<f64>().ok()? * 1e6) as u64,
        ))
    });
    let sampling = std::cell::Cell::new(false);
    let ticks = std::cell::Cell::new(0u32);
    let histogram = std::cell::RefCell::new(HashMap::<u32, u32>::new());
    let mut printed = false;
    let mut failed = false;
    for (name, start) in starts {
        eprintln!("-- {name}: start at {start:#x}");
        let result = system.run_thread_observed(
            &mut cpu,
            start,
            &[0, 0],
            u64::MAX,
            |cpu, _| {
                if sampling.get() {
                    ticks.set(ticks.get().wrapping_add(1));
                    if ticks.get().is_multiple_of(61) {
                        *histogram.borrow_mut().entry(cpu.r[15] & !63).or_default() += 1;
                    }
                }
            },
            |sys| {
                capture(sys);
                if let Some((from, to)) = pc_window {
                    let now = sys.kernel.now_us();
                    sampling.set((from..to).contains(&now));
                    if now >= to && !printed {
                        printed = true;
                        let h = histogram.borrow();
                        let total: u32 = h.values().sum();
                        let mut top: Vec<_> = h.iter().collect();
                        top.sort_by(|a, b| b.1.cmp(a.1));
                        eprintln!("-- pc histogram: {total} samples");
                        for (block, n) in top.into_iter().take(25) {
                            eprintln!(
                                "--   {block:#010x} {:5.1}%",
                                100.0 * *n as f64 / total.max(1) as f64
                            );
                        }
                    }
                }
            },
        );
        if let Err(e) = result {
            eprintln!("-- {name}: stopped: {e:?}");
            failed = true;
            break;
        }
    }
    // A failed emulator closes the window at once; waiting for the render thread must not delay that.
    if failed {
        quit.store(true, Ordering::Relaxed);
    }
    // Let the render thread finish what it was handed (pictures, dumps) before the session is over.
    drop(jobs);
    if let Some(handle) = render_handle {
        let _ = handle.join();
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
    #[test]
    fn a_game_that_keeps_to_real_time_is_never_reported() {
        let mut lag = Lag::new();
        for second in (5..=60u64).step_by(5) {
            assert_eq!(lag.look(second * 1_000_000, second * 990_000, false), None);
        }
    }

    #[test]
    fn two_windows_behind_in_a_row_are_reported_once_until_it_catches_up() {
        let mut lag = Lag::new();
        // 60 % of real time in each window of five seconds.
        assert_eq!(
            lag.look(5_000_000, 3_000_000, false),
            None,
            "one is not yet a trend"
        );
        let said = lag
            .look(10_000_000, 6_000_000, false)
            .expect("the second window says it");
        assert!((said - 0.6).abs() < 1e-9, "{said}");
        assert_eq!(
            lag.look(15_000_000, 9_000_000, false),
            None,
            "not again while it lasts"
        );
        // Back to real time, then behind again: it says so again.
        assert_eq!(lag.look(20_000_000, 14_000_000, false), None);
        assert_eq!(lag.look(25_000_000, 17_000_000, false), None);
        assert!(lag.look(30_000_000, 20_000_000, false).is_some());
    }

    #[test]
    fn a_window_in_which_the_menu_paused_the_game_does_not_count() {
        let mut lag = Lag::new();
        assert_eq!(lag.look(5_000_000, 0, true), None);
        assert_eq!(lag.look(10_000_000, 0, true), None);
        assert_eq!(lag.look(15_000_000, 0, true), None);
        // Nothing was counted: it takes two real windows after the menu to say anything.
        assert_eq!(lag.look(20_000_000, 3_000_000, false), None);
    }

    #[test]
    fn a_pause_seen_by_a_check_too_early_to_close_the_window_still_counts() {
        let mut lag = Lag::new();
        assert_eq!(lag.look(3_000_000, 0, true), None);
        assert_eq!(lag.look(5_000_000, 1_000_000, false), None);
        assert_eq!(lag.look(10_000_000, 4_000_000, false), None);
        assert!(lag.look(15_000_000, 6_000_000, false).is_some());
    }

    #[test]
    fn a_run_opens_its_log_with_the_way_it_runs_the_game() {
        assert_eq!(
            run_line("0.0.1", true),
            "-- player 0.0.1: running translated blocks"
        );
        assert_eq!(
            run_line("0.0.1", false),
            "-- player 0.0.1: running the interpreter alone"
        );
    }

    #[test]
    fn a_short_window_is_not_looked_at() {
        let mut lag = Lag::new();
        assert_eq!(lag.look(1_000_000, 0, false), None);
        assert_eq!(lag.look(4_999_999, 0, false), None);
    }

    use std::ffi::OsStr;

    #[test]
    fn translated_blocks_run_unless_the_interpreter_is_asked_for() {
        assert_eq!(jit_choice(None, false), Jit::On, "the default");
        assert_eq!(jit_choice(Some(OsStr::new("1")), false), Jit::On);
        assert_eq!(jit_choice(Some(OsStr::new("0")), false), Jit::Off);
    }

    #[test]
    fn the_histogram_needs_the_interpreter_and_says_so_only_when_the_blocks_were_asked_for() {
        assert_eq!(jit_choice(None, true), Jit::Off);
        assert_eq!(
            jit_choice(Some(OsStr::new("1")), true),
            Jit::NotWithHistogram
        );
        assert_eq!(jit_choice(Some(OsStr::new("0")), true), Jit::Off);
    }

    #[test]
    fn the_mounts_come_from_the_game_chosen_unless_the_environment_names_them() {
        let game = install::Game {
            eboot: PathBuf::from("/g:copy/patch0/eboot.bin.elf"),
            modules: PathBuf::from("/g:copy/app0/sce_module"),
            app0: vec![
                PathBuf::from("/g:copy/patch0"),
                PathBuf::from("/g:copy/app0"),
            ],
            addcont: Some(PathBuf::from("/g:copy/addcont0")),
        };
        let none = || None::<std::ffi::OsString>;
        let chosen = Mounts::of(Some(&game), none(), none(), None);
        assert_eq!(
            chosen.app0,
            Some(game.app0.clone()),
            "a colon is not a separator here"
        );
        assert_eq!(chosen.addcont, game.addcont);
        let named = Mounts::of(
            Some(&game),
            Some("/a:/b".into()),
            Some("/c".into()),
            Some(PathBuf::from("/kept")),
        );
        assert_eq!(
            named.app0,
            Some(vec![PathBuf::from("/a"), PathBuf::from("/b")])
        );
        assert_eq!(named.addcont, Some(PathBuf::from("/c")));
        let bare = Mounts::of(None, none(), none(), None);
        assert_eq!((bare.app0, bare.addcont), (None, None));
        // The folder chosen by hand beats the one in the game folder, and the variable beats both.
        let kept = Mounts::of(Some(&game), none(), none(), Some(PathBuf::from("/kept")));
        assert_eq!(kept.addcont, Some(PathBuf::from("/kept")));
    }

    use super::*;

    #[test]
    fn a_player_started_by_the_launcher_ends_to_restart_and_one_on_its_own_starts_itself() {
        assert_eq!(restart_by_exit(true), Some(75));
        assert_eq!(restart_by_exit(false), None);
    }

    #[test]
    fn starting_again_does_not_write_over_this_run_s_recordings() {
        let again = again(std::path::Path::new("player"), Vec::new());
        assert!(install::RECORDINGS.contains(&"MURAMASA_PLAYER_SCENEINFO_TEX"));
        for name in install::RECORDINGS {
            assert!(
                again.get_envs().any(|(k, v)| k == name && v.is_none()),
                "{name} is passed on"
            );
        }
    }

    #[test]
    fn only_the_newest_scale_asked_for_is_taken() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert_eq!(latest::<u32>(&rx, false), None);
        for scale in [1, 2, 3, 4] {
            tx.send(scale).unwrap();
        }
        assert_eq!(latest(&rx, false), Some(4));
        assert_eq!(latest(&rx, false), None);
        tx.send(2).unwrap();
        assert_eq!(latest(&rx, true), Some(2));
        drop(tx);
        assert_eq!(latest(&rx, true), None);
    }

    #[test]
    fn text_is_redrawn_with_the_system_serif_unless_told_otherwise() {
        assert_eq!(text_font(None, false), Some(PathBuf::from(SYSTEM_SERIF)));
        assert_eq!(
            text_font(Some("mine.ttf".into()), false),
            Some(PathBuf::from("mine.ttf"))
        );
        assert_eq!(text_font(None, true), None);
    }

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
    fn a_stall_the_sound_queue_covers_is_caught_up() {
        let mut p = Pacer::new();
        // A scene change took 80 ms of wall time and no game time: nothing to sleep, and the debt stays...
        assert_eq!(p.delay(0, 80_000), 0);
        // ...so the game runs on without sleeping until it has made up the sound the device played meanwhile...
        assert_eq!(p.delay(60_000, 90_000), 0);
        // ...and only then sleeps again, against the same clock as before the stall.
        assert_eq!(p.delay(110_000, 100_000), 10_000);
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
    fn one_sleep_is_never_longer_than_a_tenth_of_a_second() {
        let mut p = Pacer::new();
        assert_eq!(p.delay(5_000_000, 0), 100_000);
    }

    #[test]
    fn the_game_argument_names_a_folder_and_nothing_else_does() {
        assert_eq!(
            game_argument("--game=/Games/Muramasa Rebirth"),
            Some(PathBuf::from("/Games/Muramasa Rebirth"))
        );
        assert_eq!(game_argument("--game="), Some(PathBuf::new()));
        assert_eq!(game_argument("--game"), None);
        assert_eq!(game_argument("/path/to/eboot.elf"), None);
        assert_eq!(game_argument("--check"), None);
    }

    #[test]
    fn the_texture_pack_argument_names_a_path_and_nothing_else_does() {
        assert_eq!(
            texture_pack_argument("--texture-pack=/Packs/ia anime.muratex"),
            Some(PathBuf::from("/Packs/ia anime.muratex"))
        );
        assert_eq!(
            texture_pack_argument("--texture-pack="),
            None,
            "empty: none"
        );
        assert_eq!(texture_pack_argument("--texture-pack"), None);
        assert_eq!(texture_pack_argument("--game=/Games/Muramasa"), None);
        assert_eq!(texture_pack_argument("/path/to/eboot.elf"), None);
    }

    #[test]
    fn release_builds_are_never_tracked() {
        let ignored = include_str!("../../../.gitignore");
        assert!(ignored.lines().any(|l| l.trim() == "/dist/"));
    }

    #[test]
    fn the_dump_setting_names_texture_dump_in_the_data_folder_only_when_on() {
        let data = Some(PathBuf::from("/Games/Muramasa"));
        assert_eq!(
            dump_folder(true, data.clone()),
            Some(PathBuf::from("/Games/Muramasa/texture-dump"))
        );
        assert_eq!(dump_folder(false, data), None);
        assert_eq!(dump_folder(true, None), None);
    }

    #[test]
    fn the_dump_textures_argument_names_a_folder_and_nothing_else_does() {
        assert_eq!(
            dump_textures_argument("--dump-textures=/Pictures/my game"),
            Some(PathBuf::from("/Pictures/my game"))
        );
        assert_eq!(dump_textures_argument("--dump-textures="), None);
        assert_eq!(dump_textures_argument("--dump-textures"), None);
        assert_eq!(dump_textures_argument("--texture-pack=/p.muratex"), None);
        assert_eq!(dump_textures_argument("--game=/g"), None);
    }

    #[test]
    fn recomplauncher_hands_the_player_the_options_it_reads() {
        // What RecompLauncher passes is written in `recomplauncher.json`; the player must read exactly that.
        let json = include_str!("../../../recomplauncher.json");
        for flag in ["--game=", "--texture-pack="] {
            let arg = format!("\"{flag}{{input:");
            assert!(
                json.contains(&arg),
                "{flag} is not passed in recomplauncher.json"
            );
        }
        assert!(game_argument("--game=/g").is_some());
        assert!(texture_pack_argument("--texture-pack=/p.muratex").is_some());
        // The pack is asked for as an extra: nothing is held back without it.
        let at = json
            .find("\"id\": \"texturepack\"")
            .expect("the texture pack input");
        let block = &json[at..json[at..].find('}').map_or(json.len(), |n| at + n + 40)];
        assert!(
            block.contains("\"optional\": true"),
            "the pack must be optional"
        );
    }

    #[test]
    fn every_setting_recomplauncher_shows_is_one_the_player_reads_back_as_written() {
        let json: serde_json::Value =
            serde_json::from_str(include_str!("../../../recomplauncher.json")).unwrap();
        // The settings file the launcher edits is the one the player keeps its settings in.
        assert_eq!(json["config"][0]["file"][0]["path"], "{data}/settings.txt");
        assert_eq!(json["config"][0]["format"], "ini");
        let mut lines: Vec<(String, String)> = Vec::new();
        for setting in json["settings"].as_array().unwrap() {
            for choice in setting["choices"].as_array().into_iter().flatten() {
                for (k, v) in choice["set"].as_object().unwrap() {
                    lines.push((k.clone(), v.as_str().unwrap().to_string()));
                }
            }
            if let Some(slider) = setting.get("slider") {
                let key = slider["key"].as_str().unwrap().to_string();
                for n in
                    (slider["min"].as_i64().unwrap()..=slider["max"].as_i64().unwrap()).step_by(1)
                {
                    lines.push((key.clone(), n.to_string()));
                }
            }
            for (k, v) in setting["defaults"].as_object().unwrap() {
                lines.push((k.clone(), v.as_str().unwrap().to_string()));
            }
        }
        assert!(lines.len() > 20, "the rows were read: {}", lines.len());
        for (key, value) in lines {
            let kept = menu::Settings::parse(&format!("{key}={value}\n")).to_text();
            assert!(
                kept.lines().any(|l| l == format!("{key}={value}")),
                "{key}={value} is not read back as written:\n{kept}"
            );
        }
    }

    #[test]
    fn the_settings_are_kept_in_the_data_folder_recomplauncher_gives() {
        let root = install::data_root(Some("/g/recompdata".into()), Some("/Users/me".into()));
        assert_eq!(
            settings_file(None, root.clone()),
            Some(PathBuf::from("/g/recompdata/settings.txt"))
        );
        assert_eq!(
            settings_file(Some("/x/s.txt".into()), root),
            Some(PathBuf::from("/x/s.txt"))
        );
    }

    #[test]
    fn an_empty_game_folder_is_no_game_whatever_the_current_folder_holds() {
        assert_eq!(
            game_in(std::path::Path::new("")).err(),
            Some("--game= names no folder".to_string())
        );
        assert!(game_in(std::path::Path::new("/nonexistent/game")).is_err());
    }
}
