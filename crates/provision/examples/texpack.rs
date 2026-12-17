//! Makes a texture pack from a folder of replacements:
//! `cargo run --release -p provision --example texpack -- <folder> <name>.muratex`
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, out] = args.as_slice() else {
        eprintln!("usage: texpack <folder of .rgba files> <pack>.muratex");
        std::process::exit(2);
    };
    match provision::texpack::pack(Path::new(from), Path::new(out)) {
        Ok(count) => println!("{count} pictures in {out}"),
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
}
