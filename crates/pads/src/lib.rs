//! Game controllers, for the player (which plays with them) and the launcher (which maps their buttons).
pub mod drawing;
pub mod native_pad;

use gilrs::{Button, EventType, Gilrs};
use native_pad::Snapshot;
use settings::Controller;
use std::time::SystemTime;

/// The buttons that went down from what each controller held before (`before`, by identity) to what they hold now,
/// which becomes the next `before`. A controller seen for the first time starts from nothing held.
pub fn fresh(before: &mut Vec<Snapshot>, now: Vec<Snapshot>) -> Vec<Button> {
    let mut down = Vec::new();
    for snapshot in &now {
        let empty = Snapshot::default();
        let past = before
            .iter()
            .find(|b| b.identity == snapshot.identity)
            .unwrap_or(&empty);
        down.extend(
            native_pad::changes(past, snapshot)
                .into_iter()
                .filter(|(_, pressed)| *pressed)
                .map(|(button, _)| button),
        );
    }
    *before = now;
    down
}

/// Whether a press made at `at` counts when only presses from `since` on are wanted (all of them when there is no
/// such time). gilrs stamps each event when the system made it, so a press made before the boundary is refused even if
/// it reaches us after it.
pub fn counts(at: SystemTime, since: Option<SystemTime>) -> bool {
    since.is_none_or(|since| at >= since)
}

/// The controllers connected, and what is pressed on them.
pub struct Pads {
    devices: Option<Gilrs>,
    natives: Vec<Snapshot>,
    since: Option<SystemTime>,
}

impl Pads {
    /// Starts looking at the controllers; with none to look at, it just never sees a button.
    pub fn open() -> Pads {
        Pads {
            devices: Gilrs::new().ok(),
            natives: Vec::new(),
            since: None,
        }
    }

    /// From now on only presses made after this call count: what was pressed before it, even if it has not reached us
    /// yet, is forgotten, and so are the buttons held now.
    pub fn arm(&mut self) {
        self.since = Some(SystemTime::now());
        let _ = self.pressed();
    }

    /// The buttons pressed since the last call, from any controller.
    pub fn pressed(&mut self) -> Vec<Button> {
        let natives = native_pad::read();
        let mut down = fresh(&mut self.natives, natives);
        let native_count = self.natives.len();
        let Some(devices) = self.devices.as_mut() else {
            return down;
        };
        while let Some(event) = devices.next_event() {
            let vendor = devices.gamepad(event.id).vendor_id();
            if let EventType::ButtonPressed(button, _) = event.event {
                // An Xbox pad on macOS is read through the system's framework above: gilrs hears nothing real of it.
                if !native_pad::ignore_gilrs(vendor, native_count) && counts(event.time, self.since)
                {
                    down.push(button);
                }
            }
        }
        down
    }

    /// The drawing, and so the button names, of the controller connected: an Xbox one the system's framework reads,
    /// else the first `gilrs` knows. None when there is no controller.
    pub fn controller(&self) -> Option<Controller> {
        if !self.natives.is_empty() {
            return Some(Controller::Xbox);
        }
        self.devices
            .as_ref()?
            .gamepads()
            .find(|(_, pad)| pad.is_connected())
            .map(|(_, pad)| Controller::of(pad.name(), pad.vendor_id()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(identity: usize, held: &[Button]) -> Snapshot {
        Snapshot {
            identity,
            held: held.to_vec(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn a_button_is_reported_once_when_it_goes_down_and_not_while_it_is_held() {
        let mut before = Vec::new();
        assert_eq!(
            fresh(&mut before, vec![holding(1, &[Button::South])]),
            [Button::South]
        );
        assert_eq!(fresh(&mut before, vec![holding(1, &[Button::South])]), []);
        assert_eq!(
            fresh(
                &mut before,
                vec![holding(1, &[Button::South, Button::East])]
            ),
            [Button::East]
        );
        assert_eq!(fresh(&mut before, vec![holding(1, &[])]), []);
        assert_eq!(
            fresh(&mut before, vec![holding(1, &[Button::South])]),
            [Button::South]
        );
    }

    #[test]
    fn each_controller_is_compared_with_its_own_past() {
        let mut before = vec![holding(1, &[Button::South]), holding(2, &[])];
        // The second one presses what the first holds: that is new for it.
        let down = fresh(
            &mut before,
            vec![holding(1, &[Button::South]), holding(2, &[Button::South])],
        );
        assert_eq!(down, [Button::South]);
        // The first is unplugged: the second stays what it was.
        assert_eq!(fresh(&mut before, vec![holding(2, &[Button::South])]), []);
        assert_eq!(before.len(), 1);
    }

    #[test]
    fn a_press_made_before_the_boundary_is_refused_even_if_it_arrives_after() {
        use std::time::Duration;
        let boundary = SystemTime::now();
        let before = boundary - Duration::from_millis(5);
        let after = boundary + Duration::from_millis(5);
        assert!(!counts(before, Some(boundary)));
        assert!(counts(boundary, Some(boundary)));
        assert!(counts(after, Some(boundary)));
        assert!(counts(before, None), "with no boundary everything counts");
    }
}
