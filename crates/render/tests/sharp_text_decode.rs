//! Once a font is installed, the game's font atlas comes out of the texture decoder redrawn. A test of its own: the
//! installed font is for the whole process.

use loader::Memory;
use render::{decode_texture, sharpen_text_with, Font};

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
    // Any other texture is left as it is.
    assert_eq!(decode_texture(words(512), &memory).unwrap().width, 512);
}
