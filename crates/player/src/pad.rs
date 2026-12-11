//! A game controller as the console's: which button stands for which, and where its sticks are. Reading the device
//! is the window's job; this is what its events mean.
use crate::menu::Press;
use gilrs::{Axis, Button};
use kernel::button;

/// How far a stick must leave the middle to count: a stick at rest is rarely exactly there.
const DEAD: f32 = 0.12;

/// The button of the console that a controller's button stands for, by where it is: `South` is the cross on a
/// PlayStation controller and A on an Xbox one. The console has one button on each shoulder, so both of the
/// controller's act as it. 0 for a button the console does not have.
pub fn button_for(pad: Button) -> u32 {
    match pad {
        Button::South => button::CROSS,
        Button::East => button::CIRCLE,
        Button::West => button::SQUARE,
        Button::North => button::TRIANGLE,
        Button::DPadUp => button::UP,
        Button::DPadDown => button::DOWN,
        Button::DPadLeft => button::LEFT,
        Button::DPadRight => button::RIGHT,
        Button::Start => button::START,
        Button::Select => button::SELECT,
        Button::LeftTrigger | Button::LeftTrigger2 => button::L1,
        Button::RightTrigger | Button::RightTrigger2 => button::R1,
        _ => 0,
    }
}

/// What a controller's button does in the settings menu.
pub fn press_for(pad: Button) -> Option<Press> {
    match pad {
        Button::DPadUp => Some(Press::Up),
        Button::DPadDown => Some(Press::Down),
        Button::DPadLeft => Some(Press::Left),
        Button::DPadRight => Some(Press::Right),
        Button::South => Some(Press::Confirm),
        Button::East | Button::Mode => Some(Press::Back),
        _ => None,
    }
}

/// What the controller holds right now.
#[derive(Default)]
pub struct Pad {
    held: Vec<Button>,
    /// Left X and Y, right X and Y, each from -1 to 1 with up positive.
    sticks: [f32; 4],
}

impl Pad {
    pub fn press(&mut self, pad: Button, down: bool) {
        self.held.retain(|b| *b != pad);
        if down {
            self.held.push(pad);
        }
    }

    pub fn tilt(&mut self, axis: Axis, value: f32) {
        let at = match axis {
            Axis::LeftStickX => 0,
            Axis::LeftStickY => 1,
            Axis::RightStickX => 2,
            Axis::RightStickY => 3,
            _ => return,
        };
        self.sticks[at] = value;
    }

    /// Lets go of the buttons; the sticks report where they are again at their next move.
    pub fn release(&mut self) {
        self.held.clear();
    }

    /// The console's buttons held.
    pub fn buttons(&self) -> u32 {
        self.held.iter().fold(0, |all, b| all | button_for(*b))
    }

    /// The sticks as the console reports them (`Kernel::live_sticks`): a byte an axis, 0x80 at rest, down and right
    /// towards 255.
    pub fn sticks(&self) -> u32 {
        let byte = |value: f32| {
            let value = if value.abs() < DEAD { 0.0 } else { value };
            ((value.clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8
        };
        let [lx, ly, rx, ry] = self.sticks;
        // The controller counts up as positive, the console as 0.
        u32::from_le_bytes([byte(lx), byte(-ly), byte(rx), byte(-ry)])
    }
}

/// Every controller connected, each with what it holds: one letting go, or leaving, takes nothing from another.
#[derive(Default)]
pub struct Pads(Vec<(usize, Pad)>);

impl Pads {
    /// The controller `id`, noted from its first event on.
    pub fn of(&mut self, id: usize) -> &mut Pad {
        let at = self
            .0
            .iter()
            .position(|(known, _)| *known == id)
            .unwrap_or_else(|| {
                self.0.push((id, Pad::default()));
                self.0.len() - 1
            });
        &mut self.0[at].1
    }

    pub fn remove(&mut self, id: usize) {
        self.0.retain(|(known, _)| *known != id);
    }

    pub fn release(&mut self) {
        self.0.iter_mut().for_each(|(_, pad)| pad.release());
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The buttons any of them holds.
    pub fn buttons(&self) -> u32 {
        self.0.iter().fold(0, |all, (_, pad)| all | pad.buttons())
    }

    /// Each axis from whichever controller has it furthest from the middle.
    pub fn sticks(&self) -> u32 {
        let mut out = Pad::default().sticks().to_le_bytes();
        for (_, pad) in &self.0 {
            for (axis, byte) in out.iter_mut().zip(pad.sticks().to_le_bytes()) {
                if byte.abs_diff(0x80) > axis.abs_diff(0x80) {
                    *axis = byte;
                }
            }
        }
        u32::from_le_bytes(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_controller_letting_go_or_leaving_takes_nothing_from_another() {
        let mut pads = Pads::default();
        assert_eq!(pads.sticks().to_le_bytes(), [0x80; 4]);
        pads.of(0).press(Button::South, true);
        pads.of(1).press(Button::South, true);
        pads.of(1).tilt(Axis::LeftStickX, 1.0);
        pads.of(0).press(Button::South, false);
        assert_eq!(pads.buttons(), button::CROSS);
        pads.remove(0);
        assert_eq!(pads.buttons(), button::CROSS);
        // The one at rest does not hide the one pushed.
        pads.of(2).tilt(Axis::LeftStickY, -1.0);
        assert_eq!(pads.sticks().to_le_bytes(), [255, 255, 0x80, 0x80]);
        pads.remove(1);
        assert_eq!(pads.buttons(), 0);
    }

    #[test]
    fn buttons_stand_where_they_are_on_the_console() {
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
            (Button::Mode, 0),
        ] {
            assert_eq!(button_for(pad), console, "{pad:?}");
        }
    }

    #[test]
    fn the_console_button_stays_held_while_either_shoulder_is() {
        let mut pad = Pad::default();
        pad.press(Button::LeftTrigger, true);
        pad.press(Button::LeftTrigger2, true);
        pad.press(Button::South, true);
        pad.press(Button::LeftTrigger2, false);
        assert_eq!(pad.buttons(), button::L1 | button::CROSS);
        pad.press(Button::LeftTrigger, false);
        assert_eq!(pad.buttons(), button::CROSS);
        pad.release();
        assert_eq!(pad.buttons(), 0);
    }

    #[test]
    fn sticks_come_out_as_the_console_reports_them() {
        let mut pad = Pad::default();
        assert_eq!(pad.sticks().to_le_bytes(), [0x80; 4]);
        // All the way left and up; the right one all the way right and down.
        pad.tilt(Axis::LeftStickX, -1.0);
        pad.tilt(Axis::LeftStickY, 1.0);
        pad.tilt(Axis::RightStickX, 1.0);
        pad.tilt(Axis::RightStickY, -1.0);
        assert_eq!(pad.sticks().to_le_bytes(), [0, 0, 255, 255]);
        // Part of the way is part of the way, and a hair off the middle is the middle.
        pad.tilt(Axis::LeftStickX, 0.5);
        pad.tilt(Axis::LeftStickY, 0.05);
        assert_eq!(pad.sticks().to_le_bytes()[..2], [191, 0x80]);
        pad.tilt(Axis::LeftStickX, 0.0);
        pad.tilt(Axis::RightStickX, 0.0);
        pad.tilt(Axis::RightStickY, 0.0);
        assert_eq!(pad.sticks().to_le_bytes(), [0x80; 4]);
    }

    #[test]
    fn the_menu_is_walked_with_the_directions_and_answered_with_cross_and_circle() {
        assert_eq!(press_for(Button::DPadUp), Some(Press::Up));
        assert_eq!(press_for(Button::DPadDown), Some(Press::Down));
        assert_eq!(press_for(Button::DPadLeft), Some(Press::Left));
        assert_eq!(press_for(Button::DPadRight), Some(Press::Right));
        assert_eq!(press_for(Button::South), Some(Press::Confirm));
        assert_eq!(press_for(Button::East), Some(Press::Back));
        assert_eq!(press_for(Button::Mode), Some(Press::Back));
        assert_eq!(press_for(Button::Start), None);
    }
}
