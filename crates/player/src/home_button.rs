//! macOS opens its Games app when a controller's PlayStation or Xbox button is pressed. An application in front may
//! claim the button instead (`GCControllerElement.preferredSystemGestureState`), and the player does: it opens the
//! settings menu. Whether the system gives way is the user's setting in System Settings, Game Controllers.

/// Claims the button on every controller macOS knows of, and returns how many were claimed. Controllers show up
/// some time after the application starts and whenever one is connected, so this is called again and again.
#[cfg(target_os = "macos")]
pub fn claim() -> usize {
    use objc2_game_controller::{GCController, GCInputButtonHome, GCSystemGestureState};
    let mut claimed = 0;
    // SAFETY: calls into Apple's GameController framework on the main thread (the window's), with the objects it
    // hands out.
    unsafe {
        // The framework's name for the button; absent on a macOS without it.
        let Some(name) = GCInputButtonHome else {
            return 0;
        };
        for controller in GCController::controllers() {
            let buttons = controller.physicalInputProfile().buttons();
            if let Some(home) = buttons.objectForKey(name) {
                if home.preferredSystemGestureState() != GCSystemGestureState::Disabled {
                    home.setPreferredSystemGestureState(GCSystemGestureState::Disabled);
                }
                claimed += 1;
            }
        }
    }
    claimed
}

#[cfg(not(target_os = "macos"))]
pub fn claim() -> usize {
    0
}
