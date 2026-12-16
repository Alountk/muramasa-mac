//! Once a font is installed, the game's font atlas comes out of the texture decoder redrawn. A test of its own: the
//! installed font is for the whole process.

use loader::Memory;
use render::{decode_texture, sharpen_text_with, show_sharp_text, Font};

/// A linear `U8U8U8U8` texture of `side` x `side` texels at `ADDRESS`.
const ADDRESS: u32 = 0x10_0000;
fn words(side: u32) -> [u32; 4] {
    [
        0,
        3 << 29 | 0x0c << 24 | (side - 1) << 12 | (side - 1),
        ADDRESS,
        0,
    ]
}

/// The layout the decoder recognises: blocks where `.`, `-`, `I`, `M` and `_` are.
fn memory_with_atlas() -> Memory {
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
    // The dark rim of the serif; the brush font has none.
    for y in 0..7 {
        for x in 13..19 {
            let at = ((32 + y) * 1024 + 9 * 32 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    let mut memory = Memory::default();
    memory.map(ADDRESS, 4 << 20).unwrap();
    memory.write(ADDRESS, &rgba).unwrap();
    memory
}

#[test]
fn the_font_atlas_is_decoded_at_four_times_its_size_once_a_font_is_installed() {
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf")
    else {
        eprintln!("skipped: the system has no Times New Roman Bold");
        return;
    };
    let memory = memory_with_atlas();
    sharpen_text_with(Font::new(bytes).expect("a font"));
    let first = decode_texture(words(1024), &memory).unwrap();
    assert_eq!((first.width, first.height), (4096, 4096));
    // Drawn once: another thread, with a texture cache of its own, is handed the same pixels.
    let again = std::thread::spawn(|| decode_texture(words(1024), &memory_with_atlas()).unwrap())
        .join()
        .unwrap();
    assert!(std::sync::Arc::ptr_eq(&first.rgba, &again.rgba));
    // The same bytes bound with the bilinear filter: the same picture, filtered as asked.
    let [_, shape, address, swizzle] = words(1024);
    let filtered = decode_texture([0x1400, shape, address, swizzle], &memory).unwrap();
    assert!(filtered.linear && !first.linear);
    assert!(std::sync::Arc::ptr_eq(&first.rgba, &filtered.rgba));
    // The same bytes read with red and blue swapped are another picture.
    let mut tinted = memory_with_atlas();
    // A red texel in a cell that is only enlarged (column 3 of row 20).
    for y in 4..12 {
        for x in 4..12 {
            let at = ADDRESS + ((20 * 32 + y) * 1024 + 3 * 32 + x) * 4;
            tinted.write(at, &[255, 0, 0, 255]).unwrap();
        }
    }
    let at = ((20 * 128 + 32) * 4096 + 3 * 128 + 32) * 4;
    let red = decode_texture(words(1024), &tinted).unwrap();
    let blue = decode_texture([0, shape, address, 1 << 28], &tinted).unwrap();
    assert_eq!(&red.rgba[at..at + 3], [255, 0, 0]);
    assert_eq!(&blue.rgba[at..at + 3], [0, 0, 255]);
    // Brush lettering comes out larger too: white shapes on nothing.
    let mut lettering = vec![255u8; 256 * 256 * 4];
    for (i, texel) in lettering.chunks_exact_mut(4).enumerate() {
        texel[3] = if (i % 256) < 100 { 255 } else { 0 };
    }
    let mut other = Memory::default();
    other.map(ADDRESS, 4 << 20).unwrap();
    other.write(ADDRESS, &lettering).unwrap();
    assert_eq!(decode_texture(words(256), &other).unwrap().width, 1024);
    // Any other texture is left as it is.
    assert_eq!(decode_texture(words(512), &memory).unwrap().width, 512);
    // Switched off while running, a texture already decoded is the game's own again; switched back on, it is the
    // redrawn one, not drawn a second time.
    show_sharp_text(false);
    assert_eq!(decode_texture(words(1024), &memory).unwrap().width, 1024);
    show_sharp_text(true);
    let back = decode_texture(words(1024), &memory).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first.rgba, &back.rgba));
}
