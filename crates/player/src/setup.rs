//! The first-run screen's state: which folder was offered as the game and what the player found in it, and where the
//! choice is kept.

use crate::install::{inspect, Found, Game};
use std::path::{Path, PathBuf};

/// What the first-run screen knows.
#[derive(Default)]
pub struct Setup {
    offered: Option<(PathBuf, Found)>,
}

/// How a line of the screen is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

impl Setup {
    /// A folder was dropped on the window or chosen: what is in it is looked at now.
    pub fn offer(&mut self, folder: PathBuf) {
        let found = inspect(&folder);
        self.offered = Some((folder, found));
    }

    /// The game offered, when it can be run.
    pub fn game(&self) -> Option<(&Path, &Game)> {
        match &self.offered {
            Some((folder, Found::Ready(game))) => Some((folder, game)),
            _ => None,
        }
    }

    /// What the screen says about the folder offered, a line each.
    pub fn about_the_folder(&self) -> Vec<(Tone, String)> {
        let Some((folder, found)) = &self.offered else {
            return Vec::new();
        };
        let mut lines = vec![(Tone::Plain, folder.display().to_string())];
        match found {
            Found::Ready(game) => {
                lines.push((Tone::Good, "This is the game, ready to play.".to_string()));
                if game.addcont.is_none() {
                    lines.push((Tone::Plain, "No add-on content (optional).".to_string()));
                }
            }
            Found::Console => {
                lines.push((
                    Tone::Bad,
                    "This is the game as it comes off the console.".to_string(),
                ));
                lines.push((
                    Tone::Bad,
                    "It is encrypted and has to be decrypted first.".to_string(),
                ));
            }
            Found::Encrypted => lines.push((
                Tone::Bad,
                "The game is still encrypted: it has to be decrypted first.".to_string(),
            )),
            Found::Missing(files) => {
                lines.push((Tone::Bad, "This is not the game: it lacks".to_string()));
                // A long list would not fit the screen.
                lines.extend(files.iter().take(3).map(|f| (Tone::Bad, format!("  {f}"))));
                if files.len() > 3 {
                    lines.push((Tone::Bad, format!("  and {} more", files.len() - 3)));
                }
            }
        }
        lines
    }
}

/// The file that keeps the game folder chosen, beside the settings.
fn kept(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("game.txt")
}

/// The game folder chosen in an earlier run, if it is still a game.
pub fn remembered(settings_file: &Path) -> Option<Game> {
    let text = std::fs::read_to_string(kept(settings_file)).ok()?;
    match inspect(Path::new(text.trim_end_matches('\n'))) {
        Found::Ready(game) => Some(game),
        _ => None,
    }
}

/// Keeps `folder` as the game, through a temporary file so that a failure leaves what was there.
pub fn remember(settings_file: &Path, folder: &Path) -> std::io::Result<()> {
    let file = kept(settings_file);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temporary = file.with_extension("txt.new");
    std::fs::write(&temporary, format!("{}\n", folder.display()))?;
    std::fs::rename(temporary, file)
}

/// Asks for a folder with the system's own dialog. `None` when it was cancelled or cannot be shown.
#[cfg(target_os = "macos")]
pub fn choose_folder() -> Option<PathBuf> {
    let script =
        "POSIX path of (choose folder with prompt \"Choose the folder of Muramasa Rebirth\")";
    let out = std::process::Command::new("osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim_end_matches('\n');
    (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text.trim_end_matches('/')))
}

#[cfg(not(target_os = "macos"))]
pub fn choose_folder() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn nothing_is_said_before_a_folder_is_offered() {
        let setup = Setup::default();
        assert!(setup.about_the_folder().is_empty());
        assert!(setup.game().is_none());
    }

    #[test]
    fn a_game_folder_is_accepted_and_said_so() {
        let folder = dir("good");
        crate::install::make_game(&folder);
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        assert_eq!(setup.game().map(|(f, _)| f), Some(folder.as_path()));
        let lines = setup.about_the_folder();
        assert_eq!(lines[0].1, folder.display().to_string());
        assert!(lines.iter().any(|(t, _)| *t == Tone::Good));
        assert!(!lines.iter().any(|(t, _)| *t == Tone::Bad));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_that_is_not_the_game_is_refused_with_what_it_lacks() {
        let folder = dir("bad");
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        assert!(setup.game().is_none());
        let lines = setup.about_the_folder();
        let bad = lines.iter().filter(|(t, _)| *t == Tone::Bad).count();
        assert_eq!(
            bad,
            1 + 3 + 1,
            "the heading, three files, and how many more"
        );
        assert!(lines.last().unwrap().1.contains("and 5 more"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_second_offer_replaces_the_first() {
        let (good, bad) = (dir("first"), dir("second"));
        crate::install::make_game(&good);
        let mut setup = Setup::default();
        setup.offer(good.clone());
        setup.offer(bad.clone());
        assert!(setup.game().is_none());
        assert_eq!(setup.about_the_folder()[0].1, bad.display().to_string());
        let _ = std::fs::remove_dir_all(&good);
        let _ = std::fs::remove_dir_all(&bad);
    }

    #[test]
    fn the_folder_chosen_is_remembered_while_it_is_still_a_game() {
        let (data, folder) = (dir("data"), dir("kept"));
        crate::install::make_game(&folder);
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
}
