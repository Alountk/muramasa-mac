//! Loads the user's own modules. Skipped when absent: the executable at `game/eboot.bin.elf` (or `MURAMASA_EBOOT`),
//! the modules in `game/modules/` (or `MURAMASA_MODULES`).
use loader::{load, Memory};
use sce::Module;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game")
}

fn read(path: PathBuf) -> Option<Vec<u8>> {
    match std::fs::read(&path) {
        Ok(b) => Some(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("no file at {}: skipping", path.display());
            None
        }
        Err(e) => panic!("{}: {e}", path.display()),
    }
}

fn module_path(name: &str) -> PathBuf {
    match std::env::var_os("MURAMASA_MODULES") {
        Some(d) => PathBuf::from(d).join(name),
        None => root().join("modules").join(name),
    }
}

#[test]
fn the_executable_loads_at_its_own_addresses_with_295_import_stubs() {
    let path = match std::env::var_os("MURAMASA_EBOOT") {
        Some(p) => PathBuf::from(p),
        None => root().join("eboot.bin.elf"),
    };
    let Some(bytes) = read(path) else { return };
    let module = Module::parse(&bytes).unwrap();
    let mut memory = Memory::new();
    let loaded = load(&mut memory, &module, None).unwrap();
    assert_eq!(loaded.bases, vec![0x8100_0000, 0x813f_2000]);
    assert_eq!(loaded.start, 0x8121_2dd0);
    assert_eq!(loaded.imports.len(), 295);
    // Segment bytes are the file's; the part past the file bytes is zero.
    assert_eq!(memory.read(0x8100_0000, 4).unwrap(), &bytes[0xa0..0xa4]);
    assert_eq!(memory.read_u32(0x813f_2000 + 0x389cc).unwrap(), 0);
    // Every stub is in the code segment and holds the unlinked template (`mvn r0, #0`, `bx lr`).
    for i in &loaded.imports {
        assert_eq!(memory.read_u32(i.stub).unwrap(), 0xe3e0_0000, "{i:?}");
        assert_eq!(memory.read_u32(i.stub + 4).unwrap(), 0xe12f_ff1e);
    }
}

/// A relocatable module loaded at the base its file was stored for is unchanged by relocation; loaded elsewhere,
/// every target moves by the difference of the bases and nothing else changes.
#[test]
fn relocating_a_module_moves_exactly_its_targets() {
    for name in ["libult", "libface", "libc", "libsmart", "libfios2"] {
        let Some(bytes) = read(module_path(&format!("{name}.suprx.elf"))) else {
            return;
        };
        let module = Module::parse(&bytes).unwrap();
        let (mut home, mut moved) = (Memory::new(), Memory::new());
        let a = load(&mut home, &module, Some(0x8100_0000)).unwrap();
        let b = load(&mut moved, &module, Some(0x9230_0000)).unwrap();
        // Unrelocated reference: the segments as the file holds them.
        let size0 = module.segments[0].mem_size;
        let page = (size0 + 0xfff) & !0xfff;
        assert_eq!(a.bases, vec![0x8100_0000, 0x8100_0000 + page], "{name}");
        assert_eq!(b.bases, vec![0x9230_0000, 0x9230_0000 + page], "{name}");
        let mut targets = std::collections::HashSet::new();
        for r in &module.relocations {
            for k in 0..4 {
                targets.insert((r.target_segment, r.offset + k));
            }
        }
        let delta = 0x9230_0000u32 - 0x8100_0000;
        for (seg, s) in module.segments.iter().enumerate() {
            let (ha, hb) = (a.bases[seg], b.bases[seg]);
            for off in 0..s.data.len() as u32 {
                let (x, y) = (
                    home.read(ha + off, 1).unwrap()[0],
                    moved.read(hb + off, 1).unwrap()[0],
                );
                assert_eq!(
                    x, s.data[off as usize],
                    "{name}: relocating at the file's base changed byte {off:#x}"
                );
                if !targets.contains(&(seg as u8, off)) {
                    assert_eq!(
                        x, y,
                        "{name}: segment {seg} byte {off:#x} is not a relocation target"
                    );
                }
            }
        }
        // Import stubs moved with their segment: same set, each shifted by the difference of the bases, all mapped.
        assert_eq!(a.imports.len(), b.imports.len());
        for (x, y) in a.imports.iter().zip(&b.imports) {
            assert_eq!((&x.library, x.nid), (&y.library, y.nid), "{name}");
            assert_eq!(y.stub.wrapping_sub(x.stub), delta, "{name}: {x:?}");
            assert!(moved.read(y.stub, 4).is_ok(), "{name}: {y:?}");
        }
        // Spot check a word relocation: it moved by the difference of the bases.
        let w = module
            .relocations
            .iter()
            .find(|r| r.kind == sce::RelocationKind::Abs32)
            .unwrap();
        let (x, y) = (
            home.read_u32(a.bases[usize::from(w.target_segment)] + w.offset)
                .unwrap(),
            moved
                .read_u32(b.bases[usize::from(w.target_segment)] + w.offset)
                .unwrap(),
        );
        assert_eq!(y.wrapping_sub(x), delta, "{name}");
    }
}

/// Exported symbols move with their segment (the Thumb bit stays), and every function lands on readable code.
#[test]
fn exports_are_rebased_and_point_into_mapped_memory() {
    for name in ["libult", "libface", "libc", "libsmart", "libfios2"] {
        let Some(bytes) = read(module_path(&format!("{name}.suprx.elf"))) else {
            return;
        };
        let module = Module::parse(&bytes).unwrap();
        let (mut home, mut moved) = (Memory::new(), Memory::new());
        let a = load(&mut home, &module, Some(0x8100_0000)).unwrap();
        let b = load(&mut moved, &module, Some(0x9230_0000)).unwrap();
        let total: usize = module
            .exports
            .iter()
            .map(|e| usize::from(e.functions) + e.variables as usize)
            .sum();
        assert!(total > 0, "{name}");
        assert_eq!((a.exports.len(), b.exports.len()), (total, total), "{name}");
        // A base that is not page aligned is refused (bit 0 of an export is the Thumb bit, and segments sit on pages).
        assert!(load(&mut Memory::new(), &module, Some(0x9230_0001)).is_err());
        let delta = 0x9230_0000u32 - 0x8100_0000;
        for (x, y) in a.exports.iter().zip(&b.exports) {
            assert_eq!(x.0, y.0, "{name}: same symbol order");
            assert_eq!(y.1.wrapping_sub(x.1), delta, "{name}: {x:?}");
            assert!(moved.read_u8(y.1 & !1).is_ok(), "{name}: {y:?}");
        }
    }
}

/// The executable's exports stay where the file says (it is not relocated).
#[test]
fn the_executable_exports_its_start_function() {
    let path = match std::env::var_os("MURAMASA_EBOOT") {
        Some(p) => PathBuf::from(p),
        None => root().join("eboot.bin.elf"),
    };
    let Some(bytes) = read(path) else { return };
    let module = Module::parse(&bytes).unwrap();
    let mut memory = Memory::new();
    let loaded = load(&mut memory, &module, None).unwrap();
    assert!(loaded.exports.iter().any(|&(_, a)| a == 0x8121_2dd1));
}
