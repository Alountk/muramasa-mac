//! Unpacks a texture pack into a folder: `cargo run --release -p provision --example untexpack -- <pack> <folder>`
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pack, out] = args.as_slice() else {
        eprintln!("usage: untexpack <pack>.muratex <folder>");
        std::process::exit(2);
    };
    match provision::texpack::unpack(Path::new(pack), Path::new(out)) {
        Ok(count) => println!("{count} pictures in {out}"),
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
}
