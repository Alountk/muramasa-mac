//! A software renderer for the draws the kernel records. It exists to give a deterministic picture of a scene
//! before any GPU work: it reads each [`DrawCall`] snapshot, transforms its vertices, rasterises the triangles and
//! blends them over the screen.
//!
//! What is measured and what is assumed. Measured on the game's own draws (see docs/SOURCES.md): the vertex
//! layouts (position in register 0, colour in register 4, texture coordinates in register 8), the primitives
//! (triangle fans and lists), the viewport, and that the first sixteen floats of the vertex default uniform buffer
//! behave as a column-major matrix (for example 2/812 and -2/460 on the diagonal). Assumed, and open: texture
//! coordinates are scaled by the floats at 16..18, a tint is at 18..22, and fragment programs are replaced by
//! "texture times vertex colour times tint, alpha blended", because the GXP instruction encoding is not decoded.
mod dump;
mod font;
mod lettering;
mod pack;
mod png;
mod sharp;
mod texture;

#[doc(hidden)]
pub use dump::dump_textures_to;
pub use font::{is_brush_atlas, is_font_atlas, redraw_brush_atlas, redraw_font_atlas, Font};
pub use lettering::{is_lettering, redraw_lettering};
pub use pack::{replace_textures_from, replace_textures_from_all};
pub use sharp::{sharpen_brush_with, sharpen_text_with, show_sharp_text};

/// Calls `draw(n, strip)` for every `size`-byte strip of `pixels` (the last may be shorter), sharing the strips among
/// the processor's cores.
fn parallel_strips(pixels: &mut [u8], size: usize, draw: impl Fn(usize, &mut [u8]) + Sync) {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let strips = std::sync::Mutex::new(pixels.chunks_mut(size).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..cores {
            scope.spawn(|| loop {
                let next = strips
                    .lock()
                    .expect("no worker panics with the lock")
                    .next();
                let Some((n, strip)) = next else {
                    break;
                };
                draw(n, strip);
            });
        }
    });
}
pub use png::{adler32, crc32};

pub use png::encode as encode_png;
pub use texture::{decode as decode_texture, morton, Texture};

use kernel::{DrawCall, SceneTarget};
use loader::Memory;
use std::collections::HashMap;
use std::sync::Mutex;

/// The console's screen.
pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 544;

/// `SceGxmPrimitiveType` (vita-headers `gxm.h`).
const PRIMITIVE_TRIANGLES: u32 = 0x0000_0000;
const PRIMITIVE_TRIANGLE_STRIP: u32 = 0x0c00_0000;
const PRIMITIVE_TRIANGLE_FAN: u32 = 0x1000_0000;
/// `SceGxmAttributeFormat` values used by the game.
const FORMAT_U8: u8 = 0;
const FORMAT_U8N: u8 = 4;
const FORMAT_U16N: u8 = 6;
const FORMAT_F32: u8 = 9;
/// Vertex registers the game's programs read their inputs from.
const REG_POSITION: u16 = 0;
const REG_COLOUR: u16 = 4;
const REG_UV: u16 = 8;
/// `SceGxmViewportMode`: disabled is 0x10000, enabled 0 (vita-headers `gxm.h`).
const VIEWPORT_DISABLED: u32 = 0x0001_0000;
const DEFAULT_VIEWPORT: [f32; 6] = [480.0, 480.0, 272.0, -272.0, 0.0, 1.0];

/// An RGBA8 picture, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// An opaque black picture.
    pub fn black() -> Picture {
        let mut rgba = vec![0u8; WIDTH * HEIGHT * 4];
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Picture {
            width: WIDTH,
            height: HEIGHT,
            rgba,
        }
    }

    /// A fully transparent black picture of `width` x `height`: what an offscreen target holds before anything is
    /// drawn into it.
    pub fn transparent(width: usize, height: usize) -> Picture {
        Picture {
            width,
            height,
            rgba: vec![0u8; width * height * 4],
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    pub fn to_png(&self) -> Vec<u8> {
        encode_png(self.width as u32, self.height as u32, &self.rgba)
    }
}

/// A vertex after the vertex stage.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vertex {
    /// Screen position in pixels of the 960 x 544 picture.
    pub x: f32,
    pub y: f32,
    pub colour: [f32; 4],
    /// Texture coordinates, already multiplied by the program's scale when the draw samples.
    pub uv: [f32; 2],
}

/// One attribute value as floats (unused components are 0), or `None` for a format not supported yet.
fn read_attribute(format: u8, count: usize, bytes: &[u8]) -> Option<[f32; 4]> {
    let mut out = [0.0f32; 4];
    for (i, o) in out.iter_mut().enumerate().take(count.min(4)) {
        *o = match format {
            FORMAT_F32 => f32::from_le_bytes(bytes.get(i * 4..i * 4 + 4)?.try_into().ok()?),
            FORMAT_U8N => *bytes.get(i)? as f32 / 255.0,
            FORMAT_U8 => *bytes.get(i)? as f32,
            FORMAT_U16N => {
                u16::from_le_bytes(bytes.get(i * 2..i * 2 + 2)?.try_into().ok()?) as f32 / 65535.0
            }
            _ => return None,
        };
    }
    Some(out)
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// The attributes of the vertex a draw's index names, as the program's input registers hold them: position,
/// colour and texture coordinates.
/// The first two floats of an attribute for the vertex `index` names, if the streams hold them.
fn attribute_value(draw: &DrawCall, a: &kernel::VertexAttribute, index: u32) -> Option<[f32; 2]> {
    let stream = draw.stream_data.get(a.stream_index as usize)?;
    let stride = draw
        .vertex_layout
        .streams
        .get(a.stream_index as usize)?
        .stride as usize;
    let at = (index as usize)
        .checked_mul(stride)?
        .checked_add(a.offset as usize)?;
    let value = read_attribute(a.format, a.component_count as usize, stream.get(at..)?)?;
    Some([*value.first()?, *value.get(1)?])
}

/// Whether `a` holds the same values as `p` for every vertex the draw names (a copy of the position).
fn copies(draw: &DrawCall, a: &kernel::VertexAttribute, p: &kernel::VertexAttribute) -> bool {
    !draw.indices.is_empty()
        && draw.indices.iter().all(|&i| {
            let (x, y) = (attribute_value(draw, a, i), attribute_value(draw, p, i));
            x.is_some() && x == y
        })
}

/// The register of the texture coordinates. A program that carries copies of the position before them (the game's
/// 9-attribute layout, whose second stream starts with the position again) has a copy at the usual register: the
/// coordinates are then the last two-component attribute that is not a copy. Offsets cannot tell the copy apart (it
/// may sit at the same offset in another stream, as coordinates may), so the values of every vertex decide (the
/// first vertex alone would match coordinates that begin at the origin).
///
/// A program with nothing at register 8 and two floats at register 4 (where the others keep a colour of four
/// components) has its coordinates there: the copy passes of the opening's radial blur (vertex program 81429f38).
fn uv_register(draw: &DrawCall) -> u16 {
    let attributes = &draw.vertex_layout.attributes;
    let at = |reg| attributes.iter().find(|a| a.reg_index == reg);
    if at(REG_UV).is_none()
        && at(REG_COLOUR).is_some_and(|a| a.component_count == 2 && a.format == FORMAT_F32)
    {
        return REG_COLOUR;
    }
    let (Some(p), Some(u)) = (at(REG_POSITION), at(REG_UV)) else {
        return REG_UV;
    };
    if !copies(draw, u, p) {
        return REG_UV;
    }
    attributes
        .iter()
        .filter(|a| a.component_count == 2 && a.reg_index > REG_UV && !copies(draw, a, p))
        .map(|a| a.reg_index)
        .max()
        .unwrap_or(REG_UV)
}

/// The vertex program of the solid fill (`8142580c`, with the `_Color` fragment program).
const FILL_VERTEX_PROGRAM: u32 = 0x8142_580c;

/// The vertex programs that blend several vertex sets (`docs/gxp-programs.md`, rounds sixteen and seventeen).
const MORPH2_PROGRAM: u32 = 0x8142_8b94;
const MORPH4_PROGRAM: u32 = 0x8142_88e4;

/// The first uniform word after the tint: the rate of the two-set program, the first weight of the four-set one.
const MORPH_WORD: usize = 22;

/// One attribute of the draw's layout, in the order the layout lists them, for vertex `index`.
fn attribute_at(draw: &DrawCall, which: usize, index: u32) -> Option<Vec<f32>> {
    let a = draw.vertex_layout.attributes.get(which)?;
    let stream = draw.stream_data.get(a.stream_index as usize)?;
    let stride = draw
        .vertex_layout
        .streams
        .get(a.stream_index as usize)?
        .stride as usize;
    let at = (index as usize)
        .checked_mul(stride)?
        .checked_add(a.offset as usize)?;
    read_attribute(a.format, a.component_count as usize, stream.get(at..)?).map(|v| v.to_vec())
}

/// The vertex of a program that blends vertex sets: `position = sum(w_i x position_i)` and
/// `colour = sum(w_i x colour_i)`, the weights being the uniform words from `MORPH_WORD` (a single rate `r` of the
/// two-set program is the weights `(1 - r, r)`). `None` for any other program, or when the draw's layout or uniforms
/// are not the ones measured.
fn read_morphed(
    draw: &DrawCall,
    index: u32,
    uniforms: &[f32],
) -> Option<([f32; 2], [f32; 4], [f32; 2])> {
    // The roles are bound by list position, so the layout must be the measured one: registers 0, 4, 8, ... in
    // order (any other layout is read by register as every other program is).
    let regs_in_order = draw
        .vertex_layout
        .attributes
        .iter()
        .enumerate()
        .all(|(i, a)| a.reg_index as usize == 4 * i);
    if !regs_in_order {
        return None;
    }
    // (position attribute, colour attribute) of each set, and the texture coordinates' attribute.
    let (sets, uv, weights): (&[(usize, usize)], usize, Vec<f32>) = match draw.vertex_program_header
    {
        MORPH2_PROGRAM if draw.vertex_layout.attributes.len() == 5 => {
            let r = *uniforms.get(MORPH_WORD)?;
            (&[(0, 1), (3, 4)], 2, vec![1.0 - r, r])
        }
        MORPH4_PROGRAM if draw.vertex_layout.attributes.len() == 9 => (
            &[(0, 1), (2, 3), (5, 6), (7, 8)],
            4,
            uniforms.get(MORPH_WORD..MORPH_WORD + 4)?.to_vec(),
        ),
        _ => return None,
    };
    let (mut position, mut colour) = ([0.0f32; 2], [0.0f32; 4]);
    for (&(p, c), w) in sets.iter().zip(&weights) {
        let (pv, cv) = (attribute_at(draw, p, index)?, attribute_at(draw, c, index)?);
        position[0] += w * pv.first()?;
        position[1] += w * pv.get(1)?;
        for (o, v) in colour.iter_mut().zip(cv.iter().chain([1.0; 4].iter())) {
            *o += w * v;
        }
    }
    let uv = attribute_at(draw, uv, index)?;
    Some((position, colour, [*uv.first()?, *uv.get(1)?]))
}

fn read_vertex(draw: &DrawCall, index: u32, uv_reg: u16) -> Option<([f32; 2], [f32; 4], [f32; 2])> {
    let mut position = None;
    let mut colour = [1.0f32; 4];
    let mut uv = [0.0f32; 2];
    for a in &draw.vertex_layout.attributes {
        let stream = draw.stream_data.get(a.stream_index as usize)?;
        let stride = draw
            .vertex_layout
            .streams
            .get(a.stream_index as usize)?
            .stride as usize;
        let at = (index as usize)
            .checked_mul(stride)?
            .checked_add(a.offset as usize)?;
        let bytes = stream.get(at..)?;
        let value = read_attribute(a.format, a.component_count as usize, bytes)?;
        match a.reg_index {
            REG_POSITION => position = Some([value[0], value[1]]),
            r if r == uv_reg => uv = [value[0], value[1]],
            REG_COLOUR => colour = value,
            _ => {}
        }
    }
    Some((position?, colour, uv))
}

/// The game's pixel-space projection scales by about 1/400 horizontally and 1/230 vertically (halves of its 812 x 460
/// working area); a matrix whose scale is below this is that projection, not a normalised one.
const PIXEL_PROJECTION_SCALE: f32 = 0.01;

/// Whether the program takes its positions as they are, in clip space, instead of through the matrix its uniforms
/// carry. Measured against the reference runtime on the menu's title strips (vertex program 81428600): positions
/// -1..1 and texture coordinates already 0..1 next to the pixel projection, which the program leaves unused. Through
/// that projection such a quad would be a pixel wide, so a draw is taken for one when it carries texture coordinates,
/// has the pixel projection, and every position lies within -1.5..1.5 and the quad is not a point; without coordinates
/// only a draw covering all of -1..1 is (see the body).
fn takes_clip_space(draw: &DrawCall, uniforms: &[f32]) -> bool {
    // The solid fill's vertex program (`docs/gxp-programs.md`, round eighteen) has no matrix: its four corners of
    // -1..1 are clip coordinates and cover the whole target.
    if draw.vertex_program_header == FILL_VERTEX_PROGRAM {
        return true;
    }
    let projection = match (uniforms.first(), uniforms.get(5)) {
        (Some(&x), Some(&y)) if uniforms.len() >= 16 => {
            x != 0.0
                && y != 0.0
                && x.abs() < PIXEL_PROJECTION_SCALE
                && y.abs() < PIXEL_PROJECTION_SCALE
        }
        _ => false,
    };
    // A morphing program's positions are blended later, by the matrix: its first set says nothing of the space.
    let morphs = draw
        .indices
        .first()
        .is_some_and(|&i| read_morphed(draw, i, uniforms).is_some());
    if !projection || morphs {
        return false;
    }
    let uv_reg = uv_register(draw);
    let has_uv = draw
        .vertex_layout
        .attributes
        .iter()
        .any(|a| a.reg_index == uv_reg);
    // Without coordinates there is little to tell the two spaces apart: a draw is clip space only when it covers the
    // whole of -1..1 on both axes (a full-screen quad, or the triangle (-1,-1) (3,-1) (-1,3)).
    let bound = if has_uv { 1.5 } else { 3.5 };
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for &i in &draw.indices {
        let Some(([x, y], _, _)) = read_vertex(draw, i, uv_reg) else {
            return false;
        };
        if !(x.abs() <= bound && y.abs() <= bound) {
            return false;
        }
        lo = [lo[0].min(x), lo[1].min(y)];
        hi = [hi[0].max(x), hi[1].max(y)];
    }
    if !has_uv {
        // The corner of clip space sits exactly at -1; a small pixel-space square about the origin does not.
        return !draw.indices.is_empty()
            && lo.iter().all(|&l| (l + 1.0).abs() < 1e-3)
            && hi.iter().all(|&h| h >= 1.0);
    }
    !draw.indices.is_empty() && (hi[0] - lo[0] >= 0.2 || hi[1] - lo[1] >= 0.2)
}

/// The vertex a draw's index `i` names, after the vertex stage.
fn shade_vertex(
    draw: &DrawCall,
    uniforms: &[f32],
    viewport: [f32; 6],
    index: u32,
    clip_space: bool,
    uv_reg: u16,
) -> Option<Vertex> {
    let ([px, py], colour, uv) = match read_morphed(draw, index, uniforms) {
        Some(v) => v,
        None => read_vertex(draw, index, uv_reg)?,
    };
    // A column-major 4x4 matrix applied to (x, y, 0, 1), when the program has one.
    let m = |i: usize| uniforms.get(i).copied().unwrap_or(0.0);
    let (cx, cy, cw) = if uniforms.len() >= 16 && !clip_space {
        (
            m(0) * px + m(4) * py + m(12),
            m(1) * px + m(5) * py + m(13),
            m(3) * px + m(7) * py + m(15),
        )
    } else {
        (px, py, 1.0)
    };
    let w = if cw.abs() < 1e-12 { 1.0 } else { cw };
    let (nx, ny) = (cx / w, cy / w);
    Some(Vertex {
        x: viewport[0] + viewport[1] * nx,
        y: viewport[2] + viewport[3] * ny,
        colour,
        uv,
    })
}

/// The triangles (as index triples into the draw's index list) a primitive makes.
fn triangles(primitive: u32, count: usize) -> Vec<[usize; 3]> {
    match primitive {
        PRIMITIVE_TRIANGLES => (0..count / 3)
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect(),
        PRIMITIVE_TRIANGLE_STRIP => (0..count.saturating_sub(2))
            .map(|i| {
                if i % 2 == 0 {
                    [i, i + 1, i + 2]
                } else {
                    [i + 1, i, i + 2]
                }
            })
            .collect(),
        PRIMITIVE_TRIANGLE_FAN => (1..count.saturating_sub(1))
            .map(|i| [0, i, i + 1])
            .collect(),
        _ => Vec::new(),
    }
}

/// Everything one draw needs at the fragment stage.
struct Material<'a> {
    texture: Option<&'a Texture>,
    tint: [f32; 4],
    blend: Blend,
    stencil: Option<StencilTest>,
}

/// The stencil test and operations of a draw (`SceGxmStencilFunc` and `SceGxmStencilOp`). The CPU rasteriser has no
/// depth buffer, so a fragment that passes the stencil test passes the depth test too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilTest {
    pub func: u32,
    pub stencil_fail: u32,
    pub depth_pass: u32,
    pub compare_mask: u8,
    pub write_mask: u8,
    pub reference: u8,
}

impl StencilTest {
    /// The test of a draw, or `None` while the game has not set a stencil function (it is not tested then).
    pub fn of(draw: &DrawCall) -> Option<StencilTest> {
        let s = draw.state.front_stencil;
        // The game passes the function number in bits 25 and up (measured: 0x04000000 is EQUAL).
        let func = if s.func >= 1 << 25 {
            s.func >> 25
        } else {
            s.func
        };
        draw.state.front_stencil_set.then_some(StencilTest {
            func,
            stencil_fail: s.stencil_fail,
            depth_pass: s.depth_pass,
            compare_mask: s.compare_mask,
            write_mask: s.write_mask,
            reference: s.reference as u8,
        })
    }

    /// Whether a fragment passes against the `value` in the stencil buffer.
    pub fn passes(&self, value: u8) -> bool {
        let (r, v) = (
            self.reference & self.compare_mask,
            value & self.compare_mask,
        );
        match self.func {
            0 => false,
            1 => r < v,
            2 => r == v,
            3 => r <= v,
            4 => r > v,
            5 => r != v,
            6 => r >= v,
            _ => true,
        }
    }

    /// The value after applying `op` (`KEEP, ZERO, REPLACE, INCR, DECR, INVERT, INCR_WRAP, DECR_WRAP`), under the
    /// write mask.
    pub fn apply(&self, op: u32, value: u8) -> u8 {
        let new = match op {
            1 => 0,
            2 => self.reference,
            3 => value.saturating_add(1),
            4 => value.saturating_sub(1),
            5 => !value,
            6 => value.wrapping_add(1),
            7 => value.wrapping_sub(1),
            _ => return value,
        };
        (value & !self.write_mask) | (new & self.write_mask)
    }
}

/// How a draw's fragment output meets the target. The game passes no blend description to the shader patcher
/// (measured: all 104 fragment programs of its first second), so the blend lives in the program's last instruction
/// word (`docs/gxp-programs.md`, rounds nine and ten): `81a00d21_60000000` alpha-blends, `81a00c21_60000000` adds
/// the colour weighted by alpha, `81a00c21_60050000` subtracts it. Any other program is alpha-blended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Alpha,
    Add,
    Subtract,
    /// The draw writes its colour and alpha as they are, with no blending: the output of a fill program, which
    /// the game draws with no blend state (measured: the draw that opens an offscreen scene writes transparent
    /// black and so clears the buffer the earlier scene left). The CPU rasteriser replaces alpha too; the GPU backend
    /// draws finished pictures over an opaque target and replaces the colour only.
    Replace,
}

/// Whether the fragment program at `header` reads a texture: whether its parameter table declares a sampler. A
/// program that declares none ignores the texture the game left bound (measured: the program the logo's brush
/// strokes use draws flat bands of the vertex colour, whatever the bound texture holds). A table that cannot be
/// read counts as sampling, which is what every draw did before.
pub fn program_samples(memory: &Memory, header: u32) -> bool {
    let declared = (|| {
        let head = memory.read(header, gxp::HEADER_WORDS * 4).ok()?;
        let parsed = gxp::Header::parse(head).ok()?;
        let bytes = memory.read(header, parsed.size as usize).ok()?;
        gxp::parameters(bytes)
    })();
    declared.is_none_or(|all| all.iter().any(|p| p.category == gxp::Category::Sampler))
}

/// Whether a fragment program fills with a colour: its parameter table is a single uniform named `_Color`, so what it
/// outputs is the colour the game set in the fragment uniforms. Measured: the program the game starts every scene
/// with declares `_Color` alone, and the reference runtime draws its full-screen triangle in the uniform's colour
/// (opaque black) whatever the vertices carry. Other uniform-only programs are not this: the `_Fog` ones keep the
/// vertex colour's alpha (`docs/gxp-programs.md`). A program that cannot be read does not fill.
pub fn program_fills(memory: &Memory, header: u32) -> bool {
    let declared = (|| {
        let head = memory.read(header, gxp::HEADER_WORDS * 4).ok()?;
        let parsed = gxp::Header::parse(head).ok()?;
        let bytes = memory.read(header, parsed.size as usize).ok()?;
        gxp::parameters(bytes)
    })();
    declared.is_some_and(|all| {
        matches!(all.as_slice(), [p] if p.category == gxp::Category::Uniform && p.name == "_Color")
    })
}

/// The parameters a program of the guest's memory declares, as `(name, category)` (a diagnostic aid).
pub fn program_parameters(memory: &Memory, header: u32) -> Option<Vec<(String, gxp::Category)>> {
    let head = memory.read(header, gxp::HEADER_WORDS * 4).ok()?;
    let parsed = gxp::Header::parse(head).ok()?;
    let bytes = memory.read(header, parsed.size as usize).ok()?;
    Some(
        gxp::parameters(bytes)?
            .into_iter()
            .map(|p| (p.name, p.category))
            .collect(),
    )
}

/// The blend a fragment program of the guest's memory selects, from its last instruction word.
pub fn program_blend(memory: &Memory, header: u32) -> Blend {
    let last = (|| {
        let head = memory.read(header, gxp::HEADER_WORDS * 4).ok()?;
        let parsed = gxp::Header::parse(head).ok()?;
        let bytes = memory.read(header, parsed.size as usize).ok()?;
        let program = gxp::Program {
            offset: 0,
            header: parsed,
            bytes,
        };
        program.instructions()?.last().copied()
    })();
    match last {
        Some([0x6000_0000, 0x81a0_0c21]) => Blend::Add,
        Some([0x6005_0000, 0x81a0_0c21]) => Blend::Subtract,
        _ => Blend::Alpha,
    }
}

fn edge(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// Whether a pixel centre exactly on the edge `from -> to` belongs to this triangle. The rule is a consistent
/// tie-break (the two triangles that share an edge walk it in opposite directions, so exactly one owns it), so a
/// blended pixel on a shared diagonal is drawn once, not twice.
fn owns_edge(from: &Vertex, to: &Vertex) -> bool {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

/// Rows `y0..y1` of a picture: what one thread draws into.
struct Band<'a> {
    y0: usize,
    y1: usize,
    width: usize,
    rgba: &'a mut [u8],
    /// The stencil value of each pixel of the band, zero at the start of every scene.
    stencil: Vec<u8>,
}

fn rasterise(band: &mut Band, tri: [&Vertex; 3], material: &Material) {
    let [a, mut b, mut c] = tri;
    let mut area = edge((a.x, a.y), (b.x, b.y), (c.x, c.y));
    if area == 0.0 || !area.is_finite() {
        return;
    }
    if area < 0.0 {
        // Walk every triangle in the same direction.
        std::mem::swap(&mut b, &mut c);
        area = -area;
    }
    let owned = [owns_edge(b, c), owns_edge(c, a), owns_edge(a, b)];
    let clamp = |v: f32, lo: usize, hi: usize| v.max(lo as f32).min(hi as f32);
    let min_x = clamp(a.x.min(b.x).min(c.x).floor(), 0, band.width) as usize;
    let max_x = clamp(a.x.max(b.x).max(c.x).ceil(), 0, band.width) as usize;
    let min_y = clamp(a.y.min(b.y).min(c.y).floor(), band.y0, band.y1) as usize;
    let max_y = clamp(a.y.max(b.y).max(c.y).ceil(), band.y0, band.y1) as usize;
    for y in min_y..max_y {
        for x in min_x..max_x {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let w = [
                edge((b.x, b.y), (c.x, c.y), p),
                edge((c.x, c.y), (a.x, a.y), p),
                edge((a.x, a.y), (b.x, b.y), p),
            ];
            if w.iter()
                .zip(owned)
                .any(|(w, owned)| *w < 0.0 || (*w == 0.0 && !owned))
            {
                continue;
            }
            if let Some(st) = &material.stencil {
                let at = (y - band.y0) * band.width + x;
                let value = band.stencil[at];
                let op = if st.passes(value) {
                    st.depth_pass
                } else {
                    st.stencil_fail
                };
                band.stencil[at] = st.apply(op, value);
                if !st.passes(value) {
                    continue;
                }
            }
            let (w0, w1, w2) = (w[0] / area, w[1] / area, w[2] / area);
            let mix = |f: fn(&Vertex) -> f32| w0 * f(a) + w1 * f(b) + w2 * f(c);
            let mut rgba = [
                mix(|v| v.colour[0]),
                mix(|v| v.colour[1]),
                mix(|v| v.colour[2]),
                mix(|v| v.colour[3]),
            ];
            if let Some(t) = material.texture {
                let u = mix(|v| v.uv[0]) * t.width as f32;
                let v = mix(|v| v.uv[1]) * t.height as f32;
                let texel = t.sample(u, v);
                for (o, s) in rgba.iter_mut().zip(texel) {
                    *o *= s / 255.0;
                }
            }
            for (o, t) in rgba.iter_mut().zip(material.tint) {
                *o *= t;
            }
            let alpha = rgba[3].clamp(0.0, 1.0);
            // A transparent pixel leaves the target as it is under every blend (`src * 0 + d * 1`, `d + 0`,
            // `d - 0` are exact), and an opaque one replaces it under alpha blending (`src * 1 + d * 0`): both
            // give the bytes the general formula gives, without its arithmetic. A NaN colour channel is the
            // exception for the transparent case (`NaN * 0` is NaN, which the formula turns into 0), so it takes
            // the general path.
            if alpha == 0.0
                && material.blend != Blend::Replace
                && !rgba[..3].iter().any(|c| c.is_nan())
            {
                continue;
            }
            let i = ((y - band.y0) * band.width + x) * 4;
            let opaque_replace = alpha == 1.0 && material.blend == Blend::Alpha;
            for (dst, src) in band.rgba[i..i + 3].iter_mut().zip(rgba) {
                let src = src.clamp(0.0, 1.0) * 255.0;
                if opaque_replace {
                    *dst = src.clamp(0.0, 255.0).round() as u8;
                    continue;
                }
                let d = *dst as f32;
                let out = match material.blend {
                    Blend::Alpha => src * alpha + d * (1.0 - alpha),
                    Blend::Add => d + src * alpha,
                    Blend::Subtract => d - src * alpha,
                    Blend::Replace => src,
                };
                *dst = out.clamp(0.0, 255.0).round() as u8;
            }
            // The alpha channel is what a later draw sampling this picture as a texture blends with. Over the
            // opaque black of a screen it stays 255 whatever is drawn; over a transparent offscreen target it
            // accumulates the coverage.
            let (da, sa) = (band.rgba[i + 3] as f32, alpha * 255.0);
            let out = match material.blend {
                Blend::Alpha => sa + da * (1.0 - alpha),
                Blend::Add => da + sa,
                Blend::Subtract => da,
                Blend::Replace => sa,
            };
            band.rgba[i + 3] = out.clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// One draw after the vertex stage: what any backend needs to put it on a target.
#[derive(Debug)]
pub struct PreparedDraw {
    /// One entry per index of the draw (`None` when its attributes could not be read).
    pub vertices: Vec<Option<Vertex>>,
    /// Triples of positions in `vertices`.
    pub triangles: Vec<[usize; 3]>,
    /// The texture the draw samples: an index into `PreparedScene::textures`.
    pub texture: Option<usize>,
    pub tint: [f32; 4],
    pub blend: Blend,
    /// The stencil test, `None` when the game never set one for the draw.
    pub stencil: Option<StencilTest>,
}

/// A scene ready to be drawn by any backend: draws in order and the textures they sample, decoded once.
#[derive(Debug, Default)]
pub struct PreparedScene {
    pub draws: Vec<PreparedDraw>,
    pub textures: Vec<Texture>,
}

/// A colour buffer as the scenes drawn into it have left it: the game's buffers keep their contents from one scene
/// to the next, and a scene adds to them (measured: a frame of the logo that has two draws still shows the whole
/// image). It is also what a draw reads when it samples the buffer as a texture.
#[derive(Debug, Clone)]
pub struct BufferImage {
    pub picture: Picture,
    /// Row stride in pixels, and the surface's format word.
    pub stride: u32,
    pub format: u32,
}

impl BufferImage {
    /// An empty (transparent black) buffer of the shape a scene's colour surface describes.
    pub fn new(target: &SceneTarget) -> BufferImage {
        BufferImage {
            picture: Picture::transparent(target.width as usize, target.height as usize),
            stride: target.stride,
            format: target.format,
        }
    }

    /// Draws a prepared scene onto the buffer's present contents.
    pub fn draw(&mut self, scene: &PreparedScene) {
        let picture = std::mem::replace(&mut self.picture, Picture::transparent(0, 0));
        self.picture = rasterise_onto(scene, picture);
    }
}

/// The shape of a colour buffer, without its pixels: what deciding whether a texture can be read from it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferShape {
    pub width: usize,
    pub height: usize,
    /// Row stride in pixels, and the surface's format word.
    pub stride: u32,
    pub format: u32,
}

impl BufferShape {
    /// The shape of the buffer a scene's colour surface describes.
    pub fn of(target: &SceneTarget) -> BufferShape {
        BufferShape {
            width: target.width as usize,
            height: target.height as usize,
            stride: target.stride,
            format: target.format,
        }
    }
}

impl BufferImage {
    pub fn shape(&self) -> BufferShape {
        BufferShape {
            width: self.picture.width,
            height: self.picture.height,
            stride: self.stride,
            format: self.format,
        }
    }
}

/// A texture of a draw that is a colour buffer, as a backend keeping the buffers reads it: the buffer at `address`,
/// its top left `width` x `height` pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferRead {
    pub address: u32,
    pub width: u32,
    pub height: u32,
}

/// A prepared scene whose textures that come from colour buffers are still to be filled in: the memory the rest was
/// read from is not needed to finish it, only the buffers' pictures, so a thread that owns the buffers can do it.
#[derive(Debug)]
pub struct Deferred {
    scene: PreparedScene,
    /// The slot of `scene.textures` that stands for a buffer, and the descriptor that reads it.
    waiting: Vec<(usize, [u32; 4])>,
}

impl Deferred {
    /// The scene as it stands: the slots waiting for a buffer hold a 1 x 1 transparent texture.
    pub fn scene(&self) -> &PreparedScene {
        &self.scene
    }

    /// The slots waiting for a colour buffer that a backend keeping the buffers itself can fill straight from the
    /// buffer: the descriptor reads the pixels row by row in the surface's own byte order, rows as wide as the
    /// buffer's stride (what the game's offscreen passes do). A slot whose descriptor reads them in any other way
    /// (Z-order, another component order, another row width) is not listed and stays as it is. The shape is
    /// asked for by the buffer's data address.
    pub fn buffer_reads(
        &self,
        shapes: &dyn Fn(u32) -> Option<BufferShape>,
    ) -> Vec<(usize, BufferRead)> {
        self.waiting
            .iter()
            .filter_map(|(slot, words)| {
                let address = words[2] & !3;
                let shape = shapes(address)?;
                if !offscreen_viable(*words, &shape) {
                    return None;
                }
                let (width, height) = texture::dimensions(*words)?;
                let identity = !texture::is_swizzled(*words)
                    && texture::four_component_mode(*words) == Some(0)
                    && (shape.format >> 20) & 3 == 0
                    && shape.stride as usize == width;
                identity.then_some((
                    *slot,
                    BufferRead {
                        address,
                        width: u32::try_from(width).ok()?,
                        height: u32::try_from(height).ok()?,
                    },
                ))
            })
            .collect()
    }

    /// The scene without its buffer textures filled in, for a backend that reads the buffers itself (see
    /// [`Deferred::buffer_reads`]).
    pub fn into_unresolved(self) -> PreparedScene {
        self.scene
    }

    /// Fills in the textures read from colour buffers, as [`prepare_scene_with`] does when it is given `buffers`.
    pub fn resolve<'t>(
        mut self,
        buffers: &dyn Fn(u32) -> Option<&'t BufferImage>,
    ) -> PreparedScene {
        for (slot, words) in &self.waiting {
            if let Some(t) = offscreen_texture(*words, buffers) {
                self.scene.textures[*slot] = t;
            }
        }
        self.scene
    }
}

/// A prepared scene that shows a colour buffer: one draw over the whole screen sampling the buffer's image, which any
/// backend draws as it draws the rest (transparent parts show the black screen under them).
pub fn display_of(buffer: &BufferImage) -> PreparedScene {
    let corner = |x: f32, y: f32| {
        Some(Vertex {
            x,
            y,
            colour: [1.0; 4],
            uv: [x / WIDTH as f32, y / HEIGHT as f32],
        })
    };
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    PreparedScene {
        draws: vec![PreparedDraw {
            vertices: vec![
                corner(0.0, 0.0),
                corner(0.0, h),
                corner(w, h),
                corner(w, 0.0),
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            texture: Some(0),
            tint: [1.0; 4],
            blend: Blend::Alpha,
            stencil: None,
        }],
        textures: vec![texture::Texture {
            width: buffer.picture.width,
            height: buffer.picture.height,
            // The picture holds colour already weighted by its coverage; over the black screen that is what shows, so
            // the draw is opaque and the weighting is not applied again.
            rgba: buffer
                .picture
                .rgba
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            // Shown at the window's size, which is not the picture's: the picture is read with a bilinear filter,
            // which at one pixel to one pixel (the dump) is the picture itself.
            linear: true,
        }],
    }
}

/// Prepares `draws`: vertices shaded, textures decoded, blends looked up. Textures are read from `memory` now, so
/// this should be called while the game's memory still holds what the scene drew with.
pub fn prepare_scene(draws: &[DrawCall], memory: &Memory) -> PreparedScene {
    prepare_scene_with(draws, memory, &|_| None)
}

/// Like [`prepare_scene`], for a scene whose draws may sample a colour buffer (the game composes its menus, titles
/// and logos that way): `buffers` finds the buffer at a data address. The texture a draw names at such an address
/// is that buffer's image, in place of whatever the memory holds.
pub fn prepare_scene_with<'t>(
    draws: &[DrawCall],
    memory: &Memory,
    buffers: &dyn Fn(u32) -> Option<&'t BufferImage>,
) -> PreparedScene {
    prepare_scene_deferred(draws, memory, &|at| buffers(at).map(BufferImage::shape))
        .resolve(buffers)
}

/// Like [`prepare_scene_with`], knowing only the shape of the colour buffers: the textures a draw reads from one are
/// left to [`Deferred::resolve`], which needs their pictures but not the game's memory.
pub fn prepare_scene_deferred(
    draws: &[DrawCall],
    memory: &Memory,
    shapes: &dyn Fn(u32) -> Option<BufferShape>,
) -> Deferred {
    let mut waiting: Vec<(usize, [u32; 4])> = Vec::new();
    let mut scene = PreparedScene::default();
    let mut decoded: HashMap<[u32; 4], Option<usize>> = HashMap::new();
    // Whether each fragment program of the scene declares a sampler: a program is read once, however many draws use it.
    let mut samplers: HashMap<u32, bool> = HashMap::new();
    let mut fills: HashMap<u32, bool> = HashMap::new();
    let mut blends: HashMap<u32, Blend> = HashMap::new();
    for draw in draws {
        let uniforms = floats(&draw.vertex_uniforms);
        // `SCE_GXM_VIEWPORT_DISABLED` (0x10000): the draw is not transformed by the viewport set earlier and covers
        // the whole target, as the default viewport does.
        let viewport = match draw.state.viewport {
            Some(v) if draw.state.viewport_mode & VIEWPORT_DISABLED == 0 => v,
            _ => DEFAULT_VIEWPORT,
        };
        let words = draw.state.fragment_textures[0];
        // A zero scale on the texture coordinates means the program does not sample (measured on flat draws). A
        // program whose uniforms are the matrix alone (the game's text draws) has no scale to be zero: it samples
        // by the coordinates as they are, when the vertices carry any. Uniforms that stop in the middle of the scale
        // (17 floats) are neither: the draw does not sample.
        // A program with its coordinates in register 4 (the radial blur's copies) has no scale there: the words hold
        // zero in some of its frames and it samples all the same.
        let samples = match uniforms.get(16..18) {
            _ if uv_register(draw) == REG_COLOUR => true,
            Some(s) => s[0] != 0.0 || s[1] != 0.0,
            None if uniforms.len() > 16 => false,
            None => draw
                .vertex_layout
                .attributes
                .iter()
                .any(|a| a.reg_index == uv_register(draw)),
        };
        let samples = samples
            && words.is_some()
            && *samplers
                .entry(draw.fragment_program_header)
                .or_insert_with(|| program_samples(memory, draw.fragment_program_header));
        let texture = match words {
            Some(w) if samples => *decoded.entry(w).or_insert_with(|| {
                if shapes(w[2] & !3).is_some_and(|shape| offscreen_viable(w, &shape)) {
                    // Read from the buffer's picture later: a 1 x 1 transparent texture holds the slot.
                    scene.textures.push(Texture {
                        width: 1,
                        height: 1,
                        rgba: vec![0; 4].into(),
                        linear: false,
                    });
                    waiting.push((scene.textures.len() - 1, w));
                    return Some(scene.textures.len() - 1);
                }
                texture::decode(w, memory).map(|t| {
                    scene.textures.push(t);
                    scene.textures.len() - 1
                })
            }),
            _ => None,
        };
        let has_texture = texture.is_some();
        let clip_space = takes_clip_space(draw, &uniforms);
        let uv_reg = uv_register(draw);
        // A fill program outputs the fragment uniforms' colour (four floats, when the game set them), not the
        // vertices' and not the tint's.
        let fill = draw.fragment_uniforms.get(..16).filter(|_| {
            *fills
                .entry(draw.fragment_program_header)
                .or_insert_with(|| program_fills(memory, draw.fragment_program_header))
        });
        let tint = match uniforms.get(18..22) {
            _ if fill.is_some() => [1.0; 4],
            Some(t) => [t[0], t[1], t[2], t[3]],
            None => [1.0; 4],
        };
        let scale = [
            uniforms.get(16).copied().unwrap_or(1.0),
            uniforms.get(17).copied().unwrap_or(1.0),
        ];
        let mut vertices: Vec<Option<Vertex>> = draw
            .indices
            .iter()
            .map(|&i| {
                shade_vertex(draw, &uniforms, viewport, i, clip_space, uv_reg).map(|mut v| {
                    // A clip-space program's coordinates are already 0..1: the scale belongs to the other programs.
                    if has_texture && !clip_space {
                        v.uv = [v.uv[0] * scale[0], v.uv[1] * scale[1]];
                    }
                    v
                })
            })
            .collect();
        if let Some(c) = fill {
            let f = |i: usize| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap());
            let colour = [f(0), f(1), f(2), f(3)];
            for v in vertices.iter_mut().flatten() {
                v.colour = colour;
            }
        }
        // The zone of the picture this draw samples, for the player who dumps the game's pictures.
        if let (Some(w), true, true) = (words, has_texture, dump::is_on()) {
            let offscreen = shapes(w[2] & !3).is_some_and(|shape| offscreen_viable(w, &shape));
            if let (false, Some(hash), Some((tw, th))) = (
                offscreen,
                texture::known_fingerprint(w),
                texture::dimensions(w),
            ) {
                let mut min = [f32::INFINITY; 2];
                let mut max = [f32::NEG_INFINITY; 2];
                for v in vertices.iter().flatten() {
                    for k in 0..2 {
                        min[k] = min[k].min(v.uv[k]);
                        max[k] = max[k].max(v.uv[k]);
                    }
                }
                dump::region(hash, tw, th, min, max);
            }
        }
        let blend = if fill.is_some() {
            Blend::Replace
        } else {
            *blends
                .entry(draw.fragment_program_header)
                .or_insert_with(|| program_blend(memory, draw.fragment_program_header))
        };
        scene.draws.push(PreparedDraw {
            triangles: triangles(draw.primitive, vertices.len()),
            vertices,
            texture,
            tint,
            blend,
            stencil: StencilTest::of(draw),
        });
    }
    Deferred { scene, waiting }
}

/// Whether the descriptor `words` can be read from a colour buffer of this shape: the texture is no larger than a
/// texture may be, the buffer is not empty, the descriptor is four bytes a texel (`U8U8U8U8`) and the surface's
/// format word holds only the swizzle (`SceGxmColorSwizzle4Mode`, bits 20 and 21; any other bit names another base
/// format, which is no four bytes a pixel).
fn offscreen_viable(words: [u32; 4], shape: &BufferShape) -> bool {
    let Some((width, height)) = texture::dimensions(words) else {
        return false;
    };
    width
        .checked_mul(height)
        .is_some_and(|n| n <= texture::MAX_TEXELS)
        && shape.width != 0
        && shape.height != 0
        && texture::four_component_mode(words).is_some()
        && shape.format & !(0x3 << 20) == 0
}

/// The texture a draw names when its data address is a colour buffer: the buffer's image, as the `width` x `height`
/// texture the descriptor declares (what was never drawn is transparent). `None` when the address is no known
/// buffer, or the descriptor or the surface is not four bytes a texel of the `U8U8U8U8` kind.
fn offscreen_texture<'t>(
    words: [u32; 4],
    buffers: &dyn Fn(u32) -> Option<&'t BufferImage>,
) -> Option<Texture> {
    let source = buffers(words[2] & !3)?;
    if !offscreen_viable(words, &source.shape()) {
        return None;
    }
    let picture = &source.picture;
    let (width, height) = texture::dimensions(words)?;
    if width.checked_mul(height)? > texture::MAX_TEXELS {
        return None;
    }
    let (target_w, target_h) = (picture.width, picture.height);
    if target_w == 0 || target_h == 0 {
        return None;
    }
    // The memory holds the buffer's pixels `stride` to a row; the descriptor numbers its texels row by row or in
    // Z-order and arranges the bytes of each by its component mode. Texel `i` of the descriptor is pixel `i` of the
    // memory, whichever shape each gives it.
    let stride = (source.stride as usize).max(1);
    let swizzled = texture::is_swizzled(words);
    // Only a descriptor of four bytes a texel reads a four-byte colour buffer (`U8U8U8U8`); any other is read from memory as before.
    let mode = texture::four_component_mode(words)?;
    // Only the swizzle (`SceGxmColorSwizzle4Mode`, bits 20 and 21: ABGR, ARGB, RGBA, BGRA) may be set; any other bit
    // names another base format (F16, U5U6U5, ...), which is no four bytes a pixel.
    if source.format & !(0x3 << 20) != 0 {
        return None;
    }
    let surface_mode = (source.format >> 20) & 3;
    let mut rgba = vec![0u8; width * height * 4];
    let (w, h) = (target_w, target_h);
    for ty in 0..height {
        for tx in 0..width {
            let index = if swizzled {
                texture::morton(tx, ty, width, height)
            } else {
                ty * width + tx
            };
            let (sx, sy) = (index % stride, index / stride);
            if sx < w && sy < h {
                let from = (sy * picture.width + sx) * 4;
                let mut px = [0u8; 4];
                px.copy_from_slice(&picture.rgba[from..from + 4]);
                // The picture is RGBA; the memory holds the surface's byte order, which the descriptor then reads.
                let px = texture::components(texture::surface_bytes(px, surface_mode), mode);
                rgba[(ty * width + tx) * 4..][..4].copy_from_slice(&px);
            } else {
                // Nothing was drawn there: transparent black, which a constant-one alpha mode makes opaque.
                let px = texture::components([0; 4], mode);
                rgba[(ty * width + tx) * 4..][..4].copy_from_slice(&px);
            }
        }
    }
    Some(Texture {
        width,
        height,
        rgba: rgba.into(),
        // A colour buffer is read with the nearest texel (measured, see `texture::is_linear`).
        linear: false,
    })
}

/// Renders `draws` in order over a black screen (see `prepare_scene` for when the memory is read).
pub fn render_scene(draws: &[DrawCall], memory: &Memory) -> Picture {
    rasterise_scene(&prepare_scene(draws, memory))
}

/// Draws a prepared scene over a black screen with the CPU rasteriser: one band of rows per thread, which gives the
/// same picture as one thread would.
pub fn rasterise_scene(scene: &PreparedScene) -> Picture {
    rasterise_onto(scene, Picture::black())
}

/// Draws a prepared scene over `picture` with the CPU rasteriser.
pub fn rasterise_onto(scene: &PreparedScene, mut picture: Picture) -> Picture {
    if picture.width == 0 || picture.height == 0 {
        return picture;
    }
    let prepared = &scene.draws;
    let materials: Vec<Material> = prepared
        .iter()
        .map(|p| Material {
            texture: p.texture.map(|i| &scene.textures[i]),
            tint: p.tint,
            blend: p.blend,
            stencil: p.stencil,
        })
        .collect();
    let (width, height) = (picture.width, picture.height);
    let threads = if prepared.is_empty() {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(8)
    };
    // Several bands for each thread, handed out as threads become free: the cost of a band depends on how much is
    // drawn over its rows, and equal bands would leave most threads waiting for the busiest one.
    let rows = height.div_ceil(threads * 4).max(1);
    let bands = Mutex::new(
        picture
            .rgba
            .chunks_mut(rows * width * 4)
            .enumerate()
            .map(|(n, chunk)| (n * rows, chunk)),
    );
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (prepared, materials, bands) = (prepared, &materials, &bands);
            scope.spawn(move || loop {
                let next = bands.lock().expect("band queue").next();
                let Some((y0, chunk)) = next else { break };
                let mut band = Band {
                    y0,
                    y1: y0 + chunk.len() / (width * 4),
                    width,
                    stencil: vec![0; chunk.len() / 4],
                    rgba: chunk,
                };
                for (p, material) in prepared.iter().zip(materials) {
                    for [i, j, k] in &p.triangles {
                        if let (Some(a), Some(b), Some(c)) =
                            (&p.vertices[*i], &p.vertices[*j], &p.vertices[*k])
                        {
                            rasterise(&mut band, [a, b, c], material);
                        }
                    }
                }
            });
        }
    });
    picture
}
