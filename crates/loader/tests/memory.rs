use loader::{bind_variable, relocate, Error, Memory, VariableImport};
use sce::{Relocation, RelocationKind};

fn reloc(kind: RelocationKind, symbol: u8, target: u8, addend: u32, offset: u32) -> Relocation {
    Relocation {
        kind,
        symbol_segment: symbol,
        target_segment: target,
        addend,
        offset,
    }
}

#[test]
fn memory_reads_writes_and_refuses_what_is_not_mapped() {
    let mut m = Memory::new();
    m.map(0x1000, 0x20).unwrap();
    m.write_u32(0x1004, 0xdead_beef).unwrap();
    assert_eq!(m.read(0x1004, 4).unwrap(), &[0xef, 0xbe, 0xad, 0xde]);
    assert_eq!(m.read_u16(0x1006).unwrap(), 0xdead);
    assert_eq!(
        m.read_u32(0x1000).unwrap(),
        0,
        "mapped memory starts zeroed"
    );
    // The last word fits; one byte further does not, and neither does a write that straddles the end.
    assert!(m.read_u32(0x101c).is_ok());
    assert_eq!(m.read_u32(0x101d), Err(Error::Unmapped(0x101d)));
    assert_eq!(m.write_u32(0x101e, 1), Err(Error::Unmapped(0x101e)));
    assert_eq!(m.read_u32(0xffc), Err(Error::Unmapped(0xffc)));
    assert_eq!(m.read_u32(0x101e), Err(Error::Unmapped(0x101e)));
}

#[test]
fn regions_may_touch_but_not_overlap() {
    let mut m = Memory::new();
    m.map(0x1000, 0x1000).unwrap();
    m.map(0x2000, 0x1000).unwrap(); // adjacent
    assert_eq!(m.map(0x1fff, 2), Err(Error::BadRegion));
    assert_eq!(m.map(0x1800, 0x10), Err(Error::BadRegion));
    assert_eq!(
        m.map(0xffff_fff0, 0x20),
        Err(Error::BadRegion),
        "past the address space"
    );
    m.write_u32(0x2000, 7).unwrap();
    assert_eq!(m.read_u32(0x2000).unwrap(), 7);
    // An access may not span two adjacent regions.
    assert_eq!(m.read_u32(0x1ffe), Err(Error::Unmapped(0x1ffe)));
}

#[test]
fn relocations_write_words_and_both_halves_of_an_address() {
    let mut m = Memory::new();
    m.map(0x9000_0000, 0x100).unwrap();
    m.map(0x9001_0000, 0x100).unwrap();
    // `movw r0, #0` and `movt r0, #0`.
    m.write(
        0x9000_0010,
        &[0x40, 0xf2, 0x00, 0x00, 0xc0, 0xf2, 0x00, 0x00],
    )
    .unwrap();
    let bases = [(0x9000_0000, 0x100), (0x9001_0000, 0x100)];
    let records = [
        reloc(RelocationKind::Abs32, 1, 0, 0x2c, 0x4),
        reloc(RelocationKind::ThumbMovw, 1, 0, 0xfaa5, 0x10),
        reloc(RelocationKind::ThumbMovt, 1, 0, 0xfaa5, 0x14),
    ];
    relocate(&mut m, &records, &bases).unwrap();
    assert_eq!(m.read_u32(0x9000_0004).unwrap(), 0x9001_002c);
    // 0x9001_faa5: low half 0xfaa5 (imm4 = 0xf, i = 1, imm3 = 2, imm8 = 0xa5), high half 0x9001.
    assert_eq!(m.read(0x9000_0010, 4).unwrap(), &[0x4f, 0xf6, 0xa5, 0x20]);
    assert_eq!(m.read(0x9000_0014, 4).unwrap(), &[0xc9, 0xf2, 0x01, 0x00]);
}

#[test]
fn a_region_may_end_at_the_last_guest_byte() {
    let mut m = Memory::new();
    m.map(0xffff_f000, 0x1000).unwrap();
    m.write_u32(0xffff_fffc, 9).unwrap();
    assert_eq!(m.read_u32(0xffff_fffc).unwrap(), 9);
    assert_eq!(m.map(0xffff_f000, 1), Err(Error::BadRegion));
    assert_eq!(
        Memory::new().map(0xffff_f000, 0x1001),
        Err(Error::BadRegion)
    );
}

#[test]
fn a_relocation_cannot_reach_past_its_segment_into_a_neighbour() {
    let mut m = Memory::new();
    m.map(0x1000, 0x1000).unwrap();
    m.map(0x2000, 0x1000).unwrap(); // mapped right after segment 0
    let placed = [(0x1000, 0x1000), (0x2000, 0x1000)];
    let records = [reloc(RelocationKind::Abs32, 0, 0, 0, 0x1000)];
    assert_eq!(
        relocate(&mut m, &records, &placed),
        Err(Error::Unmapped(0x2000))
    );
    assert_eq!(m.read_u32(0x2000).unwrap(), 0, "the neighbour is untouched");
    // The last word of the segment is fine; a word straddling its end is not.
    assert!(relocate(
        &mut m,
        &[reloc(RelocationKind::Abs32, 0, 0, 0, 0xffc)],
        &placed
    )
    .is_ok());
    assert!(relocate(
        &mut m,
        &[reloc(RelocationKind::Abs32, 0, 0, 0, 0xffe)],
        &placed
    )
    .is_err());
}

#[test]
fn an_instruction_split_across_two_regions_is_refused_untouched() {
    let mut m = Memory::new();
    m.map(0x1000, 0x1000).unwrap();
    m.map(0x2000, 0x1000).unwrap();
    m.write_u16(0x1ffe, 0xf240).unwrap(); // a `movw` whose second halfword is in the next region
                                          // Declared sizes let the record through; the memory contract still refuses the split access.
    let placed = [(0x1000, 0x2000)];
    let records = [reloc(RelocationKind::ThumbMovw, 0, 0, 0x1234, 0xffe)];
    assert_eq!(
        relocate(&mut m, &records, &placed),
        Err(Error::Unmapped(0x1ffe))
    );
    assert_eq!(m.read_u16(0x1ffe).unwrap(), 0xf240);
    assert_eq!(m.read_u16(0x2000).unwrap(), 0);
}

#[test]
fn relocations_refuse_bad_targets_and_unknown_segments() {
    let mut m = Memory::new();
    m.map(0x1000, 0x20).unwrap();
    let movw = [reloc(RelocationKind::ThumbMovw, 0, 0, 0, 0)];
    // Zeroed memory is not a `movw`.
    assert_eq!(
        relocate(&mut m, &movw, &[(0x1000, 0x20)]),
        Err(Error::NotAnInstruction(0x1000))
    );
    // A `movt` opcode where a `movw` is expected.
    m.write(0x1000, &[0xc0, 0xf2, 0, 0]).unwrap();
    assert_eq!(
        relocate(&mut m, &movw, &[(0x1000, 0x20)]),
        Err(Error::NotAnInstruction(0x1000))
    );
    assert_eq!(
        relocate(
            &mut m,
            &[reloc(RelocationKind::Abs32, 1, 0, 0, 0)],
            &[(0x1000, 0x20)]
        ),
        Err(Error::NoBase(1))
    );
    assert_eq!(
        relocate(
            &mut m,
            &[reloc(RelocationKind::Abs32, 0, 0, 0, 0x40)],
            &[(0x1000, 0x20)]
        ),
        Err(Error::Unmapped(0x1040))
    );
}

/// A fixup list as the executable stores it: `count << 8 | 0x40`, then a `kind << 8 | 1` word and an offset per record.
fn fixups(m: &mut Memory, at: u32, records: &[(u32, u32)]) {
    m.write_u32(at, ((records.len() as u32 / 2) << 8) | 0x40)
        .unwrap();
    for (i, &(kind, offset)) in records.iter().enumerate() {
        m.write_u32(at + 4 + 8 * i as u32, (kind << 8) | 1).unwrap();
        m.write_u32(at + 8 + 8 * i as u32, offset).unwrap();
    }
}

fn variable(list: u32) -> VariableImport {
    VariableImport {
        library: "SceLibc".into(),
        nid: 0x1234_5678,
        fixups: list,
        segment: (0x8100_0000, 0x100),
    }
}

#[test]
fn a_variable_import_patches_its_movw_movt_pair_with_the_exported_address() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x100).unwrap();
    m.map(0x9000_0000, 0x100).unwrap();
    // `movw r0, #0` and `movt r0, #0` at offsets 0x10 and 0x14.
    for (at, first) in [(0x8100_0010, 0xf240), (0x8100_0014, 0xf2c0)] {
        m.write_u16(at, first).unwrap();
        m.write_u16(at + 2, 0).unwrap();
    }
    fixups(&mut m, 0x9000_0000, &[(0x2f, 0x10), (0x30, 0x14)]);
    bind_variable(&mut m, &variable(0x9000_0000), 0x8234_5678).unwrap();
    let imm = |at: u32| {
        let (first, second) = (m.read_u16(at).unwrap(), m.read_u16(at + 2).unwrap());
        u32::from(first & 0xf) << 12
            | u32::from(first >> 10 & 1) << 11
            | u32::from(second >> 12 & 7) << 8
            | u32::from(second & 0xff)
    };
    assert_eq!(imm(0x8100_0010), 0x5678);
    assert_eq!(imm(0x8100_0014), 0x8234);
}

#[test]
fn a_variable_import_with_a_bad_record_changes_nothing() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x100).unwrap();
    m.map(0x9000_0000, 0x100).unwrap();
    m.write_u16(0x8100_0010, 0xf240).unwrap();
    let before = m.read(0x8100_0010, 4).unwrap().to_vec();
    // The first record is fine, the second points past the segment; then an unknown kind.
    for records in [[(0x2f, 0x10), (0x30, 0x1000)], [(0x7f, 0x10), (0x30, 0x14)]] {
        fixups(&mut m, 0x9000_0000, &records);
        assert!(bind_variable(&mut m, &variable(0x9000_0000), 0x8234_5678).is_err());
        assert_eq!(m.read(0x8100_0010, 4).unwrap(), before.as_slice());
    }
}

#[test]
fn a_variable_import_checks_every_instruction_before_patching_the_first() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x100).unwrap();
    m.map(0x9000_0000, 0x100).unwrap();
    // A real `movw` at 0x10, but no `movt` at 0x14.
    m.write_u16(0x8100_0010, 0xf240).unwrap();
    fixups(&mut m, 0x9000_0000, &[(0x2f, 0x10), (0x30, 0x14)]);
    let before = m.read(0x8100_0010, 8).unwrap().to_vec();
    assert_eq!(
        bind_variable(&mut m, &variable(0x9000_0000), 0x8234_5678),
        Err(Error::NotAnInstruction(0x8100_0014))
    );
    assert_eq!(m.read(0x8100_0010, 8).unwrap(), before.as_slice());
}

#[test]
fn a_variable_import_counts_the_header_in_pairs() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x100).unwrap();
    m.map(0x9000_0000, 0x2_0000).unwrap();
    // 2049 pairs is within the limit (the records are not valid, which is a different error), 4097 is not.
    m.write_u32(0x9000_0000, (2049 << 8) | 0x40).unwrap();
    assert_ne!(
        bind_variable(&mut m, &variable(0x9000_0000), 0),
        Err(Error::Unmapped(0x9000_0000))
    );
    m.write_u32(0x9000_0000, (4097 << 8) | 0x40).unwrap();
    assert_eq!(
        bind_variable(&mut m, &variable(0x9000_0000), 0),
        Err(Error::Unmapped(0x9000_0000))
    );
}

#[test]
fn a_fixup_list_at_the_end_of_the_address_space_is_an_error_not_an_overflow() {
    let mut m = Memory::new();
    m.map(0xffff_f000, 0x1000).unwrap();
    m.write_u32(0xffff_fffc, (1 << 8) | 0x40).unwrap();
    assert!(bind_variable(&mut m, &variable(0xffff_fffc), 0x8234_5678).is_err());
}

#[test]
fn a_fixup_record_may_end_on_the_last_byte_of_the_address_space() {
    let mut m = Memory::new();
    m.map(0xffff_f000, 0x1000).unwrap();
    m.map(0x8100_0000, 0x100).unwrap();
    // One pair starting at 0xffffffec: the second record occupies 0xfffffff8..=0xffffffff.
    fixups(&mut m, 0xffff_ffec, &[(0x2f, 0x10), (0x30, 0x14)]);
    m.write_u16(0x8100_0010, 0xf240).unwrap();
    m.write_u16(0x8100_0014, 0xf2c0).unwrap();
    bind_variable(&mut m, &variable(0xffff_ffec), 0x8234_5678).unwrap();
}

#[test]
fn regions_mapped_out_of_order_are_found_and_the_last_hit_never_misleads() {
    let mut m = Memory::new();
    // Mapped high to low, with gaps, so the address order differs from the order of mapping.
    for (base, fill) in [(0x9000_0000u32, 9u8), (0x1000_0000, 1), (0x5000_0000, 5)] {
        m.map(base, 0x100).unwrap();
        m.write(base, &[fill; 0x100]).unwrap();
    }
    // Alternate between regions (each access changes the region the cache remembers) and check every byte class.
    for _ in 0..3 {
        for (base, fill) in [(0x1000_0000u32, 1u8), (0x9000_0000, 9), (0x5000_0000, 5)] {
            assert_eq!(m.read_u8(base).unwrap(), fill);
            assert_eq!(m.read_u8(base + 0xff).unwrap(), fill);
            // One past the end, and a range that straddles the end, are not mapped even though the cached region
            // starts right below them.
            assert!(m.read_u8(base + 0x100).is_err());
            assert!(m.read(base + 0xfe, 4).is_err());
        }
    }
    // Below the lowest region and in the gaps.
    assert!(m.read_u8(0x0fff_ffff).is_err());
    assert!(m.read_u8(0x3000_0000).is_err());
    assert!(m.read_u8(0xffff_ffff).is_err());
}

#[test]
fn a_remembered_region_that_is_unmapped_is_not_read_again() {
    let mut m = Memory::new();
    m.map(0x1000_0000, 0x100).unwrap();
    m.map(0x2000_0000, 0x100).unwrap();
    assert_eq!(m.read_u8(0x2000_0000).unwrap(), 0);
    assert!(m.unmap(0x2000_0000));
    assert!(
        m.read_u8(0x2000_0000).is_err(),
        "the cache must not outlive the region"
    );
    // The remaining region still works, and an index the cache holds past the end is harmless.
    assert_eq!(m.read_u8(0x1000_0000).unwrap(), 0);
    assert!(m.unmap(0x1000_0000));
    assert!(m.read_u8(0x1000_0000).is_err());
}

#[test]
fn an_empty_region_sharing_a_base_with_a_nonempty_one_does_not_hide_it() {
    let mut m = Memory::new();
    m.map(0x1000, 0).unwrap();
    m.map(0x1000, 16).unwrap();
    m.map(0x2000, 16).unwrap();
    // The cache now remembers the 0x2000 region; the lookup of 0x1000 must still reach the non-empty region.
    assert_eq!(m.read_u8(0x2000).unwrap(), 0);
    assert_eq!(m.read_u8(0x1000).unwrap(), 0);
    assert_eq!(m.read_u8(0x100f).unwrap(), 0);
    assert!(m.read_u8(0x1010).is_err());
    // Mapped the other way round, the answers are the same (an empty region at the base of a mapped one overlaps
    // nothing, so the call is allowed).
    let mut m = Memory::new();
    m.map(0x1000, 16).unwrap();
    m.map(0x1000, 0).unwrap();
    assert_eq!(m.read_u8(0x1000).unwrap(), 0);
}

#[test]
fn writes_to_watched_code_pages_are_reported() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x4000).unwrap();
    // Nobody watches: nothing is reported.
    m.write_u32(0x8100_0000, 1).unwrap();
    assert!(!m.code_written());
    m.watch_code(0x8100_1234);
    m.take_code_writes();
    // Another page, the watched page by each kind of write, a write across the page's end.
    m.write_u8(0x8100_0fff, 1).unwrap();
    assert!(!m.code_written());
    m.write_u8(0x8100_1000, 1).unwrap();
    assert_eq!(m.take_code_writes(), (vec![0x81001], false));
    m.write_u16(0x8100_1ffe, 1).unwrap();
    m.write(0x8100_1100, &[1, 2, 3]).unwrap();
    m.fill(0x8100_1200, 0, 8).unwrap();
    // Consecutive writes to one page are listed once.
    assert_eq!(m.take_code_writes().0, vec![0x81001]);
    assert!(!m.code_written());
    // A write that straddles into the watched page from the one before.
    m.write_u32(0x8100_0ffe, 7).unwrap();
    assert_eq!(m.take_code_writes().0, vec![0x81001]);
}

#[test]
fn changing_the_mapping_reports_the_watched_pages_it_covers_and_no_others() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x3000).unwrap();
    m.watch_code(0x8100_1000);
    m.take_code_writes();
    // Data allocated and freed elsewhere, as a game does all the time, leaves the translated code alone.
    m.map(0x7000_0000, 0x40_0000).unwrap();
    assert!(!m.code_written());
    assert!(m.unmap(0x7000_0000));
    assert!(!m.code_written());
    // Unmapping the region that holds code reports its watched page, and so does mapping something there again.
    assert!(m.unmap(0x8100_0000));
    assert_eq!(m.take_code_writes(), (vec![0x81001], false));
    m.map(0x8100_1000, 0x1000).unwrap();
    assert_eq!(m.take_code_writes(), (vec![0x81001], false));
}

#[test]
fn unheard_writes_do_not_pile_up() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x2000).unwrap();
    m.watch_code(0x8100_0000);
    m.watch_code(0x8100_1000);
    for i in 0..10_000u32 {
        // Alternating pages, so consecutive repeats are not what keeps the list short.
        m.write_u8(0x8100_0000 + (i & 1) * 0x1000, 1).unwrap();
    }
    let (pages, everything) = m.take_code_writes();
    assert!(pages.len() <= 4096 && everything);
}

#[test]
fn a_bulk_write_reports_the_pages_in_its_middle() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x4000).unwrap();
    m.watch_code(0x8100_1000);
    m.take_code_writes();
    m.fill(0x8100_0000, 0, 0x3000).unwrap();
    assert_eq!(m.take_code_writes(), (vec![0x81001], false));
    m.write(0x8100_0000, &vec![1; 0x3000]).unwrap();
    assert_eq!(m.take_code_writes(), (vec![0x81001], false));
}

#[test]
fn a_huge_write_counts_as_a_change_of_everything() {
    let mut m = Memory::new();
    m.map(0x8100_0000, 0x40_0000).unwrap();
    m.watch_code(0x8120_0000);
    m.take_code_writes();
    m.fill(0x8100_0000, 0, 0x40_0000).unwrap();
    assert_eq!(m.take_code_writes(), (vec![], true));
}

#[test]
fn a_write_after_a_mark_is_seen_on_its_pages_and_nothing_before_it() {
    let mut memory = Memory::new();
    memory.map(0x1000, 0x4000).unwrap();
    memory.write_u32(0x2000, 1).unwrap();
    let mark = memory.mark();
    // Nothing written since: every page of the region reads as unchanged.
    assert!(!memory.written_since(0x1000, 0x4000, mark));
    // Each kind of write, on the page it touches only.
    let writes: [&dyn Fn(&mut Memory); 6] = [
        &|m| m.write_u8(0x1003, 7).unwrap(),
        &|m| m.write_u16(0x1ffe, 7).unwrap(),
        &|m| m.write_u32(0x1ffc, 7).unwrap(),
        &|m| m.write(0x1fff, &[1, 2]).unwrap(),
        &|m| m.fill(0x1800, 0, 0x1000).unwrap(),
        &|m| m.write(0x4fff, &[1]).unwrap(),
    ];
    let touched = [
        vec![0x1000],
        vec![0x1000],
        vec![0x1000],
        vec![0x1000, 0x2000],
        vec![0x1000, 0x2000],
        vec![0x4000],
    ];
    for (write, pages) in writes.iter().zip(touched) {
        let mark = memory.mark();
        write(&mut memory);
        for page in [0x1000u32, 0x2000, 0x3000, 0x4000] {
            assert_eq!(
                memory.written_since(page, 0x1000, mark),
                pages.contains(&page),
                "page {page:#x}"
            );
        }
        // A later mark no longer sees it.
        assert!(!memory.written_since(0x1000, 0x4000, memory.mark()));
    }
}

#[test]
fn a_region_mapped_or_unmapped_after_a_mark_counts_as_written() {
    let mut memory = Memory::new();
    memory.map(0x1000, 0x1000).unwrap();
    let mark = memory.mark();
    assert!(memory.unmap(0x1000));
    assert!(memory.written_since(0x1000, 0x1000, mark));
    let mark = memory.mark();
    memory.map(0x1000, 0x1000).unwrap();
    assert!(memory.written_since(0x1000, 0x1000, mark));
    // The last page of the address space can be asked about.
    memory.map(0xffff_f000, 0x1000).unwrap();
    let mark = memory.mark();
    assert!(!memory.written_since(0xffff_f000, 0x1000, mark));
    memory.write_u8(0xffff_ffff, 1).unwrap();
    assert!(memory.written_since(0xffff_ff00, 0x100, mark));
}
