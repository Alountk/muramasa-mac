//! The icon the Dock shows while the player runs.
//!
//! The player is a bare executable, not an application bundle, so the Dock would show the generic one: the icon is
//! handed to the running application instead.

/// Shows the logo as the icon of the application in the Dock. Does nothing off macOS, or off the main thread.
pub fn show_icon() {
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread;
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::{MainThreadMarker, NSData};

        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let data = NSData::with_bytes(include_bytes!("../assets/app-icon.png"));
        if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
            // SAFETY: called on the main thread, with an image that stays alive for the call.
            unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&image)) };
        }
    }
}
