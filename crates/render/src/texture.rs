//! Texture descriptors (`SceGxmTexture`, four control words) decoded to RGBA8.
//!
//! The field positions are the ones the kernel writes (see `kernel::texture` and docs/SOURCES.md): word 1 holds the
//! type in bits 29..31, the base format in bits 24..28 and the size (log2 in bits 16..19 / 0..3 for swizzled
//! textures, size minus one in bits 12..23 / 0..11 for linear ones); word 2 is the data address; word 3 holds the
//! component swizzle in bits 28..30.
use std::sync::Arc;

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
    /// Row-major RGBA8, shared: the decoded textures kept between scenes are handed out without copying their bytes,
    /// and the GPU knows a texture it has uploaded already by this allocation.
    pub rgba: Arc<[u8]>,
    /// Whether the sampler filters between the four nearest texels (bilinear) rather than taking the nearest one.
    pub linear: bool,
}

/// The bits of descriptor word 0 that make the sampler linear. Measured: the game's textures (descriptor word 0
/// `0x80021400`) are sampled with linear filtering by the reference runtime, and the colour buffers it samples
/// (word 0 `0x00020000`) with the nearest texel; no other descriptor word 0 has been seen.
const LINEAR_BITS: u32 = 0x1400;

/// Whether the descriptor `words` ask for linear filtering.
pub fn is_linear(words: [u32; 4]) -> bool {
    words[0] & LINEAR_BITS == LINEAR_BITS
}

impl Texture {
    /// The texel colour at texture coordinates `(u, v)` in texels (a texel's centre is at its index plus a half),
    /// as 0..255 floats: the nearest texel, or the blend of the four around the point when the texture is linear.
    /// Edges are clamped.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        // Beyond the texture the edge texel shows (edges clamp), so the coordinates are bounded first: an extreme
        // one must not overflow the neighbour index below. NaN becomes 0.
        let bound = |c: f32, size: usize| {
            if c.is_nan() {
                0.0
            } else {
                c.clamp(-1.0, size as f32 + 1.0)
            }
        };
        let (u, v) = (bound(u, self.width), bound(v, self.height));
        if !self.linear {
            let t = self.texel(u.floor() as i64, v.floor() as i64);
            return t.map(f32::from);
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let corners = [
            (self.texel(x0, y0), (1.0 - fx) * (1.0 - fy)),
            (self.texel(x0 + 1, y0), fx * (1.0 - fy)),
            (self.texel(x0, y0 + 1), (1.0 - fx) * fy),
            (self.texel(x0 + 1, y0 + 1), fx * fy),
        ];
        let mut out = [0.0f32; 4];
        for (texel, weight) in corners {
            for (o, c) in out.iter_mut().zip(texel) {
                *o += c as f32 * weight;
            }
        }
        out
    }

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
///
/// The game binds the same textures scene after scene, and decoding them was a third of the emulator thread's time in
/// combat, so a decoded texture is kept (per thread) with a hash of the bytes it was decoded from: the same control
/// words over the same bytes give the stored picture, and bytes the game has rewritten are decoded again. Hashing every
/// texture of every scene was itself a sixth of the emulator thread, so the bytes are only hashed again when the memory
/// reports a write to their pages since the last look ([`Memory::written_since`]).
pub fn decode(words: [u32; 4], memory: &Memory) -> Option<Texture> {
    let (addr, len) = source(words)?;
    let data = memory.read(addr, len).ok()?;
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let text_changes = crate::sharp::changes();
        if cache.text_changes != text_changes {
            *cache = Cache {
                text_changes,
                ..Cache::default()
            };
        }
        // The hash of `data`, once it has been worked out.
        let mut known = None;
        if let Some(entry) = cache.entries.get_mut(&words) {
            if entry.memory == memory.id() {
                if !memory.written_since(addr, len, entry.mark) {
                    return Some(entry.texture.clone());
                }
                let mark = memory.mark();
                let hash = fingerprint(data);
                if entry.fingerprint == hash {
                    entry.mark = mark;
                    return Some(entry.texture.clone());
                }
                known = Some(hash);
            }
        }
        let mark = memory.mark();
        let fingerprint = known.unwrap_or_else(|| fingerprint(data));
        // The player asked for the game's own pictures: written as the game has them, before any replacement.
        if crate::dump::is_on() {
            if let Some(original) = decode_uncached(words, memory) {
                crate::dump::write(fingerprint, &original);
            }
        }
        let texture = replaced(words, fingerprint)
            .or_else(|| Some(crate::sharp::sharpened(decode_uncached(words, memory)?)))?;
        let bytes = texture.rgba.len();
        if cache.bytes + bytes > cache_limit(crate::sharp::is_on()) {
            cache.entries.clear();
            cache.bytes = 0;
        }
        cache.bytes += bytes;
        if let Some(old) = cache.entries.insert(
            words,
            Cached {
                fingerprint,
                memory: memory.id(),
                mark,
                texture: texture.clone(),
            },
        ) {
            cache.bytes -= old.texture.rgba.len();
        }
        Some(texture)
    })
}

/// The fingerprint of the bytes `words` were last decoded from on this thread, if they were: the identity the pack and
/// the dumped pictures know the texture by.
pub(crate) fn known_fingerprint(words: [u32; 4]) -> Option<u64> {
    CACHE.with(|cache| cache.borrow().entries.get(&words).map(|e| e.fingerprint))
}

/// The player's own version of the texture, when one is installed ([`crate::pack`]).
fn replaced(words: [u32; 4], hash: u64) -> Option<Texture> {
    let (w, h) = dimensions(words)?;
    let (rgba, width, height) = crate::pack::replacement(hash, w, h)?;
    Some(Texture {
        width,
        height,
        rgba: rgba.into(),
        linear: is_linear(words),
    })
}

/// The decoded textures are kept at most this many bytes (RGBA), then the cache starts again. Text redrawn larger
/// takes 16 to 64 MB an atlas, so there is twice the room when it is.
fn cache_limit(redrawing_text: bool) -> usize {
    if redrawing_text {
        512 << 20
    } else {
        256 << 20
    }
}

struct Cached {
    fingerprint: u64,
    /// The memory the bytes were read from ([`Memory::id`]), and a [`Memory::mark`] taken when they last were.
    memory: u64,
    mark: u64,
    texture: Texture,
}

#[derive(Default)]
struct Cache {
    entries: std::collections::HashMap<[u32; 4], Cached>,
    bytes: usize,
    /// The switches of the redrawn text when the entries were decoded.
    text_changes: u64,
}

#[cfg(test)]
thread_local! {
    /// How many times this thread hashed texture bytes, for the tests.
    static HASHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

thread_local! {
    static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::new(Cache::default());
}

/// A 64-bit hash of `data`: each eight bytes are folded in with a 64 x 64 -> 128-bit multiplication whose halves are
/// XORed (as wyhash does), so that a change in one word cannot be undone by a change in the next. Four lanes take the
/// words of each 32 bytes in turn, from four different starting states, so the four multiplications of a step do not
/// wait for one another (the hash runs over every texture of every scene); the lanes are then folded together, and the
/// remaining words and bytes after them. It is not a cryptographic hash: the game's own memory is what it is run on.
pub(crate) fn fingerprint(data: &[u8]) -> u64 {
    #[cfg(test)]
    HASHED.with(|n| n.set(n.get() + 1));
    const K: [u64; 2] = [0xa076_1d64_78bd_642f, 0xe703_7ed1_a0b4_28db];
    fn fold(a: u64, b: u64) -> u64 {
        let product = u128::from(a) * u128::from(b);
        product as u64 ^ (product >> 64) as u64
    }
    let seed = K[0] ^ data.len() as u64;
    let mut lanes = [
        seed,
        seed.rotate_left(16),
        seed.rotate_left(32),
        seed.rotate_left(48),
    ];
    let mut blocks = data.chunks_exact(32);
    for block in &mut blocks {
        for (lane, word) in lanes.iter_mut().zip(block.chunks_exact(8)) {
            *lane = fold(*lane ^ u64::from_le_bytes(word.try_into().unwrap()), K[1]);
        }
    }
    // Folded once before the next lane joins, so that two lanes cannot trade places unseen.
    let mut h = fold(lanes[0], K[1]);
    for lane in &lanes[1..] {
        h = fold(h ^ lane, K[1]);
    }
    let mut chunks = blocks.remainder().chunks_exact(8);
    for c in &mut chunks {
        h = fold(h ^ u64::from_le_bytes(c.try_into().unwrap()), K[1]);
    }
    let mut tail = [0u8; 8];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    fold(h ^ u64::from_le_bytes(tail), K[0])
}

/// Where the data of the texture lies and how long it is, for the types and formats `decode_uncached` reads.
fn source(words: [u32; 4]) -> Option<(u32, usize)> {
    let base = (words[1] >> 24) & 0x1f;
    let extended = words[0] >> 31 == 1;
    let (width, height) = dimensions(words)?;
    if width.checked_mul(height)? > MAX_TEXELS {
        return None;
    }
    let len = if extended && matches!(base, BC1 | BC2 | BC3) {
        if width % 4 != 0 || height % 4 != 0 {
            return None;
        }
        (width / 4) * (height / 4) * if base == BC1 { 8 } else { 16 }
    } else {
        let bytes_per_texel = match base {
            FORMAT_U8 => 1,
            FORMAT_U8U8 => 2,
            FORMAT_U8U8U8U8 => 4,
            _ => return None,
        };
        width * height * bytes_per_texel
    };
    Some((words[2] & !3, len))
}

fn decode_uncached(words: [u32; 4], memory: &Memory) -> Option<Texture> {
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
            rgba: rgba.into(),
            linear: is_linear(words),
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
        rgba: rgba.into(),
        linear: is_linear(words),
    })
}

#[cfg(test)]
mod filter_tests {
    use super::*;

    /// A 2 x 1 texture, black then white.
    fn strip(linear: bool) -> Texture {
        Texture {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 255, 255, 255, 255].into(),
            linear,
        }
    }

    #[test]
    fn a_nearest_texture_takes_the_texel_under_the_point() {
        let t = strip(false);
        assert_eq!(t.sample(0.9, 0.5)[0], 0.0);
        assert_eq!(t.sample(1.1, 0.5)[0], 255.0);
    }

    #[test]
    fn a_linear_texture_blends_the_texels_around_the_point() {
        let t = strip(true);
        // The centres of the two texels are at 0.5 and 1.5: midway between them is an even mix.
        assert_eq!(t.sample(1.0, 0.5)[0], 127.5);
        // On a texel's centre it is that texel; beyond the first and last centres the edge is clamped.
        assert_eq!(t.sample(0.5, 0.5)[0], 0.0);
        assert_eq!(t.sample(1.5, 0.5)[0], 255.0);
        assert_eq!(t.sample(0.0, 0.5)[0], 0.0);
        assert_eq!(t.sample(2.0, 0.5)[0], 255.0);
        // A quarter of the way from the first centre to the second.
        assert_eq!(t.sample(0.75, 0.5)[0], 63.75);
    }

    #[test]
    fn coordinates_far_beyond_the_texture_show_its_edge_texel_without_overflowing() {
        for linear in [false, true] {
            let t = strip(linear);
            assert_eq!(t.sample(1e20, 0.5)[0], 255.0);
            assert_eq!(t.sample(-1e20, 0.5)[0], 0.0);
            assert_eq!(t.sample(f32::INFINITY, 1e30)[0], 255.0);
            assert_eq!(t.sample(f32::NAN, 0.5)[0], 0.0);
        }
    }

    #[test]
    fn the_game_textures_ask_for_linear_filtering_and_the_colour_buffers_for_the_nearest_texel() {
        // Measured: descriptor word 0 of the game's textures and of the colour buffers it samples.
        assert!(is_linear([0x8002_1400, 0, 0, 0]));
        assert!(!is_linear([0x0002_0000, 0, 0, 0]));
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    /// A 4 x 4 `U8U8U8U8` linear texture at 0x1000 whose first texel is `first`.
    fn memory_with(first: [u8; 4]) -> Memory {
        let mut memory = Memory::default();
        memory.map(0x1000, 0x1000).unwrap();
        let mut data = vec![7u8; 64];
        data[..4].copy_from_slice(&first);
        memory.write(0x1000, &data).unwrap();
        memory
    }

    const WORDS: [u32; 4] = [
        0,
        TYPE_LINEAR << 29 | FORMAT_U8U8U8U8 << 24 | 3 << 12 | 3,
        0x1000,
        0,
    ];

    #[test]
    fn a_texture_bound_again_is_the_one_decoded_before() {
        let memory = memory_with([1, 2, 3, 4]);
        let first = decode(WORDS, &memory).unwrap();
        assert_eq!(decode(WORDS, &memory).unwrap(), first);
        assert_eq!(first, decode_uncached(WORDS, &memory).unwrap());
    }

    #[test]
    fn unchanged_bytes_give_the_same_decoded_bytes_not_a_copy() {
        // The GPU keeps what it uploaded by this allocation: handing out a copy would upload it again every scene.
        let mut memory = memory_with([1, 2, 3, 4]);
        let first = decode(WORDS, &memory).unwrap();
        assert!(Arc::ptr_eq(
            &first.rgba,
            &decode(WORDS, &memory).unwrap().rgba
        ));
        memory.write(0x1000, &[9, 9, 9, 9]).unwrap();
        assert!(!Arc::ptr_eq(
            &first.rgba,
            &decode(WORDS, &memory).unwrap().rgba
        ));
    }

    #[test]
    fn bytes_nobody_wrote_are_not_hashed_again_and_the_same_bytes_rewritten_are_still_the_same_texture(
    ) {
        let hashed = || HASHED.with(|n| n.get());
        let mut memory = memory_with([1, 2, 3, 4]);
        let first = decode(WORDS, &memory).unwrap();
        let before = hashed();
        assert!(Arc::ptr_eq(
            &first.rgba,
            &decode(WORDS, &memory).unwrap().rgba
        ));
        assert_eq!(hashed(), before, "bytes nobody wrote were hashed again");
        // A write elsewhere in memory does not matter either.
        memory.map(0x8000, 0x1000).unwrap();
        memory.write(0x8000, &[1]).unwrap();
        decode(WORDS, &memory).unwrap();
        assert_eq!(hashed(), before);
        // The same bytes written again: hashed once, the same texture, then quiet again.
        let bytes = memory.read(0x1000, 4).unwrap().to_vec();
        memory.write(0x1000, &bytes).unwrap();
        assert!(Arc::ptr_eq(
            &first.rgba,
            &decode(WORDS, &memory).unwrap().rgba
        ));
        assert_eq!(hashed(), before + 1);
        decode(WORDS, &memory).unwrap();
        assert_eq!(hashed(), before + 1);
        // Different bytes: hashed once to see the change and the same hash kept for the new entry.
        memory.write(0x1000, &[9, 9, 9, 9]).unwrap();
        assert!(!Arc::ptr_eq(
            &first.rgba,
            &decode(WORDS, &memory).unwrap().rgba
        ));
        assert_eq!(hashed(), before + 2);
        decode(WORDS, &memory).unwrap();
        assert_eq!(hashed(), before + 2);
        // Another memory with the same words is never taken for this one.
        let other = memory_with([5, 6, 7, 8]);
        assert_eq!(
            decode(WORDS, &other).unwrap(),
            decode_uncached(WORDS, &other).unwrap()
        );
    }

    #[test]
    fn bytes_the_game_rewrote_are_decoded_again() {
        let mut memory = memory_with([1, 2, 3, 4]);
        let before = decode(WORDS, &memory).unwrap();
        memory.write(0x1000, &[9, 9, 9, 9]).unwrap();
        let after = decode(WORDS, &memory).unwrap();
        assert_ne!(after, before);
        assert_eq!(after, decode_uncached(WORDS, &memory).unwrap());
        // A change in the last byte of the data counts as well.
        memory.write(0x103f, &[1]).unwrap();
        assert_eq!(
            decode(WORDS, &memory).unwrap(),
            decode_uncached(WORDS, &memory).unwrap()
        );
    }

    #[test]
    fn a_change_in_the_odd_bytes_after_the_last_whole_word_is_seen() {
        // 3 x 3 texels of one byte: nine bytes, the ninth outside the eight-byte words.
        let words = [
            0,
            TYPE_LINEAR << 29 | FORMAT_U8 << 24 | 2 << 12 | 2,
            0x1000,
            0,
        ];
        let mut memory = memory_with([1, 2, 3, 4]);
        let before = decode(words, &memory).unwrap();
        memory.write(0x1008, &[200]).unwrap();
        let after = decode(words, &memory).unwrap();
        assert_ne!(after, before);
        assert_eq!(after, decode_uncached(words, &memory).unwrap());
    }

    #[test]
    fn every_word_of_the_lanes_and_words_that_change_places_are_seen() {
        // 72 bytes: two blocks of four lanes and one word after them.
        let data: Vec<u8> = (0..72u8).collect();
        let base = fingerprint(&data);
        for at in (0..72).step_by(8) {
            let mut changed = data.clone();
            changed[at + 3] ^= 0x40;
            assert_ne!(fingerprint(&changed), base, "a change at byte {}", at + 3);
        }
        // Two words of a lone block swapped: the lanes alone tell them apart.
        let block: Vec<u8> = (0..32u8).collect();
        for (a, b) in [(0, 8), (8, 16), (0, 24)] {
            let mut swapped = block.clone();
            for k in 0..8 {
                swapped.swap(a + k, b + k);
            }
            assert_ne!(
                fingerprint(&swapped),
                fingerprint(&block),
                "words at {a} and {b} of one block"
            );
        }
        // Two words of one block swapped, and the same word swapped between the two blocks.
        for (a, b) in [(0, 8), (8, 40), (16, 64)] {
            let mut swapped = data.clone();
            for k in 0..8 {
                swapped.swap(a + k, b + k);
            }
            assert_ne!(fingerprint(&swapped), base, "words at {a} and {b} swapped");
        }
    }

    #[test]
    fn two_changes_that_could_cancel_in_a_weak_mixer_are_both_seen() {
        // 3 x 3 texels of one byte; bytes 7 and 8 set to 0x80 and 0x10 together (the pair that cancelled in the first
        // hash this cache used), and each of them alone.
        let words = [
            0,
            TYPE_LINEAR << 29 | FORMAT_U8 << 24 | 2 << 12 | 2,
            0x1000,
            0,
        ];
        let mut memory = Memory::default();
        memory.map(0x1000, 0x1000).unwrap();
        memory.write(0x1000, &[0u8; 9]).unwrap();
        let zeros = decode(words, &memory).unwrap();
        memory.write(0x1007, &[0x80, 0x10]).unwrap();
        let both = decode(words, &memory).unwrap();
        assert_ne!(both, zeros);
        assert_eq!(both, decode_uncached(words, &memory).unwrap());
        assert_ne!(
            fingerprint(&[0, 0, 0, 0, 0, 0, 0, 0x80, 0x10]),
            fingerprint(&[0; 9])
        );
    }

    #[test]
    fn the_source_length_is_what_the_decoder_reads() {
        assert_eq!(source(WORDS), Some((0x1000, 64)));
        // BC1 4 x 4: one block of eight bytes.
        let bc1 = [
            1 << 31,
            TYPE_LINEAR << 29 | BC1 << 24 | 3 << 12 | 3,
            0x1000,
            0,
        ];
        assert_eq!(source(bc1), Some((0x1000, 8)));
    }
}

#[cfg(test)]
mod cache_limit_tests {
    use super::*;

    #[test]
    fn the_cache_is_only_larger_when_text_is_redrawn() {
        assert_eq!(cache_limit(false), 256 << 20);
        assert_eq!(cache_limit(true), 512 << 20);
    }
}
