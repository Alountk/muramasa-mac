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
                if let Some(relative) = addcont {
                    let _ = gamedir::remember_addcont(&settings, &inside.join(relative));
                }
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
                eprintln!("-- Spanish installed. {}", provision::translation::CREDIT);
                (game, None)
            }),
        },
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
