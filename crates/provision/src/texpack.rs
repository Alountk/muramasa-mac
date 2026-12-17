//! Texture packs: the player's own larger pictures of the game's textures, kept as one compressed file and unpacked
//! into the folder the player reads.
//!
//! A pack is a zip (xz) of `<hash>_<w>x<h>_<W>x<H>.rgba` files, named as the player reads them. It holds nothing of the
//! game's own data, but it is made from it, so it is made and kept by the player and never shared with the program.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// What a pack file's name ends with.
pub const EXTENSION: &str = "muratex";

/// The longest side of a picture the player draws; a pack never asks for more.
const MAX_SIDE: usize = 8192;

/// Where the pack files are kept: beside the settings.
pub fn folder(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("packs")
}

/// The names of the packs in `dir`, in order: each file `<name>.muratex` that holds a plain name.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_stem()?.to_str()?.to_string();
            (path.extension()? == EXTENSION && settings::is_pack_name(&name)).then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// The size a replacement's name says, when it is one: `<hex>_<w>x<h>_<W>x<H>.rgba` with a replacement the player can
/// draw. The bytes of such a file are exactly `W * H * 4`.
fn size_of(name: &str) -> Option<usize> {
    let mut parts = name.strip_suffix(".rgba")?.split('_');
    let hash = parts.next()?;
    let side = |s: Option<&str>| -> Option<(usize, usize)> {
        let (w, h) = s?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    };
    side(parts.next())?;
    let (w, h) = side(parts.next())?;
    let ok = !hash.is_empty()
        && hash.len() <= 16
        && hash.chars().all(|c| c.is_ascii_hexdigit())
        && parts.next().is_none()
        && [w, h].iter().all(|n| (1..=MAX_SIDE).contains(n));
    ok.then_some(w * h * 4)
}

/// Writes the replacements in `from` (the files named as the player reads them; anything else is left out) into the
/// pack `out`, through a file beside it that replaces it whole. How many it holds.
pub fn pack(from: &Path, out: &Path) -> Result<usize, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(from)
        .map_err(|e| format!("Could not read {}: {e}", from.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let named = p.file_name().and_then(|n| n.to_str()).and_then(size_of);
            named.is_some()
                && std::fs::metadata(p)
                    .is_ok_and(|m| m.is_file() && Some(m.len() as usize) == named)
        })
        .collect();
    files.sort();
    let part = out.with_extension("part");
    let written = (|| -> Result<(), String> {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Xz)
            .large_file(true);
        for path in &files {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            zip.start_file(name, options).map_err(|e| e.to_string())?;
            let mut source = std::fs::File::open(path).map_err(|e| e.to_string())?;
            std::io::copy(&mut source, &mut zip).map_err(|e| e.to_string())?;
        }
        zip.finish().map_err(|e| e.to_string())?;
        std::fs::rename(&part, out).map_err(|e| e.to_string())
    })();
    match written {
        Ok(()) => Ok(files.len()),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(format!("Could not write {}: {e}", out.display()))
        }
    }
}

/// Unpacks `pack` into `dest`, which is replaced whole only when every picture came out right. Only entries named as
/// a replacement are taken, each of the size its name says, so nothing lands outside `dest` and a pack cannot fill
/// the disk. How many pictures there are.
pub fn unpack(pack: &Path, dest: &Path) -> Result<usize, String> {
    let file =
        std::fs::File::open(pack).map_err(|e| format!("Could not open {}: {e}", pack.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("{} is not a texture pack: {e}", pack.display()))?;
    let part = dest.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    let done = (|| -> Result<usize, String> {
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        let mut count = 0;
        for i in 0..zip.len() {
            let entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let Some((name, len)) = entry
                .name()
                .ok()
                .and_then(|n| Some((n.to_string(), size_of(&n)?)))
            else {
                continue;
            };
            if entry.size() != len as u64 {
                return Err(format!("{name} is not the size its name says"));
            }
            let mut out = std::fs::File::create(part.join(&name)).map_err(|e| e.to_string())?;
            let copied = std::io::copy(&mut entry.take(len as u64 + 1), &mut out)
                .map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
            if copied != len as u64 {
                return Err(format!("{name} is not the size its name says"));
            }
            count += 1;
        }
        if count == 0 {
            return Err("the pack holds no pictures".to_string());
        }
        let _ = std::fs::remove_dir_all(dest);
        std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
        Ok(count)
    })();
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    done.map_err(|e| format!("Could not unpack {}: {e}", pack.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-texpack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_pack_unpacks_to_the_same_pictures_and_only_the_pictures_are_kept() {
        let (from, to) = (scratch("from"), scratch("to"));
        std::fs::write(from.join("00000000000000ab_1x1_2x1.rgba"), [7u8; 8]).unwrap();
        std::fs::write(from.join("00000000000000cd_2x2_1x1.rgba"), [9u8; 4]).unwrap();
        std::fs::write(from.join("notes.txt"), b"not a picture").unwrap();
        std::fs::write(from.join("00000000000000ef_1x1_2x2.rgba"), [1u8; 3]).unwrap();
        let file = to.join("look.muratex");
        assert_eq!(
            pack(&from, &file),
            Ok(2),
            "the note and the short picture stay out"
        );
        let out = to.join("plugins/look/textures");
        assert_eq!(unpack(&file, &out), Ok(2));
        assert_eq!(
            std::fs::read(out.join("00000000000000ab_1x1_2x1.rgba")).unwrap(),
            [7u8; 8]
        );
        assert_eq!(
            std::fs::read(out.join("00000000000000cd_2x2_1x1.rgba")).unwrap(),
            [9u8; 4]
        );
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
        assert!(!file.with_extension("part").exists() && !out.with_extension("part").exists());
    }

    #[test]
    fn a_pack_is_compressed() {
        let (from, to) = (scratch("zip-from"), scratch("zip-to"));
        // A flat 64 x 64 picture: 16 KB of pixels.
        std::fs::write(
            from.join("00000000000000ab_32x32_64x64.rgba"),
            vec![200u8; 64 * 64 * 4],
        )
        .unwrap();
        let file = to.join("look.muratex");
        pack(&from, &file).unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        assert!(size < 2000, "{size} bytes for 16384 of pixels");
    }

    #[test]
    fn unpacking_again_replaces_what_was_there() {
        let (from, to) = (scratch("again-from"), scratch("again-to"));
        std::fs::write(from.join("00000000000000ab_1x1_1x1.rgba"), [5u8; 4]).unwrap();
        let file = to.join("look.muratex");
        pack(&from, &file).unwrap();
        let out = to.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("old.rgba"), b"left over").unwrap();
        assert_eq!(unpack(&file, &out), Ok(1));
        assert!(!out.join("old.rgba").exists());
    }

    #[test]
    fn a_pack_that_is_not_one_or_holds_nothing_changes_nothing() {
        let dir = scratch("bad");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("keep.rgba"), b"x").unwrap();
        std::fs::write(dir.join("junk.muratex"), b"not a zip").unwrap();
        assert!(unpack(&dir.join("junk.muratex"), &out).is_err());
        assert!(unpack(&dir.join("missing.muratex"), &out).is_err());
        let empty = scratch("empty-from");
        pack(&empty, &dir.join("none.muratex")).unwrap();
        assert!(
            unpack(&dir.join("none.muratex"), &out).is_err(),
            "no pictures"
        );
        assert!(
            out.join("keep.rgba").exists(),
            "what was there is still there"
        );
        assert!(!out.with_extension("part").exists());
    }

    #[test]
    fn an_entry_outside_the_folder_or_larger_than_it_says_is_not_taken() {
        let dir = scratch("evil");
        let file = dir.join("evil.muratex");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.start_file("../escape.rgba", options).unwrap();
        zip.write_all(&[1u8; 4]).unwrap();
        zip.start_file("00000000000000ab_1x1_1x1.rgba", options)
            .unwrap();
        zip.write_all(&[2u8; 9]).unwrap();
        zip.finish().unwrap();
        let out = dir.join("out");
        assert!(
            unpack(&file, &out).is_err(),
            "a picture longer than its name says"
        );
        assert!(!dir.join("escape.rgba").exists() && !out.exists());
    }

    #[test]
    fn the_packs_are_the_plain_names_of_the_files_with_the_extension() {
        let dir = scratch("list");
        for name in [
            "b.muratex",
            "a.muratex",
            ".hidden.muratex",
            "c.zip",
            "d.muratex.part",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        assert_eq!(list(&dir), ["a", "b"]);
        assert!(list(&dir.join("missing")).is_empty());
        let settings = Path::new("/data/settings.txt");
        assert_eq!(folder(settings), Path::new("/data/packs"));
    }
}
