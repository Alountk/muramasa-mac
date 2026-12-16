//! Textures replaced by the player's own larger versions of them, read from a folder.
//!
//! A replacement is a file of raw RGBA8 named `<hash>_<w>x<h>_<W>x<H>.rgba`: the [`fingerprint`](crate::texture) of
//! the bytes the game's texture is decoded from, its size, and the size of the replacement. Keying on the game's bytes
//! and not on the decoded picture lets a tool that reads the game's files name a replacement without decoding as this
//! module does. Texture coordinates are relative to the size, so a larger picture is drawn in the same place.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The hash of a texture's bytes and its size.
type Key = (u64, usize, usize);

#[derive(Default)]
pub(crate) struct Pack(HashMap<Key, (PathBuf, usize, usize)>);

static PACK: OnceLock<Pack> = OnceLock::new();

/// Textures decoded from here on are taken from `dir` when it holds a replacement for them. Call it before any texture
/// is decoded; the first call wins. A folder that is not there replaces nothing.
pub fn replace_textures_from(dir: &Path) {
    let _ = PACK.set(Pack::read(dir));
}

/// The installed replacement for the texture of `w` x `h` decoded from bytes with `hash`: its pixels and size.
pub(crate) fn replacement(hash: u64, w: usize, h: usize) -> Option<(Vec<u8>, usize, usize)> {
    PACK.get()?.get(hash, w, h)
}

impl Pack {
    pub(crate) fn read(dir: &Path) -> Pack {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
        Pack(
            entries
                .filter_map(|e| {
                    let path = e.path();
                    let (key, w, h) = parse(path.file_name()?.to_str()?)?;
                    Some((key, (path, w, h)))
                })
                .collect(),
        )
    }

    /// The pixels are read when asked for. A file that is not the size its name says replaces nothing.
    pub(crate) fn get(&self, hash: u64, w: usize, h: usize) -> Option<(Vec<u8>, usize, usize)> {
        let (path, big_w, big_h) = self.0.get(&(hash, w, h))?;
        let rgba = std::fs::read(path).ok()?;
        (Some(rgba.len()) == big_w.checked_mul(*big_h)?.checked_mul(4))
            .then_some((rgba, *big_w, *big_h))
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
    fn a_file_that_is_not_what_its_name_says_replaces_nothing() {
        let dir = scratch("bad");
        std::fs::write(dir.join("00000000000000ab_1x1_2x2.rgba"), [1u8; 8]).unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        assert_eq!(Pack::read(&dir).get(0xab, 1, 1), None);
        assert_eq!(Pack::read(&dir.join("missing")).get(0xab, 1, 1), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
