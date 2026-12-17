//! Running a job on a thread of its own, since decrypting or moving the game takes minutes.
use crate::state::{Done, Job, Work};

/// Does the job and says what came of it.
pub fn run(job: Job) -> Done {
    match job {
        Job::Decrypt { tool, folder, out } => Done {
            work: Work::Decrypting,
            result: provision::decrypt::run(&tool, &folder, &out).map(|()| (out, None)),
        },
        Job::Move {
            folder,
            inside,
            addcont,
            settings,
        } => Done {
            work: Work::Moving,
            result: provision::moving::move_into(&folder, &inside).map(|note| {
                // The add-on folder chosen by hand was inside the game: it is where the game is now, and the choice
                // follows it before anything else can end the program.
                let note = carry_addcont(&settings, &inside, addcont, note);
                (inside, note)
            }),
        },
        Job::Translate {
            patch,
            source,
            destination,
            game,
        } => Done {
            work: Work::Translating,
            result: provision::translation::install(&patch, &source, &destination).map(|()| {
                // A diagnostic only: a failed write to stderr must not stop the worker before it reports.
                let _ = std::io::Write::write_fmt(
                    &mut std::io::stderr(),
                    format_args!("-- Spanish installed. {}\n", provision::translation::CREDIT),
                );
                (game, None)
            }),
        },
        Job::Install { app, release } => Done {
            work: Work::Updating,
            result: provision::update::install(&app, &release).map(|()| {
                (
                    std::path::PathBuf::new(),
                    Some(format!("Updated to {}. Opening it…", release.version)),
                )
            }),
        },
        Job::Textures {
            unpack,
            remove,
            adopt,
            says,
        } => Done {
            work: Work::Textures,
            result: textures(unpack, &remove, adopt)
                .map(|()| (std::path::PathBuf::new(), Some(says))),
        },
    }
}

/// Takes the folders away (each only while its pack file is there to unpack it again), then unpacks the pack into its
/// folder. A pack just added waits under another name until it has unpacked: then it takes its place among the packs,
/// and if it did not unpack, what was there before is untouched.
fn textures(
    unpack: Option<(std::path::PathBuf, std::path::PathBuf)>,
    remove: &[(std::path::PathBuf, std::path::PathBuf)],
    adopt: Option<(std::path::PathBuf, std::path::PathBuf)>,
) -> Result<(), String> {
    for (dir, pack) in remove {
        if !pack.is_file() {
            continue;
        }
        std::fs::remove_dir_all(dir)
            .map_err(|e| format!("Could not remove {}: {e}", dir.display()))?;
    }
    let unpacked = match unpack {
        Some((pack, folder)) => provision::texpack::unpack(&pack, &folder).map(|_| ()),
        None => Ok(()),
    };
    match (unpacked, adopt) {
        (Ok(()), Some((staged, pack))) => std::fs::rename(&staged, &pack)
            .map_err(|e| format!("Could not keep the pack {}: {e}", pack.display())),
        (Err(e), Some((staged, _))) => {
            let _ = std::fs::remove_file(&staged);
            Err(e)
        }
        (result, None) => result,
    }
}

/// Keeps the add-on folder chosen by hand pointing at its files after the game moved to `inside`. The move is done
/// whatever happens here, so a failure to keep the choice is told in the note, after any word the move had.
fn carry_addcont(
    settings: &std::path::Path,
    inside: &std::path::Path,
    relative: Option<std::path::PathBuf>,
    note: Option<String>,
) -> Option<String> {
    let Some(relative) = relative else {
        return note;
    };
    match gamedir::remember_addcont(settings, &inside.join(relative)) {
        Ok(()) => note,
        Err(e) => {
            // The window may close before anyone reads the note: the log beside the settings keeps it.
            crate::play::note(
                &settings.with_file_name("launcher.log"),
                &format!("-- the add-on folder chosen could not be kept after the move: {e}"),
            );
            let lost = format!(
                "The DLC folder you chose could not be kept ({e}): choose it again with DLC."
            );
            Some(note.map_or(lost.clone(), |note| format!("{note} {lost}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("muramasa-work-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_move_leaves_the_game_inside_and_says_where() {
        let (from, to) = (scratch("from"), scratch("to").join("game"));
        gamedir::make_game(&from);
        let done = run(Job::Move {
            folder: from.clone(),
            inside: to.clone(),
            addcont: None,
            settings: from.join("settings.txt"),
        });
        assert_eq!(done.work, Work::Moving);
        assert_eq!(done.result, Ok((to.clone(), None)));
        assert!(matches!(gamedir::inspect(&to), gamedir::Found::Ready(_)));
        assert!(!from.exists(), "the original is gone");
    }

    #[test]
    fn an_add_on_folder_chosen_inside_the_game_follows_it_into_the_app() {
        let (from, to) = (scratch("dlc-from"), scratch("dlc-to").join("game"));
        let settings = scratch("dlc-data").join("settings.txt");
        gamedir::make_game(&from);
        std::fs::create_dir_all(from.join("custom-dlc/OBOROMURAMASAPK1")).unwrap();
        gamedir::remember_addcont(&settings, &from.join("custom-dlc")).unwrap();
        let done = run(Job::Move {
            folder: from.clone(),
            inside: to.clone(),
            addcont: Some(PathBuf::from("custom-dlc")),
            settings: settings.clone(),
        });
        assert!(done.result.is_ok(), "{:?}", done.result);
        assert_eq!(
            gamedir::remembered_addcont(&settings),
            Some(to.join("custom-dlc")),
            "the choice points where the add-ons are now"
        );
    }

    #[test]
    fn an_add_on_choice_that_cannot_be_kept_is_told_after_the_moves_own_word() {
        let dir = scratch("dlc-lost");
        // Settings under a file, not a folder: nothing can be written there.
        let file = dir.join("file");
        std::fs::write(&file, b"x").unwrap();
        let settings = file.join("settings.txt");
        let told = carry_addcont(
            &settings,
            &dir,
            Some(PathBuf::from("custom-dlc")),
            Some("The original stays.".to_string()),
        )
        .unwrap();
        assert!(
            told.starts_with("The original stays. The DLC folder"),
            "{told}"
        );
        assert!(told.contains("choose it again with DLC"), "{told}");
        // Where the settings can be written but the choice cannot be kept, the log says so too.
        let data = scratch("dlc-log");
        std::fs::create_dir_all(data.join("addcont.txt")).unwrap();
        let told = carry_addcont(
            &data.join("settings.txt"),
            &dir,
            Some(PathBuf::from("custom-dlc")),
            None,
        );
        assert!(told.is_some());
        let log = std::fs::read_to_string(data.join("launcher.log")).unwrap();
        assert!(log.contains("could not be kept after the move"), "{log}");
        // Nothing chosen inside the game: nothing to keep, and the move's word is as it was.
        assert_eq!(
            carry_addcont(&settings, &dir, None, Some("x".to_string())),
            Some("x".to_string())
        );
    }

    #[test]
    fn a_failed_job_says_why_and_the_work_it_was() {
        let patch = scratch("nopatch");
        let done = run(Job::Translate {
            patch: patch.clone(),
            source: patch.join("none.cpk"),
            destination: patch.join("lang"),
            game: patch.clone(),
        });
        assert_eq!(done.work, Work::Translating);
        assert!(done.result.is_err());
    }

    #[test]
    fn a_decryption_with_a_missing_tool_fails() {
        let dir = scratch("tool");
        let done = run(Job::Decrypt {
            tool: dir.join("no-such-tool"),
            folder: dir.clone(),
            out: dir.join("out"),
        });
        assert_eq!(done.work, Work::Decrypting);
        assert!(done.result.is_err());
    }
}
