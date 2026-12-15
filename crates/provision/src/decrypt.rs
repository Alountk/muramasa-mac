//! Decrypting the game as it comes off the console, by a tool the player configures.
//!
//! The player carries no keys and no decryption of its own. The player points at a program (the environment
//! variable `MURAMASA_DECRYPT`, or a `decrypt.txt` beside the settings holding its path) and runs it as
//! `<tool> <console folder> <output folder>`. The program must leave in the output folder the decrypted layout
//! `install::inspect` accepts; anything else is a failure, and the output is not kept.

use gamedir::{inspect, Found};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The tool to run: the environment wins, then the first line of `decrypt.txt` in `settings_dir`.
pub fn configured(env: Option<String>, settings_dir: Option<&Path>) -> Option<PathBuf> {
    let from_env = env.filter(|v| !v.trim().is_empty());
    let line = from_env.or_else(|| {
        let text = std::fs::read_to_string(settings_dir?.join("decrypt.txt")).ok()?;
        text.lines().next().map(str::to_string)
    })?;
    let line = line.trim();
    (!line.is_empty()).then(|| PathBuf::from(line))
}

/// `path` with the links of its longest existing part resolved, so that two names for one place compare equal.
fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        if let Ok(real) = at.canonicalize() {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (at.file_name().map(|n| n.to_owned()), at.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                at = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Whether one folder is the other or inside it.
pub(crate) fn overlap(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolved(a), resolved(b));
    a.starts_with(&b) || b.starts_with(&a)
}

/// Runs `tool` on `console`, leaving the decrypted game in `out`. The tool writes beside `out`, and only a game that
/// passes the check replaces what was in `out`: on failure the old content is as it was, and the reason is short enough
/// for the screen.
pub fn run(tool: &Path, console: &Path, out: &Path) -> Result<(), String> {
    // Before anything is deleted: the output is emptied first, so it must not be (or hold) the source.
    if overlap(console, out) {
        return Err(format!(
            "the output {} and the game {} are the same place or one is inside the other",
            out.display(),
            console.display()
        ));
    }
    let staging = out.with_file_name(format!(
        ".{}.decrypting.{}",
        out.file_name()
            .map_or_else(|| "game".into(), |n| n.to_string_lossy()),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("cannot create {}: {e}", staging.display()))?;
    let done = Command::new(tool)
        .arg(console)
        .arg(&staging)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tool.display()));
    let checked = done.and_then(|done| {
        if !done.status.success() {
            let said = String::from_utf8_lossy(&done.stderr);
            let last = said.lines().rev().find(|l| !l.trim().is_empty());
            return Err(format!(
                "the decrypting tool failed ({}){}",
                done.status,
                last.map(|l| format!(": {l}")).unwrap_or_default()
            ));
        }
        match inspect(&staging) {
            Found::Ready(_) => Ok(()),
            other => Err(format!(
                "the tool finished but its output is not a game that can run ({other:?})"
            )),
        }
    });
    if let Err(why) = checked {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(why);
    }
    // The new game is good: only now does it take the place of the old one. The old one is put aside first and comes
    // back if the new one cannot be put in place; if even that fails, the new game stays where it is, since it is the
    // only copy that passed.
    let backup = out.with_file_name(format!(
        ".{}.replaced.{}",
        out.file_name()
            .map_or_else(|| "game".into(), |n| n.to_string_lossy()),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&backup);
    let had_old = out.exists();
    if had_old {
        std::fs::rename(out, &backup).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staging);
            format!("cannot set the old game in {} aside: {e}", out.display())
        })?;
    }
    if let Err(e) = std::fs::rename(&staging, out) {
        if had_old {
            let _ = std::fs::rename(&backup, out);
        }
        return Err(format!(
            "cannot put the decrypted game in {} (it is left in {}): {e}",
            out.display(),
            staging.display()
        ));
    }
    let _ = std::fs::remove_dir_all(&backup);
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("muramasa-decrypt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn tool(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("tool.sh");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_tool_that_leaves_a_runnable_game_succeeds() {
        let d = dir("ok");
        let src = d.join("console");
        std::fs::create_dir_all(&src).unwrap();
        let model = d.join("model");
        gamedir::make_game(&model);
        let t = tool(&d, &format!("cp -R '{}'/. \"$2\"", model.display()));
        let out = d.join("out");
        assert_eq!(run(&t, &src, &out), Ok(()));
        assert!(matches!(inspect(&out), Found::Ready(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_tool_gets_the_console_folder_and_the_output_folder() {
        let d = dir("args");
        let src = d.join("console");
        std::fs::create_dir_all(&src).unwrap();
        let t = tool(
            &d,
            &format!("echo \"$1|$2\" > '{}/args'; exit 1", d.display()),
        );
        let out = d.join("out");
        let _ = run(&t, &src, &out);
        let said = std::fs::read_to_string(d.join("args")).unwrap();
        // The tool writes beside the output, which is only replaced by a game that passes.
        let (given_src, given_out) = said.trim().split_once('|').unwrap();
        assert_eq!(given_src, src.display().to_string());
        assert_eq!(Path::new(given_out).parent(), Some(d.as_path()));
        assert_ne!(Path::new(given_out), out);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failing_tool_reports_its_last_line_and_leaves_nothing() {
        let d = dir("fail");
        let t = tool(
            &d,
            "echo first >&2; echo no key found >&2; mkdir -p \"$2/x\"; exit 3",
        );
        let out = d.join("out");
        let why = run(&t, &d.join("console"), &out).unwrap_err();
        assert!(why.contains("no key found"), "{why}");
        assert!(!out.exists(), "a failed output is not kept");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_game_already_in_the_output_survives_a_tool_that_fails() {
        let d = dir("keep");
        let out = d.join("out");
        gamedir::make_game(&out);
        // Each tool is written and run in its turn: they share one file.
        for body in ["mkdir -p \"$2/x\"; exit 3", "exit 0"] {
            let t = tool(&d, body);
            assert!(run(&t, &d.join("console"), &out).is_err());
            assert!(
                matches!(inspect(&out), Found::Ready(_)),
                "the game was kept"
            );
        }
        assert!(run(&d.join("no-such-tool"), &d.join("console"), &out).is_err());
        assert!(
            matches!(inspect(&out), Found::Ready(_)),
            "the game was kept"
        );
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().collect();
        assert!(
            left.iter()
                .all(|e| !e.file_name().to_string_lossy().contains("decrypting")),
            "no staging folder is left behind"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_old_game_that_cannot_be_set_aside_stays_and_leaves_no_staging() {
        let d = dir("aside");
        let (out, model) = (d.join("out"), d.join("model"));
        gamedir::make_game(&model);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("old"), b"old").unwrap();
        // The backup name is taken by something that cannot be removed: a read-only folder with a file in it.
        let taken = d.join(format!(".out.replaced.{}", std::process::id()));
        std::fs::create_dir_all(taken.join("sub")).unwrap();
        std::fs::write(taken.join("sub/f"), b"x").unwrap();
        std::fs::set_permissions(taken.join("sub"), std::fs::Permissions::from_mode(0o555))
            .unwrap();
        let t = tool(&d, &format!("cp -R '{}'/. \"$2\"", model.display()));
        let result = run(&t, &d.join("console"), &out);
        std::fs::set_permissions(taken.join("sub"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        assert!(result.is_err(), "the old game could not be set aside");
        assert!(out.join("old").exists(), "so it stays, whole");
        let staging = d.join(format!(".out.decrypting.{}", std::process::id()));
        assert!(!staging.exists(), "and the new one is not left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_game_that_passes_takes_the_place_of_the_old_one() {
        let d = dir("replace");
        let (out, model) = (d.join("out"), d.join("model"));
        gamedir::make_game(&model);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("old"), b"old").unwrap();
        let t = tool(&d, &format!("cp -R '{}'/. \"$2\"", model.display()));
        assert_eq!(run(&t, &d.join("console"), &out), Ok(()));
        assert!(matches!(inspect(&out), Found::Ready(_)));
        assert!(!out.join("old").exists(), "the old content is replaced");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_tool_whose_output_is_not_a_game_fails() {
        let d = dir("empty");
        let t = tool(&d, "exit 0");
        let out = d.join("out");
        let why = run(&t, &d.join("console"), &out).unwrap_err();
        assert!(why.contains("not a game"), "{why}");
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_output_that_is_or_holds_or_is_inside_the_source_is_refused_and_nothing_is_deleted() {
        let d = dir("overlap");
        let src = d.join("console");
        std::fs::create_dir_all(src.join("app")).unwrap();
        std::fs::write(src.join("app/file"), b"keep").unwrap();
        let t = tool(&d, "exit 0");
        let link = d.join("alias");
        std::os::unix::fs::symlink(&src, &link).unwrap();
        for out in [
            src.clone(),
            src.join("app"),
            src.join("new"),
            d.clone(),
            link,
        ] {
            let why = run(&t, &src, &out).unwrap_err();
            assert!(why.contains("same place"), "{why}");
            assert_eq!(std::fs::read(src.join("app/file")).unwrap(), b"keep");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_tool_fails_with_its_path() {
        let d = dir("missing");
        let why = run(&d.join("nope"), &d.join("console"), &d.join("out")).unwrap_err();
        assert!(why.contains("nope"), "{why}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_environment_wins_over_the_file_and_blank_means_unset() {
        let d = dir("conf");
        std::fs::write(d.join("decrypt.txt"), "/from/file\n").unwrap();
        assert_eq!(
            configured(Some("/from/env".into()), Some(&d)),
            Some("/from/env".into())
        );
        assert_eq!(configured(None, Some(&d)), Some("/from/file".into()));
        assert_eq!(
            configured(Some("  ".into()), Some(&d)),
            Some("/from/file".into())
        );
        assert_eq!(configured(None, None), None);
        std::fs::write(d.join("decrypt.txt"), "\n").unwrap();
        assert_eq!(configured(None, Some(&d)), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
