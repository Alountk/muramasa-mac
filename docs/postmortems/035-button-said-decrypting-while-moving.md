# 035: the button said "Decrypting…" while the game was being moved

## Symptom

On the first-run screen, M started moving the game into the app, and the button read "Decrypting…" although nothing
was being decrypted.

## Cause

The button chose its words from `setup.working()`, a yes or no, which was written when decrypting was the only work.
Moving (and now installing the translation) reused the flag and so the words.

## Fix

The button reads `setup.working_on()`, so each work has its own: "Decrypting…", "Moving…", "Installing…". A test
renders the three and checks they differ. The failure line is shown as given: each failure now carries its own
wording ("Could not keep it: ...", "The translation was not installed: ...") instead of one prefix for all.

## Lesson

When a second case joins a yes/no flag, look for every place that read the flag as meaning the first case.
