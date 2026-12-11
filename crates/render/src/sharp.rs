//! The textures that carry text are drawn again, larger, as they are decoded: the serif font ([`crate::font`]) and
//! the brush lettering ([`crate::lettering`]).

use std::sync::{Mutex, OnceLock, PoisonError};

use crate::{is_font_atlas, is_lettering, redraw_font_atlas, redraw_lettering, Font, Texture};

/// The font installed with [`sharpen_text_with`].
static FONT: OnceLock<Font> = OnceLock::new();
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

/// Whether a font is installed, so text is being redrawn.
pub(crate) fn is_on() -> bool {
    FONT.get().is_some()
}

/// `texture`, or its redrawn form when it carries text and a font is installed.
pub(crate) fn sharpened(texture: Texture) -> Texture {
    let Some(font) = FONT.get() else {
        return texture;
    };
    let serif = is_font_atlas(&texture);
    if !serif && !is_lettering(&texture) {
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
    let big = if serif {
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
