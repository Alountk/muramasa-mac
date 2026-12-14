//! The Spanish translation: the Muramasa Team's patch, applied to the user's own copy of the game's update file.
//!
//! Nothing of the translation is part of this program. The user names the folder of the patch they downloaded from
//! the team's page ([`PAGE`]); its zip holds an xdelta of `NinPriPatch.cpk`, which is applied to the update in the
//! game folder and written under `lang/es` beside the settings, where the player reads it in place of the game's file.

use std::io::Read;
use std::path::{Path, PathBuf};

/// Where the patch is downloaded from.
pub const PAGE: &str = "https://tradusquare.es/proyectos/muramasa-rebirth/";

/// The team's credit, as its page gives it.
pub const CREDIT: &str = "Muramasa Team. Romhacking: Darkshadow3582, FluffyRacoon. Translation: FluffyRacoon, Darkshadow3582. \
Proofreading: Darkshadow3582. Graphics: Darkshadow3582, FluffyRacoon.";

/// The zip inside the patch folder, and the entry in it that holds the delta.
const ARCHIVE: &str = "parcheador/Mara.Patcher_Data/StreamingAssets/update-vita.zip";
const ENTRY: &str = "GAME/NinPriPatch.cpk.xdelta";

/// The folder the translation is installed in, beside the settings file.
pub fn folder(settings_file: &Path) -> PathBuf {
    settings_file.with_file_name("lang").join("es")
}

/// Applies the patch in `patch_folder` to the game's `source` file and puts the result in `destination`. The file
/// is written beside its final place and renamed, so an interrupted install leaves the translation that was there.
pub fn install(patch_folder: &Path, source: &Path, destination: &Path) -> Result<(), String> {
    let archive = patch_folder.join(ARCHIVE);
    let file = std::fs::File::open(&archive)
        .map_err(|e| format!("cannot open {}: {e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("{} is not a patch: {e}", archive.display()))?;
    let mut delta = Vec::new();
    zip.by_name(ENTRY)
        .map_err(|_| format!("{} holds no {ENTRY}", archive.display()))?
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
    std::fs::create_dir_all(destination)
        .map_err(|e| format!("cannot make {}: {e}", destination.display()))?;
    let target = destination.join("NinPriPatch.cpk");
    if target.is_dir() {
        return Err(format!(
            "there is a folder where the file goes: {}",
            target.display()
        ));
    }
    let work = destination.join(".NinPriPatch.cpk.new");
    std::fs::write(&work, &translated)
        .map_err(|e| format!("cannot write {}: {e}", work.display()))?;
    std::fs::rename(&work, &target).map_err(|e| {
        let _ = std::fs::remove_file(&work);
        format!("cannot put the translation in place: {e}")
    })
}

/// A patch folder whose zip holds a delta from `from` to `to`, for tests.
#[cfg(test)]
pub(crate) fn make_patch(dir: &Path, from: &[u8], to: &[u8]) -> PathBuf {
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
