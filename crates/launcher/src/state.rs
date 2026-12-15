//! What the launcher knows and what its buttons do, apart from how it is drawn.
use gamedir::{addcont, inspect, remember, remember_addcont, remembered_folder, report, Found};
use std::path::{Path, PathBuf};

/// The pages of the window. The others (controls, display, audio, save folder) come with their own work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Game,
}

impl Tab {
    pub const ALL: [Tab; 1] = [Tab::Game];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Game => "Game",
        }
    }
}

/// What the check of a folder said.
#[derive(Debug, PartialEq, Eq)]
pub struct Check {
    pub ready: bool,
    pub says: String,
}

pub struct Launcher {
    pub tab: Tab,
    pub folder: Option<PathBuf>,
    pub check: Option<Check>,
    /// The add-on content the player will give the game: the folder chosen by hand, else the one found in the game's.
    pub addcont: Option<PathBuf>,
    /// What `MURAMASA_ADDCONT` names, which the player gives the game before any other folder.
    addcont_named: Option<PathBuf>,
    /// Something to tell the player of the launcher after an action, such as why the game could not start.
    pub notice: Option<String>,
    /// While the game runs the window is hidden and Play does nothing.
    pub playing: bool,
    /// Whether the game is the one inside the application: the player runs that one before any folder kept.
    bundle: Option<PathBuf>,
    settings_file: PathBuf,
}

impl Launcher {
    /// The launcher as it opens: the folder of the last run, checked again.
    /// `bundled` is the game inside the application, when there is one that can run: the player prefers it to any
    /// folder, so it is the game shown and no other can be chosen.
    pub fn open(settings_file: PathBuf, bundled: Option<PathBuf>) -> Launcher {
        let mut launcher = Launcher {
            tab: Tab::Game,
            folder: None,
            check: None,
            addcont: None,
            addcont_named: None,
            notice: None,
            playing: false,
            bundle: bundled.clone(),
            settings_file,
        };
        if let Some(folder) = bundled.or_else(|| remembered_folder(&launcher.settings_file)) {
            launcher.choose(folder);
        }
        launcher
    }

    /// Takes `folder` as the game and checks it.
    pub fn choose(&mut self, folder: PathBuf) {
        // The player runs the game inside the app whenever it can, so no other folder is taken while that holds.
        if let Some(bundle) = self.bundle.clone() {
            if folder != bundle && matches!(inspect(&bundle), Found::Ready(_)) {
                self.notice =
                    Some("The game is inside the app, and that is the one that runs".to_string());
                return;
            }
        }
        let (ready, says) = report(&folder);
        self.check = Some(Check { ready, says });
        self.folder = Some(folder);
        self.notice = None;
        self.refresh_addcont();
    }

    fn refresh_addcont(&mut self) {
        let game = match self.folder.as_deref().map(inspect) {
            Some(Found::Ready(game)) => Some(game),
            _ => None,
        };
        self.addcont = self
            .addcont_named
            .clone()
            .or_else(|| addcont(&self.settings_file, game.as_ref()));
    }

    /// The add-on folder the environment names, which the player prefers to any other.
    pub fn name_addcont(&mut self, folder: Option<PathBuf>) {
        self.addcont_named = folder;
        self.refresh_addcont();
    }

    /// Takes `folder` as the add-on content, which the player finds again in the file kept beside the settings.
    pub fn choose_addcont(&mut self, folder: PathBuf) {
        if !folder.join("OBOROMURAMASAPK1").is_dir() {
            self.notice =
                Some("That is not the add-on folder: OBOROMURAMASAPK1 is not in it".to_string());
            return;
        }
        match remember_addcont(&self.settings_file, &folder) {
            Ok(()) if self.addcont_named.is_some() => {
                self.notice = Some(
                    "MURAMASA_ADDCONT is set, so the game gets that folder instead".to_string(),
                );
            }
            Ok(()) => self.notice = None,
            Err(e) => self.notice = Some(format!("Could not keep the add-on folder: {e}")),
        }
        self.refresh_addcont();
    }

    /// Whether Play can start the game: the folder is there, checked, and it is the game.
    pub fn can_play(&self) -> bool {
        !self.playing && self.check.as_ref().is_some_and(|c| c.ready)
    }

    /// Keeps the folder for the player, which finds the game there. The folder to run, or why not.
    pub fn prepare_to_play(&mut self) -> Result<PathBuf, String> {
        // A game inside the app that works again is the one the player will run, whatever was chosen meanwhile.
        if let Some(bundle) = self.bundle.clone() {
            if matches!(inspect(&bundle), Found::Ready(_)) {
                self.choose(bundle);
            }
        }
        if !self.can_play() {
            return Err("There is no game to play yet".to_string());
        }
        let folder = self.folder.clone().expect("a ready game has a folder");
        // The folder may have changed since it was chosen: look again before keeping it.
        self.choose(folder.clone());
        if !self.can_play() {
            return Err(self
                .check
                .as_ref()
                .map_or_else(String::new, |c| c.says.clone()));
        }
        remember(&self.settings_file, &folder)
            .map_err(|e| format!("Could not keep the game folder: {e}"))?;
        Ok(folder)
    }

    pub fn settings_file(&self) -> &Path {
        &self.settings_file
    }
}

/// The settings file: the one named, or `settings.txt` in the data folder of `home`.
pub fn settings_file(
    named: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    named
        .map(PathBuf::from)
        .or_else(|| home.map(|h| gamedir::data_dir(Path::new(&h)).join("settings.txt")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn it_opens_on_the_game_folder_of_the_last_run() {
        let (data, game) = (scratch("data"), scratch("game"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        remember(&settings, &game).unwrap();
        let launcher = Launcher::open(settings, None);
        assert_eq!(launcher.folder.as_deref(), Some(game.as_path()));
        assert!(launcher.can_play());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn with_no_folder_there_is_nothing_to_play() {
        let data = scratch("empty");
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        assert!(launcher.folder.is_none() && !launcher.can_play());
        assert!(launcher.prepare_to_play().is_err());
        assert!(!data.join("game.txt").exists(), "nothing was kept");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_folder_that_is_not_the_game_says_what_is_missing_and_cannot_be_played() {
        let (data, folder) = (scratch("data2"), scratch("not-game"));
        let mut launcher = Launcher::open(data.join("settings.txt"), None);
        launcher.choose(folder.clone());
        let check = launcher.check.as_ref().unwrap();
        assert!(
            !check.ready && check.says.starts_with("missing:"),
            "{}",
            check.says
        );
        assert!(!launcher.can_play());
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn playing_keeps_the_folder_for_the_player_and_blocks_a_second_play() {
        let (data, game) = (scratch("data3"), scratch("game3"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.choose(game.clone());
        assert_eq!(launcher.prepare_to_play(), Ok(game.clone()));
        assert_eq!(remembered_folder(&settings), Some(game.clone()));
        launcher.playing = true;
        assert!(!launcher.can_play(), "the game is already running");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn the_settings_file_is_the_one_named_or_the_one_in_the_data_folder() {
        assert_eq!(
            settings_file(Some("/x/s.txt".into()), Some("/Users/me".into())),
            Some(PathBuf::from("/x/s.txt"))
        );
        assert_eq!(
            settings_file(None, Some("/Users/me".into())),
            Some(PathBuf::from("/Users/me/.muramasa-rust/settings.txt"))
        );
        assert_eq!(settings_file(None, None), None);
    }

    #[test]
    fn a_folder_that_stopped_being_the_game_is_not_kept_and_says_why() {
        let (data, game) = (scratch("data4"), scratch("game4"));
        gamedir::make_game(&game);
        let settings = data.join("settings.txt");
        let mut launcher = Launcher::open(settings.clone(), None);
        launcher.choose(game.clone());
        assert!(launcher.can_play());
        std::fs::remove_file(game.join("patch0/NinPriPatch.cpk")).unwrap();
        let why = launcher.prepare_to_play().unwrap_err();
        assert!(why.starts_with("missing:"), "{why}");
        assert!(!launcher.can_play(), "the screen no longer offers Play");
        assert!(!data.join("game.txt").exists(), "nothing was kept");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn add_ons_are_found_in_the_game_folder_and_a_folder_chosen_by_hand_wins() {
        let parent = scratch("addons");
        let game = parent.join("no add-on backup");
        gamedir::make_game(&game);
        let found = game.join("recomp/fs/addcont0");
        std::fs::create_dir_all(found.join("OBOROMURAMASAPK1")).unwrap();
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        assert_eq!(launcher.addcont, None);
        launcher.choose(game);
        assert_eq!(
            launcher.addcont,
            Some(found),
            "the name of the folder does not matter"
        );
        let chosen = parent.join("mine");
        std::fs::create_dir_all(chosen.join("OBOROMURAMASAPK1")).unwrap();
        launcher.choose_addcont(chosen.clone());
        assert_eq!(launcher.addcont, Some(chosen.clone()));
        assert_eq!(launcher.notice, None);
        // The player reads it from the file kept beside the settings.
        assert_eq!(
            gamedir::remembered_addcont(launcher.settings_file()),
            Some(chosen)
        );
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_folder_without_the_add_ons_is_refused_and_nothing_is_kept() {
        let parent = scratch("addons-no");
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        launcher.choose_addcont(parent.clone());
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("OBOROMURAMASAPK1"));
        assert_eq!(launcher.addcont, None);
        assert!(!parent.join("addcont.txt").exists());
        let _ = std::fs::remove_dir_all(&parent);
    }

    #[test]
    fn a_game_inside_the_app_is_the_one_shown_and_no_other_can_be_chosen() {
        let (data, inside, other) = (scratch("data5"), scratch("inside"), scratch("other"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        assert_eq!(launcher.folder.as_deref(), Some(inside.as_path()));
        launcher.choose(other.clone());
        assert_eq!(
            launcher.folder.as_deref(),
            Some(inside.as_path()),
            "the player would run the one inside"
        );
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("inside the app"));
        assert_eq!(launcher.prepare_to_play(), Ok(inside.clone()));
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn once_the_game_inside_the_app_cannot_run_another_folder_can_be_chosen() {
        let (data, inside, other) = (scratch("data6"), scratch("inside2"), scratch("other2"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        std::fs::remove_file(inside.join("patch0/NinPriPatch.cpk")).unwrap();
        launcher.choose(other.clone());
        assert_eq!(launcher.folder.as_deref(), Some(other.as_path()));
        assert!(launcher.can_play(), "the player will use this folder now");
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_game_inside_the_app_that_works_again_is_the_one_played() {
        let (data, inside, other) = (scratch("data7"), scratch("inside3"), scratch("other3"));
        gamedir::make_game(&inside);
        gamedir::make_game(&other);
        let mut launcher = Launcher::open(data.join("settings.txt"), Some(inside.clone()));
        let patch = inside.join("patch0/NinPriPatch.cpk");
        let kept = std::fs::read(&patch).unwrap();
        std::fs::remove_file(&patch).unwrap();
        launcher.choose(other.clone());
        assert_eq!(launcher.folder.as_deref(), Some(other.as_path()));
        std::fs::write(&patch, kept).unwrap();
        assert_eq!(
            launcher.prepare_to_play(),
            Ok(inside.clone()),
            "what the player runs"
        );
        assert_eq!(launcher.folder.as_deref(), Some(inside.as_path()));
        let _ = std::fs::remove_dir_all(&data);
        let _ = std::fs::remove_dir_all(&inside);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn the_add_on_folder_the_environment_names_is_the_one_shown() {
        let parent = scratch("addons-env");
        let (named, chosen) = (parent.join("named"), parent.join("chosen"));
        std::fs::create_dir_all(chosen.join("OBOROMURAMASAPK1")).unwrap();
        let mut launcher = Launcher::open(parent.join("settings.txt"), None);
        launcher.name_addcont(Some(named.clone()));
        assert_eq!(launcher.addcont, Some(named.clone()));
        launcher.choose_addcont(chosen.clone());
        assert_eq!(launcher.addcont, Some(named), "what the player will mount");
        assert!(launcher
            .notice
            .as_deref()
            .unwrap()
            .contains("MURAMASA_ADDCONT"));
        assert_eq!(
            gamedir::remembered_addcont(launcher.settings_file()),
            Some(chosen.clone()),
            "the choice is kept for when the variable is gone"
        );
        launcher.name_addcont(None);
        assert_eq!(launcher.addcont, Some(chosen));
        let _ = std::fs::remove_dir_all(&parent);
    }
}
