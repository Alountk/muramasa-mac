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
/// The most texels one picture can have (what the player's renderer takes) and the most bytes a whole pack can hold.
const MAX_TEXELS: usize = 1 << 24;
const MAX_TOTAL: u64 = 8 << 30;

/// The file a write goes to before it replaces `path`: beside it, and never `path` itself whatever its name ends with.
fn staging(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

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
            // A folder called `x.muratex` is no pack: nothing could be unpacked from it.
            (path.extension()? == EXTENSION && settings::is_pack_name(&name) && path.is_file())
                .then_some(name)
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
        && [w, h].iter().all(|n| (1..=MAX_SIDE).contains(n))
        && w * h <= MAX_TEXELS;
    // The sides are checked before they are multiplied, so nothing overflows.
    ok.then(|| w * h * 4)
}

/// Writes the replacements in `from` (the files named as the player reads them; anything else is left out) into the
/// pack `out`, through a file beside it that replaces it whole. How many it holds.
pub fn pack(from: &Path, out: &Path) -> Result<usize, String> {
    let unreadable = |e: std::io::Error| format!("Could not read {}: {e}", from.display());
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(from).map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        // Names that are no replacement are skipped; a replacement that cannot be looked at is an error, not a gap.
        let Some(named) = path.file_name().and_then(|n| n.to_str()).and_then(size_of) else {
            continue;
        };
        let meta = std::fs::metadata(&path).map_err(unreadable)?;
        if meta.is_file() && meta.len() == named as u64 {
            files.push(path);
        }
    }
    files.sort();
    let part = staging(out);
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

/// The name of the replacement a PNG becomes: `<hash>_<w>x<h>.png` (the game's picture, as `--dump-textures` names it)
/// holding a picture of `new_w` x `new_h` is `<hash>_<w>x<h>_<new_w>x<new_h>.rgba`. `None` for a name that is no dump's.
fn replacement_name(png_name: &str, new_w: u32, new_h: u32) -> Option<String> {
    let stem = png_name.strip_suffix(".png")?;
    let (hash, size) = stem.split_once('_')?;
    let (w, h) = size.split_once('x')?;
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    (!hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()) && plain(w) && plain(h))
        .then(|| format!("{hash}_{w}x{h}_{new_w}x{new_h}.rgba"))
}

/// The picture in `path` as row-major RGBA8, and its size. A picture the player cannot draw (too big, too many texels)
/// is refused from its header, before anything is allocated for it.
fn read_png(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    // Palettes and transparency become colour with alpha, 16 bits become 8: what is left is grey or colour, with or
    // without alpha.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (reader.info().width, reader.info().height);
    if !(1..=MAX_SIDE as u32).contains(&w)
        || !(1..=MAX_SIDE as u32).contains(&h)
        || w as usize * h as usize > MAX_TEXELS
    {
        return Err(format!("{w} x {h} is more than the player draws"));
    }
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("the picture is too large")?
    ];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let data = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("a palette picture was not expanded".to_string()),
    };
    Ok((rgba, w, h))
}

/// Makes the pack `out` from a folder of enlarged pictures: each `<hash>_<w>x<h>.png` (the name the player's own copy of
/// a game picture has, see `--dump-textures`) holding that picture enlarged to any size the player can draw. Files with
/// other names are left out; a picture with such a name that cannot be read or is too big is an error naming it, and
/// then `out` is not touched. How many pictures the pack holds.
pub fn pack_pngs(from: &Path, out: &Path) -> Result<usize, String> {
    let unreadable = |e: std::io::Error| format!("Could not read {}: {e}", from.display());
    let mut names: Vec<(PathBuf, String)> = Vec::new();
    for entry in std::fs::read_dir(from).map_err(unreadable)? {
        let path = entry.map_err(unreadable)?.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if path.is_file() && replacement_name(&name, 1, 1).is_some() {
            names.push((path, name));
        }
    }
    names.sort();
    // The raw files wait in a folder beside the pack, which is taken away whatever happens.
    let mut raw = out.as_os_str().to_owned();
    raw.push(".rgba.part");
    let raw = PathBuf::from(raw);
    let _ = std::fs::remove_dir_all(&raw);
    let made = (|| -> Result<usize, String> {
        std::fs::create_dir_all(&raw).map_err(|e| e.to_string())?;
        for (path, name) in &names {
            let (rgba, w, h) = read_png(path).map_err(|e| format!("{name}: {e}"))?;
            let target = replacement_name(name, w, h).unwrap_or_default();
            if size_of(&target) != Some(rgba.len()) {
                return Err(format!(
                    "{name}: a picture of {w} x {h} is not one the player can draw"
                ));
            }
            std::fs::write(raw.join(target), rgba).map_err(|e| format!("{name}: {e}"))?;
        }
        pack(&raw, out)
    })();
    let _ = std::fs::remove_dir_all(&raw);
    made
}

/// Unpacks `pack` into `dest`, which is replaced whole only when every picture came out right. Only entries named as
/// a replacement are taken, each of the size its name says, so nothing lands outside `dest` and a pack cannot fill
/// the disk. How many pictures there are.
pub fn unpack(pack: &Path, dest: &Path) -> Result<usize, String> {
    unpack_within(pack, dest, MAX_TOTAL)
}

/// `unpack`, taking no more than `max_total` bytes of pictures in all.
fn unpack_within(pack: &Path, dest: &Path, max_total: u64) -> Result<usize, String> {
    let file =
        std::fs::File::open(pack).map_err(|e| format!("Could not open {}: {e}", pack.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| format!("{} is not a texture pack: {e}", pack.display()))?;
    let part = staging(dest);
    let _ = std::fs::remove_dir_all(&part);
    let done = (|| -> Result<usize, String> {
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        let mut count = 0;
        let mut total = 0u64;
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
            total += len as u64;
            if total > max_total {
                return Err("the pack holds more pictures than fit".to_string());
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

/// The folder to read the pictures of the pack named by `pack` from, for a program that is handed the pack's path and
/// keeps nothing of its own: a folder is read where it is; a pack file is unpacked once into `cache`, in a folder named
/// for the file and its size and date, so a pack that changed is unpacked again and the copy of the old one goes. The
/// folders of other packs are never touched. A pack that cannot be unpacked is an error and changes nothing.
pub fn cached(pack: &Path, cache: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(pack)
        .map_err(|e| format!("Could not open texture pack {}: {e}", pack.display()))?;
    if meta.is_dir() {
        return Ok(pack.to_path_buf());
    }
    let stem: String = pack
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("pack")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    // `~` is never in `stem`, so the folders of the pack `a` are told from those of the pack `a-b`.
    let dest = cache.join(format!("{stem}~{}~{modified}", meta.len()));
    if dest.is_dir() {
        return Ok(dest);
    }
    // What an earlier version of this pack left (and a half-unpacked one, `.part`): it is out of date now.
    let prefix = format!("{stem}~");
    for e in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    std::fs::create_dir_all(cache)
        .map_err(|e| format!("Could not make {}: {e}", cache.display()))?;
    unpack(pack, &dest)?;
    Ok(dest)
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

    /// A pack of one picture made in `dir` as `<name>.muratex`, holding `fill` in its pixels.
    fn one_picture_pack(dir: &Path, name: &str, fill: u8, wide: usize) -> PathBuf {
        let from = dir.join(format!("src-{name}-{fill}"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(
            from.join(format!("00000000000000ab_1x1_{wide}x1.rgba")),
            vec![fill; wide * 4],
        )
        .unwrap();
        let file = dir.join(format!("{name}.muratex"));
        pack(&from, &file).unwrap();
        file
    }

    #[test]
    fn a_pack_named_by_its_path_is_unpacked_once_into_the_cache() {
        let dir = scratch("cached-once");
        let cache = dir.join("cache/texture-packs");
        let file = one_picture_pack(&dir, "look", 7, 2);
        let out = cached(&file, &cache).unwrap();
        assert!(out.starts_with(&cache));
        assert_eq!(
            std::fs::read(out.join("00000000000000ab_1x1_2x1.rgba")).unwrap(),
            [7u8; 8]
        );
        // Asked again, it is not unpacked again: what the first time left there is still there.
        std::fs::write(out.join("mark"), b"still here").unwrap();
        assert_eq!(cached(&file, &cache), Ok(out.clone()));
        assert!(out.join("mark").exists());
    }

    #[test]
    fn a_pack_that_changed_replaces_its_unpacked_copy_and_leaves_other_packs_alone() {
        let dir = scratch("cached-changed");
        let cache = dir.join("cache/texture-packs");
        let other = one_picture_pack(&dir, "look-two", 3, 1);
        let kept = cached(&other, &cache).unwrap();
        let file = one_picture_pack(&dir, "look", 7, 2);
        let old = cached(&file, &cache).unwrap();
        // The same name, a different pack (another size): the copy of the old one goes.
        let file = one_picture_pack(&dir, "look", 9, 3);
        let new = cached(&file, &cache).unwrap();
        assert_ne!(old, new);
        assert!(!old.exists(), "the old unpacked copy is gone");
        assert!(new.is_dir());
        assert!(
            kept.is_dir(),
            "`look-two` is not `look`: its copy is not touched"
        );
    }

    #[test]
    fn a_folder_of_pictures_is_used_where_it_is() {
        let dir = scratch("cached-folder");
        let cache = dir.join("cache/texture-packs");
        assert_eq!(cached(&dir, &cache), Ok(dir.clone()));
        assert!(!cache.exists(), "nothing is unpacked for a folder");
    }

    #[test]
    fn a_pack_that_is_missing_or_broken_is_an_error_and_leaves_the_cache_as_it_was() {
        let dir = scratch("cached-bad");
        let cache = dir.join("cache/texture-packs");
        let file = one_picture_pack(&dir, "look", 7, 2);
        let good = cached(&file, &cache).unwrap();
        std::fs::write(dir.join("junk.muratex"), b"not a zip").unwrap();
        assert!(cached(&dir.join("junk.muratex"), &cache).is_err());
        assert!(cached(&dir.join("missing.muratex"), &cache).is_err());
        assert!(cached(Path::new(""), &cache).is_err());
        assert!(good.is_dir(), "the good copy is still there");
        let left: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "no half-unpacked folder is left behind");
    }

    #[test]
    fn a_pack_with_an_odd_file_name_gets_a_plain_folder_name() {
        let dir = scratch("cached-odd");
        let cache = dir.join("cache/texture-packs");
        let file = one_picture_pack(&dir, "my pack (1)", 7, 2);
        let out = cached(&file, &cache).unwrap();
        let name = out.file_name().unwrap().to_str().unwrap();
        assert!(
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-~".contains(c)),
            "{name}"
        );
    }

    /// A PNG of the colour type and bit depth given, written the way an upscaler would.
    fn write_png(path: &Path, w: u32, h: u32, color: png::ColorType, bytes: &[u8]) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(bytes)
            .unwrap();
    }

    #[test]
    fn enlarged_pictures_become_a_pack_named_by_their_original_and_new_size() {
        let (from, to) = (scratch("png-from"), scratch("png-to"));
        // 1 x 1 in the game, 2 x 1 enlarged, with alpha.
        write_png(
            &from.join("00000000000000ab_1x1.png"),
            2,
            1,
            png::ColorType::Rgba,
            &[1, 2, 3, 4, 5, 6, 7, 8],
        );
        // No alpha channel: opaque. No colour: grey in all three.
        write_png(
            &from.join("00000000000000cd_2x2_unused.png"),
            1,
            1,
            png::ColorType::Rgb,
            &[9, 8, 7],
        );
        write_png(
            &from.join("00000000000000cd_2x2.png"),
            1,
            1,
            png::ColorType::Rgb,
            &[9, 8, 7],
        );
        write_png(
            &from.join("00000000000000ef_1x1.png"),
            1,
            1,
            png::ColorType::Grayscale,
            &[50],
        );
        std::fs::write(from.join("notes.txt"), b"not a picture").unwrap();
        let file = to.join("mine.muratex");
        assert_eq!(
            pack_pngs(&from, &file),
            Ok(3),
            "the note and the odd name stay out"
        );
        let out = to.join("out");
        assert_eq!(unpack(&file, &out), Ok(3));
        let read = |n: &str| std::fs::read(out.join(n)).unwrap();
        assert_eq!(
            read("00000000000000ab_1x1_2x1.rgba"),
            [1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(read("00000000000000cd_2x2_1x1.rgba"), [9, 8, 7, 255]);
        assert_eq!(read("00000000000000ef_1x1_1x1.rgba"), [50, 50, 50, 255]);
        assert_eq!(
            std::fs::read_dir(&to).unwrap().flatten().count(),
            2,
            "only the pack and `out` are left"
        );
    }

    #[test]
    fn a_picture_that_cannot_be_read_or_drawn_stops_the_pack_and_changes_nothing() {
        let (from, to) = (scratch("png-bad-from"), scratch("png-bad-to"));
        let file = to.join("mine.muratex");
        std::fs::write(&file, b"the pack that was there").unwrap();
        write_png(
            &from.join("00000000000000ab_1x1.png"),
            1,
            1,
            png::ColorType::Rgba,
            &[1, 2, 3, 4],
        );
        std::fs::write(from.join("00000000000000cd_1x1.png"), b"not a png").unwrap();
        let said = pack_pngs(&from, &file).unwrap_err();
        assert!(said.contains("00000000000000cd_1x1.png"), "{said}");
        assert_eq!(std::fs::read(&file).unwrap(), b"the pack that was there");
        assert_eq!(
            std::fs::read_dir(&to).unwrap().flatten().count(),
            1,
            "no staging left behind"
        );

        // Bigger than the player draws: refused with its name, not left out.
        let big = scratch("png-big-from");
        write_png(
            &big.join("00000000000000ab_1x1.png"),
            8193,
            1,
            png::ColorType::Grayscale,
            &vec![0u8; 8193],
        );
        let said = pack_pngs(&big, &file).unwrap_err();
        assert!(said.contains("00000000000000ab_1x1.png"), "{said}");
        assert_eq!(std::fs::read(&file).unwrap(), b"the pack that was there");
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

    #[test]
    fn a_folder_named_like_a_pack_is_not_listed() {
        let dir = scratch("list-dir");
        std::fs::write(dir.join("real.muratex"), b"x").unwrap();
        std::fs::create_dir_all(dir.join("folder.muratex")).unwrap();
        assert_eq!(list(&dir), ["real"]);
    }

    #[test]
    fn a_picture_beyond_the_texels_the_renderer_takes_is_not_one_and_huge_sides_do_not_overflow() {
        assert_eq!(size_of("ab_1x1_4096x4096.rgba"), Some(4096 * 4096 * 4));
        assert_eq!(size_of("ab_1x1_8192x4096.rgba"), None);
        assert_eq!(size_of("ab_1x1_18446744073709551615x2.rgba"), None);
        assert_eq!(size_of("ab_1x1_2x18446744073709551615.rgba"), None);
    }

    #[test]
    fn a_replacement_that_cannot_be_looked_at_stops_the_pack_instead_of_being_left_out() {
        let (from, to) = (scratch("dangling-from"), scratch("dangling-to"));
        let out = to.join("look.muratex");
        std::fs::write(&out, b"the pack there was").unwrap();
        std::os::unix::fs::symlink(
            to.join("nowhere"),
            from.join("00000000000000ab_1x1_1x1.rgba"),
        )
        .unwrap();
        assert!(pack(&from, &out).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"the pack there was");
    }

    #[test]
    fn a_destination_ending_in_part_is_not_its_own_staging_file() {
        let (from, to) = (scratch("part-from"), scratch("part-to"));
        std::fs::write(from.join("00000000000000ab_1x1_1x1.rgba"), [5u8; 4]).unwrap();
        let out = to.join("look.part");
        assert_eq!(pack(&from, &out), Ok(1));
        let dest = to.join("textures.part");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("keep.rgba"), "old").unwrap();
        assert_eq!(unpack(&out, &dest), Ok(1));
        assert!(dest.join("00000000000000ab_1x1_1x1.rgba").is_file());
        // A pack that fails leaves the destination as it was.
        let bad = to.join("bad.muratex");
        std::fs::write(&bad, b"nope").unwrap();
        assert!(unpack(&bad, &dest).is_err());
        assert!(dest.join("00000000000000ab_1x1_1x1.rgba").is_file());
    }

    #[test]
    fn a_pack_that_holds_more_than_the_limit_is_refused_before_it_fills_the_disk() {
        let (from, to) = (scratch("total-from"), scratch("total-to"));
        for n in 1..=3 {
            std::fs::write(from.join(format!("{n:016x}_1x1_2x2.rgba")), [1u8; 16]).unwrap();
        }
        let file = to.join("look.muratex");
        assert_eq!(pack(&from, &file), Ok(3));
        let dest = to.join("textures");
        assert!(unpack_within(&file, &dest, 40).is_err());
        assert!(!dest.exists(), "nothing replaces the destination");
        assert_eq!(unpack_within(&file, &dest, 48), Ok(3));
    }
}
