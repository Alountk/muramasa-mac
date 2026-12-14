//! Moving the game into the application, so that deleting the application deletes the game too.
//!
//! The game is copied beside its destination, checked, put in place, and only then is the original removed: a failure
//! at any step leaves the original as it was.

use crate::decrypt::overlap;
use crate::install::{inspect, Found};
use std::path::{Path, PathBuf};

/// A file of the game as the move sees it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    path: PathBuf,
    size: u64,
    modified: Option<std::time::SystemTime>,
}

/// Every file under `dir`, sorted. Only plain files and folders travel: a link, a pipe, a socket or a device is
/// refused (opening a pipe to copy it could wait for ever).
fn listing(dir: &Path) -> Result<Vec<Entry>, String> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        let entries =
            std::fs::read_dir(at).map_err(|e| format!("cannot read {}: {e}", at.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() {
                let meta = entry.metadata().map_err(|e| e.to_string())?;
                out.push(Entry {
                    path: path.strip_prefix(root).unwrap_or(&path).to_path_buf(),
                    size: meta.len(),
                    modified: meta.modified().ok(),
                });
            } else {
                return Err(format!(
                    "{} is a link or a special file, which is not moved",
                    path.display()
                ));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// What a copy must reproduce: paths and sizes.
fn shape(listing: &[Entry]) -> Vec<(&Path, u64)> {
    listing.iter().map(|e| (e.path.as_path(), e.size)).collect()
}

/// A name beside the destination that nothing else uses: the process and the time are in it.
fn unique(parent: &Path, name: &str, kind: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    parent.join(format!(".{name}.{kind}.{}.{nanos}", std::process::id()))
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
    let before = listing(source)?;
    // Created here and now, so that no folder that already exists (the game offered included) is the stage.
    let stage = unique(parent, &name, "new");
    std::fs::create_dir(&stage).map_err(|e| format!("cannot create {}: {e}", stage.display()))?;
    let copied = copy_tree(source, &stage).and_then(|()| {
        if shape(&listing(&stage)?) != shape(&before) {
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
    // The game that was there is set aside under a name nobody has and removed once the new one is in place.
    let old = destination.exists().then(|| unique(parent, &name, "old"));
    if let Some(old) = &old {
        if let Err(e) = std::fs::rename(destination, old) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(format!("cannot set aside {}: {e}", destination.display()));
        }
    }
    if let Err(e) = std::fs::rename(&stage, destination) {
        if let Some(old) = &old {
            let _ = std::fs::rename(old, destination);
        }
        let _ = std::fs::remove_dir_all(&stage);
        return Err(format!("cannot put the game in place: {e}"));
    }
    if let Some(old) = &old {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(remove_original(source, &before))
}

/// Removes the original once the copy is in place, unless it is no longer what was copied: a file added or changed
/// while the copy ran exists only there. Returns the note to show when it stays.
fn remove_original(source: &Path, copied: &[Entry]) -> Option<String> {
    match listing(source) {
        Ok(now) if now == copied => std::fs::remove_dir_all(source)
            .err()
            .map(|e| format!("the game is in the app but the original could not be removed: {e}")),
        _ => Some(
            "the game is in the app; the original was kept because it changed while it was copied"
                .to_string(),
        ),
    }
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
    fn a_pipe_in_the_game_is_refused_instead_of_waited_for() {
        let d = dir("fifo");
        let source = d.join("source");
        crate::install::make_game(&source);
        let made = std::process::Command::new("mkfifo")
            .arg(source.join("app0/pipe"))
            .status()
            .unwrap();
        assert!(made.success());
        let why = move_into(&source, &d.join("dest")).unwrap_err();
        assert!(why.contains("special file"), "{why}");
        assert!(matches!(inspect(&source), Found::Ready(_)));
        assert!(!d.join("dest").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_game_named_like_a_staging_folder_is_moved_and_never_deleted_early() {
        let d = dir("names");
        let source = d.join(".game.new");
        crate::install::make_game(&source);
        let old = d.join(".game.old");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("mine"), b"not ours to delete").unwrap();
        assert_eq!(move_into(&source, &d.join("game")), Ok(None));
        assert!(matches!(inspect(&d.join("game")), Found::Ready(_)));
        assert!(!source.exists());
        assert_eq!(
            std::fs::read(old.join("mine")).unwrap(),
            b"not ours to delete"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_original_that_changed_while_it_was_copied_is_kept() {
        let d = dir("changed");
        let source = d.join("source");
        crate::install::make_game(&source);
        let copied = listing(&source).unwrap();
        std::fs::write(source.join("app0/notes.txt"), b"written during the copy").unwrap();
        let note = remove_original(&source, &copied).expect("it says why");
        assert!(note.contains("kept"), "{note}");
        assert!(source.join("app0/notes.txt").exists());
        // The same size but another time counts as changed too.
        let again = listing(&source).unwrap();
        std::fs::write(source.join("app0/notes.txt"), b"written during the copy").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(source.join("app0/notes.txt"))
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(remove_original(&source, &again).is_some());
        assert!(source.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_original_that_cannot_be_removed_is_reported_and_the_game_is_in_place() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("stuck");
        let holder = d.join("holder");
        let source = holder.join("source");
        crate::install::make_game(&source);
        std::fs::set_permissions(&holder, std::fs::Permissions::from_mode(0o555)).unwrap();
        let moved = move_into(&source, &d.join("dest"));
        std::fs::set_permissions(&holder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let note = moved.unwrap().expect("it says the original stays");
        assert!(note.contains("could not be removed"), "{note}");
        assert!(matches!(inspect(&d.join("dest")), Found::Ready(_)));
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
