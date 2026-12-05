//! The user's own modules loaded and started together. Skipped when the files are absent: the executable at
//! `game/eboot.bin.elf` (or `MURAMASA_EBOOT`) and the modules in `game/modules/` (or `MURAMASA_MODULES`).
use cpu::Cpu;
use kernel::System;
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

#[test]
fn the_modules_start_and_the_executable_runs_into_its_own_engine() {
    let eboot = match std::env::var_os("MURAMASA_EBOOT") {
        Some(p) => PathBuf::from(p),
        None => root().join("eboot.bin.elf"),
    };
    let modules = match std::env::var_os("MURAMASA_MODULES") {
        Some(d) => PathBuf::from(d),
        None => root().join("modules"),
    };
    let Some(eboot) = read(eboot) else { return };
    let mut system = System::new();
    system.lenient = true;
    let mut cpu = Cpu::new(0);
    system.memory.map(0x7000_0000, 0x10_0000).unwrap();
    cpu.r[13] = 0x7010_0000;
    let mut starts = Vec::new();
    for name in ["libc", "libfios2", "libult", "libface", "libsmart"] {
        let Some(bytes) = read(modules.join(format!("{name}.suprx.elf"))) else {
            return;
        };
        let loaded = system.load(&Module::parse(&bytes).unwrap(), true).unwrap();
        starts.push((name, loaded.start | 1));
    }
    let loaded = system.load(&Module::parse(&eboot).unwrap(), false).unwrap();
    // The process parameter block ("PSP2") was found among the executable's exports.
    assert!(loaded.exports.iter().any(|&(_, a)| a == 0x8142_4938));
    // Every module's start routine ends its thread with status 0 (libc's does it by calling sceKernelExitThread).
    for (name, start) in starts {
        let status = system
            .run_thread(&mut cpu, start, &[0, 0], 5_000_000, |_, _| {})
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(status, 0, "{name}");
    }
    // The executable's own start routine runs into the engine without any CPU or kernel error (the engine's own
    // threads appear after ~400M instructions: see the `run` example in release mode) (it does not end by itself: it is the game's main loop).
    let start = loaded.start | 1;
    let r = system.run_thread(&mut cpu, start, &[0, 0], 3_000_000, |_, _| {});
    assert_eq!(r, Err(kernel::SystemError::StepLimit));
}
