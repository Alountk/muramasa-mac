//! What the player draws that is not the menu's text: the controller drawings (shared with the launcher, in `pads`) and
//! the logo.
use paint::Art;

pub use pads::drawing::{art, lit, replacement, spot, Controller, View};

/// The "Muramasa Mac" logo: the first of the five the project owner made.
pub fn logo() -> Art {
    Art::from_png(include_bytes!("../assets/logo.png")).expect("a drawing built into the player")
}
