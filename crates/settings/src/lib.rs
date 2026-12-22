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
    /// The controller RecompLauncher says the player has (`RECOMPLAUNCHER_PAD`): `xbox` or `playstation`.
    pub fn from_launcher(value: &str) -> Option<Controller> {
        match value {
            "xbox" => Some(Controller::Xbox),
            "playstation" => Some(Controller::PlayStation),
            _ => None,
        }
    }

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

/// The item called `wanted` among `all` (each with its name); none when nothing is wanted or none has that name.
pub fn pick_named<T>(
    all: impl IntoIterator<Item = (String, T)>,
    wanted: Option<&str>,
) -> Option<T> {
    let wanted = wanted?;
    all.into_iter()
        .find(|(name, _)| name == wanted)
        .map(|(_, item)| item)
}

/// The names of a list of things told apart: a count after the second of two called the same, so that each can be
/// chosen (the sound outputs of a Mac list the same name twice when one is on a display and its twin).
pub fn label_unique(names: Vec<String>) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for base in names {
        // The first of a name keeps it; a later one gets the first count that no label has yet.
        let mut label = base.clone();
        let mut count = 1;
        while labels.contains(&label) {
            count += 1;
            label = format!("{base} ({count})");
        }
        labels.push(label);
    }
    labels
}

/// Where a screen is from the main one, whose top left corner is the origin the system counts from.
pub fn place_of(position: (i32, i32)) -> String {
    let mut parts = Vec::new();
    match position.0.signum() {
        1 => parts.push("right of main"),
        -1 => parts.push("left of main"),
        _ => {}
    }
    match position.1.signum() {
        1 => parts.push("below main"),
        -1 => parts.push("above main"),
        _ => {}
    }
    if parts.is_empty() {
        "main".to_string()
    } else {
        parts.join(", ")
    }
}

/// A name without the count the system adds to twins ("LG FULL HD (2)" is "LG FULL HD"), so that twins are seen as
/// called the same and told apart by where they are instead.
fn without_count(name: &str) -> &str {
    match name.rsplit_once(" (") {
        Some((base, count))
            if !base.is_empty()
                && count
                    .strip_suffix(')')
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) =>
        {
            base
        }
        _ => name,
    }
}

/// The names screens are chosen by: what the system calls them, and only for those called the same, where each is
/// ("LG FULL HD (left of main)"). A screen the system gives no name is "Display". The player and the launcher both
/// name the screens with this, so that a name chosen in one is found in the other.
pub fn label_screens(screens: Vec<(Option<String>, (i32, i32))>) -> Vec<String> {
    let bases: Vec<String> = screens
        .iter()
        .map(|(name, _)| {
            name.as_deref()
                .map(without_count)
                .filter(|n| !n.is_empty())
                .unwrap_or("Display")
                .to_string()
        })
        .collect();
    let told: Vec<String> = bases
        .iter()
        .zip(&screens)
        .map(|(base, (_, at))| {
            if bases.iter().filter(|other| *other == base).count() > 1 {
                format!("{base} ({})", place_of(*at))
            } else {
                base.clone()
            }
        })
        .collect();
    label_unique(told)
}

/// The screen called `wanted` among `screens` (each with the name the system gives it, if any, and where it is),
/// named as [`label_screens`] does.
pub fn pick_screen<T>(
    screens: Vec<(Option<String>, (i32, i32), T)>,
    wanted: Option<&str>,
) -> Option<T> {
    let (infos, items): (Vec<_>, Vec<_>) = screens
        .into_iter()
        .map(|(name, at, item)| ((name, at), item))
        .unzip();
    pick_named(label_screens(infos).into_iter().zip(items), wanted)
}

/// The choice after (`up`) or before `current` in the list `options`, going round: none (the system's own) comes
/// before the first option. A `current` that is not in the list counts as none.
pub fn step_choice(current: &Option<String>, options: &[String], up: bool) -> Option<String> {
    let slots = options.len() + 1;
    let at = current
        .as_ref()
        .and_then(|c| options.iter().position(|o| o == c))
        .map_or(0, |i| i + 1);
    let next = if up {
        (at + 1) % slots
    } else {
        (at + slots - 1) % slots
    };
    next.checked_sub(1).map(|i| options[i].clone())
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub volume: u32,
    pub fullscreen: bool,
    /// [`MATCH_WINDOW`], or how many times the game's 960 x 544 the picture is drawn at.
    pub resolution: u32,
    /// Whether the game's text is redrawn sharper.
    pub sharp_text: bool,
    /// Takes effect at the next start.
    pub language: Language,
    /// Whether the launcher asks GitHub for a newer version when it opens.
    pub check_updates: bool,
    /// Whether the game's own pictures are written to the data folder as they are drawn, for making a texture pack.
    pub dump_textures: bool,
    /// The keys and controller buttons of the console's.
    pub bindings: Bindings,
    /// The screen the game opens on, by its name; none is the system's choice.
    pub monitor: Option<String>,
    /// The sound output the game plays through, by its name; none is the system's default.
    pub audio_device: Option<String>,
    /// The texture pack the game is drawn with, by its name; none draws the game's own pictures.
    pub texture_pack: Option<String>,
}

/// Whether `name` can be a texture pack's name: it becomes the name of a folder, so it is one plain name.
pub fn is_pack_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.chars().all(|c| !c.is_control() && !"/\\:".contains(c))
}

/// Where the unpacked texture pack `name` is, beside the settings file: the folder the player reads its pictures from.
pub fn texture_pack_dir(settings_file: &std::path::Path, name: &str) -> std::path::PathBuf {
    settings_file
        .with_file_name("plugins")
        .join(name)
        .join("textures")
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            volume: FULL_VOLUME,
            fullscreen: false,
            resolution: MATCH_WINDOW,
            sharp_text: true,
            check_updates: true,
            dump_textures: false,
            language: Language::English,
            bindings: Bindings::default(),
            monitor: None,
            audio_device: None,
            texture_pack: None,
        }
    }
}

/// A value as written, without the line's end (which may be a carriage return).
fn raw(value: &str) -> String {
    value.trim_end_matches('\r').to_string()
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
                ("check_updates", v) => {
                    if let Ok(v) = v.parse() {
                        settings.check_updates = v;
                    }
                }
                ("dump_textures", v) => {
                    if let Ok(v) = v.parse() {
                        settings.dump_textures = v;
                    }
                }
                ("language", "en") => settings.language = Language::English,
                ("language", "es") => settings.language = Language::Spanish,
                // Names of devices are kept exactly as written (a name may begin or end with a space).
                ("monitor", _) => {
                    settings.monitor = Some(raw(value)).filter(|v| !v.is_empty());
                }
                ("audio_device", _) => {
                    settings.audio_device = Some(raw(value)).filter(|v| !v.is_empty());
                }
                ("texture_pack", _) => {
                    settings.texture_pack = Some(raw(value)).filter(|v| is_pack_name(v));
                }
                // The mapping's own lines, and nothing else it knows.
                (name, value) => settings.bindings.read(name, value),
            }
        }
        settings.bindings.check_keys();
        settings
    }

    /// Takes into the saved settings what the user changed from `before` to `after`, and nothing else: what the
    /// environment forced for one session is not saved as the user's choice.
    pub fn take_changes(&mut self, before: &Settings, after: &Settings) {
        // Taken apart field by field, so that a new setting cannot be left out.
        let Settings {
            volume,
            fullscreen,
            resolution,
            sharp_text,
            language,
            check_updates,
            dump_textures,
            bindings,
            monitor,
            audio_device,
            texture_pack,
        } = after.clone();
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
        if check_updates != before.check_updates {
            self.check_updates = check_updates;
        }
        if dump_textures != before.dump_textures {
            self.dump_textures = dump_textures;
        }
        if bindings != before.bindings {
            self.bindings = bindings;
        }
        if monitor != before.monitor {
            self.monitor = monitor;
        }
        if audio_device != before.audio_device {
            self.audio_device = audio_device;
        }
        if texture_pack != before.texture_pack {
            self.texture_pack = texture_pack;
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

    pub fn to_text(&self) -> String {
        let language = match self.language {
            Language::English => "en",
            Language::Spanish => "es",
        };
        let named = |name: &str, value: &Option<String>| {
            value
                .as_ref()
                .map_or(String::new(), |v| format!("{name}={v}\n"))
        };
        format!(
            "volume={}\nfullscreen={}\nresolution={}\nsharp_text={}\nlanguage={language}\ncheck_updates={}\ndump_textures={}\n{}{}{}{}",
            self.volume,
            self.fullscreen,
            self.resolution,
            self.sharp_text,
            self.check_updates,
            self.dump_textures,
            named("monitor", &self.monitor),
            named("audio_device", &self.audio_device),
            named("texture_pack", &self.texture_pack),
            self.bindings.to_text()
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_launchers_pad_names_are_two_and_nothing_else_is_one() {
        assert_eq!(Controller::from_launcher("xbox"), Some(Controller::Xbox));
        assert_eq!(
            Controller::from_launcher("playstation"),
            Some(Controller::PlayStation)
        );
        assert_eq!(Controller::from_launcher("switch"), None);
        assert_eq!(Controller::from_launcher(""), None);
    }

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
            ..saved.clone()
        };
        let quieter = Settings {
            volume: 3,
            ..session.clone()
        };
        saved.take_changes(&session, &quieter);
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
            ..quieter.clone()
        };
        saved.take_changes(&quieter, &windowed);
        assert_eq!((saved.fullscreen, saved.resolution), (false, 2));
        let sharp = Settings {
            sharp_text: true,
            ..windowed.clone()
        };
        saved.take_changes(&windowed, &sharp);
        assert!(saved.sharp_text);
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_screen_and_the_sound_output_chosen_come_back_and_none_is_the_systems_own() {
        let saved = Settings {
            monitor: Some("DELL U2720Q".to_string()),
            audio_device: Some("Speakers = Studio (2)".to_string()),
            ..Settings::default()
        };
        // A name with an equals sign in it is kept whole.
        assert_eq!(Settings::parse(&saved.to_text()), saved);
        let default = Settings::default().to_text();
        assert!(!default.contains("monitor") && !default.contains("audio_device"));
        assert_eq!(
            Settings::parse("monitor=\naudio_device=\n"),
            Settings::default()
        );
    }

    #[test]
    fn only_a_screen_or_output_the_user_changed_is_saved() {
        let mut saved = Settings::default();
        let before = Settings::default();
        let after = Settings {
            monitor: Some("Left".to_string()),
            ..Settings::default()
        };
        saved.take_changes(&before, &after);
        assert_eq!(saved.monitor.as_deref(), Some("Left"));
        assert_eq!(saved.audio_device, None);
    }

    #[test]
    fn a_name_is_found_among_the_items_only_when_wanted() {
        let all = || vec![("A".to_string(), 1), ("B".to_string(), 2)];
        assert_eq!(pick_named(all(), Some("B")), Some(2));
        assert_eq!(pick_named(all(), Some("C")), None);
        assert_eq!(pick_named(all(), None), None);
    }

    #[test]
    fn a_choice_steps_round_the_list_with_the_systems_own_before_the_first() {
        let list = names(&["A", "B"]);
        assert_eq!(step_choice(&None, &list, true).as_deref(), Some("A"));
        assert_eq!(
            step_choice(&Some("A".into()), &list, true).as_deref(),
            Some("B")
        );
        assert_eq!(
            step_choice(&Some("B".into()), &list, true),
            None,
            "round to the system's own"
        );
        assert_eq!(step_choice(&None, &list, false).as_deref(), Some("B"));
        assert_eq!(step_choice(&Some("A".into()), &list, false), None);
        // One that is no longer there counts as the system's own.
        assert_eq!(
            step_choice(&Some("gone".into()), &list, true).as_deref(),
            Some("A")
        );
        // With nothing to choose from, there is only the system's own.
        assert_eq!(step_choice(&Some("gone".into()), &[], true), None);
        assert_eq!(step_choice(&None, &[], false), None);
    }

    #[test]
    fn two_things_called_the_same_are_told_apart() {
        let names = ["LG", "Mac", "LG"].map(String::from).to_vec();
        assert_eq!(label_unique(names), ["LG", "Mac", "LG (2)"]);
    }

    #[test]
    fn stepping_up_visits_every_output_even_when_two_are_called_the_same() {
        // The right arrow once stopped at the first of two "LG FULL HD" outputs.
        let list = label_unique(["A", "LG", "LG", "B"].map(String::from).to_vec());
        let mut at: Option<String> = None;
        let mut seen = Vec::new();
        for _ in 0..list.len() + 1 {
            at = step_choice(&at, &list, true);
            seen.push(at.clone());
        }
        let wanted: Vec<Option<String>> = list.iter().cloned().map(Some).chain([None]).collect();
        assert_eq!(seen, wanted);
    }

    #[test]
    fn a_label_is_never_given_twice_even_when_a_name_already_ends_in_a_count() {
        let names = ["A (2)", "A", "A"].map(String::from).to_vec();
        let labels = label_unique(names);
        assert_eq!(labels, ["A (2)", "A", "A (3)"]);
        let mut sorted = labels.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), labels.len());
    }

    #[test]
    fn a_device_name_with_spaces_at_its_ends_is_saved_and_read_back_as_it_is() {
        let settings = Settings {
            monitor: Some(" Studio ".to_string()),
            audio_device: Some("  Out  ".to_string()),
            ..Settings::default()
        };
        let back = Settings::parse(&settings.to_text());
        assert_eq!(back.monitor.as_deref(), Some(" Studio "));
        assert_eq!(back.audio_device.as_deref(), Some("  Out  "));
        // A file written on Windows ends its lines with a carriage return.
        let crlf = Settings::parse("monitor=Studio\r\naudio_device=\r\n");
        assert_eq!(crlf.monitor.as_deref(), Some("Studio"));
        assert_eq!(crlf.audio_device, None);
    }

    #[test]
    fn a_screen_with_a_name_of_its_own_is_listed_by_the_name_alone() {
        let screens = vec![
            (Some("LG Ultra HD".to_string()), (0, 0)),
            (Some("Built-in".to_string()), (5120, 0)),
        ];
        assert_eq!(label_screens(screens), ["LG Ultra HD", "Built-in"]);
    }

    #[test]
    fn screens_called_the_same_say_where_they_are_and_only_those() {
        let screens = vec![
            (Some("LG Ultra HD".to_string()), (0, 0)),
            (Some("LG FULL HD".to_string()), (5120, 0)),
            (Some("LG FULL HD".to_string()), (-1920, 0)),
        ];
        assert_eq!(
            label_screens(screens),
            [
                "LG Ultra HD",
                "LG FULL HD (right of main)",
                "LG FULL HD (left of main)"
            ]
        );
        // Alike and one of them the main one.
        let two = vec![
            (Some("Dell".to_string()), (0, 0)),
            (Some("Dell".to_string()), (0, -1080)),
        ];
        assert_eq!(label_screens(two), ["Dell (main)", "Dell (above main)"]);
    }

    #[test]
    fn a_screen_with_no_name_is_a_display_and_one_alike_in_the_same_place_gets_a_count() {
        let screens = vec![
            (None, (0, 0)),
            (Some(String::new()), (1, 1)),
            (None, (1, 1)),
        ];
        assert_eq!(
            label_screens(screens),
            [
                "Display (main)",
                "Display (right of main, below main)",
                "Display (right of main, below main) (2)"
            ]
        );
    }

    #[test]
    fn the_screen_wanted_is_found_by_the_label_it_was_listed_with() {
        let screens = || {
            vec![
                (Some("DELL".to_string()), (0, 0), 'a'),
                (Some("Mac".to_string()), (1, 0), 'b'),
                (Some("DELL".to_string()), (-1, 0), 'c'),
            ]
        };
        assert_eq!(pick_screen(screens(), Some("DELL (main)")), Some('a'));
        assert_eq!(
            pick_screen(screens(), Some("DELL (left of main)")),
            Some('c')
        );
        assert_eq!(pick_screen(screens(), Some("Mac")), Some('b'));
        assert_eq!(
            pick_screen(screens(), Some("DELL")),
            None,
            "alike ones are not told by the bare name"
        );
        assert_eq!(pick_screen(screens(), None), None);
    }

    #[test]
    fn where_a_screen_is_is_said_from_the_main_one() {
        assert_eq!(place_of((0, 0)), "main");
        assert_eq!(place_of((3008, 0)), "right of main");
        assert_eq!(place_of((-3840, -100)), "left of main, above main");
        assert_eq!(place_of((0, 1080)), "below main");
    }

    #[test]
    fn twins_the_system_already_counted_are_told_apart_by_place_instead() {
        let screens = vec![
            (Some("LG Ultra HD".to_string()), (0, 0)),
            (Some("LG FULL HD (1)".to_string()), (5120, 0)),
            (Some("LG FULL HD (2)".to_string()), (-1920, 0)),
        ];
        assert_eq!(
            label_screens(screens),
            [
                "LG Ultra HD",
                "LG FULL HD (right of main)",
                "LG FULL HD (left of main)"
            ]
        );
        // A count that is not the system's twin count stays part of the name.
        let one = vec![
            (Some("Monitor (HDR)".to_string()), (0, 0)),
            (Some("Mac".to_string()), (1, 0)),
        ];
        assert_eq!(label_screens(one), ["Monitor (HDR)", "Mac"]);
    }

    #[test]
    fn the_check_for_updates_is_on_until_the_player_turns_it_off() {
        assert!(Settings::default().check_updates);
        assert!(
            Settings::parse("volume=5\n").check_updates,
            "a file from before it keeps it on"
        );
        let off = Settings {
            check_updates: false,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&off.to_text()), off);
        assert!(!Settings::parse("check_updates=false\n").check_updates);
        assert!(Settings::parse("check_updates=maybe\n").check_updates);
        // One turned off in a session is saved; one left alone is not taken from the session.
        let mut saved = Settings::default();
        saved.take_changes(&Settings::default(), &off);
        assert!(!saved.check_updates);
        saved.take_changes(&off, &off);
        assert!(!saved.check_updates);
    }

    #[test]
    fn a_texture_pack_is_kept_by_name_and_only_a_plain_name_is_taken() {
        let chosen = Settings {
            texture_pack: Some("ia-anime".to_string()),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&chosen.to_text()), chosen);
        assert!(!Settings::default().to_text().contains("texture_pack"));
        for bad in ["", ".hidden", "../up", "a/b", "a\\b", "c:d"] {
            let read = Settings::parse(&format!("texture_pack={bad}\n"));
            assert_eq!(read.texture_pack, None, "{bad:?}");
        }
        let file = std::path::Path::new("/data/settings.txt");
        assert_eq!(
            texture_pack_dir(file, "ia-anime"),
            std::path::Path::new("/data/plugins/ia-anime/textures")
        );
        // Like the other choices, one made in a session is saved, and one left alone is not.
        let mut saved = Settings::default();
        saved.take_changes(&Settings::default(), &chosen);
        assert_eq!(saved.texture_pack.as_deref(), Some("ia-anime"));
        saved.take_changes(&chosen, &chosen);
        assert_eq!(saved.texture_pack.as_deref(), Some("ia-anime"));
    }

    #[test]
    fn dump_textures_is_off_until_chosen_and_is_kept_as_written() {
        assert!(!Settings::default().dump_textures);
        assert!(!Settings::parse("volume=5\n").dump_textures);
        assert!(Settings::parse("dump_textures=true\n").dump_textures);
        assert!(!Settings::parse("dump_textures=maybe\n").dump_textures);
        let on = Settings {
            dump_textures: true,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&on.to_text()), on);
        assert!(on.to_text().contains("dump_textures=true\n"));
    }

    #[test]
    fn dump_textures_chosen_in_a_session_is_taken_and_the_rest_is_not() {
        let before = Settings::default();
        let after = Settings {
            dump_textures: true,
            ..Settings::default()
        };
        let mut saved = Settings {
            volume: 3,
            ..Settings::default()
        };
        saved.take_changes(&before, &after);
        assert!(saved.dump_textures);
        assert_eq!(saved.volume, 3);
    }
}
