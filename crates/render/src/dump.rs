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

fn stem(hash: u64, width: usize, height: usize) -> String {
    format!("{hash:016x}_{width}x{height}")
}

/// A rectangle of a picture in texels: left, top, right and bottom, the last two not included.
pub(crate) type Rect = [u32; 4];

/// The texels a draw samples when its texture coordinates (0 to 1 over the picture) run from `min` to `max`, rounded
/// outwards and kept inside the picture. `None` for coordinates that are not numbers or cover no texel.
pub(crate) fn texel_rect(
    min: [f32; 2],
    max: [f32; 2],
    width: usize,
    height: usize,
) -> Option<Rect> {
    let edge = |v: f32, size: usize, up: bool| -> Option<u32> {
        if v.is_nan() {
            return None;
        }
        let texels = f64::from(v) * size as f64;
        let texels = if up { texels.ceil() } else { texels.floor() };
        Some(texels.clamp(0.0, size as f64) as u32)
    };
    let rect = [
        edge(min[0], width, false)?,
        edge(min[1], height, false)?,
        edge(max[0], width, true)?,
        edge(max[1], height, true)?,
    ];
    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
}

/// Joins rectangles that overlap or touch into the one that holds both, until no two do: what a sheet's draws leave is
/// the zones the game really uses, not one rectangle a draw.
pub(crate) fn merge(rects: &mut Vec<Rect>) {
    'again: loop {
        for i in 0..rects.len() {
            for j in i + 1..rects.len() {
                let (a, b) = (rects[i], rects[j]);
                if a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3] {
                    rects[i] = [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ];
                    rects.remove(j);
                    continue 'again;
                }
            }
        }
        return;
    }
}

fn parse_regions(text: &str) -> Vec<Rect> {
    text.lines()
        .filter_map(|line| {
            let n: Vec<u32> = line
                .split_whitespace()
                .map(|t| t.parse().ok())
                .collect::<Option<_>>()?;
            <Rect>::try_from(n).ok()
        })
        .collect()
}

fn regions_text(rects: &[Rect]) -> String {
    rects
        .iter()
        .map(|r| format!("{} {} {} {}\n", r[0], r[1], r[2], r[3]))
        .collect()
}

/// Writes the zones of the picture `hash` (`width` x `height`) to `<hash>_<w>x<h>.regions` in `dir`: a rectangle a
/// line, as four numbers, left top right bottom.
pub(crate) fn write_regions(
    dir: &Path,
    hash: u64,
    width: usize,
    height: usize,
    rects: &[Rect],
) -> std::io::Result<()> {
    let file = dir.join(format!("{}.regions", stem(hash, width, height)));
    let part = file.with_extension("regions.part");
    std::fs::create_dir_all(dir)?;
    std::fs::write(&part, regions_text(rects))
        .and_then(|()| std::fs::rename(&part, &file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
}

thread_local! {
    /// The zones this thread has seen sampled, by picture, joined as they came ([`merge`]).
    static REGIONS: std::cell::RefCell<std::collections::HashMap<(u64, usize, usize), Vec<Rect>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// A draw sampled the picture `hash` (`width` x `height`) between the texture coordinates `min` and `max`: the zone is
/// kept, and written beside the pictures when it is a new one. Zones from earlier sessions are kept too.
pub(crate) fn region(hash: u64, width: usize, height: usize, min: [f32; 2], max: [f32; 2]) {
    let Some(dir) = DIR.get() else { return };
    let Some(rect) = texel_rect(min, max, width, height) else {
        return;
    };
    let changed = REGIONS.with(|all| {
        let mut all = all.borrow_mut();
        let rects = all.entry((hash, width, height)).or_insert_with(|| {
            let file = dir.join(format!("{}.regions", stem(hash, width, height)));
            std::fs::read_to_string(file)
                .map(|t| parse_regions(&t))
                .unwrap_or_default()
        });
        if rects
            .iter()
            .any(|r| r[0] <= rect[0] && r[1] <= rect[1] && r[2] >= rect[2] && r[3] >= rect[3])
        {
            return None;
        }
        rects.push(rect);
        merge(rects);
        Some(rects.clone())
    });
    if let Some(rects) = changed {
        if let Err(e) = write_regions(dir, hash, width, height, &rects) {
            if !SAID.with(|said| said.replace(true)) {
                eprintln!("-- cannot write textures to {}: {e}", dir.display());
            }
        }
    }
}

/// Writes `texture`, the picture of the game's bytes with `hash`, when it has not been written yet.
pub(crate) fn write(hash: u64, texture: &Texture) {
    let Some(dir) = DIR.get() else { return };
    let key = (hash, texture.width, texture.height);
    if !DONE.with(|done| done.borrow_mut().insert(key)) {
        return;
    }
    let file = dir.join(format!("{}.png", stem(hash, texture.width, texture.height)));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texels_a_draw_samples_are_rounded_outwards_and_kept_inside_the_picture() {
        assert_eq!(
            texel_rect([0.0, 0.0], [1.0, 1.0], 64, 32),
            Some([0, 0, 64, 32])
        );
        assert_eq!(
            texel_rect([0.26, 0.26], [0.5, 0.5], 8, 8),
            Some([2, 2, 4, 4])
        );
        assert_eq!(
            texel_rect([-1.0, -1.0], [3.0, 3.0], 8, 8),
            Some([0, 0, 8, 8])
        );
        // Nothing to draw, or no numbers: no zone.
        assert_eq!(texel_rect([0.5, 0.5], [0.5, 0.5], 8, 8), None);
        assert_eq!(texel_rect([f32::NAN, 0.0], [1.0, 1.0], 8, 8), None);
    }

    #[test]
    fn zones_that_overlap_or_touch_become_one_and_apart_ones_stay() {
        let mut rects = vec![[0, 0, 4, 4], [10, 10, 12, 12], [4, 0, 8, 4], [3, 3, 6, 9]];
        merge(&mut rects);
        rects.sort();
        assert_eq!(rects, vec![[0, 0, 8, 9], [10, 10, 12, 12]]);
    }

    #[test]
    fn zones_are_written_a_line_each_and_read_back() {
        let dir = std::env::temp_dir().join(format!("muramasa-regions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_regions(&dir, 0xab, 64, 32, &[[0, 0, 8, 9], [10, 10, 12, 12]]).unwrap();
        let file = dir.join("00000000000000ab_64x32.regions");
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "0 0 8 9\n10 10 12 12\n");
        assert_eq!(parse_regions(&text), vec![[0, 0, 8, 9], [10, 10, 12, 12]]);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no half-written file is left"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
