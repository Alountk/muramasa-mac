//! Checks against the five relocatable modules the game loads (`libc`, `libult`, `libface`, `libsmart`,
//! `libfios2`). Skipped when absent: put the decrypted `*.suprx.elf` files in `game/modules/`, or point
//! `MURAMASA_MODULES` at their directory.
use sce::{Module, RelocationKind};
use std::path::PathBuf;

fn dir() -> PathBuf {
    match std::env::var_os("MURAMASA_MODULES") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game/modules"),
    }
}

/// The 16-bit immediate of a Thumb-2 `movw` or `movt` (encoding T3), from its two halfwords.
fn thumb_immediate(first: u16, second: u16) -> u32 {
    let (h, l) = (u32::from(first), u32::from(second));
    (h & 0xf) << 12 | (h >> 10 & 1) << 11 | (l >> 12 & 7) << 8 | (l & 0xff)
}

/// Record counts measured on 2026-12-05 (docs/SOURCES.md), and the claim behind `Relocation`: every record whose
/// target lies in the file holds, already, `base + addend` for the file's own bases (segment 0 at `0x81000000`, the
/// next segment on the following 4 KiB page).
#[test]
fn every_relocation_record_matches_the_value_stored_in_the_file() {
    for (name, expected) in [
        ("libc", 9_006),
        ("libult", 4_661),
        ("libface", 950),
        ("libsmart", 10_993),
        ("libfios2", 6_021),
    ] {
        let path = dir().join(format!("{name}.suprx.elf"));
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("no module at {}: skipping", path.display());
                return;
            }
            Err(e) => panic!("{}: {e}", path.display()),
        };
        let m = Module::parse(&bytes).unwrap();
        assert_eq!(m.relocations.len(), expected, "{name}");
        let bases = [
            0x8100_0000u32,
            0x8100_0000 + ((m.segments[0].mem_size + 0xfff) & !0xfff),
        ];
        let (mut checked, mut outside) = (0, 0);
        for r in &m.relocations {
            let target = &m.segments[usize::from(r.target_segment)].data;
            let at = r.offset as usize;
            let Some(stored) = target.get(at..at + 4) else {
                outside += 1; // zero-filled part of the segment (memory size beyond the file)
                continue;
            };
            let half = |i: usize| u16::from_le_bytes([stored[i], stored[i + 1]]);
            let found = match r.kind {
                RelocationKind::Abs32 => u32::from_le_bytes(stored.try_into().unwrap()),
                _ => thumb_immediate(half(0), half(2)),
            };
            assert_eq!(
                found,
                r.value(bases[usize::from(r.symbol_segment)]),
                "{name}: {r:?}"
            );
            checked += 1;
        }
        assert_eq!(outside, 0, "{name}");
        assert_eq!(checked + outside, expected, "{name}");
    }
}
