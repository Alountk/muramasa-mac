//! The textures that carry text are drawn again, larger, as they are decoded: the serif font ([`crate::font`]) and
//! the brush lettering ([`crate::lettering`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::{
    is_brush_atlas, is_font_atlas, is_lettering, redraw_brush_atlas, redraw_font_atlas,
    redraw_lettering, Font, Texture,
};

/// The font installed with [`sharpen_text_with`].
static FONT: OnceLock<Font> = OnceLock::new();
/// The font installed with [`sharpen_brush_with`].
static BRUSH: OnceLock<Font> = OnceLock::new();
/// Whether the installed font is in use ([`show_sharp_text`]), and how many times that has changed.
static SHOWN: AtomicBool = AtomicBool::new(true);
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// The textures redrawn so far, the oldest first, by the hash of their decoded pixels (so that the same bytes read
/// another way are drawn anew): the texture cache is per thread and starts again when it is full, and the drawing is
/// not done twice.
static REDRAWN: Mutex<Vec<(Key, Texture)>> = Mutex::new(Vec::new());
/// The redrawn textures kept at most this many bytes (a 1024 x 1024 atlas redrawn is 64 MB).
const KEPT_BYTES: usize = 256 << 20;

/// The hash of a texture's decoded pixels, and its size.
type Key = (u64, usize, usize);

/// The texture decoder hands out the game's text redrawn: its serif font with `font`, and its brush lettering with a
/// sharper outline. Call it before any texture is decoded (a thread that has decoded one already keeps what it has).
/// The first call wins.
pub fn sharpen_text_with(font: Font) {
    let _ = FONT.set(font);
}

/// The game's brush font is drawn with `font`. Without one it is only enlarged. As [`sharpen_text_with`], which
/// switches the redrawing on; the first call wins.
pub fn sharpen_brush_with(font: Font) {
    let _ = BRUSH.set(font);
}

/// Switches the redrawn text on or off while the game runs (it is on once a font is installed). Textures decoded
/// from here on follow, those already decoded included.
pub fn show_sharp_text(show: bool) {
    if SHOWN.swap(show, Ordering::Relaxed) != show {
        CHANGES.fetch_add(1, Ordering::Release);
    }
}

/// Counts the switches of [`show_sharp_text`]: a cache of decoded textures from an earlier count is out of date.
pub(crate) fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}

/// Whether text is being redrawn: a font is installed and switched on.
pub(crate) fn is_on() -> bool {
    FONT.get().is_some() && SHOWN.load(Ordering::Relaxed)
}

/// `texture`, or its redrawn form when it carries text and the text is being redrawn.
pub(crate) fn sharpened(texture: Texture) -> Texture {
    let Some(font) = FONT.get().filter(|_| is_on()) else {
        return texture;
    };
    let brush = is_brush_atlas(&texture);
    let serif = !brush && is_font_atlas(&texture);
    if !brush && !serif && !is_lettering(&texture) {
        return texture;
    }
    let pixels = crate::texture::fingerprint(&texture.rgba);
    let key = (pixels, texture.width, texture.height);
    let mut redrawn = REDRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, big)) = redrawn.iter().find(|(k, _)| *k == key) {
        // The filter is the caller's, not the one the texture was first bound with.
        return Texture {
            linear: texture.linear,
            ..big.clone()
        };
    }
    let big = if brush {
        redraw_brush_atlas(&texture, BRUSH.get())
    } else if serif {
        redraw_font_atlas(&texture, Some(font))
    } else {
        redraw_lettering(&texture)
    };
    redrawn.push((key, big.clone()));
    while redrawn.len() > 1 && redrawn.iter().map(|(_, t)| t.rgba.len()).sum::<usize>() > KEPT_BYTES
    {
        redrawn.remove(0);
    }
    big
}
