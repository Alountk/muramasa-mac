//! The Spanish translation: the Muramasa Team's patch, applied to the user's own copy of the game's update file.
//!
//! Nothing of the translation is part of this program. The user names the folder of the patch they downloaded from
//! the team's page ([`PAGE`]); its zip holds an xdelta of `NinPriPatch.cpk`, which is applied to the update in the
//! game folder and written under `lang/es` beside the settings, where the player reads it in place of the game's file.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Where the patch is downloaded from.
pub const PAGE: &str = "https://tradusquare.es/proyectos/muramasa-rebirth/";

/// The team's credit, as its page gives it.
pub const CREDIT: &str = "Muramasa Team. Romhacking: Darkshadow3582, FluffyRacoon. Translation: FluffyRacoon, Darkshadow3582. \
Proofreading: Darkshadow3582. Graphics: Darkshadow3582, FluffyRacoon.";

/// The credit in one short line.
pub const CREDIT_SHORT: &str = "Spanish: Muramasa Team, FluffyRacoon, Darkshadow3582";

/// The zip inside the patch folder, and the entry in it that holds the delta.
const ARCHIVE: &str = "parcheador/Mara.Patcher_Data/StreamingAssets/update-vita.zip";
const ENTRY: &str = "GAME/NinPriPatch.cpk.xdelta";

/// The folder the translation is installed in, beside the settings file.
pub fn folder(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("lang").join("es")
}

/// Applies the patch, which is the 7z the team's page gives or the folder it unpacks to, to the game's `source` file and puts the result in `destination`. The file
/// is written beside its final place and renamed, so an interrupted install leaves the translation that was there.
pub fn install(patch: &Path, source: &Path, destination: &Path) -> Result<(), String> {
    let (name, bytes) = patch_zip(patch)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("{} is not a patch: {e}", name.display()))?;
    let mut delta = Vec::new();
    zip.by_name(ENTRY)
        .map_err(|_| format!("{} holds no {ENTRY}", name.display()))?
        .read_to_end(&mut delta)
        .map_err(|e| format!("cannot read the patch: {e}"))?;
    let original =
        std::fs::read(source).map_err(|e| format!("cannot read {}: {e}", source.display()))?;
    // The delta carries the checksum of what it makes: a file it was not made for does not pass.
    let translated = oxidelta::compress::decoder::decode_all(&original, &delta).map_err(|_| {
        format!(
            "{} is not the file this patch is for (the game's 1.06 update)",
            source.display()
        )
    })?;
    if translated.is_empty() {
        return Err("the patch makes an empty file".to_string());
    }
    std::fs::create_dir_all(destination)
        .map_err(|e| format!("cannot make {}: {e}", destination.display()))?;
    let target = destination.join("NinPriPatch.cpk");
    if target.is_dir() {
        return Err(format!(
            "there is a folder where the file goes: {}",
            target.display()
        ));
    }
    // Its own name, made new: another player installing at the same time never writes the same file.
    let (work, mut file) = staging(destination)?;
    let written = file.write_all(&translated).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&work);
        return Err(format!("cannot write {}: {e}", work.display()));
    }
    std::fs::rename(&work, &target).map_err(|e| {
        let _ = std::fs::remove_file(&work);
        format!("cannot put the translation in place: {e}")
    })
}

/// The patcher's own zip, as bytes, with the name to give when something is wrong with it: from the 7z that was
/// downloaded (wherever in it the patcher's folders are) or from the folder that 7z unpacks to.
fn patch_zip(patch: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    if patch.is_dir() {
        let archive = patch.join(ARCHIVE);
        let bytes = std::fs::read(&archive)
            .map_err(|e| format!("cannot open {}: {e}", archive.display()))?;
        return Ok((archive, bytes));
    }
    let mut reader = sevenz_rust2::ArchiveReader::open(patch, sevenz_rust2::Password::empty())
        .map_err(|e| format!("{} is not a 7z patch: {e}", patch.display()))?;
    let wanted = ARCHIVE.rsplit('/').next().unwrap_or(ARCHIVE).to_lowercase();
    let inside = reader
        .archive()
        .files
        .iter()
        .map(|f| f.name().to_string())
        .find(|n| {
            let n = n.replace('\\', "/").to_lowercase();
            n.ends_with("/streamingassets/update-vita.zip") && n.rsplit('/').next() == Some(&wanted)
        })
        .ok_or_else(|| format!("{} holds no {wanted}", patch.display()))?;
    let bytes = reader
        .read_file(&inside)
        .map_err(|e| format!("cannot read {inside} in {}: {e}", patch.display()))?;
    Ok((patch.to_path_buf(), bytes))
}

/// A file made new in `destination` under a name nobody else has.
fn staging(destination: &Path) -> Result<(PathBuf, std::fs::File), String> {
    for n in 0..100u32 {
        let work = destination.join(format!(".NinPriPatch.cpk.{}.{n}.new", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&work)
        {
            Ok(file) => return Ok((work, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("cannot write {}: {e}", work.display())),
        }
    }
    Err(format!(
        "cannot make a work file in {}",
        destination.display()
    ))
}

/// A patch folder made from `from` to `to`, for the tests of this crate and of those that use it.
#[doc(hidden)]
pub fn make_patch(dir: &Path, from: &[u8], to: &[u8]) -> PathBuf {
    use std::io::Write;
    let folder = dir.join("patch");
    let archive = folder.join(ARCHIVE);
    std::fs::create_dir_all(archive.parent().unwrap()).unwrap();
    let mut delta = Vec::new();
    oxidelta::compress::encoder::encode_all(&mut delta, from, to, Default::default()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file(ENTRY, stored).unwrap();
    zip.write_all(&delta).unwrap();
    zip.finish().unwrap();
    folder
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("translation-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_patch_is_applied_to_the_users_file() {
        let dir = scratch("applied");
        let source = dir.join("NinPriPatch.cpk");
        std::fs::write(&source, b"the original game file, as it comes").unwrap();
        let folder = make_patch(
            &dir,
            b"the original game file, as it comes",
            b"el archivo del juego, ya traducido",
        );
        let out = dir.join("settings/lang/es");
        install(&folder, &source, &out).unwrap();
        assert_eq!(
            std::fs::read(out.join("NinPriPatch.cpk")).unwrap(),
            b"el archivo del juego, ya traducido"
        );
        assert_eq!(
            std::fs::read(&source).unwrap(),
            b"the original game file, as it comes",
            "the game is untouched"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&out).unwrap().collect();
        assert_eq!(leftovers.len(), 1, "no work file is left");
    }

    /// The patch as the team's download is: a 7z holding the patcher's folders.
    fn seven_zipped(dir: &Path, folder: &Path, name: &str) -> PathBuf {
        let archive = dir.join(name);
        sevenz_rust2::compress_to_path(folder, &archive).unwrap();
        archive
    }

    #[test]
    fn the_patch_is_applied_straight_from_its_7z() {
        let dir = scratch("sevenz");
        let source = dir.join("NinPriPatch.cpk");
        std::fs::write(&source, b"the original game file, as it comes").unwrap();
        let folder = make_patch(&dir, b"the original game file, as it comes", b"traducido");
        let archive = seven_zipped(&dir, &folder, "Muramasa-Patch.7z");
        let out = dir.join("settings/lang/es");
        install(&archive, &source, &out).unwrap();
        assert_eq!(
            std::fs::read(out.join("NinPriPatch.cpk")).unwrap(),
            b"traducido"
        );
        assert!(archive.is_file(), "the download is left where it was");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_7z_with_the_patcher_inside_one_more_folder_is_found() {
        let dir = scratch("sevenz-nested");
        let source = dir.join("NinPriPatch.cpk");
        std::fs::write(&source, b"the original game file, as it comes").unwrap();
        let folder = make_patch(&dir, b"the original game file, as it comes", b"traducido");
        let wrapped = dir.join("wrapped/Muramasa Rebirth Patch");
        std::fs::create_dir_all(wrapped.parent().unwrap()).unwrap();
        std::fs::rename(&folder, &wrapped).unwrap();
        let archive = seven_zipped(&dir, &dir.join("wrapped"), "wrapped.7z");
        let out = dir.join("settings/lang/es");
        install(&archive, &source, &out).unwrap();
        assert_eq!(
            std::fs::read(out.join("NinPriPatch.cpk")).unwrap(),
            b"traducido"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_7z_without_the_patch_and_a_file_that_is_no_7z_are_named() {
        let dir = scratch("sevenz-wrong");
        let source = dir.join("NinPriPatch.cpk");
        std::fs::write(&source, b"x").unwrap();
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("readme.txt"), b"nothing here").unwrap();
        let archive = seven_zipped(&dir, &other, "other.7z");
        let out = dir.join("settings/lang/es");
        let said = install(&archive, &source, &out).unwrap_err();
        assert!(said.contains("update-vita.zip"), "{said}");
        let plain = dir.join("plain.7z");
        std::fs::write(&plain, b"not a 7z at all").unwrap();
        let said = install(&plain, &source, &out).unwrap_err();
        assert!(said.contains("plain.7z"), "{said}");
        assert!(!out.exists(), "nothing was written");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_the_patch_was_not_made_for_is_refused_and_the_old_translation_stays() {
        let dir = scratch("wrong");
        // Big enough that the delta copies from the original instead of carrying every byte itself.
        let made_for: Vec<u8> = (0..20_000u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 24) as u8)
            .collect();
        let mut translated = made_for.clone();
        translated[100..110].copy_from_slice(b"traducido!");
        let folder = make_patch(&dir, &made_for, &translated);
        let other: Vec<u8> = made_for.iter().map(|b| b.wrapping_add(1)).collect();
        let source = dir.join("other.cpk");
        std::fs::write(&source, other).unwrap();
        let out = dir.join("lang/es");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("NinPriPatch.cpk"), b"older translation").unwrap();
        let why = install(&folder, &source, &out).unwrap_err();
        assert!(why.contains("not the file this patch is for"), "{why}");
        assert_eq!(
            std::fs::read(out.join("NinPriPatch.cpk")).unwrap(),
            b"older translation"
        );
    }

    #[test]
    fn a_patch_that_makes_an_empty_file_is_refused() {
        let dir = scratch("empty");
        let source = dir.join("a.cpk");
        std::fs::write(&source, b"abc").unwrap();
        let folder = make_patch(&dir, b"abc", b"");
        let out = dir.join("out");
        let why = install(&folder, &source, &out).unwrap_err();
        assert!(why.contains("empty"), "{why}");
        assert!(!out.join("NinPriPatch.cpk").exists());
    }

    #[test]
    fn two_installs_do_not_share_a_work_file() {
        let dir = scratch("staging");
        let (first, _a) = staging(&dir).unwrap();
        let (second, _b) = staging(&dir).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn a_folder_that_is_not_the_patch_is_named() {
        let dir = scratch("nopatch");
        let source = dir.join("a.cpk");
        std::fs::write(&source, b"x").unwrap();
        let why = install(&dir, &source, &dir.join("out")).unwrap_err();
        assert!(why.contains("update-vita.zip"), "{why}");
        assert!(
            !dir.join("out").exists(),
            "nothing is made for a patch that is not there"
        );
    }

    #[test]
    fn a_folder_where_the_file_goes_is_refused() {
        let dir = scratch("folder");
        let source = dir.join("a.cpk");
        std::fs::write(&source, b"abc").unwrap();
        let folder = make_patch(&dir, b"abc", b"xyz");
        let out = dir.join("out");
        std::fs::create_dir_all(out.join("NinPriPatch.cpk")).unwrap();
        let why = install(&folder, &source, &out).unwrap_err();
        assert!(why.contains("a folder where the file goes"), "{why}");
    }

    #[test]
    fn the_translation_lives_beside_the_settings() {
        assert_eq!(
            folder(Path::new("/s/settings.txt")),
            Path::new("/s/lang/es")
        );
    }
}
