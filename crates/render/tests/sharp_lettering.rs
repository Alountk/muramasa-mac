//! The brush lettering (white shapes whose outline is in the alpha) is enlarged with a sharper outline that keeps its
//! thin strokes.

use render::{is_lettering, redraw_lettering, Texture};

const SIDE: usize = 256;

/// A white texture whose alpha is `alpha(x, y)`.
fn white(side: usize, alpha: impl Fn(usize, usize) -> u8) -> Texture {
    let rgba: Vec<u8> = (0..side * side)
        .flat_map(|i| [255, 255, 255, alpha(i % side, i / side)])
        .collect();
    Texture {
        width: side,
        height: side,
        rgba: rgba.into(),
        linear: true,
    }
}

fn in_box(x: usize, y: usize, [x0, y0, x1, y1]: [usize; 4]) -> bool {
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

/// A solid block, a triangle with a stair-stepped slope, and a soft ramp like a glow.
fn lettering() -> Texture {
    white(SIDE, |x, y| {
        let block = in_box(x, y, [20, 20, 120, 100]);
        let triangle = in_box(x, y, [20, 140, 120, 240]) && x - 20 < (y - 140);
        if block || triangle {
            255
        } else if in_box(x, y, [180, 40, 244, 100]) {
            ((x - 180) * 4) as u8
        } else {
            0
        }
    })
}

fn alpha(t: &Texture, x: usize, y: usize) -> u8 {
    t.rgba[(y * t.width + x) * 4 + 3]
}

#[test]
fn white_shapes_on_nothing_are_lettering() {
    assert!(is_lettering(&lettering()));
}

#[test]
fn pictures_glows_and_small_textures_are_not() {
    let mut coloured = lettering();
    coloured.rgba = coloured
        .rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], 40, 40, p[3]])
        .collect::<Vec<_>>()
        .into();
    assert!(!is_lettering(&coloured), "a coloured picture");
    let glow = white(SIDE, |x, y| {
        let d = x.abs_diff(128).max(y.abs_diff(128));
        200usize.saturating_sub(d * 2) as u8
    });
    assert!(!is_lettering(&glow), "a soft glow");
    assert!(!is_lettering(&white(SIDE, |_, _| 255)), "a white sheet");
    assert!(!is_lettering(&white(SIDE, |_, _| 0)), "nothing at all");
    let small = white(
        64,
        |x, y| if in_box(x, y, [8, 8, 40, 40]) { 255 } else { 0 },
    );
    assert!(!is_lettering(&small), "a small texture");
}

#[test]
fn it_comes_out_four_times_the_size_and_still_white() {
    let big = redraw_lettering(&lettering());
    assert_eq!((big.width, big.height, big.linear), (1024, 1024, true));
    assert_eq!(alpha(&big, 280, 240), 255, "inside the block");
    assert_eq!(&big.rgba[(240 * 1024 + 280) * 4..][..3], [255; 3]);
    assert_eq!(alpha(&big, 600, 600), 0, "outside every shape");
}

#[test]
fn the_edge_of_a_shape_is_narrow() {
    let big = redraw_lettering(&lettering());
    // Across the block's left edge, at texel 20 (output 80).
    let between = (64..96)
        .filter(|&x| (20..=235).contains(&alpha(&big, x, 240)))
        .count();
    assert!((1..=3).contains(&between), "{between} pixels of edge");
}

#[test]
fn a_stair_stepped_slope_comes_out_smooth() {
    let big = redraw_lettering(&lettering());
    // Down the slope the edge moves one texel a row in steps of four output pixels; smoothed, it never jumps more
    // than two between one output row and the next.
    let edge = |y: usize| (80..480).rfind(|&x| alpha(&big, x, y) >= 128).unwrap();
    let positions: Vec<usize> = (640..880).map(edge).collect();
    let jump = positions
        .windows(2)
        .map(|w| w[0].abs_diff(w[1]))
        .max()
        .unwrap();
    assert!(jump <= 2, "the edge jumps {jump} pixels: {positions:?}");
}

#[test]
fn a_soft_ramp_stays_soft() {
    let big = redraw_lettering(&lettering());
    for texel in [190, 200, 212, 224, 234] {
        let want = (texel - 180) * 4;
        let got = usize::from(alpha(&big, texel * 4 + 2, 280));
        assert!(got.abs_diff(want) <= 6, "at {texel}: {got}, want {want}");
    }
}

#[test]
fn a_thin_faint_stroke_is_not_lost() {
    // The side of a small "o": one texel wide and not quite solid.
    let thin = white(SIDE, |x, y| {
        if in_box(x, y, [20, 20, 120, 100]) {
            255
        } else if in_box(x, y, [160, 20, 161, 100]) {
            190
        } else {
            0
        }
    });
    let big = redraw_lettering(&thin);
    let strongest = (632..656).map(|x| alpha(&big, x, 240)).max().unwrap();
    assert!(strongest >= 180, "the stroke came out at {strongest}");
}

/// A white block with a black outline eight texels wide, as the names of blades and abilities are drawn.
fn outlined() -> Texture {
    let mut texture = white(SIDE, |x, y| {
        if in_box(x, y, [20, 20, 200, 120]) {
            255
        } else {
            0
        }
    });
    texture.rgba = texture
        .rgba
        .chunks_exact(4)
        .enumerate()
        .flat_map(|(i, p)| {
            let inside = in_box(i % SIDE, i / SIDE, [28, 28, 192, 112]);
            let grey = if inside { 255 } else { 0 };
            [grey, grey, grey, p[3]]
        })
        .collect::<Vec<_>>()
        .into();
    texture
}

#[test]
fn white_letters_with_a_black_outline_are_lettering() {
    assert!(is_lettering(&outlined()));
}

#[test]
fn a_black_or_a_grey_shape_is_not_lettering() {
    for grey in [0, 128] {
        let mut shape = outlined();
        shape.rgba = shape
            .rgba
            .chunks_exact(4)
            .flat_map(|p| [grey, grey, grey, p[3]])
            .collect::<Vec<_>>()
            .into();
        assert!(!is_lettering(&shape), "all at {grey}");
    }
}

#[test]
fn the_line_between_a_letter_and_its_outline_is_narrow() {
    let big = redraw_lettering(&outlined());
    // Across the inner edge of the left outline, at texel 28 (output 112).
    let between = (96..128)
        .filter(|&x| (20..=235).contains(&big.rgba[(280 * big.width + x) * 4]))
        .count();
    assert!((1..=2).contains(&between), "{between} pixels of edge");
}
