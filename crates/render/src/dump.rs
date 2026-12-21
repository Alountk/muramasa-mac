//! Writing the game's own textures out for the player: the first step of making a texture pack of their own.
//!
//! A texture is known by the fingerprint of its bytes in the game's memory when it is drawn, so the pictures can only
//! be had while the game runs: each one it draws is written once, as the game has it, to the folder the player named.
//! They are the player's own copy of their own game; nothing here sends them anywhere.
use crate::texture::Texture;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// From here on every texture the game draws is written to `dir` as `<hash>_<w>x<h>.png` (the hash as 16 hex digits,
/// as the names of a pack's replacements have it), unless a file of that name is already there. Call it before any
/// texture is decoded; the first call wins.
pub fn dump_textures_to(dir: &Path) {
    let _ = DIR.set(dir.to_path_buf());
}

/// Whether textures are being written, so the picture is only worked out when it will be used.
pub(crate) fn is_on() -> bool {
    DIR.get().is_some()
}

thread_local! {
    /// What this thread has written or found already, so a texture drawn every frame costs one lookup, not a file check.
    static DONE: std::cell::RefCell<HashSet<(u64, usize, usize)>> = std::cell::RefCell::new(HashSet::new());
    static SAID: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Writes `texture`, the picture of the game's bytes with `hash`, when it has not been written yet.
pub(crate) fn write(hash: u64, texture: &Texture) {
    let Some(dir) = DIR.get() else { return };
    let key = (hash, texture.width, texture.height);
    if !DONE.with(|done| done.borrow_mut().insert(key)) {
        return;
    }
    let file = dir.join(format!(
        "{hash:016x}_{}x{}.png",
        texture.width, texture.height
    ));
    if file.exists() {
        return;
    }
    let png = crate::png::encode(texture.width as u32, texture.height as u32, &texture.rgba);
    // Beside the file under another name until it is whole, so a game closed in the middle leaves no broken picture.
    let part = file.with_extension("png.part");
    let wrote = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&part, png))
        .and_then(|()| std::fs::rename(&part, &file));
    if let Err(e) = wrote {
        let _ = std::fs::remove_file(&part);
        // Said once: a full disk would otherwise say it for every texture.
        if !SAID.with(|said| said.replace(true)) {
            eprintln!("-- cannot write textures to {}: {e}", dir.display());
        }
    }
}
