//! The drawings of a PlayStation and an Xbox controller shown on the controls screen, and where each button is on
//! them. The drawings are the project owner's own (`docs/SOURCES.md`); the positions were measured on them.
use crate::bindings::{Bindings, ACTIONS};
use gilrs::Button;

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

/// Which controller to draw instead, and its drawing, when `gone` was disconnected (none: at startup). Only the
/// loss of the one drawn from (`drawn`) changes it; then the first still connected takes its place.
pub fn replacement(
    drawn: Option<usize>,
    gone: Option<usize>,
    connected: &[(usize, String, Option<u16>)],
) -> Option<(usize, Controller)> {
    if gone.is_some() && gone != drawn {
        return None;
    }
    connected
        .iter()
        .find(|(id, ..)| Some(*id) != gone)
        .map(|(id, name, vendor)| (*id, Controller::of(name, *vendor)))
}

/// The two drawings of a controller: its face, and its top edge with the shoulder buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Face,
    Top,
}

/// A button's place on a drawing, in the drawing's pixels: the centre and half sizes of an ellipse over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub view: View,
    pub x: usize,
    pub y: usize,
    pub half_width: usize,
    pub half_height: usize,
}

/// A drawing: lines on a transparent ground.
pub struct Art {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub fn art(controller: Controller, view: View) -> Art {
    let file: &[u8] = match (controller, view) {
        (Controller::PlayStation, View::Face) => include_bytes!("../assets/ps4_front.png"),
        (Controller::PlayStation, View::Top) => include_bytes!("../assets/ps4_top.png"),
        (Controller::Xbox, View::Face) => include_bytes!("../assets/xbox_front.png"),
        (Controller::Xbox, View::Top) => include_bytes!("../assets/xbox_top.png"),
    };
    decode(file)
}

/// The pixels of a picture built into the player, which are RGBA.
fn decode(file: &[u8]) -> Art {
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .expect("a drawing built into the player");
    let size = reader.output_buffer_size().expect("a small drawing");
    let mut rgba = vec![0; size];
    let frame = reader
        .next_frame(&mut rgba)
        .expect("a drawing built into the player");
    Art {
        width: frame.width as usize,
        height: frame.height as usize,
        rgba,
    }
}

/// The "Muramasa Mac" logo: the first of the five the project owner made.
pub fn logo() -> Art {
    decode(include_bytes!("../assets/logo.png"))
}

/// Where a button is on a controller's drawings.
pub fn spot(controller: Controller, button: Button) -> Option<Spot> {
    use Button as B;
    use View::{Face, Top};
    let (view, x, y, half_width, half_height) = match controller {
        Controller::PlayStation => match button {
            B::South => (Face, 574, 183, 21, 21),
            B::East => (Face, 625, 132, 21, 21),
            B::West => (Face, 523, 132, 21, 21),
            B::North => (Face, 574, 82, 21, 21),
            B::DPadUp => (Face, 146, 100, 17, 22),
            B::DPadDown => (Face, 146, 163, 17, 22),
            B::DPadLeft => (Face, 115, 132, 22, 17),
            B::DPadRight => (Face, 177, 132, 22, 17),
            B::Select => (Face, 219, 66, 11, 19),
            B::Start => (Face, 500, 66, 11, 19),
            B::LeftThumb => (Face, 248, 226, 42, 42),
            B::RightThumb => (Face, 471, 226, 42, 42),
            B::LeftTrigger => (Top, 128, 138, 46, 22),
            B::RightTrigger => (Top, 592, 138, 46, 22),
            B::LeftTrigger2 => (Top, 129, 58, 34, 36),
            B::RightTrigger2 => (Top, 591, 58, 34, 36),
            _ => return None,
        },
        Controller::Xbox => match button {
            B::South => (Face, 548, 192, 25, 25),
            B::East => (Face, 597, 145, 25, 25),
            B::West => (Face, 498, 145, 25, 25),
            B::North => (Face, 548, 97, 25, 25),
            B::DPadUp => (Face, 271, 226, 16, 18),
            B::DPadDown => (Face, 271, 291, 16, 18),
            B::DPadLeft => (Face, 238, 258, 18, 16),
            B::DPadRight => (Face, 304, 258, 18, 16),
            B::Select => (Face, 309, 144, 17, 17),
            B::Start => (Face, 412, 144, 17, 17),
            B::LeftThumb => (Face, 182, 141, 39, 39),
            B::RightThumb => (Face, 450, 245, 39, 39),
            B::LeftTrigger => (Top, 166, 214, 46, 17),
            B::RightTrigger => (Top, 554, 214, 46, 17),
            B::LeftTrigger2 => (Top, 150, 128, 33, 40),
            B::RightTrigger2 => (Top, 570, 128, 33, 40),
            _ => return None,
        },
    };
    Some(Spot {
        view,
        x,
        y,
        half_width,
        half_height,
    })
}

/// The buttons to light up while row `row` of the controls screen is selected: those that do its action now. A
/// direction of the stick with no button of its own lights the stick.
pub fn lit(bindings: &Bindings, row: usize) -> Vec<Button> {
    let Some((_, name, _)) = ACTIONS.get(row) else {
        return Vec::new();
    };
    let buttons = bindings.pad_buttons(row);
    if buttons.is_empty() && name.starts_with("stick_") {
        return vec![Button::LeftThumb];
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: [Controller; 2] = [Controller::PlayStation, Controller::Xbox];

    fn row(name: &str) -> usize {
        ACTIONS.iter().position(|(_, n, _)| *n == name).unwrap()
    }

    #[test]
    fn an_xbox_controller_gets_its_own_drawing_and_any_other_the_playstation_one() {
        const MICROSOFT: Option<u16> = Some(0x045e);
        const SONY: Option<u16> = Some(0x054c);
        for (name, vendor, drawn) in [
            // macOS names a Microsoft pad plain "Controller".
            ("Controller", MICROSOFT, Controller::Xbox),
            ("Xbox Wireless Controller", None, Controller::Xbox),
            ("Microsoft X-Box One pad", Some(0x1234), Controller::Xbox),
            ("Controller", None, Controller::PlayStation),
            ("PS4 Controller", SONY, Controller::PlayStation),
            ("Wireless Controller", SONY, Controller::PlayStation),
            ("8BitDo Pro 2", Some(0x2dc8), Controller::PlayStation),
        ] {
            assert_eq!(Controller::of(name, vendor), drawn, "{name} {vendor:?}");
        }
    }

    #[test]
    fn only_losing_the_controller_drawn_changes_the_drawing() {
        let there = [
            (0, "PS4 Controller".to_string(), Some(0x054c)),
            (1, "Controller".to_string(), Some(0x045e)),
        ];
        let playstation = Some((0, Controller::PlayStation));
        let xbox = Some((1, Controller::Xbox));
        assert_eq!(replacement(None, None, &there), playstation);
        assert_eq!(replacement(Some(1), Some(2), &there), None);
        assert_eq!(replacement(Some(0), Some(0), &there), xbox);
        assert_eq!(replacement(Some(0), Some(0), &there[..1]), None);
        assert_eq!(replacement(None, None, &[]), None);
    }

    #[test]
    fn the_buttons_of_the_selected_action_are_lit() {
        let mut b = Bindings::default();
        assert_eq!(lit(&b, row("cross")), [Button::South]);
        assert_eq!(
            lit(&b, row("l1")),
            [Button::LeftTrigger, Button::LeftTrigger2]
        );
        b.bind_pad(row("cross"), Button::RightThumb);
        assert_eq!(lit(&b, row("cross")), [Button::RightThumb]);
        assert_eq!(lit(&b, row("stick_up")), [Button::LeftThumb]);
        // "Restore defaults" and "Back" are no action.
        assert_eq!(lit(&b, ACTIONS.len()), []);
    }

    #[test]
    fn every_button_that_can_be_mapped_is_inside_both_drawings() {
        let b = Bindings::default();
        let mapped = [
            Button::South,
            Button::East,
            Button::West,
            Button::North,
            Button::DPadUp,
            Button::DPadDown,
            Button::DPadLeft,
            Button::DPadRight,
            Button::LeftTrigger,
            Button::LeftTrigger2,
            Button::RightTrigger,
            Button::RightTrigger2,
            Button::LeftThumb,
            Button::RightThumb,
            Button::Start,
            Button::Select,
        ];
        assert!((0..ACTIONS.len()).any(|r| !lit(&b, r).is_empty()));
        for controller in BOTH {
            for button in mapped {
                let spot = spot(controller, button)
                    .unwrap_or_else(|| panic!("{controller:?} {button:?} has no place"));
                let art = art(controller, spot.view);
                assert!(spot.x >= spot.half_width && spot.x + spot.half_width < art.width);
                assert!(spot.y >= spot.half_height && spot.y + spot.half_height < art.height);
            }
        }
    }

    #[test]
    fn the_xbox_drawing_carries_no_logo() {
        let art = art(Controller::Xbox, View::Face);
        assert_eq!(art.rgba.len(), art.width * art.height * 4);
        // Inside the ring of the middle button, where the trademark was.
        for y in 51..88 {
            for x in 342..379 {
                let from_centre = (x as i32 - 360).pow(2) + (y as i32 - 69).pow(2);
                if from_centre < 18 * 18 {
                    assert!(art.rgba[(y * art.width + x) * 4 + 3] < 16, "ink at {x},{y}");
                }
            }
        }
    }
}
