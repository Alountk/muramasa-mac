//! Guest memory and a loader for the modules read by the `sce` crate.
//!
//! Memory is a set of non-overlapping regions at guest addresses. Loading copies each segment's file bytes, leaves the
//! rest of its memory size zero, and, for a relocatable module, rewrites every relocation target for the chosen
//! bases (the record format and the file's own bases are in `sce::Relocation`).

use sce::{Module, Relocation, RelocationKind};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The region would overlap one already mapped, or run past the 32-bit address space.
    BadRegion,
    /// An access (or a relocation target) is not inside one mapped region.
    Unmapped(u32),
    /// A `movw`/`movt` relocation points at bytes that are not that instruction.
    NotAnInstruction(u32),
    /// A relocation names a segment the caller gave no base for.
    NoBase(u8),
}

struct Region {
    base: u32,
    data: Vec<u8>,
}

/// Guest memory: little-endian, byte-addressable, accesses must lie inside one region.
#[derive(Default)]
pub struct Memory {
    regions: Vec<Region>,
}

impl Memory {
    pub fn new() -> Memory {
        Memory::default()
    }

    /// Maps `size` zero bytes at `base`.
    pub fn map(&mut self, base: u32, size: u32) -> Result<(), Error> {
        let end = base.checked_add(size).ok_or(Error::BadRegion)?;
        if self
            .regions
            .iter()
            .any(|r| u64::from(base) < u64::from(r.base) + r.data.len() as u64 && r.base < end)
        {
            return Err(Error::BadRegion);
        }
        self.regions.push(Region {
            base,
            data: vec![0; size as usize],
        });
        Ok(())
    }

    fn locate(&self, va: u32, len: usize) -> Result<(usize, usize), Error> {
        self.regions
            .iter()
            .enumerate()
            .find_map(|(i, r)| {
                let at = usize::try_from(va.checked_sub(r.base)?).ok()?;
                (at.checked_add(len)? <= r.data.len()).then_some((i, at))
            })
            .ok_or(Error::Unmapped(va))
    }

    pub fn read(&self, va: u32, len: usize) -> Result<&[u8], Error> {
        let (i, at) = self.locate(va, len)?;
        Ok(&self.regions[i].data[at..at + len])
    }

    pub fn write(&mut self, va: u32, bytes: &[u8]) -> Result<(), Error> {
        let (i, at) = self.locate(va, bytes.len())?;
        self.regions[i].data[at..at + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    pub fn read_u16(&self, va: u32) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.read(va, 2)?.try_into().unwrap()))
    }

    pub fn read_u32(&self, va: u32) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.read(va, 4)?.try_into().unwrap()))
    }

    pub fn write_u16(&mut self, va: u32, v: u16) -> Result<(), Error> {
        self.write(va, &v.to_le_bytes())
    }

    pub fn write_u32(&mut self, va: u32, v: u32) -> Result<(), Error> {
        self.write(va, &v.to_le_bytes())
    }
}

/// Applies relocation records. `bases[i]` is where segment `i` was mapped.
pub fn relocate(memory: &mut Memory, records: &[Relocation], bases: &[u32]) -> Result<(), Error> {
    for r in records {
        let base_of = |segment: u8| {
            bases
                .get(usize::from(segment))
                .copied()
                .ok_or(Error::NoBase(segment))
        };
        let at = base_of(r.target_segment)?.wrapping_add(r.offset);
        let value = r.value(base_of(r.symbol_segment)?);
        match r.kind {
            RelocationKind::Abs32 => memory.write_u32(at, value)?,
            RelocationKind::ThumbMovw | RelocationKind::ThumbMovt => {
                // Encoding T3: first halfword `11110 i 10 0 1 0 0 imm4` (`movw`) or `... 1 1 0 0 imm4` (`movt`);
                // second halfword `0 imm3 Rd imm8`.
                let (first, second) = (memory.read_u16(at)?, memory.read_u16(at.wrapping_add(2))?);
                let opcode = if r.kind == RelocationKind::ThumbMovw {
                    0xf240
                } else {
                    0xf2c0
                };
                if first & 0xfbf0 != opcode || second & 0x8000 != 0 {
                    return Err(Error::NotAnInstruction(at));
                }
                let imm = value & 0xffff;
                let first = (first & 0xfbf0) | ((imm >> 11 & 1) << 10) as u16 | (imm >> 12) as u16;
                let second =
                    (second & 0x8f00) | ((imm >> 8 & 7) << 12) as u16 | (imm & 0xff) as u16;
                memory.write_u16(at, first)?;
                memory.write_u16(at.wrapping_add(2), second)?;
            }
        }
    }
    Ok(())
}

/// One imported function: where its stub sits. The CPU treats an arrival at `stub` as a call into the system layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub library: String,
    pub nid: u32,
    pub stub: u32,
}

/// A module placed in memory.
pub struct Loaded {
    /// Where each segment of the module was mapped.
    pub bases: Vec<u32>,
    pub imports: Vec<Import>,
    /// The start routine's address (module information `+0x44`, a segment-0 offset, plus the load base). The Thumb bit
    /// is not included: the export table gives the same routine with it set.
    pub start: u32,
}

/// Page size used to place a relocatable module's later segments.
pub const PAGE: u32 = 0x1000;

/// Maps the segments of `module` into `memory`. With `base` = `None` each segment goes at its own address (the main
/// executable); with `Some(b)` segment 0 goes at `b` and every later segment on the next page after the previous
/// one (the layout the relocation records assume), and the relocations are applied.
pub fn load(memory: &mut Memory, module: &Module, base: Option<u32>) -> Result<Loaded, Error> {
    let mut bases = Vec::new();
    let mut next = base;
    for s in &module.segments {
        let at = match next {
            None => s.vaddr,
            Some(b) => b,
        };
        memory.map(at, s.mem_size)?;
        memory.write(at, s.data)?;
        bases.push(at);
        next = next.map(|b| (b.wrapping_add(s.mem_size).wrapping_add(PAGE - 1)) & !(PAGE - 1));
    }
    if base.is_some() {
        relocate(memory, &module.relocations, &bases)?;
    }
    let imports = module
        .libraries
        .iter()
        .flat_map(|l| {
            l.functions.iter().map(|&(nid, stub)| Import {
                library: l.name.clone(),
                nid,
                stub,
            })
        })
        .collect();
    Ok(Loaded {
        start: bases
            .first()
            .copied()
            .unwrap_or(0)
            .wrapping_add(module.info.start),
        bases,
        imports,
    })
}
