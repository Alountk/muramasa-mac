//! Reader for GXP shader programs.
//!
//! The layout is derived from measurements of real samples, never from third-party descriptions
//! (see `docs/gxp-programs.md` and `CLEANROOM.md`). Only facts that were verified are exposed
//! as named fields; everything else stays in [`Header::words`].

use std::ops::Range;

/// The four signature bytes every program starts with.
pub const MAGIC: [u8; 4] = *b"GXP\0";
/// Number of 32-bit words kept from the start of a program (0x70 bytes, the header length all samples declare).
pub const HEADER_WORDS: usize = 28;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Fewer bytes than a header, or the signature is missing.
    NotAProgram,
    /// The declared size is smaller than the header or larger than the data.
    BadSize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    /// Word at `+4` (`0x02000501` in every sample).
    pub version: u32,
    /// Word at `+8`: total size of the program in bytes (verified against the distance to the next program).
    pub size: u32,
    /// Words at `+0x0C` and `+0x10`: differ between programs; look like an identifier.
    pub id: [u32; 2],
    /// Word at `+0x14`: flag bits (8 distinct values among the samples; meaning not worked out).
    pub flags: u32,
    /// The whole header, little-endian words, including the ones above.
    pub words: [u32; HEADER_WORDS],
}

#[derive(Debug)]
pub struct Program<'a> {
    /// Offset of the signature inside the searched data.
    pub offset: usize,
    pub header: Header,
    /// The program's bytes: `header.size` of them.
    pub bytes: &'a [u8],
}

impl Program<'_> {
    /// The program's instructions as pairs of little-endian 32-bit words, or `None` if the header's code range
    /// (word `+0x40` = start relative to itself, word `+0x68` = end relative to itself, word `+0x3C` = count) does
    /// not describe `count` 8-byte instructions inside the program. Verified on all 64 programs of the sample game.
    pub fn instructions(&self) -> Option<Vec<[u32; 2]>> {
        let w = &self.header.words;
        let start = 0x40usize.checked_add(w[16] as usize)?;
        let end = 0x68usize.checked_add(w[26] as usize)?;
        let count = w[15] as usize;
        if end > self.bytes.len() || start > end || end - start != count.checked_mul(8)? {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes(self.bytes[at..at + 4].try_into().unwrap());
        Some(
            (0..count)
                .map(|i| [word(start + i * 8), word(start + i * 8 + 4)])
                .collect(),
        )
    }
}

impl Header {
    pub fn parse(bytes: &[u8]) -> Result<Header, Error> {
        let header_len = HEADER_WORDS * 4;
        if bytes.len() < header_len || bytes[0..4] != MAGIC {
            return Err(Error::NotAProgram);
        }
        let mut words = [0u32; HEADER_WORDS];
        for (i, w) in words.iter_mut().enumerate() {
            *w = u32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
        }
        Ok(Header {
            version: words[1],
            size: words[2],
            id: [words[3], words[4]],
            flags: words[5],
            words,
        })
    }
}

/// Bytes of one entry of the parameter table.
pub const PARAMETER_SIZE: usize = 16;
/// Header word `+0x18` has this bit set when the parameter table starts with an 8-byte prefix.
pub const PARAMETER_PREFIX_FLAG: u32 = 0x1000_0000;
/// Length of that prefix.
pub const PARAMETER_PREFIX: usize = 8;

/// The kind of a parameter, from the low nibble of its second word. Verified on all 100 entries of the 64
/// programs: 36 attributes, 31 uniforms, 33 samplers (the values are the public `SceGxmParameterCategory`
/// ones, and the counts match what the programs' names show).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Attribute,
    Uniform,
    Sampler,
    Other(u8),
}

/// One entry of a program's parameter table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// The name, read from where the entry's first word points (relative to the entry itself).
    pub name: String,
    pub category: Category,
    /// The four words of the entry. Word 0 is the name offset, word 1 holds the category in its low nibble,
    /// word 3 is the resource index (attribute register offset, uniform offset or texture unit): this last
    /// meaning is a hypothesis that fits all samples; the rest of the bits are not worked out.
    pub words: [u32; 4],
}

impl Parameter {
    /// The entry's resource index (see [`Parameter::words`]).
    pub fn resource_index(&self) -> u32 {
        self.words[3]
    }
}

impl Header {
    /// How many parameters the program declares (header word `+0x24`; equals the number of names in all 64
    /// samples).
    pub fn parameter_count(&self) -> u32 {
        self.words[9]
    }

    /// Where the parameter table starts, relative to the program: right after the code (header word `+0x68`),
    /// past an 8-byte prefix if word `+0x18` carries [`PARAMETER_PREFIX_FLAG`]. `None` if the arithmetic overflows.
    pub fn parameters_offset(&self) -> Option<usize> {
        let end = 0x68usize.checked_add(self.words[26] as usize)?;
        if self.words[6] & PARAMETER_PREFIX_FLAG != 0 {
            end.checked_add(PARAMETER_PREFIX)
        } else {
            Some(end)
        }
    }
}

/// Longest parameter name accepted. The samples' names are under 16 bytes; the limit keeps a hostile table from
/// making every entry scan a huge shared name.
pub const MAX_NAME: usize = 256;

/// Walks the parameter table of a whole program (`bytes` from its signature), calling `visit` with each entry's
/// four words, category and name. Everything is read inside the program's declared size, never past it. `None` if
/// the table or any name does not fit, a name is too long or is not UTF-8.
fn walk(bytes: &[u8], mut visit: impl FnMut([u32; 4], Category, &str)) -> Option<()> {
    let header = Header::parse(bytes).ok()?;
    let size = header.size as usize;
    if size < HEADER_WORDS * 4 || size > bytes.len() {
        return None;
    }
    let bytes = &bytes[..size];
    let start = header.parameters_offset()?;
    let count = header.parameter_count() as usize;
    let table_end = start.checked_add(count.checked_mul(PARAMETER_SIZE)?)?;
    if table_end > bytes.len() {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    for i in 0..count {
        let at = start + i * PARAMETER_SIZE;
        let words = [word(at), word(at + 4), word(at + 8), word(at + 12)];
        let name_at = at.checked_add(words[0] as usize)?;
        let window = bytes.get(name_at..)?;
        let window = &window[..window.len().min(MAX_NAME + 1)];
        let name_len = window.iter().position(|&b| b == 0)?;
        let name = std::str::from_utf8(&window[..name_len]).ok()?;
        let category = match words[1] & 0xf {
            0 => Category::Attribute,
            1 => Category::Uniform,
            2 => Category::Sampler,
            other => Category::Other(other as u8),
        };
        visit(words, category, name);
    }
    Some(())
}

/// The parameter entries of a whole program: `bytes` is the program from its signature, at least `header.size`
/// long (only that many bytes are read). `None` if the table or any name does not fit inside it.
pub fn parameters(bytes: &[u8]) -> Option<Vec<Parameter>> {
    let mut found = Vec::new();
    walk(bytes, |words, category, name| {
        found.push(Parameter {
            name: name.to_string(),
            category,
            words,
        });
    })?;
    Some(found)
}

/// Whether the parameter table of the program is well formed, without building any [`Parameter`]: nothing is
/// allocated, so a hostile table costs only time bounded by its entry count times [`MAX_NAME`].
pub fn parameters_are_valid(bytes: &[u8]) -> bool {
    walk(bytes, |_, _, _| {}).is_some()
}

impl Program<'_> {
    /// This program's parameters; see [`parameters`].
    pub fn parameters(&self) -> Option<Vec<Parameter>> {
        parameters(self.bytes)
    }
}

/// Every well-formed program found in `data`, in order of appearance.
pub fn find_programs(data: &[u8]) -> Vec<Program<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at + MAGIC.len() <= data.len() {
        let Some(rel) = data[at..].windows(MAGIC.len()).position(|w| w == MAGIC) else {
            break;
        };
        let offset = at + rel;
        at = offset + 1;
        let Ok(header) = Header::parse(&data[offset..]) else {
            continue;
        };
        let size = header.size as usize;
        if size < HEADER_WORDS * 4 || size > data.len() - offset {
            continue;
        }
        found.push(Program {
            offset,
            header,
            bytes: &data[offset..offset + size],
        });
        at = offset + size; // a program's own bytes are not searched for another signature
    }
    found
}

/// Byte ranges (relative to the start) where two programs of the same size differ; `None` if the sizes differ.
pub fn differing_ranges(a: &Program<'_>, b: &Program<'_>) -> Option<Vec<Range<usize>>> {
    if a.bytes.len() != b.bytes.len() {
        return None;
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (i, (x, y)) in a.bytes.iter().zip(b.bytes).enumerate() {
        if x == y {
            continue;
        }
        match ranges.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => ranges.push(i..i + 1),
        }
    }
    Some(ranges)
}
