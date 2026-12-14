# 034: moving the game could hang, delete the original early, or delete what was not copied

## Symptom

Found in review of the move into the app, before it was released:

- a pipe inside the game folder made the copy wait for ever (opening a pipe with no writer blocks);
- the staging and backup folders had fixed names (`.game.new`, `.game.old`) and were emptied first, so offering a game
  that lived at one of those names deleted it before anything was checked, and a folder of the user's with that name
  was deleted too;
- a file added to the original while the copy ran was deleted with it, never having been copied;
- when the original could not be removed the app started the game anyway, with the problem only on stderr.

## Cause

The first version treated the copy as one step in a quiet place: it assumed only plain files, that the names it chose
were free, that the original did not change meanwhile, and that a leftover could wait for the log.

## Fix

Only plain files and folders are listed; the stage is created at a name made of the process and the time, with
`create_dir` (which fails if it exists), and the old game is set aside under a name of the same kind, so nothing that
exists is emptied. Before the original is removed it is listed again and compared, by path, size and time, with what
was copied; if it changed it is kept and the player is told. A leftover original is shown on the screen, in the place
of the failure line, and the game waits for Enter. Each has a test.

## Lesson

Before an operation deletes something of the user's, list what it will delete again at the last moment, and never
empty a path the operation did not create.
