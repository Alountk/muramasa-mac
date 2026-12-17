//! Textures replaced by the player's own larger versions of them, read from a folder.
//!
//! A replacement is a file of raw RGBA8 named `<hash>_<w>x<h>_<W>x<H>.rgba`: the [`fingerprint`](crate::texture) of
//! the bytes the game's texture is decoded from, its size, and the size of the replacement. Keying on the game's bytes
//! and not on the decoded picture lets a tool that reads the game's files name a replacement without decoding as this
//! module does. Texture coordinates are relative to the size, so a larger picture is drawn in the same place.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The longest side of a replacement: what every GPU is sure to take.
const MAX_SIDE: usize = 8192;

/// The hash of a texture's bytes and its size.
type Key = (u64, usize, usize);

#[derive(Default)]
pub(crate) struct Pack(HashMap<Key, (PathBuf, usize, usize)>);

static PACK: OnceLock<Pack> = OnceLock::new();

/// Textures decoded from here on are taken from `dir` when it holds a replacement for them. Call it before any texture
/// is decoded; the first call wins. A folder that is not there replaces nothing.
pub fn replace_textures_from(dir: &Path) {
    replace_textures_from_all(&[dir.to_path_buf()]);
}

/// Like [`replace_textures_from`] for several folders: where two hold a replacement for the same texture, the one
/// listed first is used.
pub fn replace_textures_from_all(dirs: &[PathBuf]) {
    let _ = PACK.set(Pack::read_all(dirs));
}

/// The texture folders of the plugins under `root`: `root/<name>/textures` for each `<name>` that has one, in name
/// order. A plugin is only a folder of replacements, so it carries none of the game's own data.
pub fn plugin_texture_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("textures"))
        .filter(|dir| dir.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// The installed replacement for the texture of `w` x `h` decoded from bytes with `hash`: its pixels and size.
pub(crate) fn replacement(hash: u64, w: usize, h: usize) -> Option<(Vec<u8>, usize, usize)> {
    PACK.get()?.get(hash, w, h)
}

impl Pack {
    pub(crate) fn read(dir: &Path) -> Pack {
        Pack::read_all(&[dir.to_path_buf()])
    }

    pub(crate) fn read_all(dirs: &[PathBuf]) -> Pack {
        let mut found = HashMap::new();
        for dir in dirs {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = e.path();
                let Some((key, w, h)) = path.file_name().and_then(|n| n.to_str()).and_then(parse)
                else {
                    continue;
                };
                found.entry(key).or_insert((path, w, h));
            }
        }
        Pack(found)
    }

    /// The pixels are read when asked for. A replacement nothing can draw (an empty side, one longer than
    /// [`MAX_SIDE`], too many texels) or a file that is not the size its name says replaces nothing, and no more than
    /// that size is ever read.
    pub(crate) fn get(&self, hash: u64, w: usize, h: usize) -> Option<(Vec<u8>, usize, usize)> {
        let (path, big_w, big_h) = self.0.get(&(hash, w, h))?;
        let sides = 1..=MAX_SIDE;
        if !sides.contains(big_w) || !sides.contains(big_h) {
            return None;
        }
        let texels = big_w * big_h;
        if texels > crate::texture::MAX_TEXELS {
            return None;
        }
        let len = texels * 4;
        // Looked at before it is opened: opening a pipe would wait for someone to write to it.
        let found = std::fs::metadata(path).ok()?;
        if !found.is_file() || found.len() != len as u64 {
            return None;
        }
        let mut rgba = Vec::with_capacity(len);
        let file = std::fs::File::open(path).ok()?;
        file.take(len as u64).read_to_end(&mut rgba).ok()?;
        (rgba.len() == len).then_some((rgba, *big_w, *big_h))
    }
}

/// The key and the replacement's size, from a file name.
fn parse(name: &str) -> Option<(Key, usize, usize)> {
    let mut parts = name.strip_suffix(".rgba")?.split('_');
    let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
    let size = |s: &str| {
        let (w, h) = s.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    };
    let (w, h) = size(parts.next()?)?;
    let (big_w, big_h) = size(parts.next()?)?;
    parts
        .next()
        .is_none()
        .then_some(((hash, w, h), big_w, big_h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("muramasa-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_replacement_is_found_by_the_hash_and_the_size_of_the_original() {
        let dir = scratch("found");
        std::fs::write(dir.join("00000000000000ab_1x1_2x1.rgba"), [1u8; 8]).unwrap();
        let pack = Pack::read(&dir);
        assert_eq!(pack.get(0xab, 1, 1), Some((vec![1; 8], 2, 1)));
        assert_eq!(pack.get(0xab, 2, 1), None, "another size");
        assert_eq!(pack.get(0xac, 1, 1), None, "other bytes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_replacement_nothing_can_draw_is_not_taken() {
        let dir = scratch("sizes");
        // No texels, a side no GPU is sure to take, and more texels than the decoder allows.
        for (hash, size) in [(1, "0x2"), (2, "2x0"), (3, "8193x1"), (4, "8192x4096")] {
            let (w, h) = size.split_once('x').unwrap();
            let len = w.parse::<usize>().unwrap() * h.parse::<usize>().unwrap() * 4;
            let file = std::fs::File::create(dir.join(format!("{hash:016x}_1x1_{size}.rgba")));
            file.unwrap().set_len(len as u64).unwrap();
            assert!(Pack::read(&dir).get(hash, 1, 1).is_none(), "{size}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_not_what_its_name_says_replaces_nothing() {
        let dir = scratch("bad");
        std::fs::write(dir.join("00000000000000ab_1x1_2x2.rgba"), [1u8; 8]).unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        assert_eq!(Pack::read(&dir).get(0xab, 1, 1), None);
        assert_eq!(Pack::read(&dir.join("missing")).get(0xab, 1, 1), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn where_two_folders_replace_the_same_texture_the_first_one_wins() {
        let (first, second) = (scratch("first"), scratch("second"));
        std::fs::write(first.join("00000000000000ab_1x1_2x1.rgba"), [1u8; 8]).unwrap();
        std::fs::write(second.join("00000000000000ab_1x1_2x1.rgba"), [2u8; 8]).unwrap();
        std::fs::write(second.join("00000000000000cd_1x1_2x1.rgba"), [3u8; 8]).unwrap();
        let pack = Pack::read_all(&[first.clone(), second.clone()]);
        assert_eq!(pack.get(0xab, 1, 1), Some((vec![1; 8], 2, 1)));
        assert_eq!(
            pack.get(0xcd, 1, 1),
            Some((vec![3; 8], 2, 1)),
            "only the second has it"
        );
        let _ = std::fs::remove_dir_all(&first);
        let _ = std::fs::remove_dir_all(&second);
    }

    #[test]
    fn a_plugin_is_a_folder_with_textures_and_they_are_listed_in_name_order() {
        let root = scratch("plugins");
        for name in ["b-look", "a-look"] {
            std::fs::create_dir_all(root.join(name).join("textures")).unwrap();
        }
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        let listed = plugin_texture_dirs(&root);
        assert_eq!(
            listed,
            [root.join("a-look/textures"), root.join("b-look/textures")]
        );
        assert!(plugin_texture_dirs(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}
