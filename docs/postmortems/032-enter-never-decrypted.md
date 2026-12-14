# 032: the decrypting step could not be reached, could delete the source and could start a stale answer

## Symptom

Found in review of the decrypting step, before it was released: with the console's folder offered and a tool set,
Enter opened the folder chooser again. The decryption could never start from the keyboard.

## Cause

The Enter arm was guarded by "a game is ready", which is true only for a decrypted folder. The decrypt call sat inside
that arm, so it was reachable only when it was not needed. The test called the decrypting method directly, so it never
went through the key.

## Fix

What Enter does is one method, `setup_confirm`: start the game when it is ready, start the tool when a console folder
and a tool are there, do nothing while the tool runs, and only otherwise let the chooser open. The test goes through
that method.

## Second round of the same review

Once Enter reached the tool, two more defects became reachable:

- `decrypt::run` empties its output folder first, so offering the kept folder (`~/.muramasa-rust/game`) as the console
  dump made the output the source and deleted it. `run` now refuses, before any deletion, an output that is the source,
  holds it or is inside it, comparing paths with their links resolved.
- A tool's answer replaced the folder offered at that moment, so choosing another folder while it ran started the old
  one. Each answer carries the folder that started it and is dropped when another is offered.

## Lesson

A test that calls the step directly proves the step, not that the user can reach it. Test through the entry point the
user presses.
