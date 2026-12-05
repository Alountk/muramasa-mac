//! Reader for the module information and import table of the game's decrypted executable.
//!
//! Layout facts were measured from the user's own copy of the executable (see `docs/SOURCES.md`, the rows dated
//! 2026-12-03 and 2026-12-05, and `CLEANROOM.md`). Only fields whose meaning was checked against the data are
//! named; the rest stay available as raw words in [`ModuleInfo::words`].
//!
//! The executable is a 32-bit little-endian ELF for ARM whose header field `e_entry` is not a code address: it is
//! `segment << 30 | offset` and points at the module information block, which holds (among other things) the range
//! of the import table.

use std::ops::Range;

/// Size in bytes of one import-table entry (every entry measured declares it).
pub const IMPORT_ENTRY_SIZE: u32 = 0x34;
/// Size in bytes of one unwind-index entry.
pub const UNWIND_ENTRY_SIZE: u32 = 8;
/// Size in bytes of one export-table entry (the low half of its first word).
pub const EXPORT_ENTRY_SIZE: u32 = 0x20;
/// Bytes of the module information block kept as raw words (0x70, the part read so far).
pub const INFO_WORDS: usize = 28;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a 32-bit little-endian ELF, or too short to hold its own headers.
    NotElf,
    /// A 32-bit ELF, but not for ARM (machine 40).
    NotArm,
    /// A segment, table or string points outside the loaded image.
    OutOfImage,
    /// `e_entry` does not name a loaded segment, or its offset leaves that segment.
    BadEntry,
    /// The import range is not a whole number of entries, or an entry declares another size.
    BadImportTable,
    /// The export range is not a whole number of entries, or an entry declares another size.
    BadExportTable,
    /// The unwind index range is not a whole number of entries, or an entry's first word has its top bit set.
    BadUnwindTable,
    /// A relocation segment is not a whole number of 12-byte records, or a record has a field this reader does not know.
    BadRelocationTable,
}

/// Size in bytes of one relocation record.
pub const RELOCATION_SIZE: usize = 12;

/// What a relocation writes at its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocationKind {
    /// ELF type 2: the 32-bit word at the target becomes the address.
    Abs32,
    /// ELF type `0x2f`: the 16-bit immediate of the Thumb-2 `movw` at the target becomes the low half of the address.
    ThumbMovw,
    /// ELF type `0x30`: the immediate of the Thumb-2 `movt` at the target becomes the high half of the address.
    ThumbMovt,
}

/// One relocation record (12 bytes, little-endian words `[kind << 8 | symbol_segment << 4 | target_segment << 16, addend,
/// offset]`). The module file is stored as if loaded with segment 0 at `0x81000000` and each later segment on the next
/// 4 KiB page after the previous one; loading it elsewhere means writing `base[symbol_segment] + addend` at
/// `target_segment`'s `offset`. Measured on all five modules: for every record whose target lies in the file, the stored
/// value equals that formula with the file's own bases (see `docs/SOURCES.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relocation {
    pub kind: RelocationKind,
    /// Segment whose load address the value is relative to.
    pub symbol_segment: u8,
    /// Segment holding the word or instruction to patch.
    pub target_segment: u8,
    /// Offset of the value inside the symbol segment.
    pub addend: u32,
    /// Offset of the patched word or instruction inside the target segment.
    pub offset: u32,
}

impl Relocation {
    /// The value this record writes when the symbol segment is loaded at `base`: the whole address for
    /// [`RelocationKind::Abs32`], one half of it (in the low 16 bits) for a `movw` or `movt`.
    pub fn value(&self, base: u32) -> u32 {
        let address = base.wrapping_add(self.addend);
        match self.kind {
            RelocationKind::Abs32 => address,
            RelocationKind::ThumbMovw => address & 0xffff,
            RelocationKind::ThumbMovt => address >> 16,
        }
    }
}

/// One loadable segment: guest address, bytes present in the file, and size in memory (the rest is zero).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment<'a> {
    pub vaddr: u32,
    pub mem_size: u32,
    pub data: &'a [u8],
    /// Program-header flags (bit 0 execute, bit 1 write, bit 2 read).
    pub flags: u32,
}

/// The module information block (`e_entry`). Offsets in the `*_range` fields are relative to segment 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleInfo {
    /// The module name, up to 27 bytes at `+4`.
    pub name: String,
    /// Range of the export table (`+0x24`, `+0x28`).
    pub exports: Range<u32>,
    /// Range of the import table (`+0x2c`, `+0x30`).
    pub imports: Range<u32>,
    /// The module's own NID (`+0x34`).
    pub nid: u32,
    /// Start routine (`+0x44`, segment-0 offset) and stop routine (`+0x48`, `0xffffffff` when absent).
    pub start: u32,
    pub stop: u32,
    /// ARM exception index and table ranges (`+0x4c..+0x58`): the unwind data, which also marks function bounds.
    pub exidx: Range<u32>,
    pub extab: Range<u32>,
    /// The first words of the block, little-endian, including everything above.
    pub words: [u32; INFO_WORDS],
}

/// What the unwind index says about one function (ARM exception-handling ABI index, 8 bytes per entry).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unwind {
    /// The second word is `1`: the function cannot be unwound (the start routine, and the end marker).
    CantUnwind,
    /// The second word has its top bit set: a compact unwind description held in the word itself.
    Inline(u32),
    /// Otherwise the second word is an offset to a longer description; this is that description's guest address.
    Table(u32),
}

/// One entry of the unwind index. The index is sorted by address, so the next entry's address bounds the code this
/// entry covers; it is not necessarily the function's end, because the ARM ABI only requires entries for functions
/// that can unwind (a leaf function without one can sit between two entries). The last entry of the measured
/// executable is not a function but an end marker (the address of the module information block).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnwindEntry {
    /// Guest address of the first instruction, without the Thumb bit.
    pub address: u32,
    /// The function starts in Thumb state (the index stores the address with bit 0 set).
    pub thumb: bool,
    pub unwind: Unwind,
}

/// One entry of the export table (`0x20` bytes): symbols the module exports, each a NID and an address. Word 1 holds
/// an attribute in its low half (`0x8000` in the executable) and the number of functions in its high half; word 2 is
/// the number of variables and word 3 the number of TLS variables; words 6 and 7 point at the NID table and the
/// address table, which list the functions first, then the variables, then the TLS variables. In the measured
/// executable there is one entry with 1 function (the start routine, an odd address: Thumb state) and 2 variables
/// (the module information block itself, and one at `0x81424938` that is not identified); the count was checked
/// against the distance between the two tables (12 bytes, 3 words).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// The entry's eight words, little-endian.
    pub words: [u32; 8],
    pub functions: u16,
    pub variables: u32,
    pub tls_variables: u32,
    /// NIDs and addresses of all the symbols, functions first. An odd function address means Thumb state.
    pub symbols: Vec<(u32, u32)>,
}

/// A library the module imports from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub name: String,
    pub nid: u32,
    pub version: u16,
    pub attributes: u16,
    /// NIDs of the imported functions, and the guest addresses of their stubs (same order).
    pub functions: Vec<(u32, u32)>,
    /// NIDs of the imported variables, and the guest addresses of their slots (same order).
    pub variables: Vec<(u32, u32)>,
}

#[derive(Debug)]
pub struct Module<'a> {
    pub segments: Vec<Segment<'a>>,
    pub info: ModuleInfo,
    pub exports: Vec<Export>,
    pub unwind: Vec<UnwindEntry>,
    pub libraries: Vec<Library>,
    /// Relocation records of the segments of type `0x60000000`; empty for the main executable, which is not relocatable.
    pub relocations: Vec<Relocation>,
}

fn read_relocations(segments: &[&[u8]], loaded: usize) -> Result<Vec<Relocation>, Error> {
    let mut out = Vec::new();
    for data in segments {
        if data.len() % RELOCATION_SIZE != 0 {
            return Err(Error::BadRelocationTable);
        }
        out.reserve(data.len() / RELOCATION_SIZE);
        for r in data.chunks_exact(RELOCATION_SIZE) {
            let word = |k: usize| u32_at(r, 4 * k).unwrap();
            let w0 = word(0);
            let kind = match (w0 >> 8) & 0xff {
                2 => RelocationKind::Abs32,
                0x2f => RelocationKind::ThumbMovw,
                0x30 => RelocationKind::ThumbMovt,
                _ => return Err(Error::BadRelocationTable),
            };
            let (symbol_segment, target_segment) =
                (((w0 >> 4) & 0xf) as usize, (w0 >> 16) as usize);
            // Bits 0-3 and 24-31 are zero in every measured record; a segment must be one the module loads.
            if w0 & 0xf != 0
                || w0 >> 24 != 0
                || symbol_segment >= loaded
                || target_segment >= loaded
            {
                return Err(Error::BadRelocationTable);
            }
            out.push(Relocation {
                kind,
                symbol_segment: symbol_segment as u8,
                target_segment: target_segment as u8,
                addend: word(1),
                offset: word(2),
            });
        }
    }
    Ok(out)
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

impl<'a> Module<'a> {
    /// Parses the ELF headers, the module information block and the import table.
    pub fn parse(elf: &'a [u8]) -> Result<Module<'a>, Error> {
        if elf.get(..4) != Some(b"\x7fELF") || elf.get(4) != Some(&1) || elf.get(5) != Some(&1) {
            return Err(Error::NotElf);
        }
        let header = |o| u32_at(elf, o).ok_or(Error::NotElf);
        if u16_at(elf, 18).ok_or(Error::NotElf)? != 40 {
            return Err(Error::NotArm);
        }
        let entry = header(24)?;
        let phoff = header(28)? as usize;
        let phentsize = u16_at(elf, 42).ok_or(Error::NotElf)? as usize;
        let phnum = u16_at(elf, 44).ok_or(Error::NotElf)? as usize;
        let mut segments = Vec::new();
        let mut relocation_segments = Vec::new();
        for i in 0..phnum {
            let at = phoff + i * phentsize;
            let word = |k: usize| u32_at(elf, at + 4 * k).ok_or(Error::NotElf);
            if word(0)? == 0x6000_0000 {
                let (off, len) = (word(1)? as usize, word(4)? as usize);
                relocation_segments.push(
                    elf.get(off..off.checked_add(len).ok_or(Error::OutOfImage)?)
                        .ok_or(Error::OutOfImage)?,
                );
                continue;
            }
            if word(0)? != 1 {
                continue; // only PT_LOAD segments are part of the image
            }
            let (off, vaddr, filesz, memsz, flags) = (
                word(1)? as usize,
                word(2)?,
                word(4)? as usize,
                word(5)?,
                word(6)?,
            );
            let data = elf.get(off..off + filesz).ok_or(Error::OutOfImage)?;
            segments.push(Segment {
                vaddr,
                mem_size: memsz,
                data,
                flags,
            });
        }
        let mut module = Module {
            segments,
            info: ModuleInfo {
                name: String::new(),
                exports: 0..0,
                imports: 0..0,
                nid: 0,
                start: 0,
                stop: 0,
                exidx: 0..0,
                extab: 0..0,
                words: [0; INFO_WORDS],
            },
            exports: Vec::new(),
            unwind: Vec::new(),
            libraries: Vec::new(),
            relocations: Vec::new(),
        };
        let segment = module
            .segments
            .get((entry >> 30) as usize)
            .ok_or(Error::BadEntry)?;
        // The whole block must lie inside the segment `e_entry` names, not merely at an address another one covers.
        let offset = (entry & 0x3fff_ffff) as usize;
        if offset + INFO_WORDS * 4 > segment.data.len() {
            return Err(Error::BadEntry);
        }
        let info_va = segment.vaddr.wrapping_add(offset as u32);
        module.info = module.read_info(info_va)?;
        module.exports = module.read_exports()?;
        module.unwind = module.read_unwind()?;
        module.libraries = module.read_imports()?;
        module.relocations = read_relocations(&relocation_segments, module.segments.len())?;
        Ok(module)
    }

    /// The bytes at guest address `va`, if all of them are file-backed in one segment.
    pub fn read(&self, va: u32, len: usize) -> Option<&'a [u8]> {
        // The first segment that holds the whole slice; adjacent segments share an address (one's end is the next's
        // start), so a segment that only reaches `va` is not enough.
        self.segments.iter().find_map(|s| {
            let at = usize::try_from(va.checked_sub(s.vaddr)?).ok()?;
            s.data.get(at..at.checked_add(len)?)
        })
    }

    fn word(&self, va: u32) -> Result<u32, Error> {
        let b = self.read(va, 4).ok_or(Error::OutOfImage)?;
        Ok(u32::from_le_bytes(b.try_into().unwrap()))
    }

    fn cstr(&self, va: u32, max: usize) -> Result<String, Error> {
        let mut out = Vec::new();
        for i in 0..max as u32 {
            let b = *self
                .read(va.wrapping_add(i), 1)
                .ok_or(Error::OutOfImage)?
                .first()
                .unwrap();
            if b == 0 {
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            out.push(b);
        }
        Err(Error::OutOfImage)
    }

    fn read_info(&self, va: u32) -> Result<ModuleInfo, Error> {
        let mut words = [0u32; INFO_WORDS];
        for (i, w) in words.iter_mut().enumerate() {
            *w = self.word(va.wrapping_add(4 * i as u32))?;
        }
        let name = self.cstr(va.wrapping_add(4), 27)?;
        let w = |off: usize| words[off / 4];
        Ok(ModuleInfo {
            name,
            exports: w(0x24)..w(0x28),
            imports: w(0x2c)..w(0x30),
            nid: w(0x34),
            start: w(0x44),
            stop: w(0x48),
            exidx: w(0x4c)..w(0x50),
            extab: w(0x54)..w(0x58),
            words,
        })
    }

    fn read_unwind(&self) -> Result<Vec<UnwindEntry>, Error> {
        let range = &self.info.exidx;
        let base = self.segments[0].vaddr;
        if range.end < range.start || !(range.end - range.start).is_multiple_of(UNWIND_ENTRY_SIZE) {
            return Err(Error::BadUnwindTable);
        }
        // The whole index must lie in the image before anything is reserved for it: the range comes from the file.
        let len = (range.end - range.start) as usize;
        self.read(base.wrapping_add(range.start), len)
            .ok_or(Error::OutOfImage)?;
        // Offsets are 31-bit and relative to the word that holds them.
        let prel31 = |at: u32, word: u32| at.wrapping_add((((word << 1) as i32) >> 1) as u32);
        let mut out = Vec::with_capacity(len / UNWIND_ENTRY_SIZE as usize);
        let mut at = range.start;
        while at < range.end {
            let e = base.wrapping_add(at);
            let (first, second) = (self.word(e)?, self.word(e.wrapping_add(4))?);
            if first >> 31 != 0 {
                return Err(Error::BadUnwindTable);
            }
            let start = prel31(e, first);
            let unwind = match second {
                1 => Unwind::CantUnwind,
                w if w >> 31 != 0 => Unwind::Inline(w & 0x7fff_ffff),
                w => Unwind::Table(prel31(e.wrapping_add(4), w)),
            };
            out.push(UnwindEntry {
                address: start & !1,
                thumb: start & 1 != 0,
                unwind,
            });
            at += UNWIND_ENTRY_SIZE;
        }
        Ok(out)
    }

    fn read_exports(&self) -> Result<Vec<Export>, Error> {
        let range = &self.info.exports;
        let base = self.segments[0].vaddr;
        if range.end < range.start || !(range.end - range.start).is_multiple_of(EXPORT_ENTRY_SIZE) {
            return Err(Error::BadExportTable);
        }
        let mut out = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let e = base.wrapping_add(at);
            let mut words = [0u32; 8];
            for (i, w) in words.iter_mut().enumerate() {
                *w = self.word(e.wrapping_add(4 * i as u32))?;
            }
            if words[0] & 0xffff != EXPORT_ENTRY_SIZE {
                return Err(Error::BadExportTable);
            }
            let (nids, entries) = (words[6], words[7]);
            let functions = (words[1] >> 16) as u16;
            let (variables, tls_variables) = (words[2], words[3]);
            let total = u32::from(functions)
                .checked_add(variables)
                .and_then(|n| n.checked_add(tls_variables))
                .ok_or(Error::BadExportTable)?;
            let symbols = (0..total)
                .map(|i| {
                    Ok((
                        self.word(nids.wrapping_add(4 * i))?,
                        self.word(entries.wrapping_add(4 * i))?,
                    ))
                })
                .collect::<Result<Vec<_>, Error>>()?;
            out.push(Export {
                words,
                functions,
                variables,
                tls_variables,
                symbols,
            });
            at += EXPORT_ENTRY_SIZE;
        }
        Ok(out)
    }

    fn read_imports(&self) -> Result<Vec<Library>, Error> {
        let range = &self.info.imports;
        let base = self.segments[0].vaddr;
        if range.end < range.start || !(range.end - range.start).is_multiple_of(IMPORT_ENTRY_SIZE) {
            return Err(Error::BadImportTable);
        }
        let mut libs = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let e = base.wrapping_add(at);
            let h = |o: u32| {
                self.read(e.wrapping_add(o), 2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
            };
            // Every byte the entry declares must be present, including the fields this reader does not decode.
            self.read(e, IMPORT_ENTRY_SIZE as usize)
                .ok_or(Error::OutOfImage)?;
            let size = h(0).ok_or(Error::OutOfImage)?;
            if u32::from(size) != IMPORT_ENTRY_SIZE {
                return Err(Error::BadImportTable);
            }
            let field = |o: u32| h(o).ok_or(Error::OutOfImage);
            let (version, attributes) = (field(2)?, field(4)?);
            let (nfunc, nvar) = (field(6)?, field(8)?);
            let table = |nids: u32, entries: u32, n: u16| -> Result<Vec<(u32, u32)>, Error> {
                (0..u32::from(n))
                    .map(|i| {
                        Ok((
                            self.word(nids.wrapping_add(4 * i))?,
                            self.word(entries.wrapping_add(4 * i))?,
                        ))
                    })
                    .collect()
            };
            let name = self.cstr(self.word(e.wrapping_add(0x14))?, 255)?;
            let nid = self.word(e.wrapping_add(0x10))?;
            let functions = table(
                self.word(e.wrapping_add(0x1c))?,
                self.word(e.wrapping_add(0x20))?,
                nfunc,
            )?;
            let variables = if nvar == 0 {
                Vec::new()
            } else {
                table(
                    self.word(e.wrapping_add(0x24))?,
                    self.word(e.wrapping_add(0x28))?,
                    nvar,
                )?
            };
            libs.push(Library {
                name,
                nid,
                version,
                attributes,
                functions,
                variables,
            });
            at += IMPORT_ENTRY_SIZE;
        }
        Ok(libs)
    }
}
