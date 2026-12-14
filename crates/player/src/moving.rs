//! Moving the game into the application, so that deleting the application deletes the game too.
//!
//! The game is copied beside its destination, checked, put in place, and only then is the original removed: a failure
//! at any step leaves the original as it was.

use crate::decrypt::overlap;
use crate::install::{inspect, Found};
use std::path::{Path, PathBuf};

/// Every file under `dir` as (path relative to `dir`, size), sorted. Links are refused: they would not travel.
fn listing(dir: &Path) -> Result<Vec<(PathBuf, u64)>, String> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<(PathBuf, u64)>) -> Result<(), String> {
        let entries =
            std::fs::read_dir(at).map_err(|e| format!("cannot read {}: {e}", at.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let path = entry.path();
            if kind.is_symlink() {
                return Err(format!("{} is a link, which is not moved", path.display()));
            } else if kind.is_dir() {
                walk(root, &path, out)?;
            } else {
                let size = entry.metadata().map_err(|e| e.to_string())?.len();
                out.push((path.strip_prefix(root).unwrap_or(&path).to_path_buf(), size));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let target = to.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| format!("cannot copy {}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Moves the game in `source` to `destination`. Returns a note when the game is in place but the original could not
/// be removed. On an error nothing at `destination` is changed and `source` is untouched.
pub fn move_into(source: &Path, destination: &Path) -> Result<Option<String>, String> {
    if overlap(source, destination) {
        return Err(
            "the game and its destination are the same place or one is inside the other"
                .to_string(),
        );
    }
    if !matches!(inspect(source), Found::Ready(_)) {
        return Err("that folder is not a game that can run".to_string());
    }
    let parent = destination
        .parent()
        .ok_or("the destination has no folder to hold it")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    let name = destination
        .file_name()
        .ok_or("the destination has no name")?
        .to_string_lossy()
        .into_owned();
    let stage = parent.join(format!(".{name}.new"));
    let old = parent.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_dir_all(&old);

    let before = listing(source)?;
    let copied = copy_tree(source, &stage).and_then(|()| {
        if listing(&stage)? != before {
            return Err("the copy does not match the original".to_string());
        }
        match inspect(&stage) {
            Found::Ready(_) => Ok(()),
            _ => Err("the copy is not a game that can run".to_string()),
        }
    });
    if let Err(why) = copied {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(why);
    }
    let had_old = destination.exists();
    if had_old {
        if let Err(e) = std::fs::rename(destination, &old) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(format!("cannot set aside {}: {e}", destination.display()));
        }
    }
    if let Err(e) = std::fs::rename(&stage, destination) {
        if had_old {
            let _ = std::fs::rename(&old, destination);
        }
        let _ = std::fs::remove_dir_all(&stage);
        return Err(format!("cannot put the game in place: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(std::fs::remove_dir_all(source)
        .err()
        .map(|e| format!("the game is in the app but the original could not be removed: {e}")))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("muramasa-moving-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_game_is_in_place_and_the_original_is_gone() {
        let d = dir("ok");
        let source = d.join("source");
        crate::install::make_game(&source);
        std::fs::write(source.join("app0/extra.txt"), b"all of it").unwrap();
        let dest = d.join("App.app/Contents/Resources/game");
        assert_eq!(move_into(&source, &dest), Ok(None));
        assert!(!source.exists());
        assert!(matches!(inspect(&dest), Found::Ready(_)));
        assert_eq!(
            std::fs::read(dest.join("app0/extra.txt")).unwrap(),
            b"all of it"
        );
        let hidden: Vec<_> = std::fs::read_dir(dest.parent().unwrap())
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(hidden.len(), 1, "no staging folder is left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_game_already_there_is_replaced() {
        let d = dir("replace");
        let source = d.join("source");
        crate::install::make_game(&source);
        let dest = d.join("game");
        std::fs::create_dir_all(dest.join("stale")).unwrap();
        std::fs::write(dest.join("stale/old"), b"x").unwrap();
        assert_eq!(move_into(&source, &dest), Ok(None));
        assert!(!dest.join("stale").exists());
        assert!(matches!(inspect(&dest), Found::Ready(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_cannot_be_moved_is_refused_and_the_original_stays() {
        let d = dir("refuse");
        // Not a game.
        let empty = d.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(move_into(&empty, &d.join("dest"))
            .unwrap_err()
            .contains("not a game"));
        assert!(empty.exists() && !d.join("dest").exists());
        // Overlap: inside itself, and the folder itself.
        let source = d.join("source");
        crate::install::make_game(&source);
        for dest in [source.clone(), source.join("inside"), d.clone()] {
            assert!(move_into(&source, &dest)
                .unwrap_err()
                .contains("same place"));
        }
        // A link would not travel.
        std::os::unix::fs::symlink("/etc", source.join("app0/link")).unwrap();
        let why = move_into(&source, &d.join("dest")).unwrap_err();
        assert!(why.contains("link"), "{why}");
        assert!(
            matches!(inspect(&source), Found::Ready(_)),
            "the original is intact"
        );
        assert!(!d.join("dest").exists());
        assert!(
            !d.join(".dest.new").exists(),
            "no staging folder is left behind"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
