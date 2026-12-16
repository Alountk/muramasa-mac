//! Xbox controllers through Apple's GameController framework. macOS gives the buttons of an Xbox pad to that
//! framework and nothing to the HID interface `gilrs` reads (the pad connects and then stays silent), so the player
//! reads those pads here and ignores what `gilrs` says of them.
use gilrs::Button;

/// Microsoft's maker id: the controllers read here, as `gilrs` reports it.
pub const MICROSOFT: u16 = 0x045e;

/// What a controller holds at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Which controller this is, for as long as it is connected (its position in the system's list is not: it
    /// moves when another one is unplugged).
    pub identity: usize,
    pub held: Vec<Button>,
    /// Left stick x and y, right stick x and y, each from -1 to 1 with up positive, as `gilrs` gives them.
    pub sticks: [f32; 4],
}

/// The buttons that went down (true) or up (false) from one snapshot to the next.
pub fn changes(before: &Snapshot, now: &Snapshot) -> Vec<(Button, bool)> {
    let up = before.held.iter().filter(|b| !now.held.contains(b));
    let down = now.held.iter().filter(|b| !before.held.contains(b));
    up.map(|b| (*b, false))
        .chain(down.map(|b| (*b, true)))
        .collect()
}

/// Whether what `gilrs` says of a controller is left out, because the system's framework is read for it instead.
/// Only when that framework has an Xbox controller to read: a Microsoft pad it does not cover keeps `gilrs`.
pub fn ignore_gilrs(vendor: Option<u16>, native_pads: usize) -> bool {
    cfg!(target_os = "macos") && vendor == Some(MICROSOFT) && native_pads > 0
}

/// What each Xbox controller macOS knows of holds now, in the order the system lists them.
#[cfg(target_os = "macos")]
pub fn read() -> Vec<Snapshot> {
    use objc2_game_controller::{GCController, GCDevice};
    let mut all = Vec::new();
    // SAFETY: calls into Apple's GameController framework on the main thread (the window's), with the objects it
    // hands out.
    unsafe {
        for controller in GCController::controllers() {
            let xbox = controller
                .productCategory()
                .to_string()
                .to_ascii_lowercase()
                .contains("xbox");
            let Some(pad) = controller.extendedGamepad().filter(|_| xbox) else {
                continue;
            };
            // The framework keeps one object for a controller as long as it is connected.
            let identity = std::ptr::from_ref::<GCController>(&controller) as usize;
            let mut held = Vec::new();
            let mut hold = |down: bool, button: Button| {
                if down {
                    held.push(button);
                }
            };
            hold(pad.buttonA().isPressed(), Button::South);
            hold(pad.buttonB().isPressed(), Button::East);
            hold(pad.buttonX().isPressed(), Button::West);
            hold(pad.buttonY().isPressed(), Button::North);
            let dpad = pad.dpad();
            hold(dpad.up().isPressed(), Button::DPadUp);
            hold(dpad.down().isPressed(), Button::DPadDown);
            hold(dpad.left().isPressed(), Button::DPadLeft);
            hold(dpad.right().isPressed(), Button::DPadRight);
            hold(pad.leftShoulder().isPressed(), Button::LeftTrigger);
            hold(pad.rightShoulder().isPressed(), Button::RightTrigger);
            hold(pad.leftTrigger().isPressed(), Button::LeftTrigger2);
            hold(pad.rightTrigger().isPressed(), Button::RightTrigger2);
            if let Some(thumb) = pad.leftThumbstickButton() {
                hold(thumb.isPressed(), Button::LeftThumb);
            }
            if let Some(thumb) = pad.rightThumbstickButton() {
                hold(thumb.isPressed(), Button::RightThumb);
            }
            // Menu is the small button on the right, like Options; View (the framework's "options") the left, like Share.
            hold(pad.buttonMenu().isPressed(), Button::Start);
            // The Xbox button: with the system's gesture claimed, it opens the menu.
            if let Some(home) = pad.buttonHome() {
                hold(home.isPressed(), Button::Mode);
            }
            if let Some(view) = pad.buttonOptions() {
                hold(view.isPressed(), Button::Select);
            }
            let (left, right) = (pad.leftThumbstick(), pad.rightThumbstick());
            all.push(Snapshot {
                identity,
                held,
                sticks: [
                    left.xAxis().value(),
                    left.yAxis().value(),
                    right.xAxis().value(),
                    right.yAxis().value(),
                ],
            });
        }
    }
    all
}

#[cfg(not(target_os = "macos"))]
pub fn read() -> Vec<Snapshot> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holding(held: &[Button]) -> Snapshot {
        Snapshot {
            held: held.to_vec(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn what_went_down_or_up_between_two_snapshots_is_reported() {
        let rest = holding(&[]);
        let a = holding(&[Button::South]);
        let ab = holding(&[Button::South, Button::East]);
        assert_eq!(changes(&rest, &a), [(Button::South, true)]);
        assert_eq!(changes(&a, &ab), [(Button::East, true)]);
        assert_eq!(changes(&ab, &rest).len(), 2);
        assert!(changes(&ab, &rest).contains(&(Button::South, false)));
        assert!(changes(&ab, &rest).contains(&(Button::East, false)));
        assert_eq!(changes(&ab, &ab), []);
    }

    #[test]
    fn gilrs_is_left_out_only_for_a_microsoft_pad_while_the_framework_has_one() {
        let on_a_mac = cfg!(target_os = "macos");
        assert_eq!(ignore_gilrs(Some(MICROSOFT), 1), on_a_mac);
        assert!(!ignore_gilrs(Some(MICROSOFT), 0));
        assert!(!ignore_gilrs(Some(0x054c), 1));
        assert!(!ignore_gilrs(None, 1));
    }

    #[test]
    fn a_stick_that_moves_changes_no_button() {
        let mut moved = holding(&[]);
        moved.sticks[1] = 0.8;
        assert_eq!(changes(&holding(&[]), &moved), []);
    }
}
