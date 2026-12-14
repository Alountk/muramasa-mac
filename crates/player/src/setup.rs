//! The first-run screen's state: which folder was offered as the game and what the player found in it, and where the
//! choice is kept.

use crate::install::{inspect, Found, Game};
use std::path::{Path, PathBuf};

/// What the first-run screen knows.
#[derive(Default)]
pub struct Setup {
    offered: Option<(PathBuf, Found)>,
    /// Why the folder offered could not be kept, until the next offer.
    failure: Option<String>,
    /// The tool that decrypts the game as it comes off the console, when one is configured.
    tool: Option<PathBuf>,
    /// Something to tell the player that is not a failure (the game is kept, but...), until the next offer.
    note: Option<String>,
    /// What is running in the background, if anything.
    working: Option<Work>,
    /// Where the game goes when it is moved into the application, when the program is one.
    bundle: Option<PathBuf>,
    /// The Spanish translation is installed already.
    spanish: bool,
}

/// What the first-run screen waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Decrypting,
    Moving,
    Translating,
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
        self.failure = None;
        self.note = None;
    }

    /// Which tool decrypts the console's folders, if any.
    pub fn use_tool(&mut self, tool: Option<PathBuf>) {
        self.tool = tool;
    }

    /// Something runs (or has stopped): the screen says so while it does.
    pub fn set_working(&mut self, working: Option<Work>) {
        self.working = working;
    }

    pub fn working(&self) -> bool {
        self.working.is_some()
    }

    pub fn working_on(&self) -> Option<Work> {
        self.working
    }

    /// Where the game goes when it is moved into the application; None when the program is not one.
    pub fn use_bundle(&mut self, game_folder: Option<PathBuf>) {
        self.bundle = game_folder;
    }

    /// Whether the Spanish translation is installed already, which decides if it is offered.
    pub fn use_spanish(&mut self, installed: bool) {
        self.spanish = installed;
    }

    /// The update file of the game offered, which the translation's patch is applied to, when the game is ready, the
    /// translation is not installed yet and nothing runs.
    pub fn to_translate(&self) -> Option<PathBuf> {
        match &self.offered {
            Some((_, Found::Ready(game))) if self.working.is_none() && !self.spanish => game
                .app0
                .first()
                .map(|update| update.join("NinPriPatch.cpk")),
            _ => None,
        }
    }

    /// The game offered and the place inside the application it can move to, when it is not there already.
    pub fn to_move(&self) -> Option<(&Path, &Path)> {
        match (&self.offered, &self.bundle) {
            (Some((folder, Found::Ready(_))), Some(inside))
                if self.working.is_none() && folder != inside =>
            {
                Some((folder, inside))
            }
            _ => None,
        }
    }

    /// The folder offered, whatever is in it.
    pub fn offered_folder(&self) -> Option<&Path> {
        self.offered.as_ref().map(|(folder, _)| folder.as_path())
    }

    /// The console's folder offered and the tool that decrypts it, when both are there and nothing runs yet.
    pub fn to_decrypt(&self) -> Option<(&Path, &Path)> {
        match (&self.offered, &self.tool) {
            (Some((folder, Found::Console)), Some(tool)) if self.working.is_none() => {
                Some((folder, tool))
            }
            _ => None,
        }
    }

    /// The folder offered could not be kept: the screen says why.
    pub fn fail(&mut self, why: String) {
        self.failure = Some(why);
    }

    /// Something the player should know although nothing failed.
    pub fn tell(&mut self, note: String) {
        self.note = Some(note);
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The folder offered was kept after all.
    pub fn clear_failure(&mut self) {
        self.failure = None;
    }

    /// Why the folder offered could not be kept, if that happened.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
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
                if self.spanish && self.working.is_none() {
                    lines.push((Tone::Good, crate::translation::CREDIT_SHORT.to_string()));
                }
                if self.working == Some(Work::Translating) {
                    lines.push((
                        Tone::Good,
                        "Installing the Spanish translation…".to_string(),
                    ));
                } else if self.to_translate().is_some() {
                    lines.push((
                        Tone::Plain,
                        "T adds the Spanish translation (Muramasa Team); the patch is at"
                            .to_string(),
                    ));
                    lines.push((Tone::Plain, crate::translation::PAGE.to_string()));
                }
                if self.working == Some(Work::Moving) {
                    lines.push((
                        Tone::Good,
                        "Moving the game into the app: this can take a minute.".to_string(),
                    ));
                } else if self.to_move().is_some() {
                    lines.push((
                        Tone::Plain,
                        "M moves it into the app; the original folder is deleted.".to_string(),
                    ));
                }
            }
            Found::Console => {
                let tone = if self.tool.is_some() {
                    Tone::Plain
                } else {
                    Tone::Bad
                };
                lines.push((
                    tone,
                    "This is the game as it comes off the console.".to_string(),
                ));
                lines.push((
                    tone,
                    "It is encrypted and has to be decrypted first.".to_string(),
                ));
                if self.working == Some(Work::Decrypting) {
                    lines.push((
                        Tone::Good,
                        "Decrypting: this can take a few minutes.".to_string(),
                    ));
                } else if let Some(tool) = &self.tool {
                    lines.push((
                        Tone::Plain,
                        format!("It will be decrypted with {}.", tool.display()),
                    ));
                } else {
                    lines.push((
                        Tone::Bad,
                        "Set MURAMASA_DECRYPT to a decrypting tool.".to_string(),
                    ));
                }
            }
            Found::Encrypted => lines.push((
                Tone::Bad,
                "The game is still encrypted: it has to be decrypted first.".to_string(),
            )),
            Found::Missing(files) => {
                lines.push((Tone::Bad, "This is not the game: it lacks".to_string()));
                // A long list would not fit the screen.
                lines.extend(files.iter().take(2).map(|f| (Tone::Bad, format!("  {f}"))));
                if files.len() > 2 {
                    lines.push((Tone::Bad, format!("  and {} more", files.len() - 2)));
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
    match inspect(Path::new(text.strip_suffix('\n').unwrap_or(&text))) {
        Found::Ready(game) => Some(game),
        _ => None,
    }
}

/// Keeps `folder` as the game, through a staging file of its own so that a failure leaves what was there and another
/// process keeping its folder at the same time cannot publish a half-written file.
pub fn remember(settings_file: &Path, folder: &Path) -> std::io::Result<()> {
    use std::io::Write;
    let file = kept(settings_file);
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
        .and_then(|()| std::fs::rename(&staging, &file));
    if written.is_err() {
        let _ = std::fs::remove_file(&staging);
    }
    written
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

    fn console(name: &str) -> PathBuf {
        let folder = dir(name);
        std::fs::create_dir_all(folder.join("app/PCSE00240/sce_pfs")).unwrap();
        folder
    }

    #[test]
    fn the_console_folder_is_decrypted_only_when_a_tool_is_set() {
        let folder = console("tool");
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        assert!(setup.to_decrypt().is_none());
        let lines = setup.about_the_folder();
        assert!(lines
            .iter()
            .any(|(t, l)| *t == Tone::Bad && l.contains("MURAMASA_DECRYPT")));
        setup.use_tool(Some(PathBuf::from("/x/tool")));
        assert_eq!(
            setup.to_decrypt(),
            Some((folder.as_path(), Path::new("/x/tool")))
        );
        let lines = setup.about_the_folder();
        assert!(!lines.iter().any(|(t, _)| *t == Tone::Bad));
        assert!(lines.iter().any(|(_, l)| l.contains("/x/tool")));
        setup.set_working(Some(Work::Decrypting));
        assert!(setup.to_decrypt().is_none(), "it does not run twice");
        assert!(setup
            .about_the_folder()
            .iter()
            .any(|(t, l)| *t == Tone::Good && l.contains("Decrypting")));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_tool_changes_nothing_for_a_folder_that_is_not_the_console_s() {
        let folder = dir("plain");
        crate::install::make_game(&folder);
        let mut setup = Setup::default();
        setup.use_tool(Some(PathBuf::from("/x/tool")));
        setup.offer(folder.clone());
        assert!(setup.to_decrypt().is_none());
        assert!(setup.game().is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_game_can_move_into_the_app_only_when_there_is_one_and_it_is_not_there() {
        let folder = dir("move");
        crate::install::make_game(&folder);
        let inside = dir("inside").join("game");
        let mut setup = Setup::default();
        setup.offer(folder.clone());
        assert!(setup.to_move().is_none(), "not running as an app");
        setup.use_bundle(Some(inside.clone()));
        assert_eq!(setup.to_move(), Some((folder.as_path(), inside.as_path())));
        assert!(setup
            .about_the_folder()
            .iter()
            .any(|(_, l)| l.contains("M moves it")));
        setup.set_working(Some(Work::Moving));
        assert!(setup.to_move().is_none(), "not twice");
        assert!(setup
            .about_the_folder()
            .iter()
            .any(|(t, l)| *t == Tone::Good && l.contains("Moving")));
        setup.set_working(None);
        setup.offer(inside.clone());
        assert!(setup.to_move().is_none(), "already in the app");
        let _ = std::fs::remove_dir_all(&folder);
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
        assert_eq!(bad, 1 + 2 + 1, "the heading, two files, and how many more");
        assert!(lines.last().unwrap().1.contains("and 6 more"));
        assert!(lines.len() <= 5, "the action bar sits below five lines");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_name_ending_in_a_newline_is_kept_whole() {
        let parent = dir("newline");
        let folder = parent.join("game\n");
        crate::install::make_game(&folder);
        let settings = parent.join("data").join("settings.txt");
        remember(&settings, &folder).unwrap();
        let game = remembered(&settings).expect("the folder is found again");
        assert_eq!(game.eboot, folder.join("patch0/eboot.bin.elf"));
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn keeping_the_folder_leaves_another_writers_staging_file_alone() {
        let parent = dir("staging");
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
    fn a_failure_is_said_until_the_next_offer() {
        let mut setup = Setup::default();
        assert!(setup.about_the_folder().is_empty());
        setup.fail("no room".to_string());
        assert_eq!(setup.failure(), Some("no room"));
        setup.offer(dir("after-failure"));
        assert_eq!(setup.failure(), None, "a new offer clears it");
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
