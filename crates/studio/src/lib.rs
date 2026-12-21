//! What the texture studio does with a folder of the game's own pictures (`--dump-textures`), apart from drawing it.
//!
//! The folder holds each picture the game drew, `<hash>_<w>x<h>.png`, and the zones of it the game used,
//! `<hash>_<w>x<h>.regions`. Those are the originals and are never written here. The player's own versions live in
//! `mine/` under the same names; one switched off waits in `mine/off/`, so every substitution can be taken out and put
//! back by itself, and the pack is made from `mine/` alone.
//!
//! Everything is made from the player's game and stays in the folder the player named.
use std::path::{Path, PathBuf};

/// A zone of a picture, in texels: left, top, right, bottom (the last two not included).
pub type Zone = [u32; 4];

/// Whether the player's own version of a picture is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The game's picture is used: there is no version of it.
    Original,
    /// The player's version is in `mine/` and goes into the pack.
    Mine,
    /// The player's version is kept in `mine/off/` and stays out of the pack.
    Off,
}

/// One picture the game drew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub hash: u64,
    pub width: usize,
    pub height: usize,
    /// The zones of it the game drew; none when the dump has no `.regions` file for it.
    pub zones: Vec<Zone>,
    pub state: State,
}

impl Sheet {
    fn file(&self) -> String {
        format!("{:016x}_{}x{}.png", self.hash, self.width, self.height)
    }
}

/// The folder of the game's pictures and the player's own beside them.
pub struct Studio {
    dir: PathBuf,
}

/// `<hash>_<w>x<h>` of a dumped picture's file name, taken apart.
fn parse(name: &str) -> Option<(u64, usize, usize)> {
    let stem = name.strip_suffix(".png")?;
    let (hash, size) = stem.split_once('_')?;
    let (w, h) = size.split_once('x')?;
    if hash.len() != 16 {
        return None;
    }
    Some((
        u64::from_str_radix(hash, 16).ok()?,
        w.parse().ok().filter(|&n| n > 0)?,
        h.parse().ok().filter(|&n| n > 0)?,
    ))
}

fn zones_of(text: &str) -> Vec<Zone> {
    text.lines()
        .filter_map(|line| {
            let n: Vec<u32> = line
                .split_whitespace()
                .map(|t| t.parse().ok())
                .collect::<Option<_>>()?;
            Zone::try_from(n).ok()
        })
        .collect()
}

impl Studio {
    pub fn open(dir: &Path) -> Studio {
        Studio {
            dir: dir.to_path_buf(),
        }
    }

    fn mine(&self) -> PathBuf {
        self.dir.join("mine")
    }

    fn off(&self) -> PathBuf {
        self.mine().join("off")
    }

    /// The game's own picture, which nothing here ever writes.
    pub fn original(&self, sheet: &Sheet) -> PathBuf {
        self.dir.join(sheet.file())
    }

    /// The player's version, wherever it is kept, when there is one.
    pub fn version(&self, sheet: &Sheet) -> Option<PathBuf> {
        [self.mine(), self.off()]
            .into_iter()
            .map(|d| d.join(sheet.file()))
            .find(|p| p.is_file())
    }

    /// Every picture in the folder, by hash, with its zones and whether the player has a version of it in use.
    pub fn sheets(&self) -> Result<Vec<Sheet>, String> {
        let entries = std::fs::read_dir(&self.dir)
            .map_err(|e| format!("Could not read {}: {e}", self.dir.display()))?;
        let mut sheets = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((hash, width, height)) = parse(&name) else {
                continue;
            };
            let zones = std::fs::read_to_string(entry.path().with_extension("regions"))
                .map(|t| zones_of(&t))
                .unwrap_or_default();
            let state = if self.mine().join(&name).is_file() {
                State::Mine
            } else if self.off().join(&name).is_file() {
                State::Off
            } else {
                State::Original
            };
            sheets.push(Sheet {
                hash,
                width,
                height,
                zones,
                state,
            });
        }
        sheets.sort_by_key(|s| (s.hash, s.width, s.height));
        Ok(sheets)
    }

    /// Puts the player's picture `from` in use for `sheet`, in place of an earlier version of it if there is one. Any
    /// size the player can draw; the file is copied, so the one the player made stays where it is.
    pub fn adopt(&self, sheet: &Sheet, from: &Path) -> Result<(), String> {
        let file = std::fs::File::open(from)
            .map_err(|e| format!("Could not read {}: {e}", from.display()))?;
        png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .map_err(|e| format!("{} is not a PNG picture: {e}", from.display()))?;
        let target = self.mine().join(sheet.file());
        let part = target.with_extension("png.part");
        std::fs::create_dir_all(self.mine()).map_err(|e| e.to_string())?;
        std::fs::copy(from, &part)
            .and_then(|_| std::fs::rename(&part, &target))
            .map_err(|e| {
                let _ = std::fs::remove_file(&part);
                format!("Could not keep the picture: {e}")
            })?;
        let _ = std::fs::remove_file(self.off().join(sheet.file()));
        Ok(())
    }

    /// Takes the player's version out of use, keeping it. The game's own picture comes back.
    pub fn switch_off(&self, sheet: &Sheet) -> Result<(), String> {
        self.relocate(self.mine(), self.off(), sheet)
    }

    /// Puts a switched off version back in use.
    pub fn switch_on(&self, sheet: &Sheet) -> Result<(), String> {
        self.relocate(self.off(), self.mine(), sheet)
    }

    fn relocate(&self, from: PathBuf, to: PathBuf, sheet: &Sheet) -> Result<(), String> {
        let source = from.join(sheet.file());
        if !source.is_file() {
            return Err(format!("There is no version of {} to move", sheet.file()));
        }
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        std::fs::rename(&source, to.join(sheet.file())).map_err(|e| e.to_string())
    }

    /// Deletes the player's version, in use or not. The game's own picture is not touched.
    pub fn remove(&self, sheet: &Sheet) -> Result<(), String> {
        let mut removed = false;
        for dir in [self.mine(), self.off()] {
            removed |= std::fs::remove_file(dir.join(sheet.file())).is_ok();
        }
        if removed {
            Ok(())
        } else {
            Err(format!("There is no version of {} to remove", sheet.file()))
        }
    }

    /// Makes the pack `out` from the versions in use. How many pictures it holds.
    pub fn build(&self, out: &Path) -> Result<usize, String> {
        provision::texpack::pack_pngs(&self.mine(), out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-studio-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn png(path: &Path, w: u32, h: u32) {
        let file = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&vec![200; (w * h * 4) as usize])
            .unwrap();
    }

    /// A folder with the dump of two pictures, the first with zones.
    fn dump(tag: &str) -> (PathBuf, Studio) {
        let dir = scratch(tag);
        png(&dir.join("00000000000000aa_4x4.png"), 4, 4);
        png(&dir.join("00000000000000bb_8x2.png"), 8, 2);
        std::fs::write(
            dir.join("00000000000000aa_4x4.regions"),
            "0 0 2 2\n2 2 4 4\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), "not a picture").unwrap();
        let studio = Studio::open(&dir);
        (dir, studio)
    }

    #[test]
    fn the_folder_lists_its_pictures_with_their_zones_and_nothing_else() {
        let (dir, studio) = dump("list");
        let sheets = studio.sheets().unwrap();
        assert_eq!(sheets.len(), 2);
        assert_eq!(
            (sheets[0].hash, sheets[0].width, sheets[0].height),
            (0xaa, 4, 4)
        );
        assert_eq!(sheets[0].zones, vec![[0, 0, 2, 2], [2, 2, 4, 4]]);
        assert_eq!(
            sheets[1].zones,
            Vec::<Zone>::new(),
            "no .regions file, no zones"
        );
        assert!(sheets.iter().all(|s| s.state == State::Original));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_goes_in_use_off_back_on_and_out_and_the_original_is_never_touched() {
        let (dir, studio) = dump("states");
        let original = std::fs::read(dir.join("00000000000000aa_4x4.png")).unwrap();
        let mine = dir.join("bigger.png");
        png(&mine, 8, 8);
        let sheet = studio.sheets().unwrap().remove(0);

        studio.adopt(&sheet, &mine).unwrap();
        assert_eq!(studio.sheets().unwrap()[0].state, State::Mine);
        assert!(mine.is_file(), "the player's own file stays where it was");

        studio.switch_off(&sheet).unwrap();
        assert_eq!(studio.sheets().unwrap()[0].state, State::Off);
        assert!(studio.version(&sheet).is_some(), "switched off is kept");

        studio.switch_on(&sheet).unwrap();
        assert_eq!(studio.sheets().unwrap()[0].state, State::Mine);

        studio.remove(&sheet).unwrap();
        assert_eq!(studio.sheets().unwrap()[0].state, State::Original);
        assert!(studio.version(&sheet).is_none());

        assert_eq!(std::fs::read(studio.original(&sheet)).unwrap(), original);
        assert!(studio.switch_off(&sheet).is_err(), "nothing to switch off");
        assert!(studio.remove(&sheet).is_err(), "nothing to remove");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_not_a_picture_is_refused_and_leaves_nothing() {
        let (dir, studio) = dump("refuse");
        let junk = dir.join("junk.png");
        std::fs::write(&junk, b"not a png").unwrap();
        let sheet = studio.sheets().unwrap().remove(0);
        assert!(studio.adopt(&sheet, &junk).is_err());
        assert_eq!(studio.sheets().unwrap()[0].state, State::Original);
        assert!(!dir.join("mine").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pack_holds_what_is_in_use_and_not_what_is_switched_off() {
        let (dir, studio) = dump("build");
        let sheets = studio.sheets().unwrap();
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        png(&a, 8, 8);
        png(&b, 16, 4);
        studio.adopt(&sheets[0], &a).unwrap();
        studio.adopt(&sheets[1], &b).unwrap();
        studio.switch_off(&sheets[1]).unwrap();
        let out = dir.join("mine.muratex");
        assert_eq!(studio.build(&out).unwrap(), 1);
        let dest = dir.join("unpacked");
        provision::texpack::unpack(&out, &dest).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dest)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["00000000000000aa_4x4_8x8.rgba"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
