//! The game's brush lettering, enlarged.
//!
//! Titles, menu entries and the large kanji are pictures: white shapes whose outline lives in the alpha channel,
//! some with a black line drawn round them (the names of blades and abilities), packed into atlases made for a
//! 960 x 544 screen. In a window several times that, plain filtering blurs them. So the
//! alpha is enlarged four times (Catmull-Rom) and its edge made steeper. It is not smoothed and cut at a level: that
//! looks cleaner on the large kanji but erases the thin strokes of the small words. Where the original has no hard
//! edge (a glow, a fade) the plain enlargement is kept.

use crate::Texture;

const SCALE: usize = 4;
/// The smallest and largest side looked at: smaller textures are icons, larger ones are not lettering.
const SIDES: std::ops::RangeInclusive<usize> = 256..=1024;
/// How much steeper the edge is made, and the alpha that comes out half solid: a little under half, so that thin
/// strokes gain weight and do not lose it.
const STEEPER: f32 = 1.7;
const HALF: f32 = 0.45;
/// How much steeper the line between a letter and its black outline is made.
const CONTRAST: f32 = 2.0;
/// A tile is the unit of work, in texels of the original.
const TILE: usize = 32;

/// Whether the texture is brush lettering: of a fair size, partly empty and, where it is not, either all but white and
/// mostly solid (a glow is faint nearly everywhere), or white with black round it.
pub fn is_lettering(texture: &Texture) -> bool {
    let (w, h) = (texture.width, texture.height);
    if !SIDES.contains(&w) || !SIDES.contains(&h) || texture.rgba.len() != w * h * 4 {
        return false;
    }
    let (mut visible, mut white, mut black, mut grey, mut solid) = (0usize, 0, 0, 0, 0);
    for p in texture.rgba.chunks_exact(4) {
        if p[3] > 16 {
            visible += 1;
            white += usize::from(p[..3].iter().all(|&c| c > 230));
            black += usize::from(p[..3].iter().all(|&c| c < 60));
            grey += usize::from(is_grey(p));
            solid += usize::from(p[3] > 200);
        }
    }
    let all = w * h;
    let plain = white * 100 >= visible * 98 && solid * 100 >= visible * 45;
    // Much of the in-between is the softening of the line between the two.
    let outlined = grey * 100 >= visible * 98
        && white * 100 >= visible * 15
        && black * 100 >= visible * 15
        && (white + black) * 100 >= visible * 50
        && solid * 100 >= visible * 70;
    visible * 20 >= all && visible * 10 <= all * 9 && (plain || outlined)
}

fn is_grey(p: &[u8]) -> bool {
    p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) <= 16
}

/// The Catmull-Rom weights of the four texels around a point `t` of the way from the second to the third.
pub(crate) fn weights(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        0.5 * (-t3 + 2.0 * t2 - t),
        0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
        0.5 * (-3.0 * t3 + 4.0 * t2 + t),
        0.5 * (t3 - t2),
    ]
}

/// The texel of the original at (`x`, `y`), the border repeated beyond it.
fn texel(texture: &Texture, x: isize, y: isize) -> &[u8] {
    let x = x.clamp(0, texture.width as isize - 1) as usize;
    let y = y.clamp(0, texture.height as isize - 1) as usize;
    &texture.rgba[(y * texture.width + x) * 4..][..4]
}

/// Where a pixel of the result falls in the original: the texel before it and how far past that texel's centre.
fn source(pixel: isize) -> (isize, f32) {
    let at = (pixel as f32 + 0.5) / SCALE as f32 - 0.5;
    (at.floor() as isize, at - at.floor())
}

/// The plain enlargement of the alpha over `w` x `h` pixels of the result starting at `first`: across each row of
/// texels that is needed, then down.
fn enlarged_alpha(texture: &Texture, first: (isize, isize), w: usize, h: usize) -> Vec<f32> {
    let taps = |pixel: isize| {
        let (texel, past) = source(pixel);
        (texel - 1, weights(past))
    };
    let columns: Vec<_> = (0..w as isize).map(|x| taps(first.0 + x)).collect();
    let top = taps(first.1).0;
    let rows = (taps(first.1 + h as isize - 1).0 - top) as usize + 4;
    let mut across = vec![0.0f32; w * rows];
    for (y, line) in across.chunks_exact_mut(w).enumerate() {
        for (out, (x, k)) in line.iter_mut().zip(&columns) {
            *out = (0..4)
                .map(|i| f32::from(texel(texture, x + i as isize, top + y as isize)[3]) * k[i])
                .sum::<f32>()
                / 255.0;
        }
    }
    let mut soft = vec![0.0f32; w * h];
    for (y, line) in soft.chunks_exact_mut(w).enumerate() {
        let (row, k) = taps(first.1 + y as isize);
        let row = (row - top) as usize;
        for (i, k) in k.iter().enumerate() {
            let from = &across[(row + i) * w..][..w];
            for (out, v) in line.iter_mut().zip(from) {
                *out += v * k;
            }
        }
        for out in line {
            *out = out.clamp(0.0, 1.0);
        }
    }
    soft
}

/// How hard an edge the original has at a texel, from 0 to 1: by the spread of the alpha around it.
fn hardness(texture: &Texture, x: isize, y: isize) -> f32 {
    let (mut low, mut high) = (255u8, 0u8);
    for j in -1..=1 {
        for i in -1..=1 {
            let a = texel(texture, x + i, y + j)[3];
            (low, high) = (low.min(a), high.max(a));
        }
    }
    ((f32::from(high - low) / 255.0 - 0.55) / 0.25).clamp(0.0, 1.0)
}

/// The colour at a pixel of the result: that of the texels around, each counting as much as it shows (white where
/// none does). Between white and black the change is made steeper, as the edge is.
fn colour(texture: &Texture, x: usize, y: usize) -> [u8; 3] {
    let (ix, fx) = source(x as isize);
    let (iy, fy) = source(y as isize);
    let around = [
        (texel(texture, ix, iy), (1.0 - fx) * (1.0 - fy)),
        (texel(texture, ix + 1, iy), fx * (1.0 - fy)),
        (texel(texture, ix, iy + 1), (1.0 - fx) * fy),
        (texel(texture, ix + 1, iy + 1), fx * fy),
    ];
    // Nearly always the case, and not worth the arithmetic.
    if around.iter().all(|(p, _)| p[..3] == [255; 3]) {
        return [255; 3];
    }
    let mut sum = [0.0f32; 3];
    let mut total = 0.0;
    for (p, weight) in around {
        let weight = weight * f32::from(p[3]);
        total += weight;
        for (c, v) in sum.iter_mut().zip(p) {
            *c += f32::from(*v) * weight;
        }
    }
    if total > 0.0 {
        let mixed = sum.map(|c| (c / total).round() as u8);
        if is_grey(&mixed) {
            mixed.map(|c| ((f32::from(c) - 127.5) * CONTRAST + 127.5).clamp(0.0, 255.0) as u8)
        } else {
            mixed
        }
    } else {
        [255; 3]
    }
}

/// Draws the tile whose first texel is (`left`, `top`) into `strip`, the rows of the result that its row of tiles
/// covers.
fn redraw_tile(texture: &Texture, left: usize, top: usize, strip: &mut [u8]) {
    let across = TILE.min(texture.width - left);
    let down = TILE.min(texture.height - top);
    // Nothing near the tile is visible: it stays clear.
    let near = 2;
    let empty = (-near..down as isize + near).all(|y| {
        (-near..across as isize + near)
            .all(|x| texel(texture, left as isize + x, top as isize + y)[3] == 0)
    });
    if empty {
        return;
    }
    let w = across * SCALE;
    let first = ((left * SCALE) as isize, (top * SCALE) as isize);
    let soft = enlarged_alpha(texture, first, w, down * SCALE);
    let hard: Vec<f32> = (0..across * down)
        .map(|i| {
            hardness(
                texture,
                (left + i % across) as isize,
                (top + i / across) as isize,
            )
        })
        .collect();
    let side = texture.width * SCALE;
    for y in 0..down * SCALE {
        for x in 0..across * SCALE {
            let hard = hard[(y / SCALE) * across + x / SCALE];
            let soft = soft[y * w + x];
            let sharp = ((soft - HALF) * STEEPER + 0.5).clamp(0.0, 1.0);
            let alpha = soft + (sharp - soft) * hard;
            let out = &mut strip[(y * side + left * SCALE + x) * 4..][..4];
            let alpha = (alpha * 255.0).round() as u8;
            if alpha > 0 {
                out[..3].copy_from_slice(&colour(texture, left * SCALE + x, top * SCALE + y));
            }
            out[3] = alpha;
        }
    }
}

/// The texture at four times its size. `texture` must be one [`is_lettering`] accepts. The game waits for this, so
/// the rows of tiles are shared among the processor's cores.
pub fn redraw_lettering(texture: &Texture) -> Texture {
    let (width, height) = (texture.width * SCALE, texture.height * SCALE);
    let mut rgba = [255u8, 255, 255, 0].repeat(width * height);
    crate::parallel_strips(&mut rgba, width * TILE * SCALE * 4, |row, strip| {
        for left in (0..texture.width).step_by(TILE) {
            redraw_tile(texture, left, row * TILE, strip);
        }
    });
    Texture {
        width,
        height,
        rgba: rgba.into(),
        linear: texture.linear,
    }
}
