//! What the texture studio does with a folder of the game's own pictures (`--dump-textures`), apart from drawing it.
//!
//! The folder holds each picture the game drew, `<hash>_<w>x<h>.png`, and the zones of it the game used,
//! `<hash>_<w>x<h>.regions`. Those are the originals and are never written here. The player's own versions live in
//! `mine/` under the same names; one switched off waits in `mine/off/`, so every substitution can be taken out and put
//! back by itself, and the pack is made from `mine/` alone.
//!
//! Everything is made from the player's game and stays in the folder the player named.
pub mod view;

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

/// The picture in `path` as RGBA8, whatever PNG kind it is (palette, grey, 16 bits). `None` when it cannot be read.
pub fn load(path: &Path) -> Option<paint::Art> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    // Only what a picture of the game can be: the player's own are not to fill the memory.
    if width == 0 || height == 0 || width * height > 1 << 26 {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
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
        png::ColorType::Indexed => return None,
    };
    Some(paint::Art {
        width,
        height,
        rgba,
    })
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
        std::fs::copy(from, &part).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Could not keep the picture: {e}")
        })?;
        // What was in use or switched off is kept, so that adopting another picture can be undone.
        if let Some(old) = self.version(sheet) {
            self.keep_previous(sheet, &old)?;
        }
        std::fs::rename(&part, &target).map_err(|e| format!("Could not keep the picture: {e}"))
    }

    fn previous_dir(&self) -> PathBuf {
        self.mine().join("previous")
    }

    /// Moves `old`, a version that is being replaced or removed, to `mine/previous/`, over an older one kept there.
    fn keep_previous(&self, sheet: &Sheet, old: &Path) -> Result<(), String> {
        std::fs::create_dir_all(self.previous_dir()).map_err(|e| e.to_string())?;
        std::fs::rename(old, self.previous_dir().join(sheet.file())).map_err(|e| e.to_string())
    }

    /// The version `adopt` or `remove` put aside last, when there is one.
    pub fn previous(&self, sheet: &Sheet) -> Option<PathBuf> {
        Some(self.previous_dir().join(sheet.file())).filter(|p| p.is_file())
    }

    /// Brings the version put aside back in use. What was in use goes aside in its place, so that undoing twice is
    /// doing again.
    pub fn undo(&self, sheet: &Sheet) -> Result<(), String> {
        let Some(previous) = self.previous(sheet) else {
            return Err(format!("There is nothing to undo for {}", sheet.file()));
        };
        let current = self.version(sheet);
        let place = current
            .as_ref()
            .and_then(|c| c.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.mine());
        let swap = self.previous_dir().join(format!("{}.swap", sheet.file()));
        if let Some(current) = &current {
            std::fs::rename(current, &swap).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir_all(&place).map_err(|e| e.to_string())?;
        std::fs::rename(&previous, place.join(sheet.file())).map_err(|e| e.to_string())?;
        if current.is_some() {
            std::fs::rename(&swap, self.previous_dir().join(sheet.file()))
                .map_err(|e| e.to_string())?;
        }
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

    /// Takes the player's version out, in use or not, and puts it aside (`undo` brings it back). The game's own
    /// picture is not touched.
    pub fn remove(&self, sheet: &Sheet) -> Result<(), String> {
        match self.version(sheet) {
            Some(old) => self.keep_previous(sheet, &old),
            None => Err(format!("There is no version of {} to remove", sheet.file())),
        }
    }

    /// Makes the pack `out` from the versions in use. How many pictures it holds.
    pub fn build(&self, out: &Path) -> Result<usize, String> {
        provision::texpack::pack_pngs(&self.mine(), out)
    }
}

/// The folder the `dump_textures` setting fills (`texture-dump` in the data folder), when it is there: where the
/// studio opens with no folder named.
pub fn kept_dump(
    managed: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    gamedir::data_root(managed, home)
        .map(|d| d.join("texture-dump"))
        .filter(|d| d.is_dir())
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
        // Removed is put aside, not lost.
        studio.undo(&sheet).unwrap();
        assert_eq!(studio.sheets().unwrap()[0].state, State::Mine);
        studio.remove(&sheet).unwrap();

        assert_eq!(std::fs::read(studio.original(&sheet)).unwrap(), original);
        assert!(studio.switch_off(&sheet).is_err(), "nothing to switch off");
        assert!(studio.remove(&sheet).is_err(), "nothing to remove");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adopting_another_picture_keeps_the_last_one_and_undo_swaps_them() {
        let (dir, studio) = dump("undo");
        let (a, b) = (dir.join("a.png"), dir.join("b.png"));
        png(&a, 8, 8);
        png(&b, 12, 12);
        let sheet = studio.sheets().unwrap().remove(0);
        assert!(studio.undo(&sheet).is_err(), "nothing yet to undo");
        studio.adopt(&sheet, &a).unwrap();
        studio.adopt(&sheet, &b).unwrap();
        let size = |p: PathBuf| {
            let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap()));
            let info = d.read_info().unwrap().info().clone();
            (info.width, info.height)
        };
        assert_eq!(size(studio.version(&sheet).unwrap()), (12, 12));
        assert_eq!(size(studio.previous(&sheet).unwrap()), (8, 8));
        studio.undo(&sheet).unwrap();
        assert_eq!(size(studio.version(&sheet).unwrap()), (8, 8));
        assert_eq!(size(studio.previous(&sheet).unwrap()), (12, 12));
        // The pack takes only what is in use, not what was put aside.
        assert_eq!(studio.build(&dir.join("p.muratex")).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn any_kind_of_png_loads_as_rgba() {
        let dir = scratch("load");
        let grey = dir.join("grey.png");
        let mut enc = png::Encoder::new(std::fs::File::create(&grey).unwrap(), 2, 1);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[10, 200])
            .unwrap();
        let art = load(&grey).unwrap();
        assert_eq!((art.width, art.height), (2, 1));
        assert_eq!(art.rgba, vec![10, 10, 10, 255, 200, 200, 200, 255]);
        std::fs::write(dir.join("junk.png"), b"nope").unwrap();
        assert!(load(&dir.join("junk.png")).is_none());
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

    #[test]
    fn the_studio_opens_the_kept_dump_only_when_it_is_there() {
        let root = std::env::temp_dir().join(format!("studio-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let managed = Some(root.clone().into_os_string());
        assert_eq!(kept_dump(managed.clone(), None), None);
        std::fs::create_dir_all(root.join("texture-dump")).unwrap();
        assert_eq!(kept_dump(managed, None), Some(root.join("texture-dump")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_application_bundle_carries_both_tools_built_and_signed() {
        let script = include_str!("../../../scripts/bundle.sh");
        for tool in ["texture-studio", "pngpack"] {
            assert!(script.contains(&format!("target/release/{tool}")), "{tool} not copied");
            assert!(script.contains(tool), "{tool} not named");
        }
        assert!(script.contains("-p studio"));
        // The launcher seals the bundle when signed, so it goes after every other program.
        assert!(script.contains("for program in player texture-studio pngpack launcher; do"));
        assert!(script.contains("codesign --verify --strict"));
    }
}
