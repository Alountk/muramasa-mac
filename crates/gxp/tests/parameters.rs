//! The parameter table, with synthetic programs built the way the samples are laid out.
use gxp::{parameters, Category, PARAMETER_PREFIX_FLAG};

/// A program with `entries` (name, category nibble, resource index), an 8-byte prefix when `prefix` is set, and
/// no code. Header words follow the measured layout: size at 2, flag at 6, count at 9, code end at 26.
fn program(entries: &[(&str, u32, u32)], prefix: bool) -> Vec<u8> {
    let mut b = vec![0u8; 0x70];
    b[0..4].copy_from_slice(b"GXP\0");
    let table = if prefix { 8 } else { 0 };
    let names_at = table + 16 * entries.len();
    let mut names = Vec::new();
    let mut table_bytes = vec![0u8; table];
    for (i, (name, category, resource)) in entries.iter().enumerate() {
        let entry_at = table + 16 * i;
        let offset = names_at + names.len() - entry_at;
        for w in [offset as u32, *category, 1, *resource] {
            table_bytes.extend(w.to_le_bytes());
        }
        names.extend(name.as_bytes());
        names.push(0);
    }
    b.extend(table_bytes);
    b.extend(names);
    let size = b.len() as u32;
    let set = |b: &mut Vec<u8>, word: usize, v: u32| {
        b[word * 4..word * 4 + 4].copy_from_slice(&v.to_le_bytes())
    };
    set(&mut b, 2, size);
    set(&mut b, 6, if prefix { PARAMETER_PREFIX_FLAG } else { 0 });
    set(&mut b, 9, entries.len() as u32);
    // The code is empty and ends where the header does: word 26 is relative to its own offset, 0x68.
    set(&mut b, 26, 0x70 - 0x68);
    b
}

#[test]
fn reads_names_categories_and_resource_indices() {
    let bytes = program(
        &[
            ("_aPosition", 0x400, 0),
            ("_aColor", 0x400, 4),
            ("_wvp", 0xe401, 16),
            ("_Tex", 0x1_0402, 0),
        ],
        false,
    );
    let ps = parameters(&bytes).unwrap();
    let names: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["_aPosition", "_aColor", "_wvp", "_Tex"]);
    assert_eq!(
        ps.iter().map(|p| p.category).collect::<Vec<_>>(),
        [
            Category::Attribute,
            Category::Attribute,
            Category::Uniform,
            Category::Sampler
        ]
    );
    assert_eq!(
        ps.iter().map(|p| p.resource_index()).collect::<Vec<_>>(),
        [0, 4, 16, 0]
    );
}

#[test]
fn the_prefix_flag_moves_the_table_by_eight_bytes() {
    let bytes = program(&[("_Fog", 0xe401, 0), ("_Tex", 0x1_0402, 0)], true);
    let ps = parameters(&bytes).unwrap();
    assert_eq!(ps.len(), 2);
    assert_eq!(ps[1].name, "_Tex");
    // Read without the prefix the same bytes do not make sense.
    let mut no_flag = bytes.clone();
    no_flag[24..28].copy_from_slice(&0u32.to_le_bytes());
    assert!(parameters(&no_flag).is_none() || parameters(&no_flag).unwrap()[0].name != "_Fog");
}

#[test]
fn a_program_without_parameters_has_none() {
    assert_eq!(parameters(&program(&[], false)).unwrap(), vec![]);
}

#[test]
fn truncated_tables_and_wild_name_offsets_are_refused() {
    let bytes = program(&[("_Tex", 0x1_0402, 0)], false);
    assert!(
        parameters(&bytes[..bytes.len() - 6]).is_none(),
        "the name is cut off"
    );
    let mut wild = bytes.clone();
    wild[0x70..0x74].copy_from_slice(&0x7fff_ffffu32.to_le_bytes());
    assert!(
        parameters(&wild).is_none(),
        "the name offset points outside"
    );
    let mut many = bytes.clone();
    many[9 * 4..9 * 4 + 4].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
    assert!(parameters(&many).is_none(), "the count does not fit");
    assert!(parameters(b"not a program").is_none());
}

#[test]
fn nothing_is_read_past_the_declared_size() {
    let bytes = program(&[("_Tex", 0x1_0402, 0)], false);
    // The same program followed by junk that looks like a second table and name.
    let mut longer = bytes.clone();
    longer.extend([0u8; 64]);
    assert_eq!(parameters(&longer).unwrap(), parameters(&bytes).unwrap());
    // A declared size that ends inside the table: the entry and its name are outside the program.
    let mut short = longer.clone();
    short[8..12].copy_from_slice(&0x70u32.to_le_bytes());
    assert!(parameters(&short).is_none());
    assert!(!gxp::parameters_are_valid(&short));
}

#[test]
fn names_longer_than_the_limit_are_refused_and_validation_matches_parsing() {
    let long = "x".repeat(gxp::MAX_NAME + 1);
    let bytes = program(&[(&long, 0x400, 0)], false);
    assert!(parameters(&bytes).is_none());
    assert!(!gxp::parameters_are_valid(&bytes));
    let ok = "y".repeat(gxp::MAX_NAME);
    let bytes = program(&[(&ok, 0x400, 0)], false);
    assert_eq!(parameters(&bytes).unwrap()[0].name.len(), gxp::MAX_NAME);
    assert!(gxp::parameters_are_valid(&bytes));
}
