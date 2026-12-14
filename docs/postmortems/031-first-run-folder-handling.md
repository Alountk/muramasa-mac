# 031: the folder chosen on the first run was handled loosely

## Symptom

Found in review of the first-run screen, before it was released:

- the folders of a chosen game were put in the environment, so a restart that chose another game kept the first one's;
- a game folder with a colon in its name lost its `app0` mount (the list of folders is split at colons);
- a folder name ending in a newline was read back as another folder;
- two processes keeping their folder at once shared one staging file;
- a missing font, or a settings folder that could not be written, left the screen saying "ready" with no way on;
- six lines of findings were covered by the action bar;
- a decrypted game that still had the console's `app/<id>/sce_pfs` beside it was reported as encrypted.

## Cause

The first version took the shortest path for each: environment variables as the way to hand folders to the emulator,
`join_paths` to fit a list into one, `trim_end_matches` for the line, a fixed staging name, errors printed and
forgotten, a layout drawn for three lines, and the console check placed before the check for a game that runs.

## Fix

Folders travel as a value (`Mounts`, `Launch`) and the environment only overrides them; the record is cut with
`strip_suffix`; each writer stages in `game.txt.<pid>.new`, created exclusively and removed on failure; an offer is
kept without a font and a failure is stored and drawn on the screen until the next offer; at most two missing files
are listed so five lines fit above the bar; a game that runs wins over the console's layout. Each has a test.

## Lesson

State that must outlive a restart or be read by another process needs a type or a file with a defined format, not
the environment and not a format that a valid path can break.
