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
pub struct Memory {
    /// Different for every `Memory` made in the process, so a cache of things derived from one image can tell that
    /// it was handed another.
    id: u64,
    regions: Vec<Region>,
    /// Index of the region the last access hit: most accesses land in the same region as the one before, so it is
    /// tried first (an index past the end, or a region that does not hold the range, falls back to the scan).
    last: std::cell::Cell<usize>,
    /// The same for instruction fetches, so code and data accesses (usually in different regions) do not keep
    /// evicting each other's region from the cache.
    last_code: std::cell::Cell<usize>,
    /// One bit per 4 KiB guest page that holds code someone translated ([`Memory::watch_code`]); empty while nobody
    /// does, so a store pays one test of an empty vector.
    code_pages: Vec<u64>,
    /// Pages of watched code written since [`Memory::take_code_writes`], and whether the mapping itself changed
    /// (then every watched page counts as written).
    code_written: Vec<u32>,
    code_flush: bool,
    /// For each 4 KiB guest page, the value [`Memory::mark`] had when the page was last written or (un)mapped; empty
    /// until the first region is mapped. A cache of things derived from guest bytes (decoded textures) asks
    /// [`Memory::written_since`] instead of reading the bytes again.
    stamps: Vec<u64>,
    clock: std::cell::Cell<u64>,
}

impl Default for Memory {
    fn default() -> Memory {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Memory {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            regions: Vec::new(),
            last: Default::default(),
            last_code: Default::default(),
            code_pages: Vec::new(),
            code_written: Vec::new(),
            code_flush: false,
            stamps: Vec::new(),
            clock: std::cell::Cell::new(1),
        }
    }
}

impl Memory {
    /// A number that no other `Memory` of this process has.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn new() -> Memory {
        Memory::default()
    }

    /// Starts reporting writes to the 4 KiB page that holds `va` (until the memory is dropped): a translator that
    /// keeps code derived from the guest's bytes asks to be told when they change.
    pub fn watch_code(&mut self, va: u32) {
        if self.code_pages.is_empty() {
            self.code_pages = vec![0; 1 << 14];
        }
        let page = (va >> 12) as usize;
        self.code_pages[page >> 6] |= 1 << (page & 63);
    }

    /// Notes that the `len` bytes at `va` were mapped or unmapped: the watched pages among them are reported as
    /// written. Code anywhere else is untouched, so a translator keeps it (a game allocates and frees data buffers
    /// several times a second).
    fn remapped(&mut self, va: u32, len: usize) {
        if self.code_pages.is_empty() || len == 0 {
            return;
        }
        let first = (va >> 12) as usize;
        let last = ((u64::from(va) + len as u64 - 1).min(u64::from(u32::MAX)) >> 12) as usize;
        for page in first..=last {
            if self.code_pages[page >> 6] >> (page & 63) & 1 != 0 {
                self.code_written.push(page as u32);
            }
        }
        self.bound_code_writes();
    }

    /// Nobody is listening (the translator has not run for a while): do not grow without bound.
    fn bound_code_writes(&mut self) {
        if self.code_written.len() > 4096 {
            self.code_written.clear();
            self.code_flush = true;
        }
    }

    /// Whether any watched page was written, mapped or unmapped since the last [`Memory::take_code_writes`].
    #[inline]
    pub fn code_written(&self) -> bool {
        self.code_flush || !self.code_written.is_empty()
    }

    /// The watched pages written, mapped or unmapped since the last call, and whether every watched page is suspect
    /// instead (a huge write, or too many reports left unread). Both are cleared.
    pub fn take_code_writes(&mut self) -> (Vec<u32>, bool) {
        (
            std::mem::take(&mut self.code_written),
            std::mem::take(&mut self.code_flush),
        )
    }

    /// A point in the history of writes: every write made after it is seen by [`Memory::written_since`] with the value
    /// returned, and none made before it.
    pub fn mark(&self) -> u64 {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        now
    }

    /// Whether any byte of the `len` bytes at `va` was written, or mapped or unmapped, after [`Memory::mark`] returned
    /// `mark`. It looks at whole 4 KiB pages, so a write next to the range on one of its pages counts as well.
    pub fn written_since(&self, va: u32, len: usize, mark: u64) -> bool {
        if self.stamps.is_empty() {
            return false;
        }
        let first = (va >> 12) as usize;
        let last = ((u64::from(va) + len.saturating_sub(1) as u64).min(u64::from(u32::MAX)) >> 12)
            as usize;
        self.stamps[first..=last].iter().any(|&stamp| stamp >= mark)
    }

    /// Stamps the pages of `len` bytes at `va` as written now.
    #[inline]
    fn stamp(&mut self, va: u32, len: usize) {
        if self.stamps.is_empty() {
            return;
        }
        let first = (va >> 12) as usize;
        let last = ((u64::from(va) + len.saturating_sub(1) as u64).min(u64::from(u32::MAX)) >> 12)
            as usize;
        let now = self.clock.get();
        for stamp in &mut self.stamps[first..=last] {
            *stamp = now;
        }
    }

    /// Notes a write of `len` bytes at `va`: its pages are stamped, and reported when they hold watched code.
    #[inline]
    fn noted(&mut self, va: u32, len: usize) {
        self.stamp(va, len);
        if self.code_pages.is_empty() {
            return;
        }
        let first = (va >> 12) as usize;
        let last = (va.wrapping_add(len.saturating_sub(1) as u32) >> 12) as usize;
        // A bulk write (a memset, a file read) can cover many pages: every one is checked, and a very large one
        // simply counts as a change of everything.
        if last.saturating_sub(first) > 256 {
            self.code_flush = true;
            return;
        }
        for page in first..=last.max(first) {
            if self.code_pages[page >> 6] >> (page & 63) & 1 != 0
                && self.code_written.last() != Some(&(page as u32))
            {
                self.code_written.push(page as u32);
            }
        }
        self.bound_code_writes();
    }

    /// Maps `size` zero bytes at `base`.
    pub fn map(&mut self, base: u32, size: u32) -> Result<(), Error> {
        // The exclusive end needs 33 bits: a region may include the last guest byte.
        let end = u64::from(base) + u64::from(size);
        if end > 1 << 32
            || self.regions.iter().any(|r| {
                u64::from(base) < u64::from(r.base) + r.data.len() as u64 && u64::from(r.base) < end
            })
        {
            return Err(Error::BadRegion);
        }
        // Regions never overlap, and they are kept in address order so an access finds its region by bisection.
        let at = self.regions.partition_point(|r| r.base < base);
        self.remapped(base, size as usize);
        if self.stamps.is_empty() {
            self.stamps = vec![0; 1 << 20];
        }
        self.stamp(base, size as usize);
        self.regions.insert(
            at,
            Region {
                base,
                data: vec![0; size as usize],
            },
        );
        Ok(())
    }

    #[inline]
    fn locate(&self, va: u32, len: usize) -> Result<(usize, usize), Error> {
        self.locate_cached(&self.last, va, len)
    }

    #[inline]
    fn locate_cached(
        &self,
        cache: &std::cell::Cell<usize>,
        va: u32,
        len: usize,
    ) -> Result<(usize, usize), Error> {
        let within = |r: &Region| {
            let at = usize::try_from(va.checked_sub(r.base)?).ok()?;
            // `len` can be any size a caller asks for; `at` is below 2^32, so only the sum needs checking.
            (at.checked_add(len)? <= r.data.len()).then_some(at)
        };
        let cached = cache.get();
        if let Some(at) = self.regions.get(cached).and_then(within) {
            return Ok((cached, at));
        }
        // The only regions that can hold `va` start at or before it, and the nearest one is tried first. An empty
        // region (`map(base, 0)` is allowed) can share its base with a non-empty one, so equal bases are walked.
        let mut i = self
            .regions
            .partition_point(|r| r.base <= va)
            .checked_sub(1)
            .ok_or(Error::Unmapped(va))?;
        let base = self.regions[i].base;
        let at = loop {
            if let Some(at) = within(&self.regions[i]) {
                break at;
            }
            match i.checked_sub(1) {
                Some(j) if self.regions[j].base == base => i = j,
                _ => return Err(Error::Unmapped(va)),
            }
        };
        cache.set(i);
        Ok((i, at))
    }

    pub fn read(&self, va: u32, len: usize) -> Result<&[u8], Error> {
        let (i, at) = self.locate(va, len)?;
        Ok(&self.regions[i].data[at..at + len])
    }

    pub fn write(&mut self, va: u32, bytes: &[u8]) -> Result<(), Error> {
        let (i, at) = self.locate(va, bytes.len())?;
        self.regions[i].data[at..at + bytes.len()].copy_from_slice(bytes);
        self.noted(va, bytes.len());
        Ok(())
    }

    /// Sets `len` bytes at `va` to `byte`, in place. Nothing changes when the range is not mapped.
    pub fn fill(&mut self, va: u32, byte: u8, len: u32) -> Result<(), Error> {
        let (i, at) = self.locate(va, len as usize)?;
        self.regions[i].data[at..at + len as usize].fill(byte);
        self.noted(va, len as usize);
        Ok(())
    }

    /// Removes the region that starts exactly at `base`; false when there is none.
    pub fn unmap(&mut self, base: u32) -> bool {
        let before = self.regions.len();
        let gone: Vec<(u32, usize)> = self
            .regions
            .iter()
            .filter(|r| r.base == base)
            .map(|r| (r.base, r.data.len()))
            .collect();
        self.regions.retain(|r| r.base != base);
        for (base, len) in gone {
            self.stamp(base, len);
            self.remapped(base, len);
        }
        self.regions.len() != before
    }

    /// `N` bytes at `va` as an array. A fixed length lets the copy be a few loads instead of a call to `memmove`;
    /// the scalar reads and writes below are the hottest paths of the interpreter.
    #[inline]
    fn load<const N: usize>(&self, va: u32) -> Result<[u8; N], Error> {
        let (i, at) = self.locate(va, N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(&self.regions[i].data[at..at + N]);
        Ok(out)
    }

    #[inline]
    fn store<const N: usize>(&mut self, va: u32, bytes: [u8; N]) -> Result<(), Error> {
        let (i, at) = self.locate(va, N)?;
        self.regions[i].data[at..at + N].copy_from_slice(&bytes);
        self.noted(va, N);
        Ok(())
    }

    /// An instruction halfword: like `read_u16`, with a region cache of its own.
    #[inline]
    pub fn fetch_u16(&self, va: u32) -> Result<u16, Error> {
        // Fast path: the region the previous fetch hit nearly always holds this one too.
        if let Some(r) = self.regions.get(self.last_code.get()) {
            if let Some(off) = va.checked_sub(r.base) {
                let off = off as usize;
                if let Some(b) = r.data.get(off..off + 2) {
                    return Ok(u16::from_le_bytes([b[0], b[1]]));
                }
            }
        }
        let (i, at) = self.locate_cached(&self.last_code, va, 2)?;
        let d = &self.regions[i].data;
        Ok(u16::from_le_bytes([d[at], d[at + 1]]))
    }

    pub fn read_u8(&self, va: u32) -> Result<u8, Error> {
        Ok(self.load::<1>(va)?[0])
    }

    pub fn write_u8(&mut self, va: u32, v: u8) -> Result<(), Error> {
        self.store(va, [v])
    }

    pub fn read_u16(&self, va: u32) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.load(va)?))
    }

    pub fn read_u32(&self, va: u32) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.load(va)?))
    }

    pub fn write_u16(&mut self, va: u32, v: u16) -> Result<(), Error> {
        self.store(va, v.to_le_bytes())
    }

    pub fn write_u32(&mut self, va: u32, v: u32) -> Result<(), Error> {
        self.store(va, v.to_le_bytes())
    }
}

/// Fails the way `patch` would, without writing: the four bytes at `at` must be mapped and, for `movw`/`movt`, hold
/// that instruction.
fn check_target(memory: &Memory, kind: RelocationKind, at: u32) -> Result<(), Error> {
    memory.read(at, 4)?;
    let opcode = match kind {
        RelocationKind::Abs32 => return Ok(()),
        RelocationKind::ThumbMovw => 0xf240,
        RelocationKind::ThumbMovt => 0xf2c0,
    };
    let (first, second) = (memory.read_u16(at)?, memory.read_u16(at + 2)?);
    if first & 0xfbf0 != opcode || second & 0x8000 != 0 {
        return Err(Error::NotAnInstruction(at));
    }
    Ok(())
}

/// Writes `value` where `kind` says: a whole word, or half of an address into a `movw`/`movt` (the value's low 16
/// bits).
fn patch(memory: &mut Memory, kind: RelocationKind, at: u32, value: u32) -> Result<(), Error> {
    match kind {
        RelocationKind::Abs32 => memory.write_u32(at, value)?,
        RelocationKind::ThumbMovw | RelocationKind::ThumbMovt => {
            // Encoding T3: first halfword `11110 i 10 0 1 0 0 imm4` (`movw`) or `... 1 1 0 0 imm4` (`movt`);
            // second halfword `0 imm3 Rd imm8`.
            // All four bytes must lie in one region before either halfword is patched.
            memory.read(at, 4)?;
            let (first, second) = (memory.read_u16(at)?, memory.read_u16(at + 2)?);
            let opcode = if kind == RelocationKind::ThumbMovw {
                0xf240
            } else {
                0xf2c0
            };
            if first & 0xfbf0 != opcode || second & 0x8000 != 0 {
                return Err(Error::NotAnInstruction(at));
            }
            let imm = value & 0xffff;
            let first = (first & 0xfbf0) | ((imm >> 11 & 1) << 10) as u16 | (imm >> 12) as u16;
            let second = (second & 0x8f00) | ((imm >> 8 & 7) << 12) as u16 | (imm & 0xff) as u16;
            memory.write_u16(at, first)?;
            memory.write_u16(at + 2, second)?;
        }
    }
    Ok(())
}

/// Applies relocation records. `placed[i]` is `(base, size)` of segment `i` as mapped; a record may only touch bytes
/// inside its target segment.
pub fn relocate(
    memory: &mut Memory,
    records: &[Relocation],
    placed: &[(u32, u32)],
) -> Result<(), Error> {
    for r in records {
        let base_of = |segment: u8| {
            placed
                .get(usize::from(segment))
                .map(|p| p.0)
                .ok_or(Error::NoBase(segment))
        };
        let (target_base, target_size) = placed
            .get(usize::from(r.target_segment))
            .copied()
            .ok_or(Error::NoBase(r.target_segment))?;
        if u64::from(r.offset) + 4 > u64::from(target_size) {
            return Err(Error::Unmapped(target_base.wrapping_add(r.offset)));
        }
        let at = target_base + r.offset;
        let value = r.value(base_of(r.symbol_segment)?);
        patch(memory, r.kind, at, value)?;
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

/// One imported variable. `fixups` is the guest address of the importer's list of places that need the variable's
/// address: a header word `count << 8 | 0x40`, then `2 * count` records of two words, `kind << 8 | 1` and the
/// offset in segment 0 of the instruction to patch (kind `0x2f`: `movw`, `0x30`: `movt`, `0x02`: a whole word).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableImport {
    pub library: String,
    pub nid: u32,
    pub fixups: u32,
    /// Where segment 0 of the importing module was mapped, and its size: the records' offsets are relative to it.
    pub segment: (u32, u32),
}

/// Most pairs (`movw` and `movt`) a variable's fixup list may declare.
const MAX_FIXUPS: u32 = 4096;

/// Points the places listed in `import.fixups` at `address`, the variable's location.
pub fn bind_variable(
    memory: &mut Memory,
    import: &VariableImport,
    address: u32,
) -> Result<(), Error> {
    let (base, size) = import.segment;
    let pairs = memory.read_u32(import.fixups)? >> 8;
    if pairs > MAX_FIXUPS {
        return Err(Error::Unmapped(import.fixups));
    }
    let records = pairs * 2;
    // Read and validate every record before the first patch.
    let mut todo = Vec::new();
    for i in 0..records {
        let at = import
            .fixups
            .checked_add(4 + 8 * i)
            .filter(|a| a.checked_add(7).is_some())
            .ok_or(Error::Unmapped(import.fixups))?;
        let (word, offset) = (memory.read_u32(at)?, memory.read_u32(at + 4)?);
        let kind = match (word >> 8) & 0xff {
            0x2f => RelocationKind::ThumbMovw,
            0x30 => RelocationKind::ThumbMovt,
            0x02 => RelocationKind::Abs32,
            _ => return Err(Error::Unmapped(at)),
        };
        if u64::from(offset) + 4 > u64::from(size) {
            return Err(Error::Unmapped(base.wrapping_add(offset)));
        }
        let value = match kind {
            RelocationKind::ThumbMovt => address >> 16,
            _ => address,
        };
        // The checks `patch` makes are made here too, so that nothing is written unless every record applies.
        let target = base.checked_add(offset).ok_or(Error::Unmapped(base))?;
        check_target(memory, kind, target)?;
        todo.push((kind, target, value));
    }
    for (kind, at, value) in todo {
        patch(memory, kind, at, value)?;
    }
    Ok(())
}

/// A module placed in memory.
pub struct Loaded {
    /// The variables the module imports, to be pointed at the exporting module's variable once it is loaded.
    pub variable_imports: Vec<VariableImport>,
    /// Where each segment of the module was mapped.
    pub bases: Vec<u32>,
    pub imports: Vec<Import>,
    /// Every exported function and variable as (NID, guest address), rebased like the stubs; a function's Thumb bit
    /// is kept. Thread-local variables are not addresses and are left out.
    pub exports: Vec<(u32, u32)>,
    /// The start routine's address (module information `+0x44`, a segment-0 offset, plus the load base). The Thumb bit
    /// is not included: the export table gives the same routine with it set.
    pub start: u32,
}

/// Page size used to place a relocatable module's later segments.
pub const PAGE: u32 = 0x1000;

/// Where a relocatable module's file was laid out: segment 0 here, each later segment on the next page.
pub const FILE_BASE: u32 = 0x8100_0000;

/// Bases of `sizes` laid out from `base`, each segment on the page after the previous one; `None` on overflow.
fn stacked(base: u32, sizes: &[u32]) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    let mut next = Some(u64::from(base));
    for &size in sizes {
        let at = next?;
        out.push(u32::try_from(at).ok()?);
        let end = at + u64::from(size);
        next = Some((end + u64::from(PAGE) - 1) & !(u64::from(PAGE) - 1));
    }
    Some(out)
}

/// Maps the segments of `module` into `memory`. With `base` = `None` each segment goes at its own address (the main
/// executable); with `Some(b)` segment 0 goes at `b` and every later segment on the next page after the previous
/// one (the layout the relocation records assume; `b` must be page aligned), the relocations are applied, and the import stubs, which the
/// file records at `FILE_BASE`-relative addresses, are moved with their segment.
pub fn load(memory: &mut Memory, module: &Module, base: Option<u32>) -> Result<Loaded, Error> {
    if base.is_some_and(|b| b & (PAGE - 1) != 0) {
        return Err(Error::BadRegion); // the segments are laid out on pages, and bit 0 of an address is the Thumb bit
    }
    let sizes: Vec<u32> = module.segments.iter().map(|s| s.mem_size).collect();
    let bases = match base {
        None => module.segments.iter().map(|s| s.vaddr).collect(),
        Some(b) => stacked(b, &sizes).ok_or(Error::BadRegion)?,
    };
    for (s, &at) in module.segments.iter().zip(&bases) {
        memory.map(at, s.mem_size)?;
        memory.write(at, s.data)?;
    }
    // Import stubs are recorded in file space; for a relocated module they move with their segment.
    let file_bases = match base {
        Some(_) => Some(stacked(FILE_BASE, &sizes).ok_or(Error::BadRegion)?),
        None => None,
    };
    if base.is_some() {
        let placed: Vec<(u32, u32)> = bases.iter().copied().zip(sizes.iter().copied()).collect();
        relocate(memory, &module.relocations, &placed)?;
    }
    // File-space addresses (stubs, exports) move with their segment for a relocated module.
    let rebase = |address: u32| -> Result<u32, Error> {
        match &file_bases {
            None => Ok(address),
            Some(f) => f
                .iter()
                .zip(&sizes)
                .zip(&bases)
                .find(|((&from, &n), _)| address >= from && address - from < n)
                .map(|((&from, _), &to)| to + (address - from))
                .ok_or(Error::Unmapped(address)),
        }
    };
    let mut imports = Vec::new();
    let mut variable_imports = Vec::new();
    for l in &module.libraries {
        for &(nid, fixups) in &l.variables {
            variable_imports.push(VariableImport {
                library: l.name.clone(),
                nid,
                fixups: rebase(fixups)?,
                segment: (
                    bases.first().copied().unwrap_or(0),
                    sizes.first().copied().unwrap_or(0),
                ),
            });
        }
        for &(nid, stub) in &l.functions {
            let stub = rebase(stub)?;
            imports.push(Import {
                library: l.name.clone(),
                nid,
                stub,
            });
        }
    }
    let mut exports = Vec::new();
    for e in &module.exports {
        // The functions and variables are addresses; the thread-local variables that follow them are not.
        let placed = usize::from(e.functions) + e.variables as usize;
        for &(nid, address) in e.symbols.iter().take(placed) {
            // The Thumb bit is not part of the address: it must not decide which segment holds the symbol.
            let moved = rebase(address & !1)? | (address & 1);
            exports.push((nid, moved));
        }
    }
    Ok(Loaded {
        variable_imports,
        exports,
        start: bases
            .first()
            .copied()
            .unwrap_or(0)
            .wrapping_add(module.info.start),
        bases,
        imports,
    })
}

#[cfg(test)]
mod tests {
    use super::stacked;

    #[test]
    fn segments_stack_on_the_next_page() {
        assert_eq!(
            stacked(0x8100_0000, &[0x1001, 0x10]),
            Some(vec![0x8100_0000, 0x8100_2000])
        );
        assert_eq!(stacked(0x8100_0000, &[]), Some(vec![]));
    }

    #[test]
    fn placement_that_would_wrap_past_the_address_space_fails() {
        // The first segment fits, the page after it is address 0x1_0000_0000: no later segment can go there.
        assert_eq!(stacked(0xffff_e000, &[0x1001, 0x100]), None);
        assert_eq!(stacked(0xffff_e000, &[0x1001]), Some(vec![0xffff_e000]));
    }
}
