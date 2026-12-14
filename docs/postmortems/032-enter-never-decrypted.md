# 032: Enter on a console folder opened the folder chooser instead of decrypting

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

## Lesson

A test that calls the step directly proves the step, not that the user can reach it. Test through the entry point the
user presses.
