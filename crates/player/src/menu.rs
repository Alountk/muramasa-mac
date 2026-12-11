//! The settings menu (pre-beta): what it holds and what each key does. `overlay.rs` decides how it looks.

/// Volume goes from silence to this, the game's sound as it is.
pub const FULL_VOLUME: u32 = 10;

/// What is remembered between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub volume: u32,
    pub fullscreen: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            volume: FULL_VOLUME,
            fullscreen: false,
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
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(self) -> String {
        format!("volume={}\nfullscreen={}\n", self.volume, self.fullscreen)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Volume,
    Fullscreen,
    Resume,
    Quit,
}

pub const ROWS: [Row; 4] = [Row::Volume, Row::Fullscreen, Row::Resume, Row::Quit];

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
}

/// The open menu: which row is selected.
#[derive(Debug, Default)]
pub struct Menu {
    selected: usize,
}

impl Menu {
    pub fn selected(&self) -> Row {
        ROWS[self.selected]
    }

    pub fn press(&mut self, press: Press, settings: &mut Settings) -> Outcome {
        match (press, self.selected()) {
            (Press::Back, _) | (Press::Confirm, Row::Resume) => Outcome::Close,
            (Press::Confirm, Row::Quit) => Outcome::Quit,
            (Press::Up, _) => self.step(ROWS.len() - 1),
            (Press::Down, _) => self.step(1),
            (Press::Left, Row::Volume) => set_volume(settings, settings.volume.saturating_sub(1)),
            (Press::Right, Row::Volume) => {
                set_volume(settings, (settings.volume + 1).min(FULL_VOLUME))
            }
            (Press::Left | Press::Right | Press::Confirm, Row::Fullscreen) => {
                settings.fullscreen = !settings.fullscreen;
                Outcome::Changed
            }
            _ => Outcome::None,
        }
    }

    fn step(&mut self, by: usize) -> Outcome {
        self.selected = (self.selected + by) % ROWS.len();
        Outcome::Moved
    }
}

fn set_volume(settings: &mut Settings, volume: u32) -> Outcome {
    if settings.volume == volume {
        return Outcome::None;
    }
    settings.volume = volume;
    Outcome::Changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(row: Row) -> Menu {
        Menu {
            selected: ROWS.iter().position(|r| *r == row).unwrap(),
        }
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let saved = Settings {
            volume: 3,
            fullscreen: true,
        };
        assert_eq!(Settings::parse(&saved.to_text()), saved);
    }

    #[test]
    fn a_line_that_is_not_understood_leaves_the_default() {
        assert_eq!(
            Settings::parse("volume=loud\nfullscreen=true\nlanguage=xx\nrubbish"),
            Settings {
                volume: FULL_VOLUME,
                fullscreen: true,
            }
        );
        assert_eq!(Settings::parse("volume=99").volume, FULL_VOLUME);
        assert_eq!(Settings::parse(""), Settings::default());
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
