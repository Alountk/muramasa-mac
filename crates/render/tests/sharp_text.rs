//! The game's serif font atlas is recognised by its layout and redrawn at four times its size.

use render::{is_brush_atlas, is_font_atlas, redraw_brush_atlas, redraw_font_atlas, Texture};

const SIDE: usize = 1024;

/// Fills the texels `x0..x1` x `y0..y1` of the cell (`column`, `row`) with opaque white.
fn ink(rgba: &mut [u8], column: usize, row: usize, [x0, y0, x1, y1]: [usize; 4]) {
    for y in y0..y1 {
        for x in x0..x1 {
            let at = ((row * 32 + y) * SIDE + column * 32 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[255; 4]);
        }
    }
}

fn texture(rgba: Vec<u8>, side: usize) -> Texture {
    Texture {
        width: side,
        height: side,
        rgba: rgba.into(),
        linear: true,
    }
}

/// An atlas with blocks where the real one has `.`, `-`, `I`, `M` and `_` (code `c` is in column `(c - 32) % 32`
/// of row `(c - 32) / 32`), and one block in a cell that holds no Latin character.
fn atlas() -> Vec<u8> {
    let mut rgba = vec![0; SIDE * SIDE * 4];
    ink(&mut rgba, 14, 0, [13, 21, 18, 26]); // .
    ink(&mut rgba, 13, 0, [11, 16, 20, 20]); // -
    ink(&mut rgba, 9, 1, [13, 8, 19, 25]); // I
    ink(&mut rgba, 13, 1, [7, 8, 26, 25]); // M
    ink(&mut rgba, 31, 1, [8, 26, 24, 29]); // _
    ink(&mut rgba, 3, 20, [4, 4, 12, 28]); // not a Latin cell
    rgba
}

/// The box around the bright, opaque texels of a `side` x `side` square at (`left`, `top`).
fn bounds(t: &Texture, left: usize, top: usize, side: usize) -> Option<[usize; 4]> {
    let mut found: Option<[usize; 4]> = None;
    for y in 0..side {
        for x in 0..side {
            let p = &t.rgba[((top + y) * t.width + left + x) * 4..][..4];
            if u32::from(p[0]) * u32::from(p[3]) > 115 * 255 {
                let b = found.get_or_insert([x, y, x + 1, y + 1]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    found
}

fn near(got: [usize; 4], want: [usize; 4], slack: usize) {
    assert!(
        got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= slack),
        "got {got:?}, want {want:?} within {slack}"
    );
}

#[test]
fn the_font_atlas_is_known_by_its_layout() {
    assert!(is_font_atlas(&texture(atlas(), SIDE)));
}

#[test]
fn other_textures_are_not_taken_for_the_font() {
    assert!(!is_font_atlas(&texture(vec![0; SIDE * SIDE * 4], SIDE)));
    assert!(!is_font_atlas(&texture(vec![255; SIDE * SIDE * 4], SIDE)));
    assert!(!is_font_atlas(&texture(vec![0; 512 * 512 * 4], 512)));
    // A full stop as tall as the cell is not a full stop.
    let mut rgba = atlas();
    ink(&mut rgba, 14, 0, [13, 2, 18, 26]);
    assert!(!is_font_atlas(&texture(rgba, SIDE)));
}

#[test]
fn without_a_font_every_cell_is_enlarged_in_place() {
    let big = redraw_font_atlas(&texture(atlas(), SIDE), None);
    assert_eq!((big.width, big.height, big.linear), (4096, 4096, true));
    near(
        bounds(&big, 9 * 128, 128, 128).unwrap(),
        [52, 32, 76, 100],
        3,
    );
    near(
        bounds(&big, 3 * 128, 20 * 128, 128).unwrap(),
        [16, 16, 48, 112],
        3,
    );
    assert_eq!(bounds(&big, 0, 0, 128), None);
    // Transparent surroundings stay transparent.
    assert_eq!(big.rgba[3], 0);
}

#[test]
fn with_a_font_a_latin_glyph_fills_the_box_the_old_one_filled() {
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf")
    else {
        eprintln!("skipped: the system has no Times New Roman Bold");
        return;
    };
    let font = render::Font::new(bytes).expect("a font");
    let big = redraw_font_atlas(&texture(atlas(), SIDE), Some(&font));
    // I and M, drawn by the font, in the boxes of the blocks they replace.
    near(
        bounds(&big, 9 * 128, 128, 128).unwrap(),
        [52, 32, 76, 100],
        3,
    );
    near(
        bounds(&big, 13 * 128, 128, 128).unwrap(),
        [28, 32, 104, 100],
        3,
    );
    // Not a block any more: between the strokes of the M there is a gap at the top.
    let top_middle = ((128 + 36) * 4096 + 13 * 128 + 66) * 4;
    assert!(big.rgba[top_middle] < 100);
    // The glyph has a dark rim around it, so it reads over a bright picture.
    let left_of_i = &big.rgba[((128 + 34) * 4096 + 9 * 128 + 50) * 4..][..4];
    assert!(left_of_i[0] < 60 && left_of_i[3] > 150, "{left_of_i:?}");
    // A cell with no Latin character keeps its own shape.
    near(
        bounds(&big, 3 * 128, 20 * 128, 128).unwrap(),
        [16, 16, 48, 112],
        3,
    );
}

/// The Spanish translation puts `á` where the atlas had `¬` (and `í`, `é` where it had `{`, `}`): the cell holds the
/// very picture of the letter, wherever in the cell. It must be redrawn as that letter, not as the symbol.
#[test]
fn a_symbol_cell_holding_the_picture_of_an_accented_letter_is_redrawn_as_the_letter() {
    let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf")
    else {
        eprintln!("skipped: the system has no Times New Roman Bold");
        return;
    };
    let font = render::Font::new(bytes).expect("a font");
    let mut rgba = atlas();
    // á (code 225: column 1 of row 6): an accent over a body.
    ink(&mut rgba, 1, 6, [14, 8, 17, 11]);
    ink(&mut rgba, 1, 6, [10, 13, 19, 24]);
    // The same picture, one texel lower, in the cell of ¬ (code 172: column 12 of row 4).
    ink(&mut rgba, 12, 4, [14, 9, 17, 12]);
    ink(&mut rgba, 12, 4, [10, 14, 19, 25]);
    // Another picture in the cell of § (code 167: column 7 of row 4) stays the symbol.
    ink(&mut rgba, 7, 4, [10, 8, 19, 24]);
    let big = redraw_font_atlas(&texture(rgba, SIDE), Some(&font));
    let cell = |column: usize, row: usize, lower: usize| -> Vec<u8> {
        (0..100)
            .flat_map(|y| {
                let at = ((row * 128 + y + lower) * 4096 + column * 128) * 4;
                big.rgba[at..at + 128 * 4].to_vec()
            })
            .collect()
    };
    assert!(cell(12, 4, 4) == cell(1, 6, 0), "¬ is drawn as á");
    assert!(cell(7, 4, 0) != cell(1, 6, 0), "§ is not");
}

#[test]
fn bytes_that_are_no_font_are_refused() {
    assert!(render::Font::new(vec![0; 64]).is_none());
}

/// The serif's atlas: the same layout with a dark rim round a glyph.
fn rimmed_atlas() -> Vec<u8> {
    let mut rgba = atlas();
    for y in 0..7 {
        for x in 13..19 {
            let at = ((32 + y) * SIDE + 9 * 32 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    rgba
}

#[test]
fn a_font_atlas_with_no_dark_rim_is_the_brush_font() {
    assert!(is_brush_atlas(&texture(atlas(), SIDE)));
    assert!(!is_brush_atlas(&texture(rimmed_atlas(), SIDE)), "the serif");
    assert!(is_font_atlas(&texture(rimmed_atlas(), SIDE)));
    assert!(!is_brush_atlas(&texture(vec![0; SIDE * SIDE * 4], SIDE)));
}

#[test]
fn a_brush_glyph_fills_the_old_box_in_white_with_no_rim() {
    let font = render::Font::new(include_bytes!("../../player/assets/YujiBoku-latin.ttf").to_vec())
        .expect("a font");
    let big = redraw_brush_atlas(&texture(atlas(), SIDE), Some(&font));
    assert_eq!((big.width, big.height), (4096, 4096));
    near(
        bounds(&big, 9 * 128, 128, 128).unwrap(),
        [52, 32, 76, 100],
        3,
    );
    // The game draws the shadow itself.
    assert!(big
        .rgba
        .chunks_exact(4)
        .all(|p| p[3] == 0 || p[..3] == [255; 3]));
    // Drawn by the font: the block that stood for the M has gaps now.
    let m = 13 * 128;
    let gaps = (32..100)
        .flat_map(|y| (m + 28..m + 104).map(move |x| ((128 + y) * 4096 + x) * 4 + 3))
        .filter(|&at| big.rgba[at] < 128)
        .count();
    assert!(gaps > 500, "{gaps}");
}
