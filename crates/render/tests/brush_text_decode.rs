//! The brush font comes out of the texture decoder drawn with the brush font installed for it, never with the serif.
//! A test of its own: the installed fonts are for the whole process.

use loader::Memory;
use render::{
    decode_texture, redraw_brush_atlas, sharpen_brush_with, sharpen_text_with, Font, Texture,
};

const ADDRESS: u32 = 0x10_0000;
const BRUSH: &[u8] = include_bytes!("../../player/assets/YujiBoku-latin.ttf");

#[test]
fn the_brush_font_is_not_drawn_with_the_serif() {
    let mut rgba = vec![0u8; 1024 * 1024 * 4];
    for (column, row, [x0, y0, x1, y1]) in [
        (14, 0, [13, 21, 18, 26]),
        (13, 0, [11, 16, 20, 20]),
        (9, 1, [13, 8, 19, 25]),
        (13, 1, [7, 8, 26, 25]),
        (31, 1, [8, 26, 24, 29]),
    ] {
        for y in y0..y1 {
            for x in x0..x1 {
                let at = ((row * 32 + y) * 1024 + column * 32 + x) * 4;
                rgba[at..at + 4].copy_from_slice(&[255; 4]);
            }
        }
    }
    let mut memory = Memory::default();
    memory.map(ADDRESS, 4 << 20).unwrap();
    memory.write(ADDRESS, &rgba).unwrap();
    let font = || Font::new(BRUSH.to_vec()).expect("a font");
    sharpen_text_with(font());
    sharpen_brush_with(font());
    let words = [0, 3 << 29 | 0x0c << 24 | 1023 << 12 | 1023, ADDRESS, 0];
    let decoded = decode_texture(words, &memory).unwrap();
    let original = Texture {
        width: 1024,
        height: 1024,
        rgba: rgba.into(),
        linear: false,
    };
    assert!(decoded.rgba == redraw_brush_atlas(&original, Some(&font())).rgba);
}
