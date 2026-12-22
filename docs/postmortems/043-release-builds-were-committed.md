# 043: the 0.1.3 zip and dmg were committed

**Found by:** `git status` after building 0.1.4: the old builds in `dist/` showed as deleted, so they were tracked.

**What happened:** #201 added `dist/Muramasa-Mac-0.1.3-macos-arm64.zip` and `.dmg` (13 MB) to the repository. They hold
the launcher only, no game data, but release builds belong to the release, not to the history.

**Cause:** `dist/` was not in `.gitignore` and the commit added everything in the folder.

**Fix:** `dist/` is ignored and no longer tracked. The two files stay in the history of main (rewriting it was not asked).

**Test:** `release_builds_are_never_tracked` in the player reads `.gitignore` and checks `/dist/` is in it.
