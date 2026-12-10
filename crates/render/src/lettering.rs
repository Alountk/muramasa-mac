//! The game's brush lettering, enlarged.
//!
//! Titles, menu entries and the large kanji are pictures: white shapes whose outline lives in the alpha channel,
//! packed into atlases made for a 960 x 544 screen. In a window several times that, plain filtering blurs them, and
//! merely hardening the edge shows the stair steps of the original. So the alpha is enlarged four times (Catmull-Rom),
//! smoothed by well under one original texel, and cut at its half-way level with an edge a little over a pixel wide.
//! Where the original has no hard edge (a glow, a fade) the plain enlargement is kept.

use crate::Texture;

const SCALE: usize = 4;
/// The smallest and largest side looked at: smaller textures are icons, larger ones are not lettering.
const SIDES: std::ops::RangeInclusive<usize> = 256..=1024;
/// The spread of the smoothing, in pixels of the result.
const SIGMA: f32 = 2.2;
const REACH: usize = 6;
/// How wide the edge comes out, in pixels of the result.
const EDGE: f32 = 1.3;
/// The least slope taken for the outline, so that a nearly flat patch around the half-way level is not torn apart.
const FLAT: f32 = 0.035;
/// A tile is the unit of work, in texels of the original.
const TILE: usize = 32;
/// Pixels computed around a tile so that the smoothing and the slope are right up to its border.
const MARGIN: usize = REACH + 2;

/// Whether the texture is brush lettering: of a fair size, partly empty, all but white where it is not, and mostly
/// solid there (a glow is faint nearly everywhere).
pub fn is_lettering(texture: &Texture) -> bool {
    let (w, h) = (texture.width, texture.height);
    if !SIDES.contains(&w) || !SIDES.contains(&h) || texture.rgba.len() != w * h * 4 {
        return false;
    }
    let (mut visible, mut white, mut solid) = (0usize, 0usize, 0usize);
    for p in texture.rgba.chunks_exact(4) {
        if p[3] > 16 {
            visible += 1;
            white += usize::from(p[..3].iter().all(|&c| c > 230));
            solid += usize::from(p[3] > 200);
        }
    }
    let all = w * h;
    visible * 20 >= all
        && visible * 10 <= all * 9
        && white * 100 >= visible * 98
        && solid * 100 >= visible * 45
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

/// `soft` smoothed across and then down. The outermost [`REACH`] pixels are left at zero: they are never read.
fn smoothed(soft: &[f32], kernel: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut across = vec![0.0f32; w * h];
    for (line, from) in across.chunks_exact_mut(w).zip(soft.chunks_exact(w)) {
        for (i, k) in kernel.iter().enumerate() {
            for (out, v) in line[REACH..w - REACH].iter_mut().zip(&from[i..]) {
                *out += v * k;
            }
        }
    }
    let mut down = vec![0.0f32; w * h];
    for y in REACH..h - REACH {
        let line = &mut down[y * w..][..w];
        for (i, k) in kernel.iter().enumerate() {
            for (out, v) in line.iter_mut().zip(&across[(y + i - REACH) * w..][..w]) {
                *out += v * k;
            }
        }
    }
    down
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
/// none does).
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
        sum.map(|c| (c / total).round() as u8)
    } else {
        [255; 3]
    }
}

/// Draws the tile whose first texel is (`left`, `top`) into `strip`, the rows of the result that its row of tiles
/// covers.
fn redraw_tile(texture: &Texture, kernel: &[f32], left: usize, top: usize, strip: &mut [u8]) {
    let across = TILE.min(texture.width - left);
    let down = TILE.min(texture.height - top);
    // Nothing near the tile is visible: it stays clear.
    let near = MARGIN as isize / SCALE as isize + 2;
    let empty = (-near..down as isize + near).all(|y| {
        (-near..across as isize + near)
            .all(|x| texel(texture, left as isize + x, top as isize + y)[3] == 0)
    });
    if empty {
        return;
    }
    let (w, h) = (across * SCALE + 2 * MARGIN, down * SCALE + 2 * MARGIN);
    let first = (
        (left * SCALE) as isize - MARGIN as isize,
        (top * SCALE) as isize - MARGIN as isize,
    );
    let soft = enlarged_alpha(texture, first, w, h);
    let smooth = smoothed(&soft, kernel, w, h);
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
            let at = (y + MARGIN) * w + x + MARGIN;
            let hard = hard[(y / SCALE) * across + x / SCALE];
            let mut alpha = soft[at];
            if hard > 0.0 {
                let dx = (smooth[at + 1] - smooth[at - 1]) / 2.0;
                let dy = (smooth[at + w] - smooth[at - w]) / 2.0;
                let slope = (dx * dx + dy * dy).sqrt().max(FLAT);
                let sharp = ((smooth[at] - 0.5) / (slope * EDGE) + 0.5).clamp(0.0, 1.0);
                alpha += (sharp - alpha) * hard;
            }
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
    let mut kernel: Vec<f32> = (0..=2 * REACH)
        .map(|i| {
            let d = i as f32 - REACH as f32;
            (-d * d / (2.0 * SIGMA * SIGMA)).exp()
        })
        .collect();
    let total: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|k| *k /= total);
    crate::parallel_strips(&mut rgba, width * TILE * SCALE * 4, |row, strip| {
        for left in (0..texture.width).step_by(TILE) {
            redraw_tile(texture, &kernel, left, row * TILE, strip);
        }
    });
    Texture {
        width,
        height,
        rgba: rgba.into(),
        linear: texture.linear,
    }
}
