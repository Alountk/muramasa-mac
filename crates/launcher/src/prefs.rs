//! The settings the Display, Audio and Controls pages edit: the file the player reads, changed in place and saved at
//! once, so what the window shows is what the game will use.
use settings::Settings;
use std::path::PathBuf;

/// What a row of the Display and Audio pages sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Volume,
    Fullscreen,
    Resolution,
    SharpText,
    /// Whether the game's own pictures are saved while it is played, to make a pack from.
    DumpTextures,
    Language,
    /// The screen the game opens on.
    Monitor,
    /// The sound output the game plays through.
    AudioDevice,
    /// The texture pack the game is drawn with.
    TexturePack,
    /// Whether the launcher looks for a newer version when it opens.
    CheckUpdates,
}

/// What a setting's choices are, where they depend on the machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct Env<'a> {
    /// Whether the Spanish translation is installed.
    pub spanish: bool,
    /// The names of the screens connected.
    pub monitors: &'a [String],
    /// The names of the sound outputs there are.
    pub outputs: &'a [String],
    /// The names of the texture packs there are.
    pub packs: &'a [String],
}

pub struct Prefs {
    file: PathBuf,
    pub settings: Settings,
    /// Why the last change could not be saved, when it could not.
    pub failed: Option<String>,
}

impl Prefs {
    /// The settings of `file`; the defaults when there is none or it cannot be read, as the player does.
    pub fn load(file: PathBuf) -> Prefs {
        let settings = read(&file);
        Prefs {
            file,
            settings,
            failed: None,
        }
    }

    /// Reads the file again: the player saves there while the game runs.
    pub fn reload(&mut self) {
        self.settings = read(&self.file);
    }

    /// Changes `what` one step (`up`: louder, larger, the other language; the switches just flip) and saves.
    /// `env` says what can be chosen on this machine. False when nothing changed.
    pub fn adjust(&mut self, what: Setting, up: bool, env: &Env) -> bool {
        let s = &mut self.settings;
        let changed = match what {
            Setting::Volume => s.step_volume(up),
            Setting::Resolution => s.step_resolution(up),
            Setting::Language => s.switch_language(env.spanish),
            Setting::Monitor => {
                let next = settings::step_choice(&s.monitor, env.monitors, up);
                std::mem::replace(&mut s.monitor, next.clone()) != next
            }
            Setting::AudioDevice => {
                let next = settings::step_choice(&s.audio_device, env.outputs, up);
                std::mem::replace(&mut s.audio_device, next.clone()) != next
            }
            Setting::TexturePack => {
                let next = settings::step_choice(&s.texture_pack, env.packs, up);
                std::mem::replace(&mut s.texture_pack, next.clone()) != next
            }
            Setting::Fullscreen => {
                s.fullscreen = !s.fullscreen;
                true
            }
            Setting::SharpText => {
                s.sharp_text = !s.sharp_text;
                true
            }
            Setting::DumpTextures => {
                s.dump_textures = !s.dump_textures;
                true
            }
            Setting::CheckUpdates => {
                s.check_updates = !s.check_updates;
                true
            }
        };
        if changed {
            self.save();
        }
        changed
    }

    /// Gives the action `action` (an index of `ACTIONS`) the key `key` and saves. False for a key that cannot be mapped.
    pub fn bind_key(&mut self, action: usize, key: winit::keyboard::KeyCode) -> bool {
        let bound = self.settings.bindings.bind_key(action, key);
        if bound {
            self.save();
        }
        bound
    }

    /// Makes `pad` the controller's button for the action `action` and saves. False for a button that cannot be
    /// mapped, or that is another action's only one.
    pub fn bind_pad(&mut self, action: usize, pad: gilrs::Button) -> bool {
        let bound = self.settings.bindings.bind_pad(action, pad);
        if bound {
            self.save();
        }
        bound
    }

    /// Chooses the texture pack by name (none: the game's own pictures) and saves.
    pub fn set_texture_pack(&mut self, name: Option<String>) {
        if self.settings.texture_pack != name {
            self.settings.texture_pack = name;
            self.save();
        }
    }

    /// Puts the keys and buttons back to what they were at the start, and saves.
    pub fn restore_controls(&mut self) {
        self.settings.bindings = settings::bindings::Bindings::default();
        self.save();
    }

    /// Writes the settings, through a file beside it that replaces it whole, so the player never reads half of them.
    fn save(&mut self) {
        let written = (|| {
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let part = self.file.with_extension("txt.part");
            std::fs::write(&part, self.settings.to_text())?;
            std::fs::rename(&part, &self.file)
        })();
        self.failed = written
            .err()
            .map(|e| format!("Could not save {}: {e}", self.file.display()));
    }
}

fn read(file: &std::path::Path) -> Settings {
    std::fs::read_to_string(file).map_or_else(|_| Settings::default(), |t| Settings::parse(&t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::{FULL_VOLUME, MOST_RESOLUTION};

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-prefs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn saved(file: &std::path::Path) -> Settings {
        Settings::parse(&std::fs::read_to_string(file).unwrap())
    }

    #[test]
    fn with_no_file_the_defaults_are_shown_and_nothing_is_written() {
        let dir = scratch("none");
        let file = dir.join("settings.txt");
        let prefs = Prefs::load(file.clone());
        assert_eq!(prefs.settings, Settings::default());
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_is_saved_at_once_and_the_rest_stays() {
        let dir = scratch("save");
        let file = dir.join("data").join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        assert!(prefs.adjust(Setting::Volume, false, &Env::default()));
        assert!(prefs.adjust(Setting::Fullscreen, true, &Env::default()));
        assert!(prefs.adjust(Setting::Resolution, true, &Env::default()));
        assert!(prefs.adjust(Setting::SharpText, true, &Env::default()));
        let on_disk = saved(&file);
        assert_eq!(on_disk, prefs.settings);
        assert_eq!(on_disk.volume, FULL_VOLUME - 1);
        assert!(on_disk.fullscreen);
        assert_eq!(on_disk.resolution, 1);
        assert!(!on_disk.sharp_text);
        assert_eq!(on_disk.bindings, Settings::default().bindings);
        assert_eq!(prefs.failed, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_setting_at_its_end_changes_nothing_and_writes_nothing() {
        let dir = scratch("end");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        assert!(
            !prefs.adjust(Setting::Volume, true, &Env::default()),
            "already full"
        );
        assert!(
            !prefs.adjust(Setting::Resolution, false, &Env::default()),
            "already the window's own"
        );
        assert!(
            !prefs.adjust(Setting::Language, true, &Env::default()),
            "no translation to switch to"
        );
        assert!(!file.exists());
        prefs.settings.resolution = MOST_RESOLUTION;
        assert!(!prefs.adjust(Setting::Resolution, true, &Env::default()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spanish_can_be_chosen_only_while_the_translation_is_installed() {
        let dir = scratch("language");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        assert!(prefs.adjust(
            Setting::Language,
            true,
            &Env {
                spanish: true,
                ..Env::default()
            }
        ));
        assert_eq!(saved(&file).language, settings::Language::Spanish);
        assert!(
            prefs.adjust(Setting::Language, true, &Env::default()),
            "back to English needs no translation"
        );
        assert_eq!(saved(&file).language, settings::Language::English);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_player_saved_meanwhile_is_read_again() {
        let dir = scratch("reload");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        let ingame = Settings {
            volume: 2,
            ..Settings::default()
        };
        std::fs::write(&file, ingame.to_text()).unwrap();
        prefs.reload();
        assert_eq!(prefs.settings.volume, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_that_cannot_be_saved_says_why_and_is_still_shown() {
        let dir = scratch("failed");
        // The settings file is a folder: it cannot be written.
        let file = dir.join("settings.txt");
        std::fs::create_dir_all(&file).unwrap();
        let mut prefs = Prefs::load(file);
        assert!(prefs.adjust(Setting::Volume, false, &Env::default()));
        assert_eq!(prefs.settings.volume, FULL_VOLUME - 1);
        assert!(prefs
            .failed
            .as_deref()
            .is_some_and(|why| why.contains("settings.txt")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_key_given_to_an_action_is_saved_and_the_one_that_had_it_takes_the_old_key() {
        use settings::bindings::ACTIONS;
        use settings::button;
        use winit::keyboard::KeyCode;
        let dir = scratch("bind");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        let action = |name: &str| ACTIONS.iter().position(|(_, n, _)| *n == name).unwrap();
        assert!(prefs.bind_key(action("cross"), KeyCode::Space));
        let on_disk = saved(&file).bindings;
        assert_eq!(on_disk.key(KeyCode::Space), button::CROSS);
        assert_eq!(on_disk.key(KeyCode::KeyX), 0);
        // Z was circle's: giving it to cross hands circle the space bar.
        assert!(prefs.bind_key(action("cross"), KeyCode::KeyZ));
        assert_eq!(saved(&file).bindings.key(KeyCode::Space), button::CIRCLE);
        // A key that is the player's own (Escape) cannot be mapped, and nothing is written for it.
        let before = std::fs::read_to_string(&file).unwrap();
        assert!(!prefs.bind_key(action("cross"), KeyCode::Escape));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restoring_the_controls_leaves_the_other_settings() {
        use winit::keyboard::KeyCode;
        let dir = scratch("restore");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        assert!(prefs.adjust(Setting::Volume, false, &Env::default()));
        assert!(prefs.bind_key(0, KeyCode::Space));
        prefs.restore_controls();
        let on_disk = saved(&file);
        assert_eq!(on_disk.bindings, Settings::default().bindings);
        assert_eq!(on_disk.volume, FULL_VOLUME - 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_controller_button_given_to_an_action_is_saved_and_one_that_cannot_be_is_not() {
        use settings::bindings::ACTIONS;
        use settings::button;
        let dir = scratch("bind-pad");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        let action = |name: &str| ACTIONS.iter().position(|(_, n, _)| *n == name).unwrap();
        assert!(prefs.bind_pad(action("square"), gilrs::Button::South));
        let on_disk = saved(&file).bindings;
        assert_eq!(on_disk.pad(gilrs::Button::South), button::SQUARE);
        // What South pressed goes to the button square had.
        assert_eq!(on_disk.pad(gilrs::Button::West), button::CROSS);
        let before = std::fs::read_to_string(&file).unwrap();
        assert!(!prefs.bind_pad(action("square"), gilrs::Button::Mode));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_screen_and_the_output_step_through_what_there_is_and_are_saved() {
        let dir = scratch("devices");
        let file = dir.join("settings.txt");
        let mut prefs = Prefs::load(file.clone());
        let monitors = vec!["Built-in".to_string(), "DELL".to_string()];
        let outputs = vec!["Speakers".to_string()];
        let env = Env {
            spanish: false,
            monitors: &monitors,
            outputs: &outputs,
            ..Env::default()
        };
        assert!(prefs.adjust(Setting::Monitor, true, &env));
        assert_eq!(saved(&file).monitor.as_deref(), Some("Built-in"));
        assert!(prefs.adjust(Setting::Monitor, true, &env));
        assert_eq!(saved(&file).monitor.as_deref(), Some("DELL"));
        // Round to the system's own, which is no line at all in the file.
        assert!(prefs.adjust(Setting::Monitor, true, &env));
        assert_eq!(saved(&file).monitor, None);
        assert!(prefs.adjust(Setting::AudioDevice, false, &env));
        assert_eq!(saved(&file).audio_device.as_deref(), Some("Speakers"));
        // With nothing to choose from, nothing changes and nothing is written.
        let before = std::fs::read_to_string(&file).unwrap();
        let mut bare = Prefs::load(dir.join("other.txt"));
        assert!(!bare.adjust(Setting::Monitor, true, &Env::default()));
        assert!(!dir.join("other.txt").exists());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_texture_pack_steps_through_the_packs_and_back_to_the_original() {
        let dir = scratch("pack-step");
        let mut prefs = Prefs::load(dir.join("settings.txt"));
        let packs = ["a".to_string(), "b".to_string()];
        let env = Env {
            packs: &packs,
            ..Env::default()
        };
        assert!(prefs.adjust(Setting::TexturePack, true, &env));
        assert_eq!(prefs.settings.texture_pack.as_deref(), Some("a"));
        assert!(prefs.adjust(Setting::TexturePack, true, &env));
        assert!(prefs.adjust(Setting::TexturePack, true, &env));
        assert_eq!(prefs.settings.texture_pack, None, "round to the original");
        assert!(
            !prefs.adjust(Setting::TexturePack, true, &Env::default()),
            "no packs: nothing to choose"
        );
        prefs.set_texture_pack(Some("b".to_string()));
        assert!(std::fs::read_to_string(dir.join("settings.txt"))
            .unwrap()
            .contains("texture_pack=b"));
    }
}
