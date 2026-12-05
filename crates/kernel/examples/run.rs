//! Runs the user's own executable from its entry point until the interpreter meets something it does not model
//! yet. Calls into imported functions go to the `kernel` crate; the run stops at the first one it does not implement. Usage:
//! `cargo run --release -p kernel --example run -- game/eboot.bin.elf [max-steps]`
use cpu::Cpu;
use kernel::Kernel;
use loader::{load, Memory};
use sce::Module;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .expect("usage: run <eboot.bin.elf> [max-steps] [max-import-calls]");
    let max: u64 = args
        .next()
        .map_or(10_000_000, |s| s.parse().expect("steps"));
    let bytes = std::fs::read(&path).expect("read");
    let max_calls: u32 = args.next().map_or(200, |s| s.parse().expect("calls"));
    // NID -> name from docs/imports.md, when it can be found next to the crate.
    let names = import_names();
    let module = Module::parse(&bytes).expect("parse");
    let mut memory = Memory::new();
    let loaded = load(&mut memory, &module, None).expect("load");
    let (stack_base, stack_size) = (0x7000_0000u32, 0x10_0000u32);
    memory.map(stack_base, stack_size).expect("stack");
    let mut cpu = Cpu::new(loaded.start & !1);
    cpu.r[13] = stack_base + stack_size;
    let mut steps = 0u64;
    let mut calls = 0u32;
    let mut kernel = Kernel::new();
    let stop = loop {
        if let Some(i) = loaded.imports.iter().find(|i| i.stub == cpu.r[15]) {
            if calls >= max_calls {
                break "import call limit".to_string();
            }
            // Log the call, then let the kernel answer it (or stop when it cannot).
            let name = names.get(&i.nid).map_or("?", String::as_str);
            println!(
                "{steps:>9}: {}::{name} ({:#x}) r0={:#x} r1={:#x} r2={:#x} r3={:#x}",
                i.library, i.nid, cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]
            );
            calls += 1;
            if let Err(e) = kernel.call(i.nid, &mut cpu, &mut memory) {
                break format!("kernel: {e:?}");
            }
            continue;
        }
        if steps == max {
            break "step limit".to_string();
        }
        if let Err(e) = cpu.step(&mut memory) {
            break match e {
                cpu::Error::Unimplemented { opcode, .. } => {
                    let second = memory.read_u16(cpu.r[15] + 2).unwrap_or(0);
                    format!("not implemented: {opcode:#06x} {second:#06x}")
                }
                other => format!("{other:?}"),
            };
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

/// Reads the `| n | `0xNID` | `name` |` rows of `docs/imports.md`.
fn import_names() -> std::collections::HashMap<u32, String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/imports.md");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let nid = cells.get(2)?.trim_matches('`').strip_prefix("0x")?;
            let name = cells.get(3)?.trim_matches('`');
            Some((u32::from_str_radix(nid, 16).ok()?, name.to_string()))
        })
        .collect()
}
