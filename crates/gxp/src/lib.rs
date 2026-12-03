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
