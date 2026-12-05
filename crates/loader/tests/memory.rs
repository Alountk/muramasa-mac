use loader::{relocate, Error, Memory};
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
