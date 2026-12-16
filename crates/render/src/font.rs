//! The game's fonts, redrawn.
//!
//! Descriptions, statistics and dialogue are drawn one quad per character from a 1024 x 1024 atlas of 32 x 32 texel
//! cells, 32 to a row; the Latin characters come in blocks of seven rows (codes 32 to 255) at the top, twice. A
//! window of several times 960 x 544 stretches those cells and the text is soft. The quads give their texture
//! coordinates as fractions, so an atlas four times the size drops in without touching them: the Latin cells are drawn
//! again from a font of the user's system, each glyph fitted to the box the original filled (so the game's spacing
//! stays right), and every other cell is enlarged from its own texels.
//!
//! The brush font of the menus is laid out the same way, but has no dark rim (the game draws its shadow). Its Latin
//! cells are drawn from a brush font in white, and the rest as brush lettering ([`crate::lettering`]).

use std::sync::OnceLock;

use ab_glyph::{Font as _, FontVec, PxScale};

use crate::lettering::weights;
use crate::Texture;

const ATLAS: usize = 1024;
const CELL: usize = 32;
const COLUMNS: usize = ATLAS / CELL;
const SCALE: usize = 4;
const BIG_CELL: usize = CELL * SCALE;
/// A block of Latin characters is seven rows, and the atlas holds two.
const BLOCK_ROWS: usize = 7;
const LATIN_ROWS: usize = BLOCK_ROWS * 2;
/// A texel is part of a glyph's face, not of its dark rim, when brightness times alpha passes this.
const INK: u32 = 115 * 255;
/// The dark rim of a redrawn glyph, in texels of the big atlas: solid this far out, then fading over `GLOW`.
const RIM: f32 = 3.0;
const GLOW: f32 = 8.0;

/// How far a brush glyph is thickened on every side, in texels of the big atlas: the game's strokes are heavy.
const BOLD: isize = 3;

/// A font the Latin cells are drawn with.
pub struct Font(FontVec);

impl Font {
    /// The font in a TrueType or OpenType file, or `None` if the bytes are not one.
    pub fn new(bytes: Vec<u8>) -> Option<Font> {
        FontVec::try_from_vec(bytes).ok().map(Font)
    }
}

/// The box around a glyph's face inside a cell, in texels: left, top, right, bottom (the last two excluded).
#[derive(Clone, Copy)]
struct InkBox {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl InkBox {
    fn width(self) -> usize {
        self.right - self.left
    }

    fn height(self) -> usize {
        self.bottom - self.top
    }
}

fn ink_box(texture: &Texture, column: usize, row: usize) -> Option<InkBox> {
    let mut found: Option<InkBox> = None;
    for y in 0..CELL {
        for x in 0..CELL {
            let at = ((row * CELL + y) * ATLAS + column * CELL + x) * 4;
            let p = &texture.rgba[at..at + 4];
            if u32::from(p[0]) * u32::from(p[3]) > INK {
                let b = found.get_or_insert(InkBox {
                    left: x,
                    top: y,
                    right: x + 1,
                    bottom: y + 1,
                });
                b.left = b.left.min(x);
                b.top = b.top.min(y);
                b.right = b.right.max(x + 1);
                b.bottom = b.bottom.max(y + 1);
            }
        }
    }
    found
}

/// Whether the texture is the font atlas, judged by what lies where a few characters should be: an empty space, a
/// small low full stop, a flat hyphen and underscore, and a tall `I` narrower than the `M`.
pub fn is_font_atlas(texture: &Texture) -> bool {
    if texture.width != ATLAS || texture.height != ATLAS || texture.rgba.len() != ATLAS * ATLAS * 4
    {
        return false;
    }
    let of = |c: u8| {
        let n = usize::from(c - b' ');
        ink_box(texture, n % COLUMNS, n / COLUMNS)
    };
    if of(b' ').is_some() {
        return false;
    }
    let (Some(stop), Some(hyphen), Some(i), Some(m), Some(underscore)) =
        (of(b'.'), of(b'-'), of(b'I'), of(b'M'), of(b'_'))
    else {
        return false;
    };
    stop.width() <= 10
        && stop.height() <= 10
        && stop.top >= CELL / 2
        && hyphen.width() > hyphen.height()
        && i.height() >= 12
        && i.width() < i.height()
        && m.width() > i.width()
        && m.height() >= 12
        && underscore.height() <= 6
        && underscore.top >= 18
}

/// Whether the texture is the brush font's atlas: laid out as [`is_font_atlas`] says, with nothing dark in it.
pub fn is_brush_atlas(texture: &Texture) -> bool {
    if !is_font_atlas(texture) {
        return false;
    }
    let (mut visible, mut dark) = (0usize, 0usize);
    for p in texture.rgba.chunks_exact(4) {
        if p[3] > 16 {
            visible += 1;
            dark += usize::from(p[..3].iter().all(|&c| c < 60));
        }
    }
    dark * 50 < visible
}

/// The character a cell of a Latin block holds: codes 32 to 255, with Windows-1252 in 128 to 159.
fn character(column: usize, row: usize) -> Option<char> {
    if row >= LATIN_ROWS {
        return None;
    }
    let code = (row % BLOCK_ROWS) * COLUMNS + column + 32;
    const WINDOWS_1252: [char; 32] = [
        '€', '\0', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\0', 'Ž', '\0', '\0',
        '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\0', 'ž', 'Ÿ',
    ];
    match code {
        33..=126 | 161..=255 => char::from_u32(code as u32),
        128..=159 => Some(WINDOWS_1252[code - 128]).filter(|&c| c != '\0'),
        _ => None,
    }
}

/// Whether two cells hold the same picture of a glyph's face, wherever in its cell each one sits.
fn same_face(texture: &Texture, a: ([usize; 2], InkBox), b: ([usize; 2], InkBox)) -> bool {
    if (a.1.width(), a.1.height()) != (b.1.width(), b.1.height()) {
        return false;
    }
    let inked = |([column, row], ink): ([usize; 2], InkBox), x: usize, y: usize| {
        let at = ((row * CELL + ink.top + y) * ATLAS + column * CELL + ink.left + x) * 4;
        let p = &texture.rgba[at..at + 4];
        u32::from(p[0]) * u32::from(p[3]) > INK
    };
    (0..a.1.height()).all(|y| (0..a.1.width()).all(|x| inked(a, x, y) == inked(b, x, y)))
}

/// The character to draw in a cell. A translation may put a letter it needs where the atlas had a symbol (the Spanish
/// one has `á`, `é` and `í` in the cells of `¬`, `}` and `{`): a symbol's cell holding the very picture of an accented
/// letter of its block is that letter.
fn shown_character(texture: &Texture, column: usize, row: usize, ink: InkBox) -> Option<char> {
    let c = character(column, row)?;
    if c.is_alphanumeric() {
        return Some(c);
    }
    let block = row / BLOCK_ROWS * BLOCK_ROWS;
    let letter = (0xc0..=0xff).find_map(|code: usize| {
        let at = [(code - 32) % COLUMNS, block + (code - 32) / COLUMNS];
        let letter = character(at[0], at[1]).filter(|l| l.is_alphabetic())?;
        let theirs = ink_box(texture, at[0], at[1])?;
        same_face(texture, ([column, row], ink), (at, theirs)).then_some(letter)
    });
    Some(letter.unwrap_or(c))
}

/// The coverage of `c`, stretched to fill `ink` (given in texels of the original cell), over a big cell. `None` when
/// the font has no outline for the character.
fn glyph(font: &Font, c: char, ink: InkBox) -> Option<Vec<f32>> {
    let id = font.0.glyph_id(c);
    if id.0 == 0 {
        return None;
    }
    let probe = 256.0;
    let measured = font
        .0
        .outline_glyph(id.with_scale(PxScale::from(probe)))?
        .px_bounds();
    if measured.width() <= 0.0 || measured.height() <= 0.0 {
        return None;
    }
    let scale = PxScale {
        x: probe * (ink.width() * SCALE) as f32 / measured.width(),
        y: probe * (ink.height() * SCALE) as f32 / measured.height(),
    };
    let outline = font.0.outline_glyph(id.with_scale(scale))?;
    let mut cover = vec![0.0f32; BIG_CELL * BIG_CELL];
    outline.draw(|x, y, c| {
        let (x, y) = (ink.left * SCALE + x as usize, ink.top * SCALE + y as usize);
        if x < BIG_CELL && y < BIG_CELL {
            cover[y * BIG_CELL + x] = c.clamp(0.0, 1.0);
        }
    });
    Some(cover)
}

/// How strong the rim is at each offset from a texel of the face that is close enough to reach: the offsets, and the
/// strength there. Worked out once, as every redrawn glyph uses it.
fn rim_kernel() -> &'static [(isize, isize, f32)] {
    static KERNEL: OnceLock<Vec<(isize, isize, f32)>> = OnceLock::new();
    KERNEL.get_or_init(|| {
        let reach = (RIM + GLOW).ceil() as isize;
        (-reach..=reach)
            .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
            .filter_map(|(dx, dy)| {
                let distance = ((dx * dx + dy * dy) as f32).sqrt();
                let fade = (1.0 - (distance - RIM) / GLOW).max(0.0);
                let strength = if distance <= RIM {
                    1.0
                } else {
                    0.8 * fade * fade
                };
                (strength > 0.0).then_some((dx, dy, strength))
            })
            .collect()
    })
}

/// A big cell with the glyph's face in white over a dark rim, as the game's own font has.
fn shade(cover: &[f32]) -> Vec<[u8; 4]> {
    let side = BIG_CELL as isize;
    let full = |x: isize, y: isize| {
        x >= 0 && y >= 0 && x < side && y < side && cover[(y * side + x) as usize] >= 1.0
    };
    let mut rim = vec![0.0f32; BIG_CELL * BIG_CELL];
    for (at, &c) in cover.iter().enumerate() {
        if c <= 0.0 {
            continue;
        }
        let (x, y) = (at as isize % side, at as isize / side);
        // Inside the face the rim does not show, and the texels on its edge reach everywhere outside that this one
        // would.
        if full(x, y) && full(x - 1, y) && full(x + 1, y) && full(x, y - 1) && full(x, y + 1) {
            continue;
        }
        for &(dx, dy, strength) in rim_kernel() {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= 0 && ny >= 0 && nx < side && ny < side {
                let near = (ny * side + nx) as usize;
                rim[near] = rim[near].max(strength * c);
            }
        }
    }
    cover
        .iter()
        .zip(&rim)
        .map(|(&face, &rim)| {
            let alpha = face + rim * (1.0 - face);
            let white = if alpha > 0.0 { face / alpha } else { 0.0 };
            let v = (white * 248.0).round() as u8;
            [v, v, v, (alpha * 255.0).round() as u8]
        })
        .collect()
}

/// A cell enlarged from its own texels (Catmull-Rom, colour weighted by alpha, never reading the neighbour cells):
/// across first, then down, so each texel of the result takes eight multiplications and not sixteen.
fn enlarge(texture: &Texture, column: usize, row: usize) -> Vec<[u8; 4]> {
    let mut cell = [[0.0f32; 4]; CELL * CELL];
    for (i, texel) in cell.iter_mut().enumerate() {
        let (x, y) = (column * CELL + i % CELL, row * CELL + i / CELL);
        let p = &texture.rgba[(y * ATLAS + x) * 4..][..4];
        let a = f32::from(p[3]) / 255.0;
        *texel = [
            f32::from(p[0]) * a,
            f32::from(p[1]) * a,
            f32::from(p[2]) * a,
            a,
        ];
    }
    // For each of the big positions along one side: the four texels it reads and their weights.
    let taps: [([usize; 4], [f32; 4]); BIG_CELL] = std::array::from_fn(|at| {
        let source = (at as f32 + 0.5) / SCALE as f32 - 0.5;
        let first = source.floor() as isize - 1;
        let texels =
            std::array::from_fn(|i| (first + i as isize).clamp(0, CELL as isize - 1) as usize);
        (texels, weights(source - source.floor()))
    });
    let blend = |from: [[f32; 4]; 4], w: [f32; 4]| -> [f32; 4] {
        std::array::from_fn(|c| {
            from[0][c] * w[0] + from[1][c] * w[1] + from[2][c] * w[2] + from[3][c] * w[3]
        })
    };
    let mut across = vec![[0.0f32; 4]; BIG_CELL * CELL];
    for (y, line) in across.chunks_exact_mut(BIG_CELL).enumerate() {
        for (out, (texels, w)) in line.iter_mut().zip(&taps) {
            *out = blend(texels.map(|x| cell[y * CELL + x]), *w);
        }
    }
    let mut out = Vec::with_capacity(BIG_CELL * BIG_CELL);
    for (texels, w) in &taps {
        for x in 0..BIG_CELL {
            let sum = blend(texels.map(|y| across[y * BIG_CELL + x]), *w);
            let a = sum[3].clamp(0.0, 1.0);
            let colour = |v: f32| {
                if a > 0.0 {
                    (v / a).clamp(0.0, 255.0).round() as u8
                } else {
                    0
                }
            };
            out.push([
                colour(sum[0]),
                colour(sum[1]),
                colour(sum[2]),
                (a * 255.0).round() as u8,
            ]);
        }
    }
    out
}

/// One row of cells of the big atlas.
fn redraw_row(texture: &Texture, font: Option<&Font>, row: usize, strip: &mut [u8]) {
    let side = ATLAS * SCALE;
    for column in 0..COLUMNS {
        let redrawn = font.and_then(|font| {
            let ink = ink_box(texture, column, row)?;
            let c = shown_character(texture, column, row, ink)?;
            Some(shade(&glyph(font, c, ink)?))
        });
        let cell = redrawn.unwrap_or_else(|| enlarge(texture, column, row));
        for (y, line) in cell.chunks_exact(BIG_CELL).enumerate() {
            let at = (y * side + column * BIG_CELL) * 4;
            strip[at..at + BIG_CELL * 4].copy_from_slice(line.as_flattened());
        }
    }
}

/// The brush atlas at four times its size. `texture` must be one [`is_brush_atlas`] accepts. Without a font (or for
/// a character it lacks) a cell is brush lettering like the rest of the atlas.
pub fn redraw_brush_atlas(texture: &Texture, font: Option<&Font>) -> Texture {
    let big = crate::redraw_lettering(texture);
    let Some(font) = font else {
        return big;
    };
    let mut rgba = big.rgba.to_vec();
    crate::parallel_strips(&mut rgba, big.width * BIG_CELL * 4, |row, strip| {
        for column in 0..COLUMNS {
            let Some(cover) = ink_box(texture, column, row).and_then(|ink| {
                let c = shown_character(texture, column, row, ink)?;
                Some(thickened(&glyph(font, c, ink)?))
            }) else {
                continue;
            };
            for (y, line) in cover.chunks_exact(BIG_CELL).enumerate() {
                let at = (y * big.width + column * BIG_CELL) * 4;
                for (out, &c) in strip[at..at + BIG_CELL * 4].chunks_exact_mut(4).zip(line) {
                    out.copy_from_slice(&[255, 255, 255, (c * 255.0).round() as u8]);
                }
            }
        }
    });
    Texture {
        rgba: rgba.into(),
        ..big
    }
}

/// A big cell's coverage with every stroke [`BOLD`] thicker.
fn thickened(cover: &[f32]) -> Vec<f32> {
    let side = BIG_CELL as isize;
    (0..side * side)
        .map(|at| {
            let (x, y) = (at % side, at / side);
            let mut most = 0.0f32;
            for dy in -BOLD..=BOLD {
                for dx in -BOLD..=BOLD {
                    let (nx, ny) = (x + dx, y + dy);
                    let near = dx * dx + dy * dy <= BOLD * BOLD;
                    if near && nx >= 0 && ny >= 0 && nx < side && ny < side {
                        most = most.max(cover[(ny * side + nx) as usize]);
                    }
                }
            }
            most
        })
        .collect()
}

/// The atlas at four times its size. `texture` must be one [`is_font_atlas`] accepts. Without a font (or for a
/// character it lacks) a cell is only enlarged. The game waits for this, so the rows are shared among the processor's
/// cores.
pub fn redraw_font_atlas(texture: &Texture, font: Option<&Font>) -> Texture {
    let side = ATLAS * SCALE;
    let mut rgba = vec![0u8; side * side * 4];
    crate::parallel_strips(&mut rgba, side * BIG_CELL * 4, |row, strip| {
        redraw_row(texture, font, row, strip);
    });
    Texture {
        width: side,
        height: side,
        rgba: rgba.into(),
        linear: texture.linear,
    }
}
