//! What the player remembers between runs, and what it is made of: shared by the player, which reads it, and the
//! launcher, which edits it.
use crate::bindings::Bindings;

pub mod bindings;

/// Button bits of the console's `SceCtrlData::buttons` (vita-headers `ctrl.h`, `SceCtrlButtons`). The kernel has the
/// same list; a test in the player keeps the two equal.
pub mod button {
    pub const SELECT: u32 = 0x1;
    pub const START: u32 = 0x8;
    pub const UP: u32 = 0x10;
    pub const RIGHT: u32 = 0x20;
    pub const DOWN: u32 = 0x40;
    pub const LEFT: u32 = 0x80;
    pub const L1: u32 = 0x400;
    pub const R1: u32 = 0x800;
    pub const TRIANGLE: u32 = 0x1000;
    pub const CIRCLE: u32 = 0x2000;
    pub const CROSS: u32 = 0x4000;
    pub const SQUARE: u32 = 0x8000;
    pub const STICK_UP: u32 = 0x1000_0000;
    pub const STICK_DOWN: u32 = 0x2000_0000;
    pub const STICK_LEFT: u32 = 0x4000_0000;
    pub const STICK_RIGHT: u32 = 0x8000_0000;
}

/// Which controller is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Controller {
    #[default]
    PlayStation,
    Xbox,
}

impl Controller {
    /// The drawing for a controller, by its maker (some systems name a Microsoft pad just "Controller") or else
    /// by the name the system gives it.
    pub fn of(name: &str, vendor: Option<u16>) -> Controller {
        let name = name.to_ascii_lowercase();
        let microsoft = vendor == Some(0x045e);
        let sony = vendor == Some(0x054c);
        if microsoft || (!sony && (name.contains("xbox") || name.contains("x-box"))) {
            Controller::Xbox
        } else {
            Controller::PlayStation
        }
    }
}

/// Volume goes from silence to this, the game's sound as it is.
pub const FULL_VOLUME: u32 = 10;
/// The resolution setting that follows the window's own pixels.
pub const MATCH_WINDOW: u32 = 0;
/// The most times the game's 960 x 544 the picture can be drawn at.
pub const MOST_RESOLUTION: u32 = 8;

/// The language of the game's text. The game itself is in English; Spanish is a translation the user installs
/// (`scripts/install-spanish.sh`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

/// The language a run uses: the one saved, unless it is Spanish and the translation is not there (removed, or never
/// installed), in which case the game runs in English and the menu must say so. What is saved is not changed, so the
/// choice comes back if the translation does.
pub fn language_in_use(saved: Language, translation_installed: bool) -> Language {
    match saved {
        Language::Spanish if translation_installed => Language::Spanish,
        _ => Language::English,
    }
}

/// What is remembered between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub volume: u32,
    pub fullscreen: bool,
    /// [`MATCH_WINDOW`], or how many times the game's 960 x 544 the picture is drawn at.
    pub resolution: u32,
    /// Whether the game's text is redrawn sharper.
    pub sharp_text: bool,
    /// Takes effect at the next start.
    pub language: Language,
    /// The keys and controller buttons of the console's.
    pub bindings: Bindings,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            volume: FULL_VOLUME,
            fullscreen: false,
            resolution: MATCH_WINDOW,
            sharp_text: true,
            language: Language::English,
            bindings: Bindings::default(),
        }
    }
}

impl Settings {
    /// The settings in a file's text, one `name=value` a line. A line that cannot be understood leaves its setting
    /// at the default, so a file from another version still loads.
    pub fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            match (name.trim(), value.trim()) {
                ("volume", v) => {
                    if let Ok(v) = v.parse::<u32>() {
                        settings.volume = v.min(FULL_VOLUME);
                    }
                }
                ("fullscreen", v) => {
                    if let Ok(v) = v.parse() {
                        settings.fullscreen = v;
                    }
                }
                ("resolution", v) => {
                    if let Ok(v) = v.parse::<u32>() {
                        settings.resolution = v.min(MOST_RESOLUTION);
                    }
                }
                ("sharp_text", v) => {
                    if let Ok(v) = v.parse() {
                        settings.sharp_text = v;
                    }
                }
                ("language", "en") => settings.language = Language::English,
                ("language", "es") => settings.language = Language::Spanish,
                // The mapping's own lines, and nothing else it knows.
                (name, value) => settings.bindings.read(name, value),
            }
        }
        settings.bindings.check_keys();
        settings
    }

    /// Takes into the saved settings what the user changed from `before` to `after`, and nothing else: what the
    /// environment forced for one session is not saved as the user's choice.
    pub fn take_changes(&mut self, before: Settings, after: Settings) {
        // Taken apart field by field, so that a new setting cannot be left out.
        let Settings {
            volume,
            fullscreen,
            resolution,
            sharp_text,
            language,
            bindings,
        } = after;
        if volume != before.volume {
            self.volume = volume;
        }
        if fullscreen != before.fullscreen {
            self.fullscreen = fullscreen;
        }
        if resolution != before.resolution {
            self.resolution = resolution;
        }
        if sharp_text != before.sharp_text {
            self.sharp_text = sharp_text;
        }
        if language != before.language {
            self.language = language;
        }
        if bindings != before.bindings {
            self.bindings = bindings;
        }
    }

    /// One step louder (`up`) or quieter. False when it was already at its end.
    pub fn step_volume(&mut self, up: bool) -> bool {
        let next = if up {
            (self.volume + 1).min(FULL_VOLUME)
        } else {
            self.volume.saturating_sub(1)
        };
        std::mem::replace(&mut self.volume, next) != next
    }

    /// One step larger (`up`) or smaller, from the window's own size. False when it was already at its end.
    pub fn step_resolution(&mut self, up: bool) -> bool {
        let next = if up {
            (self.resolution + 1).min(MOST_RESOLUTION)
        } else {
            self.resolution.saturating_sub(1)
        };
        std::mem::replace(&mut self.resolution, next) != next
    }

    /// The other language. False when it is Spanish that is asked for and the translation is not installed.
    pub fn switch_language(&mut self, spanish_installed: bool) -> bool {
        self.language = match self.language {
            Language::English if spanish_installed => Language::Spanish,
            Language::English => return false,
            Language::Spanish => Language::English,
        };
        true
    }

    pub fn to_text(self) -> String {
        let language = match self.language {
            Language::English => "en",
            Language::Spanish => "es",
        };
        format!(
            "volume={}\nfullscreen={}\nresolution={}\nsharp_text={}\nlanguage={language}\n{}",
            self.volume,
            self.fullscreen,
            self.resolution,
            self.sharp_text,
            self.bindings.to_text()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_and_resolution_step_within_their_ranges_and_say_whether_they_moved() {
        let mut s = Settings::default();
        assert!(!s.step_volume(true), "already at full volume");
        assert!(s.step_volume(false));
        assert_eq!(s.volume, FULL_VOLUME - 1);
        s.volume = 0;
        assert!(!s.step_volume(false), "silence is the floor");
        assert_eq!(s.volume, 0);
        assert!(!s.step_resolution(false), "the window's own is the floor");
        assert!(s.step_resolution(true));
        assert_eq!(s.resolution, 1);
        s.resolution = MOST_RESOLUTION;
        assert!(!s.step_resolution(true), "the most is the ceiling");
        assert_eq!(s.resolution, MOST_RESOLUTION);
    }

    #[test]
    fn the_language_switches_to_spanish_only_with_the_translation_there() {
        let mut s = Settings::default();
        assert!(
            !s.switch_language(false),
            "no translation: nothing to switch to"
        );
        assert_eq!(s.language, Language::English);
        assert!(s.switch_language(true));
        assert_eq!(s.language, Language::Spanish);
        // Back to English is always possible, even if the translation was removed meanwhile.
        assert!(s.switch_language(false));
        assert_eq!(s.language, Language::English);
    }

    #[test]
    fn spanish_is_used_only_while_the_translation_is_there() {
        assert_eq!(language_in_use(Language::Spanish, true), Language::Spanish);
        assert_eq!(language_in_use(Language::Spanish, false), Language::English);
        assert_eq!(language_in_use(Language::English, true), Language::English);
        assert_eq!(language_in_use(Language::English, false), Language::English);
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let saved = Settings {
            volume: 3,
            fullscreen: true,
            resolution: 4,
            sharp_text: false,
            language: Language::Spanish,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&saved.to_text()), saved);
    }

    #[test]
    fn a_line_that_is_not_understood_leaves_the_default() {
        assert_eq!(
            Settings::parse("volume=loud\nfullscreen=true\nlanguage=xx\nrubbish"),
            Settings {
                fullscreen: true,
                ..Settings::default()
            }
        );
        assert_eq!(Settings::parse("volume=99").volume, FULL_VOLUME);
        assert_eq!(Settings::parse("resolution=99").resolution, MOST_RESOLUTION);
        assert_eq!(Settings::parse(""), Settings::default());
    }

    #[test]
    fn only_what_the_user_changes_is_saved() {
        let mut saved = Settings::default();
        // The environment starts this session in full screen and with the game's own text.
        let session = Settings {
            fullscreen: true,
            sharp_text: false,
            ..saved
        };
        let quieter = Settings {
            volume: 3,
            ..session
        };
        saved.take_changes(session, quieter);
        assert_eq!(
            saved,
            Settings {
                volume: 3,
                ..Settings::default()
            }
        );
        // Changed by hand, it is the user's choice.
        let windowed = Settings {
            fullscreen: false,
            resolution: 2,
            ..quieter
        };
        saved.take_changes(quieter, windowed);
        assert_eq!((saved.fullscreen, saved.resolution), (false, 2));
        let sharp = Settings {
            sharp_text: true,
            ..windowed
        };
        saved.take_changes(windowed, sharp);
        assert!(saved.sharp_text);
    }
}
