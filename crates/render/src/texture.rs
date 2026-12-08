//! Texture descriptors (`SceGxmTexture`, four control words) decoded to RGBA8.
//!
//! The field positions are the ones the kernel writes (see `kernel::texture` and docs/SOURCES.md): word 1 holds the
//! type in bits 29..31, the base format in bits 24..28 and the size (log2 in bits 16..19 / 0..3 for swizzled
//! textures, size minus one in bits 12..23 / 0..11 for linear ones); word 2 is the data address; word 3 holds the
//! component swizzle in bits 28..30.
use loader::Memory;

const TYPE_SWIZZLED: u32 = 0;
const TYPE_LINEAR: u32 = 3;
const FORMAT_U8U8: u32 = 0x07;
const FORMAT_U8U8U8U8: u32 = 0x0c;
const FORMAT_U8: u32 = 0x00;
/// Block-compressed formats: the extension bit (word 0, bit 31) is set and the base format is 5, 6 or 7
/// (`SCE_GXM_TEXTURE_BASE_FORMAT_UBC1`, `UBC2`, `UBC3` in vita-headers `gxm.h`).
const BC1: u32 = 0x85 & 0x1f;
const BC2: u32 = 0x86 & 0x1f;
const BC3: u32 = 0x87 & 0x1f;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    pub width: usize,
    pub height: usize,
    /// Row-major RGBA8.
    pub rgba: Vec<u8>,
}

impl Texture {
    /// The texel at `(x, y)`, clamped to the edges.
    pub fn texel(&self, x: i64, y: i64) -> [u8; 4] {
        let x = x.clamp(0, self.width as i64 - 1) as usize;
        let y = y.clamp(0, self.height as i64 - 1) as usize;
        let i = (y * self.width + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// The offset of texel `(x, y)` in a swizzled (Z-order) texture of `width` x `height` texels, both powers of two:
/// the bits of x and y are interleaved, x first, and when one dimension runs out its remaining bits are taken from
/// the other one in order.
pub fn morton(x: usize, y: usize, width: usize, height: usize) -> usize {
    let (xb, yb) = (width.trailing_zeros(), height.trailing_zeros());
    let (mut out, mut shift) = (0usize, 0u32);
    for bit in 0..xb.max(yb) {
        if bit < yb {
            out |= ((y >> bit) & 1) << shift;
            shift += 1;
        }
        if bit < xb {
            out |= ((x >> bit) & 1) << shift;
            shift += 1;
        }
    }
    out
}

fn rgb565(c: u16) -> [u8; 3] {
    let (r, g, b) = ((c >> 11) & 0x1f, (c >> 5) & 0x3f, c & 0x1f);
    [
        ((r << 3) | (r >> 2)) as u8,
        ((g << 2) | (g >> 4)) as u8,
        ((b << 3) | (b >> 2)) as u8,
    ]
}

/// One 4x4 colour block (8 bytes: two RGB565 endpoints and 2-bit indices). `four_colours` forces the opaque
/// four-colour mode that BC2 and BC3 always use; BC1 picks the mode from the endpoint order and may return a
/// transparent texel.
fn colour_block(block: &[u8], four_colours: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([block[0], block[1]]);
    let c1 = u16::from_le_bytes([block[2], block[3]]);
    let (a, b) = (rgb565(c0), rgb565(c1));
    let mix = |wa: u32, wb: u32, div: u32| -> [u8; 4] {
        let f = |i: usize| ((a[i] as u32 * wa + b[i] as u32 * wb) / div) as u8;
        [f(0), f(1), f(2), 255]
    };
    let palette = if c0 > c1 || four_colours {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(2, 1, 3),
            mix(1, 2, 3),
        ]
    } else {
        [
            [a[0], a[1], a[2], 255],
            [b[0], b[1], b[2], 255],
            mix(1, 1, 2),
            [0, 0, 0, 0],
        ]
    };
    let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|i| palette[((bits >> (2 * i)) & 3) as usize])
}

/// One 4x4 block of BC3 interpolated alpha (8 bytes: two endpoints and sixteen 3-bit indices).
fn alpha_block(block: &[u8]) -> [u8; 16] {
    let (a0, a1) = (block[0] as u32, block[1] as u32);
    let palette: [u8; 8] = if a0 > a1 {
        std::array::from_fn(|i| match i {
            0 => a0 as u8,
            1 => a1 as u8,
            _ => (((8 - i as u32) * a0 + (i as u32 - 1) * a1) / 7) as u8,
        })
    } else {
        std::array::from_fn(|i| match i {
            0 => a0 as u8,
            1 => a1 as u8,
            6 => 0,
            7 => 255,
            _ => (((6 - i as u32) * a0 + (i as u32 - 1) * a1) / 5) as u8,
        })
    };
    let mut bits = 0u64;
    for (i, b) in block[2..8].iter().enumerate() {
        bits |= (*b as u64) << (8 * i);
    }
    std::array::from_fn(|i| palette[((bits >> (3 * i)) & 7) as usize])
}

/// Decodes one block of a compressed format to sixteen RGBA texels (row-major within the block).
fn decode_block(format: u32, block: &[u8]) -> [[u8; 4]; 16] {
    match format {
        BC1 => colour_block(block, false),
        BC2 => {
            let mut texels = colour_block(&block[8..16], true);
            for (i, t) in texels.iter_mut().enumerate() {
                let nibble = (block[i / 2] >> (4 * (i % 2))) & 0xf;
                t[3] = nibble * 17;
            }
            texels
        }
        _ => {
            let alpha = alpha_block(&block[0..8]);
            let mut texels = colour_block(&block[8..16], true);
            for (t, a) in texels.iter_mut().zip(alpha) {
                t[3] = a;
            }
            texels
        }
    }
}

/// Most texels one texture may have: 4096 x 4096.
pub(crate) const MAX_TEXELS: usize = 1 << 24;

/// The four bytes of a four-component texel in memory order, arranged as RGBA by the descriptor's component mode
/// (`SceGxmTextureSwizzle4Mode`: the names list the components from the high byte to the low byte of the
/// little-endian texel; a `1` is a constant one).
pub(crate) fn components(src: [u8; 4], mode: u32) -> [u8; 4] {
    match mode {
        0 => [src[0], src[1], src[2], src[3]], // ABGR
        1 => [src[2], src[1], src[0], src[3]], // ARGB
        2 => [src[3], src[2], src[1], src[0]], // RGBA
        3 => [src[1], src[2], src[3], src[0]], // BGRA
        4 => [src[0], src[1], src[2], 255],    // 1BGR
        5 => [src[2], src[1], src[0], 255],    // 1RGB
        6 => [src[3], src[2], src[1], 255],    // RGB1
        _ => [src[1], src[2], src[3], 255],    // BGR1
    }
}

/// The inverse of [`components`] for the four modes a colour surface can have (`SceGxmColorSwizzle4Mode`: ABGR,
/// ARGB, RGBA, BGRA): the bytes a surface of `mode` holds for an RGBA pixel.
pub(crate) fn surface_bytes(rgba: [u8; 4], mode: u32) -> [u8; 4] {
    match mode & 3 {
        0 => rgba,
        1 => [rgba[2], rgba[1], rgba[0], rgba[3]],
        2 => [rgba[3], rgba[2], rgba[1], rgba[0]],
        _ => [rgba[3], rgba[0], rgba[1], rgba[2]],
    }
}

/// The four-byte format of a descriptor with its component mode: `Some(mode)` for `U8U8U8U8`, the only format a
/// colour buffer is read as.
pub(crate) fn four_component_mode(words: [u32; 4]) -> Option<u32> {
    ((words[1] >> 24) & 0x1f == FORMAT_U8U8U8U8).then_some((words[3] >> 28) & 7)
}

/// Whether the descriptor lays its texels out in Z-order (`TYPE_SWIZZLED`) rather than row by row.
pub(crate) fn is_swizzled(words: [u32; 4]) -> bool {
    words[1] >> 29 == TYPE_SWIZZLED
}

/// The width and height in texels the control words describe, for a type this module knows.
pub fn dimensions(words: [u32; 4]) -> Option<(usize, usize)> {
    match words[1] >> 29 {
        TYPE_SWIZZLED => Some((
            1usize << ((words[1] >> 16) & 0xf),
            1usize << (words[1] & 0xf),
        )),
        TYPE_LINEAR => Some((
            (((words[1] >> 12) & 0xfff) + 1) as usize,
            ((words[1] & 0xfff) + 1) as usize,
        )),
        _ => None,
    }
}

/// Decodes the base level of the texture the four control words describe, reading its data from `memory`.
/// `None` for a type, format or size that is not supported yet, or data that is not readable.
pub fn decode(words: [u32; 4], memory: &Memory) -> Option<Texture> {
    let kind = words[1] >> 29;
    let base = (words[1] >> 24) & 0x1f;
    let extended = words[0] >> 31 == 1;
    let swizzle = (words[3] >> 28) & 7;
    let (width, height) = dimensions(words)?;
    if width.checked_mul(height)? > MAX_TEXELS {
        return None;
    }
    if extended && matches!(base, BC1 | BC2 | BC3) {
        // Compressed textures are 4x4 blocks; swizzled ones order the blocks in Z-order.
        if width % 4 != 0 || height % 4 != 0 {
            return None;
        }
        let (bw, bh) = (width / 4, height / 4);
        let block_bytes = if base == BC1 { 8 } else { 16 };
        let data = memory.read(words[2] & !3, bw * bh * block_bytes).ok()?;
        let mut rgba = vec![0u8; width * height * 4];
        for by in 0..bh {
            for bx in 0..bw {
                let at = if kind == TYPE_SWIZZLED {
                    morton(bx, by, bw, bh)
                } else {
                    by * bw + bx
                };
                let texels = decode_block(base, &data[at * block_bytes..(at + 1) * block_bytes]);
                for (i, t) in texels.iter().enumerate() {
                    let (x, y) = (bx * 4 + i % 4, by * 4 + i / 4);
                    rgba[(y * width + x) * 4..][..4].copy_from_slice(t);
                }
            }
        }
        return Some(Texture {
            width,
            height,
            rgba,
        });
    }
    let bytes_per_texel = match base {
        FORMAT_U8 => 1,
        FORMAT_U8U8 => 2,
        FORMAT_U8U8U8U8 => 4,
        _ => return None,
    };
    let data = memory
        .read(words[2] & !3, width * height * bytes_per_texel)
        .ok()?;
    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let at = if kind == TYPE_SWIZZLED {
                morton(x, y, width, height)
            } else {
                y * width + x
            };
            let src = &data[at * bytes_per_texel..(at + 1) * bytes_per_texel];
            let out = match base {
                FORMAT_U8 => [src[0], src[0], src[0], 255],
                // Two components, in memory order; the colour decoding of them is a guess until measured.
                FORMAT_U8U8 => [src[0], src[1], 0, 255],
                _ => components([src[0], src[1], src[2], src[3]], swizzle),
            };
            let o = (y * width + x) * 4;
            rgba[o..o + 4].copy_from_slice(&out);
        }
    }
    Some(Texture {
        width,
        height,
        rgba,
    })
}
