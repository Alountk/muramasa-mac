//! The names the system gives the screens, as System Settings shows them ("LG FULL HD", "Built-in Retina Display").
//! winit gives a Mac screen only "Monitor #" and its model number, which says nothing to whoever has to choose one.

/// The name among `screens` (each its display id and name) of the display `id`; none when it is not there or has none.
pub fn pick(screens: &[(u32, String)], id: u32) -> Option<String> {
    screens
        .iter()
        .find(|(screen, _)| *screen == id)
        .map(|(_, name)| name.clone())
        .filter(|name| !name.is_empty())
}

/// The name of the display `id` (winit's `native_id` of a monitor). It must be called from the main thread, which is
/// where a window's events are handled; from any other it finds nothing.
/// How a screen is listed: the system's name for it (winit's own where the system gives none), its size and its place.
/// The player and the launcher both list screens with this, so that what is chosen in one is found by the other.
pub fn describe(monitor: &winit::monitor::MonitorHandle) -> String {
    #[cfg(target_os = "macos")]
    let named = {
        use winit::platform::macos::MonitorHandleExtMacOS;
        name(monitor.native_id())
    };
    #[cfg(not(target_os = "macos"))]
    let named = None;
    let (size, at) = (monitor.size(), monitor.position());
    settings::describe_screen(
        named.or_else(|| monitor.name()),
        (size.width, size.height),
        (at.x, at.y),
    )
}

#[cfg(target_os = "macos")]
pub fn name(id: u32) -> Option<String> {
    use objc2_app_kit::NSScreen;
    use objc2_foundation::{MainThreadMarker, NSNumber, NSString};
    let mtm = MainThreadMarker::new()?;
    let key = NSString::from_str("NSScreenNumber");
    let mut screens = Vec::new();
    for screen in NSScreen::screens(mtm) {
        let description = screen.deviceDescription();
        let Some(number) = description.objectForKey(&key) else {
            continue;
        };
        // SAFETY: the value under "NSScreenNumber" is an NSNumber (Apple's documentation of `deviceDescription`).
        let number = unsafe { &*std::ptr::from_ref(&*number).cast::<NSNumber>() };
        screens.push((
            number.unsignedIntValue(),
            screen.localizedName().to_string(),
        ));
    }
    pick(&screens, id)
}

#[cfg(not(target_os = "macos"))]
pub fn name(_id: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_display_is_found_by_its_id() {
        let screens = vec![
            (1, "Built-in Retina Display".to_string()),
            (7, "LG FULL HD".to_string()),
            (9, String::new()),
        ];
        assert_eq!(pick(&screens, 7).as_deref(), Some("LG FULL HD"));
        assert_eq!(
            pick(&screens, 1).as_deref(),
            Some("Built-in Retina Display")
        );
        assert_eq!(pick(&screens, 2), None, "not there");
        assert_eq!(pick(&screens, 9), None, "a screen with no name has none");
    }
}
