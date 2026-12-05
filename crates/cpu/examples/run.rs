//! Runs the user's own executable from its entry point until the interpreter meets something it does not model
//! yet, or the code calls an imported function (their stubs are not implemented). Usage:
//! `cargo run --release -p cpu --example run -- game/eboot.bin.elf [max-steps]`
use cpu::Cpu;
use loader::{load, Memory};
use sce::Module;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: run <eboot.bin.elf> [max-steps]");
    let max: u64 = args
        .next()
        .map_or(10_000_000, |s| s.parse().expect("steps"));
    let bytes = std::fs::read(&path).expect("read");
    let module = Module::parse(&bytes).expect("parse");
    let mut memory = Memory::new();
    let loaded = load(&mut memory, &module, None).expect("load");
    let (stack_base, stack_size) = (0x7000_0000u32, 0x10_0000u32);
    memory.map(stack_base, stack_size).expect("stack");
    let mut cpu = Cpu::new(loaded.start & !1);
    cpu.r[13] = stack_base + stack_size;
    let mut steps = 0u64;
    let stop = loop {
        if let Some(i) = loaded.imports.iter().find(|i| i.stub == cpu.r[15]) {
            break format!("call to import {} nid {:#010x}", i.library, i.nid);
        }
        if steps == max {
            break "step limit".to_string();
        }
        if let Err(e) = cpu.step(&mut memory) {
            break format!("{e:?}");
        }
        steps += 1;
    };
    println!(
        "executed {steps} instructions, stopped at pc {:#010x}: {stop}",
        cpu.r[15]
    );
    for (i, r) in cpu.r.iter().enumerate() {
        print!("r{i}={r:#010x}{}", if i % 4 == 3 { "\n" } else { " " });
    }
}
