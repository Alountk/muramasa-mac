//! What an installation is made of, and whether a folder holds a game the player can run. Shared by the launcher
//! (which installs and checks it) and the player (which runs it).
//!
//! The game folder is the console's own layout, decrypted: `app0/` is the game (`NinPri.cpk`, and the modules in
//! `sce_module/`), `patch0/` is the update (the executable that is run, and `NinPriPatch.cpk`), and `addcont0/`, when
//! there, is the add-on content. Saves and trophies are never inside an installation: they stay in
//! `~/.muramasa-rust/`, so that deleting an installation deletes the program and the game and nothing the player made.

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
    let addcont = folder.join("addcont0");
    Found::Ready(Game {
        eboot,
        modules,
        app0: vec![patch0, app0],
        addcont: addcont.is_dir().then_some(addcont),
    })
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
    home.join(".muramasa-rust")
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
            PathBuf::from("/Users/me/.muramasa-rust")
        );
    }
}
