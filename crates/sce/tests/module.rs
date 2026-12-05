//! Public-interface tests with synthetic executables shaped like the measured one.
use sce::{
    Error, Module, RelocationKind, Unwind, UnwindEntry, EXPORT_ENTRY_SIZE, IMPORT_ENTRY_SIZE,
};

const BASE0: u32 = 0x8100_0000;
const BASE1: u32 = 0x8140_0000;

struct Lib<'a> {
    name: &'a str,
    nid: u32,
    funcs: &'a [u32],
    vars: &'a [u32],
}

/// Appends `bytes` to `data`, padded to 4, and returns their offset.
fn push(data: &mut Vec<u8>, bytes: &[u8]) -> u32 {
    let at = data.len() as u32;
    data.extend_from_slice(bytes);
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    at
}
fn words(ws: &[u32]) -> Vec<u8> {
    ws.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// A 32-bit ARM ELF with two loadable segments. The module information sits in `info_segment`; the import table
/// and everything it points at sit in segment 0.
fn elf(libs: &[Lib], info_segment: u32, tweak: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
    elf_with_relocations(libs, info_segment, tweak, &[])
}

/// Same, plus one segment of type `0x60000000` holding `relocations` when it is not empty.
fn elf_with_relocations(
    libs: &[Lib],
    info_segment: u32,
    tweak: impl Fn(&mut Vec<u8>),
    relocations: &[u8],
) -> Vec<u8> {
    let mut seg0 = vec![0u8; 0x40];
    let info_at = 0x40u32;
    let mut info = vec![0u8; 0x70];
    seg0.extend(vec![0u8; 0x70]); // room for the info when it lives here
    let mut entries = Vec::new();
    for l in libs {
        let name = push(&mut seg0, format!("{}\0", l.name).as_bytes()) + BASE0;
        let fnids = push(&mut seg0, &words(l.funcs)) + BASE0;
        let fents = push(
            &mut seg0,
            &words(
                &(0..l.funcs.len() as u32)
                    .map(|i| 0x8100_5000 + 16 * i)
                    .collect::<Vec<_>>(),
            ),
        ) + BASE0;
        let vnids = push(&mut seg0, &words(l.vars)) + BASE0;
        let vents = push(
            &mut seg0,
            &words(
                &(0..l.vars.len() as u32)
                    .map(|i| 0x8140_0100 + 4 * i)
                    .collect::<Vec<_>>(),
            ),
        ) + BASE0;
        let mut e = Vec::new();
        e.extend_from_slice(&(IMPORT_ENTRY_SIZE as u16).to_le_bytes());
        e.extend_from_slice(&1u16.to_le_bytes()); // version
        e.extend_from_slice(&0x11u16.to_le_bytes()); // attributes
        e.extend_from_slice(&(l.funcs.len() as u16).to_le_bytes());
        e.extend_from_slice(&(l.vars.len() as u16).to_le_bytes());
        e.extend_from_slice(&0u16.to_le_bytes()); // tls variables
        e.extend(words(&[
            0, l.nid, name, 0, fnids, fents, vnids, vents, 0, 0,
        ]));
        assert_eq!(e.len() as u32, IMPORT_ENTRY_SIZE);
        entries.push(e);
    }
    // One export entry with one function and two variables, then the unwind index and the import entries.
    let enids = push(&mut seg0, &words(&[0x935c_d196, 0x6c22_24ba, 0x70fb_a1e7])) + BASE0;
    let eents = push(
        &mut seg0,
        &words(&[0x8100_2001, BASE0 + info_at, 0x8100_4000]),
    ) + BASE0;
    let ent_top = push(
        &mut seg0,
        &words(&[EXPORT_ENTRY_SIZE, 0x1_8000, 2, 0, 0, 0, enids, eents]),
    );
    let ent_end = seg0.len() as u32;
    // The unwind index: a Thumb function with a compact description, an ARM function that cannot be unwound, a
    // Thumb function with a long description at BASE0 + 0x3000, and the end marker (the module information block).
    let prel = |from: u32, to: u32| to.wrapping_sub(from) & 0x7fff_ffff;
    let ex_top = seg0.len() as u32;
    for (i, (target, second)) in [
        (BASE0 + 0x1001, Some(0x80b0_b0b0u32)),
        (BASE0 + 0x2000, Some(1)),
        (BASE0 + 0x2101, None),
        (BASE0 + info_at, Some(1)),
    ]
    .into_iter()
    .enumerate()
    {
        let at = BASE0 + ex_top + 8 * i as u32;
        push(
            &mut seg0,
            &words(&[
                prel(at, target),
                second.unwrap_or_else(|| prel(at + 4, BASE0 + 0x3000)),
            ]),
        );
    }
    let ex_end = seg0.len() as u32;
    let stub_top = seg0.len() as u32;
    for e in &entries {
        push(&mut seg0, e);
    }
    let stub_end = seg0.len() as u32;
    info[4..4 + 11].copy_from_slice(b"Test_Module");
    for (off, v) in [
        (0x24, ent_top),
        (0x28, ent_end),
        (0x2c, stub_top),
        (0x30, stub_end),
        (0x34, 0x1062_02c9),
        (0x44, 0x2000),
        (0x48, 0xffff_ffff),
        (0x4c, ex_top),
        (0x50, ex_end),
        (0x54, 0x340),
        (0x58, 0x380),
    ] {
        info[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    let seg1;
    let entry;
    if info_segment == 0 {
        seg0[info_at as usize..info_at as usize + 0x70].copy_from_slice(&info);
        seg1 = vec![0u8; 0x20];
        entry = info_at;
    } else {
        seg1 = info;
        entry = 1 << 30;
    }
    tweak(&mut seg0);
    // ELF header (52 bytes) + two program headers (32 each), then the segments.
    let off0 = 0xa0u32;
    let off1 = off0 + seg0.len() as u32;
    let mut f = vec![0u8; 52];
    f[..4].copy_from_slice(b"\x7fELF");
    f[4] = 1;
    f[5] = 1;
    f[16..18].copy_from_slice(&0xfe00u16.to_le_bytes());
    f[18..20].copy_from_slice(&40u16.to_le_bytes());
    f[24..28].copy_from_slice(&entry.to_le_bytes());
    f[28..32].copy_from_slice(&52u32.to_le_bytes());
    f[42..44].copy_from_slice(&32u16.to_le_bytes());
    let phnum = if relocations.is_empty() { 2u16 } else { 3 };
    f[44..46].copy_from_slice(&phnum.to_le_bytes());
    for (off, va, data, mem, flags) in [
        (off0, BASE0, &seg0, seg0.len() as u32, 5u32),
        (off1, BASE1, &seg1, seg1.len() as u32 + 0x100, 6),
    ] {
        f.extend(words(&[
            1,
            off,
            va,
            va,
            data.len() as u32,
            mem,
            flags,
            0x10,
        ]));
    }
    let off2 = off1 + seg1.len() as u32;
    if !relocations.is_empty() {
        f.extend(words(&[
            0x6000_0000,
            off2,
            0,
            0,
            relocations.len() as u32,
            0,
            0,
            4,
        ]));
    }
    f.resize(off0 as usize, 0);
    f.extend(&seg0);
    f.extend(&seg1);
    f.extend(relocations);
    f
}

fn libs() -> Vec<Lib<'static>> {
    vec![
        Lib {
            name: "SceGxm",
            nid: 0xf76b_66bd,
            funcs: &[0x11, 0x22, 0x33],
            vars: &[],
        },
        Lib {
            name: "SceLibc",
            nid: 0xbe43_bb07,
            funcs: &[0x44],
            vars: &[0x55, 0x66],
        },
    ]
}

#[test]
fn parses_the_module_information_and_the_libraries() {
    let bytes = elf(&libs(), 0, |_| {});
    let m = Module::parse(&bytes).unwrap();
    assert_eq!(m.info.name, "Test_Module");
    assert_eq!(m.info.nid, 0x1062_02c9);
    assert_eq!((m.info.start, m.info.stop), (0x2000, 0xffff_ffff));
    assert_eq!(m.info.exidx.end - m.info.exidx.start, 4 * 8);
    assert_eq!(m.info.extab, 0x340..0x380);
    assert_eq!(
        m.unwind,
        vec![
            UnwindEntry {
                address: BASE0 + 0x1000,
                thumb: true,
                unwind: Unwind::Inline(0x00b0_b0b0)
            },
            UnwindEntry {
                address: BASE0 + 0x2000,
                thumb: false,
                unwind: Unwind::CantUnwind
            },
            UnwindEntry {
                address: BASE0 + 0x2100,
                thumb: true,
                unwind: Unwind::Table(BASE0 + 0x3000)
            },
            UnwindEntry {
                address: BASE0 + 0x40,
                thumb: false,
                unwind: Unwind::CantUnwind
            },
        ]
    );
    assert_eq!(m.exports.len(), 1);
    let export = &m.exports[0];
    assert_eq!(
        (export.functions, export.variables, export.tls_variables),
        (1, 2, 0)
    );
    assert_eq!(
        export.symbols,
        vec![
            (0x935c_d196, 0x8100_2001),
            (0x6c22_24ba, BASE0 + 0x40),
            (0x70fb_a1e7, 0x8100_4000)
        ]
    );
    assert_eq!(m.segments.len(), 2);
    assert_eq!(m.segments[0].vaddr, BASE0);
    assert_eq!(
        m.segments[1].mem_size,
        m.segments[1].data.len() as u32 + 0x100
    );
    assert_eq!(m.libraries.len(), 2);
    let gxm = &m.libraries[0];
    assert_eq!(
        (gxm.name.as_str(), gxm.nid, gxm.version, gxm.attributes),
        ("SceGxm", 0xf76b_66bd, 1, 0x11)
    );
    assert_eq!(
        gxm.functions,
        vec![
            (0x11, 0x8100_5000),
            (0x22, 0x8100_5010),
            (0x33, 0x8100_5020)
        ]
    );
    assert!(gxm.variables.is_empty());
    let libc = &m.libraries[1];
    assert_eq!(libc.functions, vec![(0x44, 0x8100_5000)]);
    assert_eq!(
        libc.variables,
        vec![(0x55, 0x8140_0100), (0x66, 0x8140_0104)]
    );
}

#[test]
fn the_entry_field_names_the_segment_that_holds_the_module_information() {
    let bytes = elf(&libs(), 1, |_| {});
    let m = Module::parse(&bytes).unwrap();
    assert_eq!(m.info.name, "Test_Module");
    assert_eq!(m.libraries.len(), 2);
}

#[test]
fn read_returns_file_backed_bytes_only() {
    let bytes = elf(&libs(), 0, |_| {});
    let m = Module::parse(&bytes).unwrap();
    assert_eq!(m.read(BASE0 + 0x44, 11).unwrap(), b"Test_Module");
    let seg1 = &m.segments[1];
    assert!(m.read(BASE1, seg1.data.len()).is_some());
    assert!(
        m.read(BASE1, seg1.data.len() + 1).is_none(),
        "the zero-filled tail is not in the file"
    );
    assert!(m.read(0x1000, 4).is_none());
}

#[test]
fn rejects_what_is_not_a_32_bit_little_endian_arm_elf() {
    let good = elf(&libs(), 0, |_| {});
    assert_eq!(Module::parse(b"hello").unwrap_err(), Error::NotElf);
    let mut wide = good.clone();
    wide[4] = 2;
    assert_eq!(Module::parse(&wide).unwrap_err(), Error::NotElf);
    let mut big = good.clone();
    big[5] = 2;
    assert_eq!(Module::parse(&big).unwrap_err(), Error::NotElf);
    let mut x86 = good;
    x86[18] = 62;
    assert_eq!(Module::parse(&x86).unwrap_err(), Error::NotArm);
}

#[test]
fn rejects_an_entry_that_names_no_segment() {
    let mut bytes = elf(&libs(), 0, |_| {});
    bytes[24..28].copy_from_slice(&(3u32 << 30).to_le_bytes());
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadEntry);
}

#[test]
fn rejects_a_malformed_import_table() {
    // The import range ends 4 bytes into the next entry.
    let bytes = elf(&libs(), 0, |seg| {
        let end = u32::from_le_bytes(seg[0x40 + 0x30..0x40 + 0x34].try_into().unwrap()) + 4;
        seg[0x40 + 0x30..0x40 + 0x34].copy_from_slice(&end.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadImportTable);
    // The first entry declares another size.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x2c..0x40 + 0x30].try_into().unwrap()) as usize;
        seg[top..top + 2].copy_from_slice(&0x30u16.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadImportTable);
}

#[test]
fn rejects_tables_that_point_outside_the_image() {
    // The first library's name pointer leaves the image.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x2c..0x40 + 0x30].try_into().unwrap()) as usize;
        seg[top + 0x14..top + 0x18].copy_from_slice(&0x9000_0000u32.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
}

#[test]
fn read_finds_the_segment_that_holds_the_whole_slice_when_segments_are_adjacent() {
    let mut bytes = elf(&libs(), 0, |_| {});
    let len0 = Module::parse(&bytes).unwrap().segments[0].data.len() as u32;
    // Move segment 1 so that it starts exactly where segment 0's file data ends. The second program header's
    // address field is at 52 + 32 + 8.
    bytes[92..96].copy_from_slice(&(BASE0 + len0).to_le_bytes());
    let m = Module::parse(&bytes).unwrap();
    assert!(
        m.read(BASE0 + len0, 4).is_some(),
        "the read starts in segment 1, not at the end of segment 0"
    );
    assert!(
        m.read(BASE0 + len0 - 4, 4).is_some(),
        "the last bytes of segment 0 still read"
    );
    assert!(
        m.read(BASE0 + len0 - 4, 8).is_none(),
        "a slice spanning two segments is not one read"
    );
}

#[test]
fn a_truncated_import_entry_is_an_error_not_a_panic() {
    // The segment ends two bytes into the first entry: its size field is readable, the rest is not.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x2c..0x40 + 0x30].try_into().unwrap()) as usize;
        seg.truncate(top + 2);
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
}

#[test]
fn rejects_an_entry_offset_that_leaves_its_segment_for_another() {
    // Segment 0 with an offset of BASE1 - BASE0 lands on segment 1's first byte, where a valid block lives.
    let mut bytes = elf(&libs(), 1, |_| {});
    assert!(Module::parse(&bytes).is_ok());
    bytes[24..28].copy_from_slice(&(BASE1 - BASE0).to_le_bytes());
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadEntry);
}

#[test]
fn rejects_an_import_entry_whose_undecoded_tail_is_missing() {
    // One library without variables: the last 16 bytes of its 0x34-byte entry are fields nothing here decodes.
    let one = libs();
    let bytes = elf(&one[..1], 0, |seg| seg.truncate(seg.len() - 16));
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
}

#[test]
fn rejects_a_malformed_export_table() {
    // The export range ends 4 bytes into the next entry.
    let bytes = elf(&libs(), 0, |seg| {
        let end = u32::from_le_bytes(seg[0x40 + 0x28..0x40 + 0x2c].try_into().unwrap()) + 4;
        seg[0x40 + 0x28..0x40 + 0x2c].copy_from_slice(&end.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadExportTable);
    // The entry declares another size.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x24..0x40 + 0x28].try_into().unwrap()) as usize;
        seg[top..top + 2].copy_from_slice(&0x1cu16.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadExportTable);
    // The counts add up past what fits in a word.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x24..0x40 + 0x28].try_into().unwrap()) as usize;
        seg[top + 4..top + 8].copy_from_slice(&0x0001_8000u32.to_le_bytes());
        seg[top + 8..top + 12].copy_from_slice(&u32::MAX.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadExportTable);
    // The symbol count runs past the tables.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x24..0x40 + 0x28].try_into().unwrap()) as usize;
        seg[top + 8..top + 12].copy_from_slice(&0x10_0000u32.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
}

#[test]
fn rejects_a_malformed_unwind_index() {
    let end_field = 0x40 + 0x50;
    // The index range ends 4 bytes into the next entry.
    let bytes = elf(&libs(), 0, |seg| {
        let end = u32::from_le_bytes(seg[end_field..end_field + 4].try_into().unwrap()) + 4;
        seg[end_field..end_field + 4].copy_from_slice(&end.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadUnwindTable);
    // The first word of an entry has its top bit set.
    let bytes = elf(&libs(), 0, |seg| {
        let top = u32::from_le_bytes(seg[0x40 + 0x4c..0x40 + 0x50].try_into().unwrap()) as usize;
        seg[top + 3] |= 0x80;
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::BadUnwindTable);
    // The range runs past the image.
    // A single entry whose first word is the segment's last word and whose second word is past the image.
    let bytes = elf(&libs(), 0, |seg| {
        let top = seg.len() as u32 - 4;
        seg[0x40 + 0x4c..0x40 + 0x50].copy_from_slice(&top.to_le_bytes());
        seg[end_field..end_field + 4].copy_from_slice(&(top + 8).to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
    // A huge declared index that starts inside the image is refused before any space is reserved for it.
    let bytes = elf(&libs(), 0, |seg| {
        seg[0x40 + 0x4c..0x40 + 0x50].copy_from_slice(&0x1000u32.to_le_bytes());
        seg[end_field..end_field + 4].copy_from_slice(&0xffff_fff8u32.to_le_bytes());
    });
    assert_eq!(Module::parse(&bytes).unwrap_err(), Error::OutOfImage);
}

fn record(
    kind: u32,
    symbol_segment: u32,
    target_segment: u32,
    addend: u32,
    offset: u32,
) -> [u32; 3] {
    [
        kind << 8 | symbol_segment << 4 | target_segment << 16,
        addend,
        offset,
    ]
}

fn flat(records: &[[u32; 3]]) -> Vec<u8> {
    words(&records.concat())
}

#[test]
fn relocation_records_are_decoded_and_resolve_against_a_base() {
    let bytes = elf_with_relocations(
        &libs(),
        0,
        |_| {},
        &flat(&[
            record(0x2f, 0, 0, 0x1_1088, 0x20),
            record(0x30, 0, 0, 0x1_1088, 0x24),
            record(2, 1, 1, 0x7c5d, 0x4),
        ]),
    );
    let m = Module::parse(&bytes).unwrap();
    assert_eq!(m.relocations.len(), 3);
    let (movw, movt, abs) = (m.relocations[0], m.relocations[1], m.relocations[2]);
    assert_eq!(movw.kind, RelocationKind::ThumbMovw);
    assert_eq!(
        (
            movw.symbol_segment,
            movw.target_segment,
            movw.addend,
            movw.offset
        ),
        (0, 0, 0x1_1088, 0x20)
    );
    assert_eq!(movt.kind, RelocationKind::ThumbMovt);
    assert_eq!(abs.kind, RelocationKind::Abs32);
    assert_eq!((abs.symbol_segment, abs.target_segment), (1, 1));
    // Loaded at 0x9000_0000: the pair writes the two halves of 0x9001_1088, the word writes the whole address.
    assert_eq!(movw.value(0x9000_0000), 0x1088);
    assert_eq!(movt.value(0x9000_0000), 0x9001);
    assert_eq!(abs.value(0x9100_0000), 0x9100_7c5d);
    // An image without relocation segments has none.
    assert!(Module::parse(&elf(&libs(), 0, |_| {}))
        .unwrap()
        .relocations
        .is_empty());
}

#[test]
fn malformed_relocation_segments_are_refused() {
    let refused = |records: &[u8]| {
        Module::parse(&elf_with_relocations(&libs(), 0, |_| {}, records)).unwrap_err()
    };
    // Not a whole number of 12-byte records.
    assert_eq!(
        refused(&flat(&[record(2, 0, 0, 0, 0)])[..11]),
        Error::BadRelocationTable
    );
    // A type this reader does not know.
    assert_eq!(
        refused(&flat(&[record(0x28, 0, 0, 0, 0)])),
        Error::BadRelocationTable
    );
    // A segment the module does not load (it loads two).
    assert_eq!(
        refused(&flat(&[record(2, 2, 0, 0, 0)])),
        Error::BadRelocationTable
    );
    assert_eq!(
        refused(&flat(&[record(2, 0, 2, 0, 0)])),
        Error::BadRelocationTable
    );
    // A set bit in a field every measured record leaves zero.
    let mut r = record(2, 0, 0, 0, 0);
    r[0] |= 1;
    assert_eq!(refused(&flat(&[r])), Error::BadRelocationTable);
    r[0] = record(2, 0, 0, 0, 0)[0] | 1 << 24;
    assert_eq!(refused(&flat(&[r])), Error::BadRelocationTable);
}
