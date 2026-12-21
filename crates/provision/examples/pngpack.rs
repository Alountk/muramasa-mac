//! Makes a texture pack from a folder of enlarged pictures, each named as `--dump-textures` named it
//! (`<hash>_<w>x<h>.png`):
//! `cargo run --release -p provision --example pngpack -- <folder> <name>.muratex`
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, out] = args.as_slice() else {
        eprintln!("usage: pngpack <folder of enlarged .png files> <pack>.muratex");
        std::process::exit(2);
    };
    match provision::texpack::pack_pngs(Path::new(from), Path::new(out)) {
        Ok(count) => println!("{count} pictures in {out}"),
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    }
}
