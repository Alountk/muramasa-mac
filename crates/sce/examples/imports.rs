//! Prints the module name and the imported libraries of an executable: `cargo run -p sce --example imports <elf>`.
use sce::Module;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: imports <eboot.bin.elf>");
    let bytes = std::fs::read(&path).expect("cannot read the file");
    let m = Module::parse(&bytes).expect("not a module this reader understands");
    println!("{} (nid {:#010x})", m.info.name, m.info.nid);
    for l in &m.libraries {
        println!(
            "{:<26} nid {:#010x}  functions {:>3}  variables {}",
            l.name,
            l.nid,
            l.functions.len(),
            l.variables.len()
        );
    }
}
