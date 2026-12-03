//! Public-interface tests with synthetic programs shaped like the measured samples.
use gxp::{differing_ranges, find_programs, Error, Header, HEADER_WORDS, MAGIC};

/// A program of `size` bytes: signature, version, size, two id words, flags, then filler.
fn program(size: u32, id: [u32; 2], flags: u32, filler: u8) -> Vec<u8> {
    let mut b = vec![filler; size as usize];
    b[0..4].copy_from_slice(&MAGIC);
    b[4..8].copy_from_slice(&0x0200_0501u32.to_le_bytes());
    b[8..12].copy_from_slice(&size.to_le_bytes());
    b[12..16].copy_from_slice(&id[0].to_le_bytes());
    b[16..20].copy_from_slice(&id[1].to_le_bytes());
    b[20..24].copy_from_slice(&flags.to_le_bytes());
    b
}

#[test]
fn parses_the_named_header_fields() {
    let h = Header::parse(&program(297, [0x3793d354, 0xc0d28d9d], 0x838c1, 0)).unwrap();
    assert_eq!(h.version, 0x0200_0501);
    assert_eq!(h.size, 297);
    assert_eq!(h.id, [0x3793d354, 0xc0d28d9d]);
    assert_eq!(h.flags, 0x838c1);
    assert_eq!(h.words.len(), HEADER_WORDS);
    assert_eq!(h.words[2], 297);
}

#[test]
fn rejects_data_without_the_signature_or_too_short() {
    let mut p = program(297, [1, 2], 0, 0);
    p[0] = b'X';
    assert_eq!(Header::parse(&p), Err(Error::NotAProgram));
    assert_eq!(Header::parse(&p[..40]), Err(Error::NotAProgram));
}

#[test]
fn finds_programs_in_order_with_their_offsets_and_bytes() {
    let mut data = vec![0xAAu8; 10];
    let first = program(300, [1, 2], 5, 0);
    let second = program(212, [3, 4], 6, 0);
    data.extend_from_slice(&first);
    data.extend_from_slice(&[0xBB; 7]);
    data.extend_from_slice(&second);
    let found = find_programs(&data);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].offset, 10);
    assert_eq!(found[0].bytes, &first[..]);
    assert_eq!(found[1].offset, 10 + 300 + 7);
    assert_eq!(found[1].header.size, 212);
}

#[test]
fn skips_a_signature_whose_declared_size_does_not_fit() {
    // Signature at the end of the data with a size that runs past it, then a good program.
    let mut data = program(300, [1, 2], 0, 0);
    data[8..12].copy_from_slice(&5000u32.to_le_bytes());
    data.extend_from_slice(&program(212, [3, 4], 0, 0));
    let found = find_programs(&data);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].header.size, 212);
}

#[test]
fn skips_a_signature_whose_size_is_smaller_than_the_header() {
    let mut p = program(300, [1, 2], 0, 0);
    p[8..12].copy_from_slice(&16u32.to_le_bytes());
    assert!(find_programs(&p).is_empty());
}

#[test]
fn reports_where_two_same_size_programs_differ() {
    let a_bytes = program(297, [0x0101_0101, 0x0202_0202], 0, 0);
    let mut b_bytes = program(297, [0x0909_0909, 0x0909_0909], 0, 0);
    b_bytes[0xd6] = 7;
    b_bytes[0xf0] = 1;
    b_bytes[0xf1] = 2;
    let a = &find_programs(&a_bytes)[0];
    let b = &find_programs(&b_bytes)[0];
    // every byte of both id words differs (0x0c..0x14), then the two code bytes.
    assert_eq!(
        differing_ranges(a, b).unwrap(),
        vec![0x0c..0x14, 0xd6..0xd7, 0xf0..0xf2]
    );
}

#[test]
fn different_sizes_cannot_be_compared() {
    let a_bytes = program(297, [1, 2], 0, 0);
    let b_bytes = program(212, [1, 2], 0, 0);
    let a = &find_programs(&a_bytes)[0];
    let b = &find_programs(&b_bytes)[0];
    assert!(differing_ranges(a, b).is_none());
}

#[test]
fn skips_a_signature_declaring_the_maximum_size() {
    let mut data = vec![0xAAu8; 1];
    let mut p = program(300, [1, 2], 0, 0);
    p[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    data.extend_from_slice(&p);
    assert!(find_programs(&data).is_empty());
}

/// A program shaped like the measured 212-byte sample: 2 instructions at 0xC4, code ending at the program end.
fn program_with_code(instrs: &[[u32; 2]], tail: usize) -> Vec<u8> {
    let start = 0xC4usize;
    let end = start + instrs.len() * 8;
    let size = end + tail;
    let mut b = program(size as u32, [1, 2], 0, 0);
    let set =
        |b: &mut Vec<u8>, off: usize, v: u32| b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    set(&mut b, 0x3c, instrs.len() as u32); // instruction count
    set(&mut b, 0x40, (start - 0x40) as u32); // code start, relative to this field
    set(&mut b, 0x68, (end - 0x68) as u32); // code end, relative to this field
    for (i, ins) in instrs.iter().enumerate() {
        set(&mut b, start + i * 8, ins[0]);
        set(&mut b, start + i * 8 + 4, ins[1]);
    }
    b
}

#[test]
fn reads_the_instruction_words_of_a_program() {
    let code = [[0, 0xfa44_0700], [0xa01d_8002, 0x4080_0c3d]];
    let bytes = program_with_code(&code, 9);
    let p = &find_programs(&bytes)[0];
    assert_eq!(p.instructions(), Some(code.to_vec()));
}

#[test]
fn no_instructions_when_the_code_range_disagrees_with_the_count() {
    let mut bytes = program_with_code(&[[1, 2], [3, 4]], 0);
    bytes[0x3c..0x40].copy_from_slice(&3u32.to_le_bytes()); // count says 3, range holds 2
    let p = &find_programs(&bytes)[0];
    assert_eq!(p.instructions(), None);
}

#[test]
fn no_instructions_when_the_code_range_leaves_the_program() {
    let mut bytes = program_with_code(&[[1, 2]], 0);
    bytes[0x40..0x44].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
    let p = &find_programs(&bytes)[0];
    assert_eq!(p.instructions(), None);
}
