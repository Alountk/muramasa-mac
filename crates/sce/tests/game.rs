//! Checks against the user's own executable. Skipped when it is absent (nothing of the game is in the repository):
//! put the decrypted `eboot.bin.elf` at `game/eboot.bin.elf`, or point `MURAMASA_EBOOT` at it.
use sce::Module;
use std::path::PathBuf;

fn path() -> PathBuf {
    match std::env::var_os("MURAMASA_EBOOT") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game/eboot.bin.elf"),
    }
}

/// The import surface measured on 2026-12-03 (docs/SOURCES.md) and again by this reader: 33 libraries, 295
/// functions, 4 variables, 67 of the functions in SceGxm.
#[test]
fn the_games_import_table_matches_the_measured_surface() {
    let bytes = match std::fs::read(path()) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("no executable at {}: skipping", path().display());
            return;
        }
        Err(e) => panic!("cannot read {}: {e}", path().display()),
    };
    let m = Module::parse(&bytes).unwrap();
    assert_eq!(m.info.name, "NinPri_PSV_Patch4");
    assert_eq!(m.libraries.len(), 33);
    assert_eq!(
        m.libraries.iter().map(|l| l.functions.len()).sum::<usize>(),
        295
    );
    assert_eq!(
        m.libraries.iter().map(|l| l.variables.len()).sum::<usize>(),
        4
    );
    let gxm = m.libraries.iter().find(|l| l.name == "SceGxm").unwrap();
    assert_eq!(gxm.functions.len(), 67);
    assert_eq!(gxm.nid, 0xf76b_66bd);
    // One export entry: a function (the start routine, odd address: Thumb state) and two variables (the module
    // information block itself, and one at 0x81424938 that is not identified).
    assert_eq!(m.exports.len(), 1);
    let export = &m.exports[0];
    assert_eq!(
        (export.functions, export.variables, export.tls_variables),
        (1, 2, 0)
    );
    assert_eq!(
        export.symbols,
        vec![
            (0x935c_d196, 0x8121_2dd1),
            (0x6c22_24ba, 0x812d_fb60),
            (0x70fb_a1e7, 0x8142_4938)
        ]
    );
    assert_eq!(m.info.start + 0x8100_0000 + 1, m.exports[0].symbols[0].1);
    // The unwind index lists 16,884 functions (16,592 in Thumb state, 292 in ARM state) and an end marker that is
    // the module information block; the start routine is in it and cannot be unwound.
    assert_eq!(m.unwind.len(), 16_885);
    let (end, funcs) = m.unwind.split_last().unwrap();
    assert_eq!((end.address, end.thumb), (0x812d_fb60, false));
    assert_eq!(funcs.iter().filter(|f| f.thumb).count(), 16_592);
    assert!(
        funcs.windows(2).all(|w| w[0].address < w[1].address),
        "sorted by address"
    );
    let start = funcs.iter().find(|f| f.address == 0x8121_2dd0).unwrap();
    assert_eq!((start.thumb, start.unwind), (true, sce::Unwind::CantUnwind));
    assert_eq!(
        m.unwind
            .iter()
            .filter(|f| f.unwind == sce::Unwind::CantUnwind)
            .count(),
        2
    );
    assert_eq!(m.segments.len(), 2);
    assert_eq!(
        (m.segments[0].vaddr, m.segments[1].vaddr),
        (0x8100_0000, 0x813f_2000)
    );
    // Every stub address the table lists lies in the code segment.
    let code = &m.segments[0];
    for l in &m.libraries {
        for &(_, stub) in &l.functions {
            assert!(
                stub >= code.vaddr && stub < code.vaddr + code.mem_size,
                "{} stub {stub:#x}",
                l.name
            );
        }
    }
}
