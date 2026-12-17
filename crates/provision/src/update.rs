//! Updating the application: the newest release of this repository is looked up, downloaded, checked and put in place
//! of the running `Muramasa Mac.app`. Only the application changes. The game moved inside it goes along; the saves,
//! the settings and the texture packs live outside it and are never touched.
//!
//! The network is `curl` (every Mac has it), so the program carries no TLS of its own. A download is trusted only after
//! its size and SHA-256 match what the release's API says, and the new programs' signatures verify.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the releases are listed (the newest one that is not a draft or a pre-release) and shown to a person.
pub const API: &str = "https://api.github.com/repos/Alountk/muramasa-mac/releases/latest";
pub const PAGE: &str = "https://github.com/Alountk/muramasa-mac/releases/latest";
/// The folder inside a bundle where the game is moved, which a new bundle takes over.
const GAME: &str = "Contents/Resources/game";
/// The most a release's file can weigh, whatever it says: the application is a few megabytes.
const MOST_BYTES: u64 = 512 << 20;

/// A release that can be installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hexadecimal.
    pub sha256: String,
    pub page: String,
}

/// `major.minor.patch` out of `0.1.0` or `v0.1.0`; nothing else is a version.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut number = || -> Option<u64> {
        let part = parts.next()?;
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    let version = (number()?, number()?, number()?);
    parts.next().is_none().then_some(version)
}

/// Whether `candidate` is a newer version than `current`. A version that is none counts as not newer.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_version(current), parse_version(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

/// What a release says about itself, as GitHub's API gives it: the asset `Muramasa-Mac-<version>-macos-arm64.zip` with
/// the size and digest the install checks. A release with no digest on its file is refused, for there would be nothing
/// to check the download against.
pub fn parse_release(json: &str) -> Result<Release, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("The release list is not readable: {e}"))?;
    let tag = value["tag_name"].as_str().unwrap_or_default();
    if parse_version(tag).is_none() {
        return Err(format!("The release \"{tag}\" has no version number"));
    }
    let version = tag.strip_prefix('v').unwrap_or(tag).to_string();
    let wanted = format!("Muramasa-Mac-{version}-macos-arm64.zip");
    let asset = value["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"].as_str() == Some(&wanted)))
        .ok_or_else(|| format!("The release {version} has no {wanted}"))?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_ascii_lowercase)
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("The release {version} gives no checksum for its file"))?;
    let size = asset["size"]
        .as_u64()
        .filter(|s| (1..=MOST_BYTES).contains(s))
        .ok_or_else(|| format!("The release {version} gives no usable size for its file"))?;
    let url = asset["browser_download_url"]
        .as_str()
        .filter(|u| u.starts_with("https://github.com/"))
        .ok_or_else(|| format!("The release {version} has no download address on GitHub"))?
        .to_string();
    Ok(Release {
        version,
        url,
        size,
        sha256,
        page: PAGE.to_string(),
    })
}

/// The newest release, asked of GitHub.
pub fn latest() -> Result<Release, String> {
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "20", "--max-filesize", "1048576"])
        .args(["--header", "Accept: application/vnd.github+json"])
        .arg(API)
        .output()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Could not reach GitHub: {}", why.trim()));
    }
    parse_release(&String::from_utf8_lossy(&out.stdout))
}

/// The SHA-256 of a file, in lower-case hexadecimal.
pub fn sha256_of(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut block = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut block).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&block[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Says whether the downloaded file is the one the release described.
fn check_download(file: &Path, release: &Release) -> Result<(), String> {
    let size = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if size != release.size {
        return Err(format!(
            "The download is {size} bytes, not the {} the release says",
            release.size
        ));
    }
    if sha256_of(file)? != release.sha256 {
        return Err("The download does not match the release's checksum".to_string());
    }
    Ok(())
}

/// Downloads the release's file to `to` and checks it.
fn download(release: &Release, to: &Path) -> Result<(), String> {
    let status = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", "900", "--max-filesize"])
        .arg(release.size.to_string())
        .arg("--output")
        .arg(to)
        .arg(&release.url)
        .output()
        .map_err(|e| format!("Could not run curl: {e}"))?;
    if !status.status.success() {
        let why = String::from_utf8_lossy(&status.stderr);
        return Err(format!("The download failed: {}", why.trim()));
    }
    check_download(to, release)
}

/// The `.app` a launcher at `exe` runs from (`X.app/Contents/MacOS/launcher`), when it does.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app" && exe.parent()?.file_name()? == "MacOS").then(|| app.to_path_buf())
}

/// Whether the programs in `app` carry a valid signature.
fn signed(program: &Path) -> Result<(), String> {
    let out = Command::new("codesign")
        .args(["--verify", "--strict"])
        .arg(program)
        .output()
        .map_err(|e| format!("Could not run codesign: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "The new {} is not signed: {}",
            program
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("program"),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Downloads `release` and puts it in place of the application at `app`. Nothing changes unless every step worked.
pub fn install(app: &Path, release: &Release) -> Result<(), String> {
    install_with(app, |zip| download(release, zip), signed)
}

/// Whether something is at `path`, a link included: a link to the game is the game, and it is not followed (it may
/// point somewhere that only resolves from where the application is).
fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Moves the game of `from` into `to`, creating the folders it goes in.
fn bring_game(from: &Path, to: &Path) -> std::io::Result<()> {
    let into = to.join(GAME);
    into.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::rename(from.join(GAME), into)
}

/// What an update interrupted before it ended left in `stage`: the application that was set aside. It is put back where
/// it was when nothing is there, and its game goes into the application that is there when that has none. What cannot
/// be saved stays where it is, and this says so. Only the folder that holds nothing of the player's is cleared.
fn recover(app: &Path, stage: &Path) -> Result<(), String> {
    let old = stage.join("old.app");
    if is_there(&old) {
        if !is_there(app) {
            std::fs::rename(&old, app)
                .map_err(|e| format!("An earlier update was interrupted and the application could not be put back from {}: {e}", old.display()))?;
        } else if is_there(&old.join(GAME)) && !is_there(&app.join(GAME)) {
            bring_game(&old, app)
                .map_err(|e| format!("An earlier update was interrupted and your game could not be brought back from {}: {e}", old.display()))?;
        }
        if is_there(&old.join(GAME)) {
            return Err(format!(
                "An earlier update left your game in {}: move it back into the application before updating",
                old.display()
            ));
        }
    }
    let _ = std::fs::remove_dir_all(stage);
    Ok(())
}

/// `install`, taking how the zip is got and how a program is verified.
fn install_with(
    app: &Path,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
    verify: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let parent = app
        .parent()
        .ok_or_else(|| "The application has no folder to update in".to_string())?;
    let cannot = |e: std::io::Error| {
        format!(
            "The application cannot be updated where it is ({}): {e}",
            parent.display()
        )
    };
    // One update at a time, whichever launcher it is: the lock goes with the process if it dies.
    let lock = std::fs::File::create(parent.join(".Muramasa Mac.update.lock")).map_err(cannot)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err("Another update is running".to_string());
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(cannot(e)),
    }
    // Beside the application, so that what is moved is moved on the same volume, in one step.
    let stage = parent.join(".Muramasa Mac.update");
    recover(app, &stage)?;
    std::fs::create_dir(&stage).map_err(cannot)?;
    let done = (|| {
        let zip = stage.join("release.zip");
        fetch(&zip)?;
        swap(app, &zip, &stage, &verify)
    })();
    let old = stage.join("old.app");
    // The application set aside goes only with a finished update; one that could not be put back is kept, and told.
    let done = match done {
        Err(why) if is_there(&old) => Err(format!(
            "{why}. The application you had is kept in {}",
            old.display()
        )),
        done => {
            let _ = std::fs::remove_dir_all(&stage);
            done
        }
    };
    let _ = lock.unlock();
    done
}

/// The one application the zip holds, whatever it is called: that is the name the release was made with, and the
/// application it replaces keeps the name it has.
fn published_in(unpacked: &Path) -> Result<PathBuf, String> {
    let mut found = std::fs::read_dir(unpacked)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "app") && p.is_dir());
    match (found.next(), found.next()) {
        (Some(app), None) => Ok(app),
        _ => Err("The download does not hold exactly one application".to_string()),
    }
}

/// Unpacks `zip` in `stage`, verifies the programs in it and swaps it for `app`, bringing the game along.
fn swap(
    app: &Path,
    zip: &Path,
    stage: &Path,
    verify: &impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let unpacked = stage.join("unpacked");
    std::fs::create_dir(&unpacked).map_err(|e| e.to_string())?;
    let out = Command::new("ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(&unpacked)
        .output()
        .map_err(|e| format!("Could not run ditto: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "The download could not be unpacked: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let new = published_in(&unpacked)?;
    for program in ["launcher", "player"] {
        let path = new.join("Contents/MacOS").join(program);
        if !path.is_file() {
            return Err(format!("The download holds no {program}"));
        }
        verify(&path)?;
    }
    let old = stage.join("old.app");
    std::fs::rename(app, &old).map_err(|e| format!("Could not set the application aside: {e}"))?;
    let put_back = |why: String| {
        // The new one goes out of the way and the old one is where it was.
        let _ = std::fs::rename(app, stage.join("failed.app"));
        let _ = std::fs::rename(&old, app);
        Err(why)
    };
    if let Err(e) = std::fs::rename(&new, app) {
        return put_back(format!("Could not put the new application in place: {e}"));
    }
    if is_there(&old.join(GAME)) {
        if let Err(e) = bring_game(&old, app) {
            return put_back(format!(
                "Could not bring the game into the new application: {e}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("muramasa-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A bundle with the two programs, each holding `tag`, and a game inside when asked.
    fn bundle(at: &Path, tag: &str, game: bool) {
        std::fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        for program in ["launcher", "player"] {
            std::fs::write(at.join("Contents/MacOS").join(program), tag).unwrap();
        }
        if game {
            std::fs::create_dir_all(at.join(GAME)).unwrap();
            std::fs::write(at.join(GAME).join("eboot.bin"), "the game").unwrap();
        }
    }

    /// The zip a release carries: the bundle with its name at the top, as `ditto` makes it.
    fn zip_of(app: &Path, out: &Path) {
        let ok = Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(out)
            .status()
            .unwrap()
            .success();
        assert!(ok);
    }

    fn tag_of(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/MacOS/launcher")).unwrap()
    }

    #[test]
    fn versions_are_numbers_compared_by_number_and_nothing_else_is_a_version() {
        assert_eq!(parse_version("v0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_version("12.3.45"), Some((12, 3, 45)));
        for bad in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "v1.2.3-rc1",
            "a.b.c",
            "1..3",
            "-1.2.3",
        ] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
        assert!(is_newer("0.0.1", "v0.1.0"));
        assert!(is_newer("0.9.9", "0.10.0"), "by number, not by text");
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(!is_newer("0.1.0", "nightly"));
        assert!(!is_newer("dev", "0.1.0"));
    }

    fn release_json(digest: &str, url: &str, name: &str) -> String {
        format!(
            r#"{{"tag_name":"v0.2.0","assets":[
                {{"name":"notes.txt","size":3,"digest":"sha256:{d}","browser_download_url":"{url}"}},
                {{"name":"{name}","size":1234,"digest":{digest},"browser_download_url":"{url}"}}]}}"#,
            d = "0".repeat(64)
        )
    }

    #[test]
    fn a_release_is_read_from_its_asset_with_its_size_and_checksum() {
        let digest = format!("\"sha256:{}\"", "AB".repeat(32));
        let json = release_json(
            &digest,
            "https://github.com/Alountk/muramasa-mac/releases/download/v0.2.0/x.zip",
            "Muramasa-Mac-0.2.0-macos-arm64.zip",
        );
        let release = parse_release(&json).unwrap();
        assert_eq!(release.version, "0.2.0");
        assert_eq!(release.size, 1234);
        assert_eq!(release.sha256, "ab".repeat(32), "lower case");
        assert!(release.url.ends_with("/x.zip"));
        assert_eq!(release.page, PAGE);
    }

    #[test]
    fn a_release_that_cannot_be_checked_is_refused() {
        let url = "https://github.com/Alountk/muramasa-mac/releases/download/v0.2.0/x.zip";
        let name = "Muramasa-Mac-0.2.0-macos-arm64.zip";
        let good = format!("\"sha256:{}\"", "ab".repeat(32));
        assert!(parse_release(&release_json(&good, url, name)).is_ok());
        for (digest, url, name, says) in [
            ("null", url, name, "no checksum"),
            ("\"sha256:abc\"", url, name, "no checksum"),
            ("\"md5:abc\"", url, name, "no checksum"),
            (
                good.as_str(),
                url,
                "Other-0.2.0.zip",
                "has no Muramasa-Mac-0.2.0",
            ),
            (
                good.as_str(),
                "http://github.com/x.zip",
                name,
                "no download address",
            ),
            (
                good.as_str(),
                "https://example.com/x.zip",
                name,
                "no download address",
            ),
        ] {
            let why = parse_release(&release_json(digest, url, name)).unwrap_err();
            assert!(why.contains(says), "{why}");
        }
        assert!(parse_release("not json").is_err());
        assert!(parse_release(r#"{"tag_name":"nightly","assets":[]}"#).is_err());
    }

    #[test]
    fn a_download_is_taken_only_when_its_size_and_checksum_match() {
        let dir = scratch("check");
        let file = dir.join("f.zip");
        std::fs::write(&file, "abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(sha256_of(&file).unwrap(), abc);
        let release = |size, sha: &str| Release {
            version: "0.2.0".into(),
            url: String::new(),
            size,
            sha256: sha.into(),
            page: String::new(),
        };
        assert!(check_download(&file, &release(3, abc)).is_ok());
        assert!(check_download(&file, &release(4, abc))
            .unwrap_err()
            .contains("not the 4"));
        assert!(check_download(&file, &release(3, &"0".repeat(64)))
            .unwrap_err()
            .contains("checksum"));
    }

    #[test]
    fn the_bundle_is_found_from_the_launcher_inside_it_and_only_then() {
        assert_eq!(
            bundle_of(Path::new("/Apps/Muramasa Mac.app/Contents/MacOS/launcher")),
            Some(PathBuf::from("/Apps/Muramasa Mac.app"))
        );
        assert_eq!(bundle_of(Path::new("/code/target/release/launcher")), None);
        assert_eq!(
            bundle_of(Path::new("/Apps/X.app/Contents/Other/launcher")),
            None
        );
    }

    #[test]
    fn an_update_replaces_the_application_and_the_game_goes_along() {
        let dir = scratch("swap");
        let app = dir.join("Muramasa Mac.app");
        bundle(&app, "old", true);
        let fresh = scratch("swap-new").join("Muramasa Mac.app");
        bundle(&fresh, "new", false);
        let zip = dir.join("release.zip.src");
        zip_of(&fresh, &zip);
        let seen = std::cell::RefCell::new(Vec::new());
        let done = install_with(
            &app,
            |to| {
                std::fs::copy(&zip, to)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            |p| {
                seen.borrow_mut().push(p.file_name().unwrap().to_owned());
                Ok(())
            },
        );
        assert_eq!(done, Ok(()));
        assert_eq!(tag_of(&app), "new");
        assert_eq!(
            std::fs::read_to_string(app.join(GAME).join("eboot.bin")).unwrap(),
            "the game"
        );
        assert_eq!(seen.borrow().len(), 2, "both programs were verified");
        assert!(
            !dir.join(".Muramasa Mac.update").exists(),
            "nothing is left behind"
        );
    }

    #[test]
    fn an_update_that_fails_leaves_the_application_and_its_game_as_they_were() {
        let dir = scratch("fail");
        let app = dir.join("Muramasa Mac.app");
        bundle(&app, "old", true);
        let fresh = scratch("fail-new").join("Muramasa Mac.app");
        bundle(&fresh, "new", false);
        let zip = dir.join("release.zip.src");
        zip_of(&fresh, &zip);
        let copy = |to: &Path| {
            std::fs::copy(&zip, to)
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
        // A program whose signature does not verify.
        let bad = install_with(&app, copy, |_| Err("not signed".to_string()));
        assert_eq!(bad, Err("not signed".to_string()));
        // A download that fails.
        let none = install_with(&app, |_| Err("offline".to_string()), |_| Ok(()));
        assert_eq!(none, Err("offline".to_string()));
        // A download that is no zip.
        let junk = install_with(
            &app,
            |to| std::fs::write(to, "nope").map_err(|e| e.to_string()),
            |_| Ok(()),
        );
        assert!(junk.unwrap_err().contains("could not be unpacked"));
        // A zip with no player.
        let half = scratch("fail-half").join("Muramasa Mac.app");
        bundle(&half, "half", false);
        std::fs::remove_file(half.join("Contents/MacOS/player")).unwrap();
        let half_zip = dir.join("half.zip.src");
        zip_of(&half, &half_zip);
        let short = install_with(
            &app,
            |to| {
                std::fs::copy(&half_zip, to)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            },
            |_| Ok(()),
        );
        assert_eq!(short, Err("The download holds no player".to_string()));
        assert_eq!(tag_of(&app), "old");
        assert!(app.join(GAME).join("eboot.bin").is_file());
        assert!(!dir.join(".Muramasa Mac.update").exists());
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_told_and_nothing_is_touched() {
        let dir = scratch("readonly");
        let app = dir.join("Muramasa Mac.app");
        bundle(&app, "old", false);
        // The folder the update would work in is a file, so it cannot be made.
        std::fs::write(dir.join(".Muramasa Mac.update"), "in the way").unwrap();
        // It is cleared as a stale leftover only when it is a folder; here it stays and the update says why.
        let told = install_with(&app, |_| Ok(()), |_| Ok(()));
        assert!(told.unwrap_err().contains("cannot be updated where it is"));
        assert_eq!(tag_of(&app), "old");
    }

    /// The zip of a fresh application called `name`, in a folder of its own.
    fn release_zip(key: &str, name: &str, tag: &str) -> PathBuf {
        let from = scratch(&format!("zip-{key}")).join(name);
        bundle(&from, tag, false);
        let zip = from.parent().unwrap().join("release.zip.src");
        zip_of(&from, &zip);
        zip
    }

    fn copy_of(zip: &Path) -> impl FnOnce(&Path) -> Result<(), String> + '_ {
        move |to| {
            std::fs::copy(zip, to)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }

    #[test]
    fn an_update_interrupted_after_the_old_application_was_set_aside_loses_neither_it_nor_its_game()
    {
        let dir = scratch("interrupted");
        let stage = dir.join(".Muramasa Mac.update");
        let app = dir.join("Muramasa Mac.app");
        // The new application was put in place but the game was not brought: it is only in the old one.
        bundle(&app, "new", false);
        bundle(&stage.join("old.app"), "old", true);
        let zip = release_zip("interrupted", "Muramasa Mac.app", "newer");
        assert_eq!(install_with(&app, copy_of(&zip), |_| Ok(())), Ok(()));
        assert_eq!(tag_of(&app), "newer");
        // The earlier game came into the application that was there, and from it into this update's.
        assert_eq!(
            std::fs::read_to_string(app.join(GAME).join("eboot.bin")).unwrap(),
            "the game"
        );
        assert!(!stage.exists());
        // Nothing is where the application was: the one set aside is put back.
        let lost = scratch("interrupted-lost");
        let stage = lost.join(".Muramasa Mac.update");
        bundle(&stage.join("old.app"), "old", true);
        let app = lost.join("Muramasa Mac.app");
        assert_eq!(
            install_with(&app, |_| Err("offline".to_string()), |_| Ok(())),
            Err("offline".to_string())
        );
        assert_eq!(tag_of(&app), "old");
        assert!(app.join(GAME).join("eboot.bin").is_file());
    }

    #[test]
    fn a_game_that_cannot_be_recovered_is_kept_and_the_update_does_not_start() {
        let dir = scratch("unrecoverable");
        let stage = dir.join(".Muramasa Mac.update");
        let app = dir.join("Muramasa Mac.app");
        // Both have a game: which is the player's is not for the updater to say.
        bundle(&app, "now", true);
        bundle(&stage.join("old.app"), "old", true);
        let zip = release_zip("unrecoverable", "Muramasa Mac.app", "newer");
        let told = install_with(&app, copy_of(&zip), |_| Ok(())).unwrap_err();
        assert!(told.contains("left your game"), "{told}");
        assert!(stage.join("old.app").join(GAME).join("eboot.bin").is_file());
        assert_eq!(tag_of(&app), "now");
    }

    #[test]
    fn two_updates_at_once_are_not_allowed_whichever_launcher_runs_them() {
        let dir = scratch("lock");
        let app = dir.join("Muramasa Mac.app");
        bundle(&app, "old", true);
        let other = std::fs::File::create(dir.join(".Muramasa Mac.update.lock")).unwrap();
        other.lock().unwrap();
        let zip = release_zip("lock", "Muramasa Mac.app", "newer");
        let told = install_with(&app, copy_of(&zip), |_| Ok(()));
        assert_eq!(told, Err("Another update is running".to_string()));
        assert_eq!(tag_of(&app), "old");
        other.unlock().unwrap();
        assert_eq!(install_with(&app, copy_of(&zip), |_| Ok(())), Ok(()));
    }

    #[test]
    fn an_application_the_player_renamed_still_updates_and_keeps_its_name() {
        let dir = scratch("renamed");
        let app = dir.join("Muramasa.app");
        bundle(&app, "old", true);
        let zip = release_zip("renamed", "Muramasa Mac.app", "newer");
        assert_eq!(install_with(&app, copy_of(&zip), |_| Ok(())), Ok(()));
        assert_eq!(tag_of(&app), "newer");
        assert!(!dir.join("Muramasa Mac.app").exists());
        assert!(app.join(GAME).join("eboot.bin").is_file());
    }

    #[test]
    fn a_game_that_is_a_link_with_a_relative_target_is_moved_as_a_link() {
        let dir = scratch("link");
        let app = dir.join("Muramasa Mac.app");
        bundle(&app, "old", false);
        // The game lives beside the application and is reached by a link that only resolves from where it is.
        std::fs::create_dir_all(dir.join("externalgame")).unwrap();
        std::fs::write(dir.join("externalgame/eboot.bin"), "outside").unwrap();
        std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
        std::os::unix::fs::symlink("../../../externalgame", app.join(GAME)).unwrap();
        let zip = release_zip("link", "Muramasa Mac.app", "newer");
        assert_eq!(install_with(&app, copy_of(&zip), |_| Ok(())), Ok(()));
        assert!(std::fs::symlink_metadata(app.join(GAME))
            .unwrap()
            .is_symlink());
        assert_eq!(
            std::fs::read_to_string(app.join(GAME).join("eboot.bin")).unwrap(),
            "outside"
        );
        assert!(
            dir.join("externalgame/eboot.bin").is_file(),
            "the game itself is untouched"
        );
    }
}
