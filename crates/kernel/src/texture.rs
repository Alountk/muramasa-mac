//! `SceGxmTexture`: the 16-byte texture descriptor the game builds in its own memory.
//!
//! The field positions come from the public vita-headers `gxm.h` (bit-fields of four control words). The headers
//! do not say how sizes are stored, so those are our own choices (see docs/SOURCES.md): linear and tiled-style
//! textures keep `width - 1` and `height - 1` in 12-bit fields, swizzled and cube ones keep log2 in 4 bits, and the
//! mip count is stored as given. Nothing here touches GXM state, so it works before `sceGxmInitialize` too.
use crate::{Error, Res, ERR_INVALID_VALUE};
use loader::Memory;

pub const SCE_GXM_TEXTURE_GET_FORMAT: u32 = 0xe868_d2b3;
pub const SCE_GXM_TEXTURE_GET_HEIGHT: u32 = 0x5420_a086;
pub const SCE_GXM_TEXTURE_GET_WIDTH: u32 = 0x126a_3eb3;
pub const SCE_GXM_TEXTURE_INIT_CUBE: u32 = 0x11dc_8dc9;
pub const SCE_GXM_TEXTURE_INIT_CUBE_ARBITRARY: u32 = 0xe3df_5e3b;
pub const SCE_GXM_TEXTURE_INIT_LINEAR: u32 = 0x4811_aecb;
pub const SCE_GXM_TEXTURE_INIT_SWIZZLED: u32 = 0xd572_d547;
pub const SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY: u32 = 0x5dbf_ba2c;
pub const SCE_GXM_TEXTURE_SET_MAG_FILTER: u32 = 0xfa69_5fd7;
pub const SCE_GXM_TEXTURE_SET_MIN_FILTER: u32 = 0x4167_64e3;
pub const SCE_GXM_TEXTURE_SET_MIP_FILTER: u32 = 0x1ca9_fe0b;
pub const SCE_GXM_TEXTURE_SET_MIPMAP_COUNT: u32 = 0xd2dc_4643;
pub const SCE_GXM_TEXTURE_SET_PALETTE: u32 = 0xdd6a_abfa;
pub const SCE_GXM_TEXTURE_SET_U_ADDR_MODE: u32 = 0x4281_763e;
pub const SCE_GXM_TEXTURE_SET_V_ADDR_MODE: u32 = 0x126c_daa3;

/// `SceGxmTextureType` >> 29.
const TYPE_SWIZZLED: u32 = 0;
const TYPE_CUBE: u32 = 2;
const TYPE_LINEAR: u32 = 3;
const TYPE_SWIZZLED_ARBITRARY: u32 = 5;
const TYPE_CUBE_ARBITRARY: u32 = 7;

const MAX_SIZE: u32 = 4096;
const MAX_MIPS: u32 = 13;

fn bits(word: u32, low: u32, count: u32) -> u32 {
    (word >> low) & ((1u32 << count) - 1)
}

fn with(word: u32, low: u32, count: u32, value: u32) -> u32 {
    let mask = ((1u32 << count) - 1) << low;
    (word & !mask) | ((value << low) & mask)
}

fn power_of_two(n: u32) -> bool {
    n != 0 && n & (n - 1) == 0
}

fn word(memory: &Memory, at: u32) -> Result<u32, Error> {
    memory.read_u32(at).map_err(Error::Memory)
}

fn put(memory: &mut Memory, at: u32, value: u32) -> Result<(), Error> {
    memory.write_u32(at, value).map_err(Error::Memory)
}

/// `sceGxmTextureInit*(texture, data, format, width, height, mipCount)`.
fn init(
    memory: &mut Memory,
    nid: u32,
    [texture, data, format, width]: [u32; 4],
    height: u32,
    mips: u32,
) -> Result<u32, Error> {
    let (kind, pot) = match nid {
        SCE_GXM_TEXTURE_INIT_SWIZZLED => (TYPE_SWIZZLED, true),
        SCE_GXM_TEXTURE_INIT_CUBE => (TYPE_CUBE, true),
        SCE_GXM_TEXTURE_INIT_LINEAR => (TYPE_LINEAR, false),
        SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY => (TYPE_SWIZZLED_ARBITRARY, false),
        _ => (TYPE_CUBE_ARBITRARY, false),
    };
    let cube = kind == TYPE_CUBE || kind == TYPE_CUBE_ARBITRARY;
    let ok = (1..=MAX_SIZE).contains(&width)
        && (1..=MAX_SIZE).contains(&height)
        && (1..=MAX_MIPS).contains(&mips)
        && data & 0xf == 0
        && (!pot || (power_of_two(width) && power_of_two(height)))
        && (!cube || width == height);
    if !ok {
        return Ok(ERR_INVALID_VALUE);
    }
    let (w0, w1) = if pot {
        let size = (width.trailing_zeros() << 16) | height.trailing_zeros();
        (0, size)
    } else {
        (0, ((width - 1) << 12) | (height - 1))
    };
    let mut w0 = with(w0, 17, 4, mips);
    w0 = with(w0, 31, 1, format >> 31);
    let mut w1 = w1;
    w1 = with(w1, 24, 5, (format >> 24) & 0x1f);
    w1 = with(w1, 29, 3, kind);
    let w2 = (data >> 2) << 2;
    let w3 = with(0, 28, 3, (format >> 12) & 7);
    // All four words must be reachable before the first is written: a failure leaves the descriptor alone.
    let old: Vec<u32> = (0..4)
        .map(|i| word(memory, texture + 4 * i))
        .collect::<Result<_, _>>()?;
    for (i, w) in [w0, w1, w2, w3].into_iter().enumerate() {
        if let Err(e) = put(memory, texture + 4 * i as u32, w) {
            for (j, o) in old.iter().enumerate().take(i) {
                let _ = put(memory, texture + 4 * j as u32, *o);
            }
            return Err(e);
        }
    }
    Ok(0)
}

fn dimension(memory: &Memory, texture: u32, width: bool) -> Result<u32, Error> {
    let w1 = word(memory, texture + 4)?;
    let kind = bits(w1, 29, 3);
    Ok(if kind == TYPE_SWIZZLED || kind == TYPE_CUBE {
        1 << if width {
            bits(w1, 16, 4)
        } else {
            bits(w1, 0, 4)
        }
    } else if width {
        bits(w1, 12, 12) + 1
    } else {
        bits(w1, 0, 12) + 1
    })
}

/// Sets `count` bits at `low` of control word 0 to `value`, if it is below `limit`.
fn set0(
    memory: &mut Memory,
    texture: u32,
    low: u32,
    count: u32,
    value: u32,
    limit: u32,
) -> Result<u32, Error> {
    if value >= limit {
        return Ok(ERR_INVALID_VALUE);
    }
    let w0 = word(memory, texture)?;
    put(memory, texture, with(w0, low, count, value))?;
    Ok(0)
}

/// The texture calls; `None` when `nid` is not one of them.
pub(crate) fn texture_call(
    nid: u32,
    [a0, a1, a2, a3]: [u32; 4],
    stack: u32,
    memory: &mut Memory,
) -> Result<Option<Res>, Error> {
    let ret = |v: u32| Ok(Some(Res::Ret(v)));
    // Every call reads or writes the 16 bytes at its first argument (and `init` two stack words): an address
    // that wraps is refused here, before any access.
    let texture_calls = [
        SCE_GXM_TEXTURE_INIT_LINEAR,
        SCE_GXM_TEXTURE_INIT_SWIZZLED,
        SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY,
        SCE_GXM_TEXTURE_INIT_CUBE,
        SCE_GXM_TEXTURE_INIT_CUBE_ARBITRARY,
        SCE_GXM_TEXTURE_GET_WIDTH,
        SCE_GXM_TEXTURE_GET_HEIGHT,
        SCE_GXM_TEXTURE_GET_FORMAT,
        SCE_GXM_TEXTURE_SET_U_ADDR_MODE,
        SCE_GXM_TEXTURE_SET_V_ADDR_MODE,
        SCE_GXM_TEXTURE_SET_MAG_FILTER,
        SCE_GXM_TEXTURE_SET_MIN_FILTER,
        SCE_GXM_TEXTURE_SET_MIP_FILTER,
        SCE_GXM_TEXTURE_SET_MIPMAP_COUNT,
        SCE_GXM_TEXTURE_SET_PALETTE,
    ];
    let init_calls = [
        SCE_GXM_TEXTURE_INIT_LINEAR,
        SCE_GXM_TEXTURE_INIT_SWIZZLED,
        SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY,
        SCE_GXM_TEXTURE_INIT_CUBE,
        SCE_GXM_TEXTURE_INIT_CUBE_ARBITRARY,
    ];
    // Only the initialisers read the two stack words.
    let stack_wraps = init_calls.contains(&nid) && stack.checked_add(8).is_none();
    if (texture_calls.contains(&nid) && a0.checked_add(16).is_none()) || stack_wraps {
        return Err(Error::BadArgument { nid });
    }
    match nid {
        SCE_GXM_TEXTURE_INIT_LINEAR
        | SCE_GXM_TEXTURE_INIT_SWIZZLED
        | SCE_GXM_TEXTURE_INIT_SWIZZLED_ARBITRARY
        | SCE_GXM_TEXTURE_INIT_CUBE
        | SCE_GXM_TEXTURE_INIT_CUBE_ARBITRARY => {
            let height = word(memory, stack)?;
            let mips = word(memory, stack + 4)?;
            ret(init(memory, nid, [a0, a1, a2, a3], height, mips)?)
        }
        SCE_GXM_TEXTURE_GET_WIDTH => ret(dimension(memory, a0, true)?),
        SCE_GXM_TEXTURE_GET_HEIGHT => ret(dimension(memory, a0, false)?),
        SCE_GXM_TEXTURE_GET_FORMAT => {
            let (w0, w1, w3) = (
                word(memory, a0)?,
                word(memory, a0 + 4)?,
                word(memory, a0 + 12)?,
            );
            ret((bits(w0, 31, 1) << 31) | (bits(w1, 24, 5) << 24) | (bits(w3, 28, 3) << 12))
        }
        SCE_GXM_TEXTURE_SET_U_ADDR_MODE => ret(set0(memory, a0, 6, 3, a1, 8)?),
        SCE_GXM_TEXTURE_SET_V_ADDR_MODE => ret(set0(memory, a0, 3, 3, a1, 8)?),
        SCE_GXM_TEXTURE_SET_MAG_FILTER => ret(set0(memory, a0, 12, 2, a1, 4)?),
        SCE_GXM_TEXTURE_SET_MIN_FILTER => ret(set0(memory, a0, 10, 2, a1, 4)?),
        // `SCE_GXM_TEXTURE_MIP_FILTER_ENABLED` is 0x200, the field's own bit.
        SCE_GXM_TEXTURE_SET_MIP_FILTER => {
            if a1 != 0 && a1 != 0x200 {
                return ret(ERR_INVALID_VALUE);
            }
            ret(set0(memory, a0, 9, 1, a1 >> 9, 2)?)
        }
        SCE_GXM_TEXTURE_SET_MIPMAP_COUNT => {
            if !(1..=MAX_MIPS).contains(&a1) {
                return ret(ERR_INVALID_VALUE);
            }
            ret(set0(memory, a0, 17, 4, a1, 16)?)
        }
        // The palette address is kept in 64-byte units.
        SCE_GXM_TEXTURE_SET_PALETTE => {
            if a1 & 0x3f != 0 {
                return ret(ERR_INVALID_VALUE);
            }
            let w3 = word(memory, a0 + 12)?;
            put(memory, a0 + 12, with(w3, 0, 26, a1 >> 6))?;
            ret(0)
        }
        _ => Ok(None),
    }
}
