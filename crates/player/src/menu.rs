//! The settings menu (pre-beta): what it holds and what each key does. `overlay.rs` decides how it looks.
use crate::bindings::{Bindings, ACTIONS};
use crate::drawing::Controller;
use gilrs::Button;
use winit::keyboard::KeyCode;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Volume,
    Fullscreen,
    Resolution,
    SharpText,
    Language,
    /// Opens the controls screen.
    Controls,
    Resume,
    Quit,
}

pub const ROWS: [Row; 8] = [
    Row::Volume,
    Row::Fullscreen,
    Row::Resolution,
    Row::SharpText,
    Row::Language,
    Row::Controls,
    Row::Resume,
    Row::Quit,
];

/// The rows of the controls screen: one for each action, then these two.
pub const RESTORE_ROW: usize = ACTIONS.len();
pub const BACK_ROW: usize = ACTIONS.len() + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

/// What a key press asks of the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed.
    None,
    /// Another row is selected.
    Moved,
    /// A setting changed: apply and save it.
    Changed,
    /// Back to the game.
    Close,
    Quit,
    /// Start the game again, for a change that only takes effect then.
    Restart,
}

/// The open menu: which row is selected, and what the player knows about the translations.
#[derive(Clone, Copy, Debug, Default)]
pub struct Menu {
    selected: usize,
    /// Whether the Spanish translation is there to choose.
    pub spanish_installed: bool,
    /// The language the game is running in.
    pub running: Language,
    /// The language chosen when the menu was opened, so that only a change just made is asked about.
    found: Language,
    /// The question asked on the way out, and whether "restart" is the answer marked.
    restart: Option<bool>,
    /// A restart was asked for and the settings could not be saved.
    unsaved: bool,
    /// The row selected on the controls screen, while that is shown.
    mapping: Option<usize>,
    /// The selected action is waiting for the key or button it is to have.
    waiting: bool,
    /// The controller the controls screen draws.
    pub controller: Controller,
}

impl Menu {
    pub fn new(spanish_installed: bool, running: Language) -> Menu {
        Menu {
            spanish_installed,
            running,
            ..Menu::default()
        }
    }

    /// This menu as it opens over the settings as they are now.
    pub fn opening(self, settings: Settings) -> Menu {
        Menu {
            found: settings.language,
            restart: None,
            unsaved: false,
            mapping: None,
            waiting: false,
            ..self
        }
    }

    /// While the menu asks whether to restart: whether restarting is the answer marked.
    pub fn asking_to_restart(&self) -> Option<bool> {
        self.restart
    }

    /// The settings could not be saved (so a restart that was asked for does not happen).
    pub fn not_saved(&mut self) {
        self.unsaved = true;
    }

    /// A later save worked.
    pub fn saved(&mut self) {
        self.unsaved = false;
    }

    /// Gives up the wait for a key or a button, changing nothing.
    pub fn stop_waiting(&mut self) -> Outcome {
        self.waiting = false;
        Outcome::Moved
    }

    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// While the controls screen is shown: the row selected there.
    pub fn mapping(&self) -> Option<usize> {
        self.mapping
    }

    /// Whether the next key or controller button is for the selected action, not for the menu.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// A key pressed while an action waits for one. Escape and F1 stop the wait.
    pub fn capture_key(&mut self, key: KeyCode, settings: &mut Settings) -> Outcome {
        let cancel = matches!(key, KeyCode::Escape | KeyCode::F1);
        self.capture(cancel, |action| settings.bindings.bind_key(action, key))
    }

    /// A controller button pressed while an action waits for one. The PlayStation or Xbox button stops the wait.
    pub fn capture_pad(&mut self, pad: Button, settings: &mut Settings) -> Outcome {
        let cancel = pad == Button::Mode;
        self.capture(cancel, |action| settings.bindings.bind_pad(action, pad))
    }

    fn capture(&mut self, cancel: bool, bind: impl FnOnce(usize) -> bool) -> Outcome {
        let Some(action) = self.mapping.filter(|_| self.waiting) else {
            return Outcome::None;
        };
        if cancel {
            self.waiting = false;
            Outcome::Moved
        } else if bind(action) {
            self.waiting = false;
            Outcome::Changed
        } else {
            Outcome::None
        }
    }

    fn press_mapping(&mut self, row: usize, press: Press, settings: &mut Settings) -> Outcome {
        let rows = BACK_ROW + 1;
        match press {
            Press::Up => self.mapping = Some((row + rows - 1) % rows),
            Press::Down => self.mapping = Some((row + 1) % rows),
            Press::Back => self.mapping = None,
            Press::Confirm if row == BACK_ROW => self.mapping = None,
            Press::Confirm if row == RESTORE_ROW => {
                settings.bindings = Bindings::default();
                return Outcome::Changed;
            }
            Press::Confirm => self.waiting = true,
            Press::Left | Press::Right => return Outcome::None,
        }
        Outcome::Moved
    }

    pub fn selected(&self) -> Row {
        ROWS[self.selected]
    }

    pub fn press(&mut self, press: Press, settings: &mut Settings) -> Outcome {
        if let Some(restart) = self.restart {
            return match press {
                Press::Confirm if restart => Outcome::Restart,
                Press::Confirm | Press::Back => Outcome::Close,
                Press::Up | Press::Down | Press::Left | Press::Right => {
                    self.restart = Some(!restart);
                    Outcome::Moved
                }
            };
        }
        if let Some(row) = self.mapping {
            return self.press_mapping(row, press, settings);
        }
        match (press, self.selected()) {
            (Press::Back, _) | (Press::Confirm, Row::Resume) => self.leave(settings),
            (Press::Confirm, Row::Controls) => {
                self.mapping = Some(0);
                Outcome::Moved
            }
            (Press::Confirm, Row::Quit) => Outcome::Quit,
            (Press::Up, _) => self.step(ROWS.len() - 1),
            (Press::Down, _) => self.step(1),
            (Press::Left, Row::Volume) => {
                let lower = settings.volume.saturating_sub(1);
                set(&mut settings.volume, lower)
            }
            (Press::Right, Row::Volume) => {
                let higher = (settings.volume + 1).min(FULL_VOLUME);
                set(&mut settings.volume, higher)
            }
            (Press::Left, Row::Resolution) => {
                let lower = settings.resolution.saturating_sub(1);
                set(&mut settings.resolution, lower)
            }
            (Press::Right, Row::Resolution) => {
                let higher = (settings.resolution + 1).min(MOST_RESOLUTION);
                set(&mut settings.resolution, higher)
            }
            (Press::Left | Press::Right | Press::Confirm, Row::SharpText) => {
                settings.sharp_text = !settings.sharp_text;
                Outcome::Changed
            }
            (Press::Left | Press::Right | Press::Confirm, Row::Fullscreen) => {
                settings.fullscreen = !settings.fullscreen;
                Outcome::Changed
            }
            (Press::Left | Press::Right | Press::Confirm, Row::Language) => {
                self.switch_language(settings)
            }
            _ => Outcome::None,
        }
    }

    /// Back to the game, unless the language was just changed: that takes a restart, which is offered first. It is
    /// not the answer marked, because restarting loses what was not saved in the game.
    fn leave(&mut self, settings: &Settings) -> Outcome {
        if settings.language == self.found || settings.language == self.running {
            return Outcome::Close;
        }
        self.restart = Some(false);
        Outcome::Moved
    }

    fn switch_language(&self, settings: &mut Settings) -> Outcome {
        settings.language = match settings.language {
            Language::English if self.spanish_installed => Language::Spanish,
            Language::English => return Outcome::None,
            Language::Spanish => Language::English,
        };
        Outcome::Changed
    }

    fn step(&mut self, by: usize) -> Outcome {
        self.selected = (self.selected + by) % ROWS.len();
        Outcome::Moved
    }
}

fn set(setting: &mut u32, value: u32) -> Outcome {
    if *setting == value {
        return Outcome::None;
    }
    *setting = value;
    Outcome::Changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::button;

    #[test]
    fn left_and_right_walk_the_resolutions_from_the_window_s_own() {
        let mut menu = on(Row::Resolution);
        let mut s = Settings::default();
        assert_eq!(s.resolution, MATCH_WINDOW);
        assert_eq!(menu.press(Press::Left, &mut s), Outcome::None);
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::Changed);
        assert_eq!(s.resolution, 1);
        s.resolution = MOST_RESOLUTION;
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::None);
        assert_eq!(menu.press(Press::Left, &mut s), Outcome::Changed);
        assert_eq!(s.resolution, MOST_RESOLUTION - 1);
    }

    #[test]
    fn enhanced_text_switches_with_left_right_or_confirm() {
        let mut menu = on(Row::SharpText);
        let mut s = Settings::default();
        assert!(s.sharp_text);
        for press in [Press::Left, Press::Right, Press::Confirm] {
            let before = s.sharp_text;
            assert_eq!(menu.press(press, &mut s), Outcome::Changed);
            assert_eq!(s.sharp_text, !before);
        }
    }

    fn on(row: Row) -> Menu {
        Menu {
            selected: ROWS.iter().position(|r| *r == row).unwrap(),
            ..Menu::default()
        }
    }

    #[test]
    fn a_change_made_while_the_translation_is_missing_keeps_the_saved_spanish() {
        let mut saved = Settings {
            language: Language::Spanish,
            ..Settings::default()
        };
        // This session runs in English because the translation is gone.
        let applied = Settings::default();
        let mut after = applied;
        after.volume = 3;
        saved.take_changes(applied, after);
        assert_eq!(saved.volume, 3);
        assert_eq!(
            saved.language,
            Language::Spanish,
            "the choice comes back with the translation"
        );
    }

    #[test]
    fn spanish_is_used_only_while_the_translation_is_there() {
        assert_eq!(language_in_use(Language::Spanish, true), Language::Spanish);
        assert_eq!(language_in_use(Language::Spanish, false), Language::English);
        assert_eq!(language_in_use(Language::English, true), Language::English);
        assert_eq!(language_in_use(Language::English, false), Language::English);
    }

    #[test]
    fn the_language_switches_only_when_the_translation_is_installed() {
        let mut s = Settings::default();
        assert_eq!(s.language, Language::English);
        let mut menu = on(Row::Language);
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::None);
        assert_eq!(s.language, Language::English);
        menu.spanish_installed = true;
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::Changed);
        assert_eq!(s.language, Language::Spanish);
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Changed);
        assert_eq!(s.language, Language::English);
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

    /// A menu just opened, with the translation installed and the game in English; then the language is switched.
    fn after_switching_the_language() -> (Menu, Settings) {
        let mut s = Settings::default();
        let mut menu = Menu::new(true, Language::English).opening(s);
        while menu.selected() != Row::Language {
            menu.press(Press::Down, &mut s);
        }
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::Changed);
        (menu, s)
    }

    #[test]
    fn leaving_after_switching_the_language_asks_to_restart() {
        let (mut menu, mut s) = after_switching_the_language();
        assert_eq!(menu.asking_to_restart(), None);
        assert_eq!(menu.press(Press::Back, &mut s), Outcome::Moved);
        // Offered, not chosen: restarting loses what was not saved in the game.
        assert_eq!(menu.asking_to_restart(), Some(false));
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Close);
    }

    #[test]
    fn accepting_restarts_and_going_back_does_not() {
        let (mut menu, mut s) = after_switching_the_language();
        menu.press(Press::Back, &mut s);
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::Moved);
        assert_eq!(menu.asking_to_restart(), Some(true));
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Restart);
        assert_eq!(menu.press(Press::Back, &mut s), Outcome::Close);
        assert_eq!(s.language, Language::Spanish, "the choice is kept");
    }

    #[test]
    fn nothing_is_asked_when_a_restart_would_change_nothing() {
        // Switched and switched back.
        let (mut menu, mut s) = after_switching_the_language();
        menu.press(Press::Left, &mut s);
        assert_eq!(menu.press(Press::Back, &mut s), Outcome::Close);
        // Left for later, and the menu opened again for something else.
        let (_, s) = after_switching_the_language();
        let mut again = Menu::new(true, Language::English).opening(s);
        assert_eq!(again.press(Press::Back, &mut s.clone()), Outcome::Close);
    }

    /// The menu on its controls screen, with the row of the action `name` selected.
    fn mapping(name: &str) -> (Menu, Settings) {
        let mut s = Settings::default();
        let mut menu = on(Row::Controls);
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Moved);
        let row = ACTIONS.iter().position(|(_, n, _)| *n == name).unwrap();
        for _ in 0..row {
            menu.press(Press::Down, &mut s);
        }
        (menu, s)
    }

    #[test]
    fn an_action_chosen_takes_the_next_key_pressed() {
        let (mut menu, mut s) = mapping("circle");
        assert!(!menu.waiting());
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Moved);
        assert!(menu.waiting());
        assert_eq!(menu.capture_key(KeyCode::Space, &mut s), Outcome::Changed);
        assert!(!menu.waiting());
        assert_eq!(s.bindings.key(KeyCode::Space), button::CIRCLE);
    }

    #[test]
    fn an_action_chosen_takes_the_next_controller_button_pressed() {
        let (mut menu, mut s) = mapping("triangle");
        menu.press(Press::Confirm, &mut s);
        assert_eq!(
            menu.capture_pad(Button::RightThumb, &mut s),
            Outcome::Changed
        );
        assert_eq!(s.bindings.pad(Button::RightThumb), button::TRIANGLE);
        assert!(!menu.waiting());
    }

    #[test]
    fn escape_or_the_home_button_stop_waiting_and_change_nothing() {
        let (mut menu, mut s) = mapping("cross");
        menu.press(Press::Confirm, &mut s);
        assert_eq!(menu.capture_key(KeyCode::Escape, &mut s), Outcome::Moved);
        assert!(!menu.waiting());
        menu.press(Press::Confirm, &mut s);
        assert_eq!(menu.capture_pad(Button::Mode, &mut s), Outcome::Moved);
        assert!(!menu.waiting());
        assert_eq!(s, Settings::default());
        // A key that cannot be mapped is waited past.
        menu.press(Press::Confirm, &mut s);
        assert_eq!(menu.capture_key(KeyCode::F5, &mut s), Outcome::None);
        assert!(menu.waiting());
    }

    #[test]
    fn the_controls_screen_restores_the_defaults_and_goes_back() {
        let (mut menu, mut s) = mapping("cross");
        s.bindings.bind_key(0, KeyCode::Space);
        // Up from the first row is the last, "Back", and above it "Restore defaults".
        menu.press(Press::Up, &mut s);
        menu.press(Press::Up, &mut s);
        assert_eq!(menu.mapping(), Some(RESTORE_ROW));
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Changed);
        assert_eq!(s, Settings::default());
        menu.press(Press::Down, &mut s);
        assert_eq!(menu.press(Press::Confirm, &mut s), Outcome::Moved);
        assert_eq!(menu.mapping(), None);
        assert_eq!(menu.selected(), Row::Controls);
        assert_eq!(menu.press(Press::Back, &mut s), Outcome::Close);
    }

    #[test]
    fn the_mapping_is_saved_with_the_other_settings() {
        let mut saved = Settings::default();
        let mut s = saved;
        s.bindings.bind_key(0, KeyCode::Space);
        s.bindings.bind_pad(1, Button::LeftThumb);
        saved.take_changes(Settings::default(), s);
        assert_eq!(Settings::parse(&saved.to_text()), s);
    }

    #[test]
    fn up_and_down_walk_the_rows_and_wrap() {
        let mut menu = Menu::default();
        let mut s = Settings::default();
        assert_eq!(menu.selected(), Row::Volume);
        assert_eq!(menu.press(Press::Down, &mut s), Outcome::Moved);
        assert_eq!(menu.selected(), Row::Fullscreen);
        menu.press(Press::Up, &mut s);
        menu.press(Press::Up, &mut s);
        assert_eq!(menu.selected(), Row::Quit);
        menu.press(Press::Down, &mut s);
        assert_eq!(menu.selected(), Row::Volume);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn left_and_right_change_the_volume_within_its_range() {
        let mut menu = on(Row::Volume);
        let mut s = Settings::default();
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::None);
        assert_eq!(menu.press(Press::Left, &mut s), Outcome::Changed);
        assert_eq!(s.volume, FULL_VOLUME - 1);
        s.volume = 0;
        assert_eq!(menu.press(Press::Left, &mut s), Outcome::None);
        assert_eq!(menu.press(Press::Right, &mut s), Outcome::Changed);
        assert_eq!(s.volume, 1);
    }

    #[test]
    fn full_screen_switches_with_left_right_or_confirm() {
        let mut menu = on(Row::Fullscreen);
        let mut s = Settings::default();
        for press in [Press::Left, Press::Right, Press::Confirm] {
            let before = s.fullscreen;
            assert_eq!(menu.press(press, &mut s), Outcome::Changed);
            assert_eq!(s.fullscreen, !before);
        }
    }

    #[test]
    fn resume_and_back_close_and_quit_asks_to_quit() {
        let mut s = Settings::default();
        assert_eq!(
            on(Row::Resume).press(Press::Confirm, &mut s),
            Outcome::Close
        );
        for row in ROWS {
            assert_eq!(on(row).press(Press::Back, &mut s), Outcome::Close);
        }
        assert_eq!(on(Row::Quit).press(Press::Confirm, &mut s), Outcome::Quit);
        assert_eq!(on(Row::Quit).press(Press::Right, &mut s), Outcome::None);
    }
}
