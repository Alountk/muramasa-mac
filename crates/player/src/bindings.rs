//! Which key and which button of a controller press each button of the console, as the user has set them. The
//! settings menu has its own fixed keys, so no mapping can lock anybody out of it.
use crate::drawing::Controller;
use gilrs::Button;
use kernel::button;
use winit::keyboard::KeyCode;

/// What can be mapped: the console's button, its name in the settings file and on screen.
pub const ACTIONS: [(u32, &str, &str); 16] = [
    (button::CROSS, "cross", "Cross"),
    (button::CIRCLE, "circle", "Circle"),
    (button::SQUARE, "square", "Square"),
    (button::TRIANGLE, "triangle", "Triangle"),
    (button::UP, "up", "Up"),
    (button::DOWN, "down", "Down"),
    (button::LEFT, "left", "Left"),
    (button::RIGHT, "right", "Right"),
    (button::L1, "l1", "L"),
    (button::R1, "r1", "R"),
    (button::START, "start", "Start"),
    (button::SELECT, "select", "Select"),
    (button::STICK_UP, "stick_up", "Stick up"),
    (button::STICK_DOWN, "stick_down", "Stick down"),
    (button::STICK_LEFT, "stick_left", "Stick left"),
    (button::STICK_RIGHT, "stick_right", "Stick right"),
];

/// The keys that can be mapped, with their names on screen. F1, F11 and Escape stay the player's.
const KEYS: &[(KeyCode, &str)] = &[
    (KeyCode::KeyA, "A"),
    (KeyCode::KeyB, "B"),
    (KeyCode::KeyC, "C"),
    (KeyCode::KeyD, "D"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyI, "I"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
    (KeyCode::KeyL, "L"),
    (KeyCode::KeyM, "M"),
    (KeyCode::KeyN, "N"),
    (KeyCode::KeyO, "O"),
    (KeyCode::KeyP, "P"),
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyS, "S"),
    (KeyCode::KeyT, "T"),
    (KeyCode::KeyU, "U"),
    (KeyCode::KeyV, "V"),
    (KeyCode::KeyW, "W"),
    (KeyCode::KeyX, "X"),
    (KeyCode::KeyY, "Y"),
    (KeyCode::KeyZ, "Z"),
    (KeyCode::Digit0, "0"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
    (KeyCode::ArrowUp, "Up arrow"),
    (KeyCode::ArrowDown, "Down arrow"),
    (KeyCode::ArrowLeft, "Left arrow"),
    (KeyCode::ArrowRight, "Right arrow"),
    (KeyCode::Enter, "Enter"),
    (KeyCode::Space, "Space"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::ShiftLeft, "Left Shift"),
    (KeyCode::ShiftRight, "Right Shift"),
    (KeyCode::ControlLeft, "Left Control"),
    (KeyCode::ControlRight, "Right Control"),
    (KeyCode::AltLeft, "Left Option"),
    (KeyCode::AltRight, "Right Option"),
    (KeyCode::Comma, ","),
    (KeyCode::Period, "."),
    (KeyCode::Slash, "/"),
    (KeyCode::Semicolon, ";"),
    (KeyCode::Quote, "'"),
    (KeyCode::BracketLeft, "["),
    (KeyCode::BracketRight, "]"),
    (KeyCode::Minus, "-"),
    (KeyCode::Equal, "="),
    (KeyCode::Backslash, "\\"),
    (KeyCode::Backquote, "`"),
    (KeyCode::Numpad0, "Keypad 0"),
    (KeyCode::Numpad1, "Keypad 1"),
    (KeyCode::Numpad2, "Keypad 2"),
    (KeyCode::Numpad3, "Keypad 3"),
    (KeyCode::Numpad4, "Keypad 4"),
    (KeyCode::Numpad5, "Keypad 5"),
    (KeyCode::Numpad6, "Keypad 6"),
    (KeyCode::Numpad7, "Keypad 7"),
    (KeyCode::Numpad8, "Keypad 8"),
    (KeyCode::Numpad9, "Keypad 9"),
];

/// The buttons of a controller that can be mapped, by where they are: their names in the settings file and on
/// screen.
const PAD_BUTTONS: [(Button, &str, &str, &str); 16] = [
    (Button::South, "south", "Cross", "A"),
    (Button::East, "east", "Circle", "B"),
    (Button::West, "west", "Square", "X"),
    (Button::North, "north", "Triangle", "Y"),
    (Button::DPadUp, "dpad_up", "D-pad up", "D-pad up"),
    (Button::DPadDown, "dpad_down", "D-pad down", "D-pad down"),
    (Button::DPadLeft, "dpad_left", "D-pad left", "D-pad left"),
    (
        Button::DPadRight,
        "dpad_right",
        "D-pad right",
        "D-pad right",
    ),
    (Button::LeftTrigger, "l1", "L1", "LB"),
    (Button::LeftTrigger2, "l2", "L2", "LT"),
    (Button::RightTrigger, "r1", "R1", "RB"),
    (Button::RightTrigger2, "r2", "R2", "RT"),
    (Button::LeftThumb, "l3", "L3", "LS"),
    (Button::RightThumb, "r3", "R3", "RS"),
    (Button::Start, "start", "Options", "Menu"),
    (Button::Select, "select", "Share", "View"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bindings {
    /// The key of each of [`ACTIONS`].
    keys: [KeyCode; 16],
    /// The console's button each of [`PAD_BUTTONS`] presses, 0 for none: several may press the same.
    pad: [u32; 16],
}

impl Default for Bindings {
    fn default() -> Bindings {
        Bindings {
            keys: [
                KeyCode::KeyX,
                KeyCode::KeyZ,
                KeyCode::KeyA,
                KeyCode::KeyS,
                KeyCode::ArrowUp,
                KeyCode::ArrowDown,
                KeyCode::ArrowLeft,
                KeyCode::ArrowRight,
                KeyCode::KeyQ,
                KeyCode::KeyW,
                KeyCode::Enter,
                KeyCode::ShiftRight,
                KeyCode::KeyI,
                KeyCode::KeyK,
                KeyCode::KeyJ,
                KeyCode::KeyL,
            ],
            // The console has one button on each shoulder: both of the controller's press it.
            pad: [
                button::CROSS,
                button::CIRCLE,
                button::SQUARE,
                button::TRIANGLE,
                button::UP,
                button::DOWN,
                button::LEFT,
                button::RIGHT,
                button::L1,
                button::L1,
                button::R1,
                button::R1,
                0,
                0,
                button::START,
                button::SELECT,
            ],
        }
    }
}

impl Bindings {
    /// The console's button a key presses, 0 for none.
    pub fn key(&self, key: KeyCode) -> u32 {
        self.keys
            .iter()
            .position(|k| *k == key)
            .map_or(0, |at| ACTIONS[at].0)
    }

    /// The console's button a controller's button presses, 0 for none.
    pub fn pad(&self, pad: Button) -> u32 {
        PAD_BUTTONS
            .iter()
            .position(|(b, ..)| *b == pad)
            .map_or(0, |at| self.pad[at])
    }

    /// Gives action `action` (an index of [`ACTIONS`]) the key `key`; the action that had it takes this one's old
    /// key, so no action is left without. False for a key that cannot be mapped.
    pub fn bind_key(&mut self, action: usize, key: KeyCode) -> bool {
        if !KEYS.iter().any(|(k, _)| *k == key) {
            return false;
        }
        let old = self.keys[action];
        if let Some(had) = self.keys.iter().position(|k| *k == key) {
            self.keys[had] = old;
        }
        self.keys[action] = key;
        true
    }

    /// Makes `pad` the controller's button for action `action`, and the only one; what it pressed before moves to
    /// the button the action had. False for a button that cannot be mapped, or that is another action's only one
    /// while this action has none to give it in exchange.
    pub fn bind_pad(&mut self, action: usize, pad: Button) -> bool {
        let Some(at) = PAD_BUTTONS.iter().position(|(b, ..)| *b == pad) else {
            return false;
        };
        let wanted = ACTIONS[action].0;
        let displaced = self.pad[at];
        let old = self.pad.iter().position(|bits| *bits == wanted);
        let others = self.pad.iter().filter(|bits| **bits == displaced).count();
        if old.is_none() && displaced != 0 && others == 1 {
            return false;
        }
        for bits in &mut self.pad {
            if *bits == wanted {
                *bits = 0;
            }
        }
        self.pad[at] = wanted;
        if let Some(old) = old.filter(|old| *old != at && displaced != wanted) {
            self.pad[old] = displaced;
        }
        true
    }

    /// The name of the key of an action.
    pub fn key_name(&self, action: usize) -> &'static str {
        let key = self.keys[action];
        KEYS.iter().find(|(k, _)| *k == key).map_or("?", |(_, n)| n)
    }

    /// The controller's buttons of an action.
    pub fn pad_buttons(&self, action: usize) -> Vec<Button> {
        PAD_BUTTONS
            .iter()
            .zip(self.pad)
            .filter(|(_, bits)| *bits == ACTIONS[action].0)
            .map(|((button, ..), _)| *button)
            .collect()
    }

    /// The names of the controller's buttons of an action; a dash when it has none.
    pub fn pad_names(&self, action: usize, controller: Controller) -> String {
        let names: Vec<&str> = self
            .pad_buttons(action)
            .into_iter()
            .filter_map(|wanted| PAD_BUTTONS.iter().find(|(b, ..)| *b == wanted))
            .map(|(_, _, playstation, xbox)| match controller {
                Controller::PlayStation => *playstation,
                Controller::Xbox => *xbox,
            })
            .collect();
        if names.is_empty() {
            "-".to_string()
        } else {
            names.join(", ")
        }
    }

    /// The lines of the settings file: `key.<action>=<key>` and `pad.<button>=<action or none>`.
    pub fn to_text(self) -> String {
        let mut text = String::new();
        for ((_, action, _), key) in ACTIONS.iter().zip(self.keys) {
            text += &format!("key.{action}={key:?}\n");
        }
        for ((_, name, ..), bits) in PAD_BUTTONS.iter().zip(self.pad) {
            let action = ACTIONS
                .iter()
                .find(|(b, ..)| *b == bits)
                .map_or("none", |(_, name, _)| name);
            text += &format!("pad.{name}={action}\n");
        }
        text
    }

    /// Once the whole file is read: two actions with one key would leave one of them unreachable, so then all the
    /// keys go back to the defaults.
    pub fn check_keys(&mut self) {
        let clash = (1..self.keys.len()).any(|i| self.keys[..i].contains(&self.keys[i]));
        if clash {
            self.keys = Bindings::default().keys;
        }
    }

    /// Takes one line of the settings file; anything it does not understand changes nothing.
    pub fn read(&mut self, name: &str, value: &str) {
        let action = |wanted: &str| ACTIONS.iter().position(|(_, n, _)| *n == wanted);
        if let Some(at) = name.strip_prefix("key.").and_then(action) {
            if let Some((key, _)) = KEYS.iter().find(|(k, _)| format!("{k:?}") == value) {
                self.keys[at] = *key;
            }
        } else if let Some(button) = name.strip_prefix("pad.") {
            let Some(at) = PAD_BUTTONS.iter().position(|(_, n, ..)| *n == button) else {
                return;
            };
            if value == "none" {
                self.pad[at] = 0;
            } else if let Some(action) = action(value) {
                self.pad[at] = ACTIONS[action].0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index of an action in `ACTIONS`.
    fn action(name: &str) -> usize {
        ACTIONS.iter().position(|(_, n, _)| *n == name).unwrap()
    }

    #[test]
    fn the_defaults_are_the_keys_and_buttons_the_player_always_had() {
        let b = Bindings::default();
        assert_eq!(b.key(KeyCode::KeyX), button::CROSS);
        assert_eq!(b.key(KeyCode::Enter), button::START);
        assert_eq!(b.key(KeyCode::KeyL), button::STICK_RIGHT);
        assert_eq!(b.key(KeyCode::KeyP), 0);
        for (pad, console) in [
            (Button::South, button::CROSS),
            (Button::East, button::CIRCLE),
            (Button::West, button::SQUARE),
            (Button::North, button::TRIANGLE),
            (Button::DPadUp, button::UP),
            (Button::DPadDown, button::DOWN),
            (Button::DPadLeft, button::LEFT),
            (Button::DPadRight, button::RIGHT),
            (Button::Start, button::START),
            (Button::Select, button::SELECT),
            (Button::LeftTrigger, button::L1),
            (Button::LeftTrigger2, button::L1),
            (Button::RightTrigger, button::R1),
            (Button::RightTrigger2, button::R1),
        ] {
            assert_eq!(b.pad(pad), console, "{pad:?}");
        }
        assert_eq!(b.pad(Button::Mode), 0);
        assert_eq!(b.pad_names(action("l1"), Controller::PlayStation), "L1, L2");
        assert_eq!(b.pad_names(action("l1"), Controller::Xbox), "LB, LT");
        assert_eq!(b.pad_names(action("start"), Controller::Xbox), "Menu");
        assert_eq!(b.key_name(action("select")), "Right Shift");
    }

    #[test]
    fn a_key_taken_from_another_action_leaves_it_the_old_one() {
        let mut b = Bindings::default();
        assert!(b.bind_key(action("cross"), KeyCode::Space));
        assert_eq!(b.key(KeyCode::Space), button::CROSS);
        assert_eq!(b.key(KeyCode::KeyX), 0);
        // Z was circle's: circle gets the space bar.
        assert!(b.bind_key(action("cross"), KeyCode::KeyZ));
        assert_eq!(b.key(KeyCode::KeyZ), button::CROSS);
        assert_eq!(b.key(KeyCode::Space), button::CIRCLE);
        assert!(!b.bind_key(action("cross"), KeyCode::Escape));
        assert_eq!(b.key(KeyCode::KeyZ), button::CROSS);
    }

    #[test]
    fn a_controller_button_given_to_an_action_swaps_with_the_one_it_had() {
        let mut b = Bindings::default();
        assert!(b.bind_pad(action("square"), Button::South));
        assert_eq!(b.pad(Button::South), button::SQUARE);
        assert_eq!(b.pad(Button::West), button::CROSS);
        // An unused button takes the action from both shoulders.
        assert!(b.bind_pad(action("l1"), Button::LeftThumb));
        assert_eq!(b.pad_names(action("l1"), Controller::PlayStation), "L3");
        assert!(!b.bind_pad(action("l1"), Button::Mode));
    }

    #[test]
    fn an_action_with_no_button_does_not_take_another_actions_only_one() {
        let mut b = Bindings::default();
        assert!(!b.bind_pad(action("stick_up"), Button::South));
        assert_eq!(b, Bindings::default());
        // A free button, or one of two that do the same, can be taken.
        assert!(b.bind_pad(action("stick_up"), Button::LeftThumb));
        assert!(b.bind_pad(action("stick_down"), Button::LeftTrigger2));
        assert_eq!(b.pad_names(action("l1"), Controller::PlayStation), "L1");
    }

    #[test]
    fn a_file_giving_two_actions_one_key_gets_the_default_keys() {
        let read = crate::menu::Settings::parse("key.cross=KeyZ\npad.l3=cross\n").bindings;
        assert_eq!(read.key(KeyCode::KeyZ), button::CIRCLE);
        assert_eq!(read.key(KeyCode::KeyX), button::CROSS);
        assert_eq!(read.pad(Button::LeftThumb), button::CROSS);
        // A swap, which reads as a clash until its second line, stays.
        let swapped = crate::menu::Settings::parse("key.cross=KeyZ\nkey.circle=KeyX\n").bindings;
        assert_eq!(swapped.key(KeyCode::KeyZ), button::CROSS);
    }

    #[test]
    fn what_is_saved_comes_back() {
        let mut b = Bindings::default();
        b.bind_key(action("triangle"), KeyCode::Space);
        b.bind_pad(action("start"), Button::RightThumb);
        let mut read = Bindings::default();
        for line in b.to_text().lines() {
            let (name, value) = line.split_once('=').unwrap();
            read.read(name, value);
        }
        assert_eq!(read, b);
        read.read("key.cross", "NoSuchKey");
        read.read("pad.nothing", "cross");
        read.read("key.nothing", "KeyA");
        assert_eq!(read, b);
    }
}
