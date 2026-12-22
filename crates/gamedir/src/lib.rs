//! What an installation is made of, and whether a folder holds a game the player can run. Shared by the launcher
//! (which installs and checks it) and the player (which runs it).
//!
//! The game folder is the console's own layout, decrypted: `app0/` is the game (`NinPri.cpk`, and the modules in
//! `sce_module/`), `patch0/` is the update (the executable that is run, and `NinPriPatch.cpk`), and `addcont0/`, when
//! there, is the add-on content. Saves and trophies are never inside an installation: they stay in
//! `~/.muramasa-mac/`, so that deleting an installation deletes the program and the game and nothing the player made.

use std::path::{Path, PathBuf};

/// The modules of the game, as files of `app0/sce_module/`.
const MODULES: [&str; 5] = [
    "libc.suprx.elf",
    "libfios2.suprx.elf",
    "libult.suprx.elf",
    "libface.suprx.elf",
    "libsmart.suprx.elf",
];

/// The first four bytes of an ELF file.
const ELF: &[u8; 4] = b"\x7fELF";

/// The first four bytes of a console executable that is still encrypted.
const ENCRYPTED: &[u8; 4] = b"SCE\0";

/// A folder the player can run the game from.
#[derive(Debug, PartialEq, Eq)]
pub struct Game {
    /// The executable of the update, as an ELF file.
    pub eboot: PathBuf,
    /// The folder holding the five modules.
    pub modules: PathBuf,
    /// The folders `app0:` reads, the update's first.
    pub app0: Vec<PathBuf>,
    /// The add-on content, which is optional: without it the player goes straight to the story.
    pub addcont: Option<PathBuf>,
}

/// What is in a folder that was offered as the game.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    Ready(Game),
    /// The files are there but the executable is not decrypted yet (it starts with `SCE\0`).
    Encrypted,
    /// The game as it comes off the console (`app/<id>`, `patch/<id>`, `addcont/<id>`, each with its `sce_pfs`): encrypted.
    Console,
    /// Files that are not there, as paths inside the folder.
    Missing(Vec<String>),
}

/// Whether `folder` holds the game as the console keeps it: an `app/<id>` folder with an encrypted file system.
fn on_the_console(folder: &Path) -> bool {
    std::fs::read_dir(folder.join("app")).is_ok_and(|titles| {
        titles
            .flatten()
            .any(|title| title.path().join("sce_pfs").is_dir())
    })
}

/// Looks at `folder`: that the files are there and that the executables are ELF files (by their first four bytes,
/// not parsed). It says a folder looks like the game; the loader still has the last word on the files.
pub fn inspect(folder: &Path) -> Found {
    match runnable(folder) {
        // The console's own folders beside a game that runs are not in the way.
        found @ Found::Ready(_) => found,
        _ if on_the_console(folder) => Found::Console,
        found => found,
    }
}

fn runnable(folder: &Path) -> Found {
    let (app0, patch0) = (folder.join("app0"), folder.join("patch0"));
    let eboot = patch0.join("eboot.bin.elf");
    let modules = app0.join("sce_module");
    let mut needed = vec![
        ("app0/NinPri.cpk".to_string(), app0.join("NinPri.cpk")),
        ("patch0/eboot.bin.elf".to_string(), eboot.clone()),
        (
            "patch0/NinPriPatch.cpk".to_string(),
            patch0.join("NinPriPatch.cpk"),
        ),
    ];
    for name in MODULES {
        needed.push((format!("app0/sce_module/{name}"), modules.join(name)));
    }
    let missing: Vec<String> = needed
        .into_iter()
        .filter(|(_, path)| !path.is_file())
        .map(|(shown, _)| shown)
        .collect();
    if !missing.is_empty() {
        // Executables that are there but not decrypted are told apart from files that are not there at all.
        if !eboot.is_file() && head(&patch0.join("eboot.bin")).as_ref() == Some(ENCRYPTED) {
            return Found::Encrypted;
        }
        return Found::Missing(missing);
    }
    // The files the loader reads must be ELF files: an executable that is there but encrypted is not usable.
    let mut not_elf = Vec::new();
    let mut encrypted = false;
    let executables = std::iter::once(("patch0/eboot.bin.elf".to_string(), eboot.clone())).chain(
        MODULES
            .iter()
            .map(|name| (format!("app0/sce_module/{name}"), modules.join(name))),
    );
    for (shown, path) in executables {
        match head(&path) {
            Some(h) if &h == ENCRYPTED => encrypted = true,
            Some(h) if &h == ELF => {}
            _ => not_elf.push(format!("{shown} (not an ELF file)")),
        }
    }
    if encrypted {
        return Found::Encrypted;
    }
    if !not_elf.is_empty() {
        return Found::Missing(not_elf);
    }
    Found::Ready(Game {
        eboot,
        modules,
        app0: vec![patch0, app0],
        addcont: addcont_in(folder),
    })
}

/// Where the add-on content is inside a game folder: `addcont0`, or `recomp/fs/addcont0`, which is where decrypting
/// the game for the recompiler leaves it. The second counts only when it holds the first add-on.
fn addcont_in(folder: &Path) -> Option<PathBuf> {
    let plain = folder.join("addcont0");
    if plain.is_dir() {
        return Some(plain);
    }
    let decrypted = folder.join("recomp/fs/addcont0");
    decrypted
        .join("OBOROMURAMASAPK1")
        .is_dir()
        .then_some(decrypted)
}

/// The first four bytes of a regular file, if it has them.
fn head(file: &Path) -> Option<[u8; 4]> {
    use std::io::Read;
    // Only a regular file is opened: a pipe or a device would block or never end.
    if !file.is_file() {
        return None;
    }
    let mut head = [0u8; 4];
    std::fs::File::open(file)
        .and_then(|mut f| f.read_exact(&mut head))
        .ok()
        .map(|()| head)
}

/// Set in the environment of the player by the launcher that starts it.
pub const LAUNCHER_ENV: &str = "MURAMASA_LAUNCHER";

/// The variables naming files a run records into: a second run would write over them. A player that starts again,
/// and one the launcher starts again for it, run without them.
pub const RECORDINGS: [&str; 6] = [
    "MURAMASA_PAD_RECORD",
    "MURAMASA_PLAYER_DUMP",
    "MURAMASA_PLAYER_PCM",
    "MURAMASA_PLAYER_SCENEINFO_TEX",
    "MURAMASA_PLAYER_SHOT",
    "MURAMASA_PLAYER_TIMELINE",
];

/// The exit status with which a player the launcher started asks to be started again (the menu's restart): the
/// process ends, its window with it, and the launcher starts a new one. `sysexits.h`'s EX_TEMPFAIL.
pub const RESTART_STATUS: i32 = 75;

/// Where the game lives when the program is a Mac application: `<name>.app/Contents/Resources/game`, for an
/// executable at `<name>.app/Contents/MacOS/<program>`. None for a program that is not inside a bundle.
pub fn bundle_game_folder(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let in_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    in_bundle.then(|| contents.join("Resources").join("game"))
}

/// The game kept inside the application, when the program is one and the game is there and can run.
pub fn bundled(exe: &Path) -> Option<Game> {
    match inspect(&bundle_game_folder(exe)?) {
        Found::Ready(game) => Some(game),
        _ => None,
    }
}

/// What `--check <folder>` says, one line a problem.
pub fn report(folder: &Path) -> (bool, String) {
    match inspect(folder) {
        Found::Ready(game) => (
            true,
            format!(
                "ready: {}{}",
                game.eboot.display(),
                if game.addcont.is_some() {
                    ", with add-on content"
                } else {
                    ", no add-on content (optional)"
                }
            ),
        ),
        Found::Console => (
            false,
            "this is the game as it comes off the console: it has to be decrypted first"
                .to_string(),
        ),
        Found::Encrypted => (
            false,
            "the executable is still encrypted: decrypt the game first".to_string(),
        ),
        Found::Missing(files) => (false, format!("missing: {}", files.join(", "))),
    }
}

/// Where saves, trophies and settings stay: outside every installation.
pub fn data_dir(home: &Path) -> PathBuf {
    home.join(".muramasa-mac")
}

/// The folder everything the player makes is kept in: the one RecompLauncher gives (`RECOMPLAUNCHER_DATA`, passed as
/// `managed`; an empty value is none), else the data folder of `home`.
pub fn data_root(
    managed: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    managed
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| data_dir(Path::new(&h))))
}

/// Whether RecompLauncher started this program (`RECOMPLAUNCHER` is `1`). It installs and updates the program itself,
/// so the program never updates itself then.
pub fn managed(value: Option<std::ffi::OsString>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// Whether RecompLauncher started the game in Big Picture mode (`RECOMPLAUNCHER_MODE` is `bigpicture`), when a game is
/// expected to open full screen. Any other value, or none, is the desktop.
pub fn big_picture(mode: Option<std::ffi::OsString>) -> bool {
    mode.is_some_and(|m| m == "bigpicture")
}

/// Makes the file this run's log goes to, `logs/player-<time>.log` in `data` (`now` is the time in seconds, as many
/// digits as the names sort by), and takes the oldest logs away so that no more than `keep` stay, this one included.
/// Only files named like the player's logs are touched.
pub fn new_log(data: &Path, now: u64, keep: usize) -> std::io::Result<PathBuf> {
    let dir = data.join("logs");
    std::fs::create_dir_all(&dir)?;
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("player-") && n.ends_with(".log"))
        })
        .collect();
    old.sort();
    let surplus = (old.len() + 1).saturating_sub(keep.max(1));
    for path in old.into_iter().take(surplus) {
        let _ = std::fs::remove_file(path);
    }
    let file = dir.join(format!("player-{now:020}.log"));
    std::fs::File::create(&file)?;
    Ok(file)
}

/// Where the game's save data is kept: the folder `named` (`MURAMASA_SAVEDATA`), else `savedata` in `root`, the data
/// folder (see `data_root`). Shared by the player, which saves there, and the launcher, which shows it.
pub fn savedata_dir(named: Option<std::ffi::OsString>, root: Option<PathBuf>) -> Option<PathBuf> {
    named
        .map(PathBuf::from)
        .or_else(|| root.map(|r| r.join("savedata")))
}

/// The file that keeps the game folder chosen, beside the settings.
fn kept(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("game.txt")
}

/// The folder kept by an earlier run, as written, whether or not it is still a game.
pub fn remembered_folder(settings_file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(kept(settings_file)).ok()?;
    Some(PathBuf::from(text.strip_suffix('\n').unwrap_or(&text)))
}

/// The game folder chosen in an earlier run, if it is still a game.
pub fn remembered(settings_file: &Path) -> Option<Game> {
    match inspect(&remembered_folder(settings_file)?) {
        Found::Ready(game) => Some(game),
        _ => None,
    }
}

/// Keeps `folder` as the game, through a staging file of its own so that a failure leaves what was there and another
/// process keeping its folder at the same time cannot publish a half-written file.
pub fn remember(settings_file: &Path, folder: &Path) -> std::io::Result<()> {
    keep(&kept(settings_file), folder)
}

/// The file that keeps the add-on folder the player chose, beside the settings.
fn kept_addcont(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("addcont.txt")
}

/// The add-on folder chosen by hand, if it is still there. It wins over the one found inside the game folder.
pub fn remembered_addcont(settings_file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(kept_addcont(settings_file)).ok()?;
    let folder = PathBuf::from(text.strip_suffix('\n').unwrap_or(&text));
    folder.is_dir().then_some(folder)
}

/// Keeps `folder` as the add-on content, in the way `remember` keeps the game.
pub fn remember_addcont(settings_file: &Path, folder: &Path) -> std::io::Result<()> {
    keep(&kept_addcont(settings_file), folder)
}

/// What the game opens as `addcont0:`: the folder chosen by hand, else the one inside the game folder.
pub fn addcont(settings_file: &Path, game: Option<&Game>) -> Option<PathBuf> {
    remembered_addcont(settings_file).or_else(|| game.and_then(|g| g.addcont.clone()))
}

fn keep(file: &Path, folder: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let staging = file.with_extension(format!("txt.{}.new", std::process::id()));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .and_then(|mut f| {
            f.write_all(format!("{}\n", folder.display()).as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&staging, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    written
}

/// A folder with everything the player needs, for the tests of this crate and of those that read it.
#[doc(hidden)]
pub fn make_game(dir: &Path) {
    for file in ["app0/NinPri.cpk", "patch0/NinPriPatch.cpk"] {
        std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), b"x").unwrap();
    }
    let mut elves = vec!["patch0/eboot.bin.elf".to_string()];
    elves.extend(MODULES.iter().map(|m| format!("app0/sce_module/{m}")));
    for file in elves {
        std::fs::create_dir_all(dir.join(&file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), b"\x7fELF").unwrap();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_log_is_made_and_only_the_last_few_are_kept() {
        let dir = std::env::temp_dir().join(format!("muramasa-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for t in 1..=7u64 {
            let path = new_log(&dir, t, 5).unwrap();
            assert_eq!(path, dir.join("logs").join(format!("player-{t:020}.log")));
            assert!(path.is_file(), "the log of the run exists");
        }
        let mut names: Vec<String> = std::fs::read_dir(dir.join("logs"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        // Five runs: the newest and the four before it.
        assert_eq!(names.len(), 5);
        assert_eq!(names[0], format!("player-{:020}.log", 3));
        // What is in the folder that is no log of the player's is left alone.
        std::fs::write(dir.join("logs").join("notes.txt"), "mine").unwrap();
        new_log(&dir, 8, 5).unwrap();
        assert!(dir.join("logs").join("notes.txt").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn big_picture_mode_is_the_only_one_that_asks_for_full_screen() {
        assert!(big_picture(Some(std::ffi::OsString::from("bigpicture"))));
        assert!(!big_picture(Some(std::ffi::OsString::from("desktop"))));
        assert!(!big_picture(Some(std::ffi::OsString::new())));
        assert!(!big_picture(None));
    }

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(dir: &Path, file: &str, bytes: &[u8]) {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// A folder with everything the player needs.
    fn complete(name: &str) -> PathBuf {
        let dir = folder(name);
        put(&dir, "app0/NinPri.cpk", b"x");
        put(&dir, "patch0/eboot.bin.elf", b"\x7fELF");
        put(&dir, "patch0/NinPriPatch.cpk", b"x");
        for module in MODULES {
            put(&dir, &format!("app0/sce_module/{module}"), b"\x7fELF");
        }
        dir
    }

    #[test]
    fn the_game_folder_of_a_bundle_is_found_from_its_executable() {
        assert_eq!(
            bundle_game_folder(Path::new("/Apps/Muramasa Mac.app/Contents/MacOS/player")),
            Some(PathBuf::from(
                "/Apps/Muramasa Mac.app/Contents/Resources/game"
            ))
        );
        for not in [
            "/usr/local/bin/player",
            "/Apps/Muramasa Mac.app/player",
            "/Apps/Muramasa Mac.app/Contents/Other/player",
            "/Apps/folder/Contents/MacOS/player",
            "player",
        ] {
            assert_eq!(bundle_game_folder(Path::new(not)), None, "{not}");
        }
    }

    #[test]
    fn a_game_inside_the_bundle_is_used_and_one_that_cannot_run_is_not() {
        let app = folder("bundle").join("Muramasa Mac.app");
        let exe = app.join("Contents/MacOS/player");
        assert!(bundled(&exe).is_none(), "no game inside yet");
        std::fs::create_dir_all(app.join("Contents/Resources/game/app0")).unwrap();
        assert!(bundled(&exe).is_none(), "an incomplete game is not used");
        make_game(&app.join("Contents/Resources/game"));
        let game = bundled(&exe).expect("the game inside runs");
        assert_eq!(
            game.eboot,
            app.join("Contents/Resources/game/patch0/eboot.bin.elf")
        );
        let _ = std::fs::remove_dir_all(app.parent().unwrap());
    }

    #[test]
    fn a_complete_folder_is_ready_and_the_update_is_read_before_the_game() {
        let dir = complete("ready");
        let Found::Ready(game) = inspect(&dir) else {
            panic!("not ready");
        };
        assert_eq!(game.eboot, dir.join("patch0/eboot.bin.elf"));
        assert_eq!(game.modules, dir.join("app0/sce_module"));
        assert_eq!(game.app0, [dir.join("patch0"), dir.join("app0")]);
        assert_eq!(game.addcont, None, "add-on content is optional");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_on_content_is_taken_when_it_is_there() {
        let dir = complete("addcont");
        put(&dir, "addcont0/OBOROMURAMASAPK1", b"x");
        let Found::Ready(game) = inspect(&dir) else {
            panic!("not ready");
        };
        assert_eq!(game.addcont, Some(dir.join("addcont0")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_missing_is_named_one_path_each() {
        let dir = complete("missing");
        std::fs::remove_file(dir.join("app0/NinPri.cpk")).unwrap();
        std::fs::remove_file(dir.join("app0/sce_module/libult.suprx.elf")).unwrap();
        assert_eq!(
            inspect(&dir),
            Found::Missing(vec![
                "app0/NinPri.cpk".to_string(),
                "app0/sce_module/libult.suprx.elf".to_string()
            ])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_folder_misses_everything() {
        let dir = folder("empty");
        let Found::Missing(files) = inspect(&dir) else {
            panic!("not missing");
        };
        assert_eq!(files.len(), 8);
        assert_eq!(inspect(&dir.join("nowhere")), inspect(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_game_as_it_comes_off_the_console_is_told_apart() {
        let dir = folder("console");
        put(&dir, "app/PCSE00240/eboot.bin", b"Z)\xc8\xb5");
        put(&dir, "app/PCSE00240/sce_pfs/files.db", b"x");
        put(&dir, "patch/PCSE00240/NinPriPatch.cpk", b"x");
        assert_eq!(inspect(&dir), Found::Console);
        let (ready, said) = report(&dir);
        assert!(!ready);
        assert!(
            said.contains("console") && said.contains("decrypt"),
            "{said}"
        );
        // A folder with an app folder that is not the game's is not it.
        let other = folder("console-not");
        put(&other, "app/Other/readme.txt", b"x");
        assert!(matches!(inspect(&other), Found::Missing(_)));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_runnable_game_is_ready_even_with_the_consoles_folders_beside_it() {
        let dir = complete("console-and-runnable");
        put(&dir, "app/PCSE00240/sce_pfs/files.db", b"x");
        assert!(matches!(inspect(&dir), Found::Ready(_)));
        // Without the runnable files the console layout is the diagnosis.
        let _ = std::fs::remove_file(dir.join("patch0/NinPriPatch.cpk"));
        assert_eq!(inspect(&dir), Found::Console);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_executable_that_is_still_encrypted_is_told_apart() {
        let dir = folder("encrypted");
        put(&dir, "app0/NinPri.cpk", b"x");
        put(&dir, "patch0/eboot.bin", b"SCE\0rest");
        put(&dir, "patch0/NinPriPatch.cpk", b"x");
        assert_eq!(inspect(&dir), Found::Encrypted);
        // The same file with an ELF next to it is not a reason to stop.
        put(&dir, "patch0/eboot.bin.elf", b"\x7fELF");
        assert!(matches!(inspect(&dir), Found::Missing(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn executables_that_are_there_but_still_encrypted_are_not_ready() {
        let dir = complete("encrypted-elf");
        put(&dir, "patch0/eboot.bin", b"SCE\0unused");
        assert!(
            matches!(inspect(&dir), Found::Ready(_)),
            "an unused encrypted file does not matter"
        );
        put(&dir, "patch0/eboot.bin.elf", b"SCE\0rest");
        assert_eq!(inspect(&dir), Found::Encrypted);
        let dir = complete("encrypted-module");
        put(&dir, "app0/sce_module/libc.suprx.elf", b"SCE\0rest");
        assert_eq!(inspect(&dir), Found::Encrypted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_not_an_elf_is_named() {
        let dir = complete("not-elf");
        put(&dir, "app0/sce_module/libult.suprx.elf", b"junk");
        assert_eq!(
            inspect(&dir),
            Found::Missing(vec![
                "app0/sce_module/libult.suprx.elf (not an ELF file)".to_string()
            ])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_report_says_what_to_do() {
        let dir = complete("report");
        assert!(report(&dir).0 && report(&dir).1.starts_with("ready:"));
        std::fs::remove_file(dir.join("patch0/NinPriPatch.cpk")).unwrap();
        assert_eq!(
            report(&dir),
            (false, "missing: patch0/NinPriPatch.cpk".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_stay_in_the_home_folder_not_in_an_installation() {
        assert_eq!(
            data_dir(Path::new("/Users/me")),
            PathBuf::from("/Users/me/.muramasa-mac")
        );
    }

    #[test]
    fn a_folder_name_ending_in_a_newline_is_kept_whole() {
        let parent = folder("newline");
        let folder = parent.join("game\n");
        make_game(&folder);
        let settings = parent.join("data").join("settings.txt");
        remember(&settings, &folder).unwrap();
        let game = remembered(&settings).expect("the folder is found again");
        assert_eq!(game.eboot, folder.join("patch0/eboot.bin.elf"));
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn keeping_the_folder_leaves_another_writers_staging_file_alone() {
        let parent = folder("staging");
        let settings = parent.join("settings.txt");
        let other = parent.join("game.txt.new");
        std::fs::write(&other, b"another process, half written").unwrap();
        remember(&settings, &parent).unwrap();
        assert_eq!(
            std::fs::read(&other).unwrap(),
            b"another process, half written"
        );
        let names: Vec<_> = std::fs::read_dir(&parent)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            !names
                .iter()
                .any(|n| n.starts_with("game.txt.") && n != "game.txt.new"),
            "no staging file is left behind: {names:?}"
        );
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn the_folder_chosen_is_remembered_while_it_is_still_a_game() {
        let (data, folder) = (folder("data"), folder("kept"));
        make_game(&folder);
        let settings = data.join("settings.txt");
        assert!(remembered(&settings).is_none());
        remember(&settings, &folder).unwrap();
        assert_eq!(
            remembered(&settings).map(|g| g.eboot),
            Some(folder.join("patch0/eboot.bin.elf"))
        );
        assert!(!data.join("game.txt.new").exists());
        // Moved or deleted: the screen asks again.
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(remembered(&settings).is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_add_ons_are_found_where_decrypting_for_the_recompiler_leaves_them() {
        let dir = complete("recomp-addons");
        put(
            &dir,
            "recomp/fs/addcont0/OBOROMURAMASAPK1/NinPriPack1.cpk",
            b"x",
        );
        let Found::Ready(game) = inspect(&dir) else {
            panic!("ready")
        };
        assert_eq!(game.addcont, Some(dir.join("recomp/fs/addcont0")));
        // A folder of that name without the first add-on is not taken for them.
        let other = complete("recomp-empty");
        std::fs::create_dir_all(other.join("recomp/fs/addcont0")).unwrap();
        let Found::Ready(game) = inspect(&other) else {
            panic!("ready")
        };
        assert_eq!(game.addcont, None);
        // addcont0 in the game folder itself comes first.
        std::fs::create_dir_all(dir.join("addcont0")).unwrap();
        let Found::Ready(game) = inspect(&dir) else {
            panic!("ready")
        };
        assert_eq!(game.addcont, Some(dir.join("addcont0")));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn an_add_on_folder_chosen_by_hand_wins_while_it_exists() {
        let (data, chosen) = (folder("addcont-data"), folder("addcont-chosen"));
        let game_dir = complete("addcont-game");
        put(&game_dir, "addcont0/OBOROMURAMASAPK1/x", b"x");
        let Found::Ready(game) = inspect(&game_dir) else {
            panic!("ready")
        };
        let settings = data.join("settings.txt");
        assert_eq!(
            addcont(&settings, Some(&game)),
            Some(game_dir.join("addcont0"))
        );
        remember_addcont(&settings, &chosen).unwrap();
        assert_eq!(addcont(&settings, Some(&game)), Some(chosen.clone()));
        assert_eq!(
            addcont(&settings, None),
            Some(chosen.clone()),
            "with no game too"
        );
        std::fs::remove_dir_all(&chosen).unwrap();
        assert_eq!(
            addcont(&settings, Some(&game)),
            Some(game_dir.join("addcont0")),
            "a folder that is gone is not offered"
        );
        assert!(!data.join("addcont.txt.new").exists());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game_dir);
    }

    #[test]
    fn the_save_folder_is_the_one_named_else_the_one_in_the_data_folder() {
        use std::ffi::OsString;
        let named = Some(OsString::from("/elsewhere/saves"));
        let home = Some(OsString::from("/Users/someone"));
        let root = data_root(None, home);
        assert_eq!(
            savedata_dir(named.clone(), root.clone()),
            Some(PathBuf::from("/elsewhere/saves"))
        );
        assert_eq!(
            savedata_dir(None, root),
            Some(PathBuf::from("/Users/someone/.muramasa-mac/savedata"))
        );
        assert_eq!(
            savedata_dir(named, None),
            Some(PathBuf::from("/elsewhere/saves"))
        );
        assert_eq!(savedata_dir(None, None), None);
    }

    #[test]
    fn recomplauncher_gives_the_data_folder_and_nothing_goes_to_the_home_folder() {
        use std::ffi::OsString;
        let home = Some(OsString::from("/Users/someone"));
        let given = Some(OsString::from("/games/muramasa/recompdata"));
        let root = data_root(given.clone(), home.clone());
        assert_eq!(root, Some(PathBuf::from("/games/muramasa/recompdata")));
        assert_eq!(
            savedata_dir(None, root),
            Some(PathBuf::from("/games/muramasa/recompdata/savedata"))
        );
        // Without it, or with an empty value, the home folder's data folder is the one.
        for none in [None, Some(OsString::new())] {
            assert_eq!(
                data_root(none, home.clone()),
                Some(PathBuf::from("/Users/someone/.muramasa-mac"))
            );
        }
        assert_eq!(
            data_root(given, None),
            Some(PathBuf::from("/games/muramasa/recompdata"))
        );
        assert_eq!(data_root(None, None), None);
    }

    #[test]
    fn only_a_one_means_that_recomplauncher_started_the_program() {
        use std::ffi::OsString;
        assert!(managed(Some(OsString::from("1"))));
        assert!(!managed(None));
        assert!(!managed(Some(OsString::from("0"))));
        assert!(!managed(Some(OsString::new())));
    }
}
