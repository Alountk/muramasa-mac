//! Starting the player, and what to do with what it says.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The player's executable: the one named, else the one beside the launcher.
pub fn player_exe(named: Option<std::ffi::OsString>, launcher: &Path) -> Option<PathBuf> {
    if let Some(named) = named {
        return Some(PathBuf::from(named));
    }
    let beside = launcher.parent()?;
    ["muramasa-player", "player"]
        .iter()
        .map(|name| beside.join(name))
        .find(|candidate| candidate.is_file())
}

/// The texture studio beside the launcher, as the application carries it.
pub fn studio_exe(launcher: &Path) -> Option<PathBuf> {
    Some(launcher.parent()?.join("texture-studio")).filter(|studio| studio.is_file())
}

/// Whether the player ended asking to be started again (the menu's restart).
pub fn restart_asked(status: &std::process::ExitStatus) -> bool {
    status.code() == Some(gamedir::RESTART_STATUS)
}

/// Adds a line to the log, so that a run starts with a line that says so. Failing to write it is no reason to stop.
pub fn note(log: &Path, line: &str) {
    use std::io::Write;
    if let Some(dir) = log.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// The command that starts `player` with no arguments, its output going to `log`. The player finds the game in the
/// file the launcher keeps beside the settings. A `restart` (the menu's) records nothing: the files the first run
/// was told to write are not written over.
pub fn command(player: &Path, log: &Path, restart: bool) -> std::io::Result<Command> {
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    let mut command = Command::new(player);
    command
        .env(gamedir::LAUNCHER_ENV, "1")
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out);
    if restart {
        for name in gamedir::RECORDINGS {
            command.env_remove(name);
        }
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("muramasa-play-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn script(dir: &Path, body: &str) -> PathBuf {
        let file = dir.join("player");
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    #[test]
    fn a_note_goes_on_a_line_of_its_own_after_what_was_there() {
        let dir = scratch("note");
        let log = dir.join("logs").join("launcher.log");
        note(&log, "-- one");
        note(&log, "-- two");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "-- one\n-- two\n");
    }

    #[test]
    fn the_player_is_started_with_no_arguments_and_its_words_go_to_the_log() {
        let dir = scratch("log");
        let player = script(&dir, "echo \"arguments: $#\"; echo oops >&2; exit 3");
        let log = dir.join("logs").join("launcher.log");
        let status = command(&player, &log, false).unwrap().status().unwrap();
        assert_eq!(status.code(), Some(3));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(
            text.contains("arguments: 0") && text.contains("oops"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_player_knows_it_was_started_by_the_launcher_and_a_restart_is_told_by_its_status() {
        use std::os::unix::process::ExitStatusExt;
        let dir = scratch("restart");
        let player = script(&dir, "echo \"launcher: $MURAMASA_LAUNCHER\"; exit 75");
        let log = dir.join("l.log");
        let status = command(&player, &log, false).unwrap().status().unwrap();
        assert!(restart_asked(&status));
        assert!(std::fs::read_to_string(&log)
            .unwrap()
            .contains("launcher: 1"));
        assert!(!restart_asked(&std::process::ExitStatus::from_raw(0)));
        assert!(!restart_asked(&std::process::ExitStatus::from_raw(3 << 8)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_run_adds_to_the_log_instead_of_replacing_it() {
        let dir = scratch("append");
        let player = script(&dir, "echo run");
        let log = dir.join("l.log");
        for _ in 0..2 {
            command(&player, &log, false).unwrap().status().unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&log)
                .unwrap()
                .matches("run")
                .count(),
            2
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_app_bundle_opens_the_launcher_and_holds_the_player_beside_it() {
        let script = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/bundle.sh"),
        )
        .expect("the bundle script");
        assert!(script.contains("<key>CFBundleExecutable</key><string>launcher</string>"));
        for program in ["player", "launcher"] {
            assert!(
                script.contains(&format!(
                    "cp target/release/{program} \"$app/Contents/MacOS/{program}\""
                )),
                "{program} goes in Contents/MacOS, where the launcher looks for the player"
            );
        }
        assert!(script.contains("cargo build --release -p player -p launcher"));
    }

    #[test]
    fn the_player_is_found_beside_the_launcher_unless_one_is_named() {
        let dir = scratch("beside");
        let launcher = dir.join("launcher");
        assert_eq!(player_exe(None, &launcher), None);
        std::fs::write(dir.join("player"), b"x").unwrap();
        assert_eq!(player_exe(None, &launcher), Some(dir.join("player")));
        std::fs::write(dir.join("muramasa-player"), b"x").unwrap();
        assert_eq!(
            player_exe(None, &launcher),
            Some(dir.join("muramasa-player")),
            "the bundle's name first"
        );
        assert_eq!(
            player_exe(Some("/n/p".into()), &launcher),
            Some(PathBuf::from("/n/p"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_player_is_started_with_the_environment_it_would_have_from_a_terminal() {
        // The game runs well only with translated blocks, which the player turns on itself: a launcher that set a
        // variable for the player could switch them off without anyone noticing (postmortem 036).
        let dir = scratch("env");
        let command = command(Path::new("player"), &dir.join("l.log"), false).unwrap();
        // The one exception tells the player who started it, which only changes how its restart ends.
        let envs: Vec<_> = command.get_envs().collect();
        assert_eq!(
            envs,
            [(
                std::ffi::OsStr::new(gamedir::LAUNCHER_ENV),
                Some(std::ffi::OsStr::new("1"))
            )],
            "nothing else is set or removed"
        );
        assert_eq!(command.get_args().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restart_records_nothing_and_the_first_start_keeps_what_the_developer_set() {
        let dir = scratch("recordings");
        let log = dir.join("l.log");
        let removed = |command: &Command, name: &str| {
            command
                .get_envs()
                .any(|(n, v)| n == std::ffi::OsStr::new(name) && v.is_none())
        };
        let first = command(Path::new("player"), &log, false).unwrap();
        let again = command(Path::new("player"), &log, true).unwrap();
        for name in gamedir::RECORDINGS {
            assert!(
                !removed(&first, name),
                "{name} is the developer's on the first start"
            );
            assert!(
                removed(&again, name),
                "{name} would be written over by the restart"
            );
        }
        // Nothing else is touched, and the player still knows the launcher started it.
        assert_eq!(again.get_envs().count(), gamedir::RECORDINGS.len() + 1);
        assert!(again
            .get_envs()
            .any(|(n, v)| n == std::ffi::OsStr::new(gamedir::LAUNCHER_ENV) && v.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_studio_is_the_one_beside_the_launcher_when_it_is_there() {
        let dir = scratch("studio");
        let launcher = dir.join("launcher");
        assert_eq!(studio_exe(&launcher), None);
        std::fs::write(dir.join("texture-studio"), b"x").unwrap();
        assert_eq!(studio_exe(&launcher), Some(dir.join("texture-studio")));
    }
}
