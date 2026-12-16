# 037: the menu's restart left the old window open and opened another game

## Symptom

After installing the Spanish translation, choosing Spanish in the in-game menu and answering "restart", the game's
window stayed open and a second game opened.

## Cause

The restart replaced the player's process with a new one (`exec`, same process id). That was written when the player was
the program the app opened. Now the launcher starts the player as a child and waits for it, and a child that replaces
itself keeps what the system had registered for the old process. The `launcher.log` of the run shows the restart did
happen (a second "player 0.0.1: running" with no "launcher starts the player" line between, and the new image's own
"Task policy set failed" line), so the new game did start; what was seen left of the old one was its window. The exact
reason the window survives the replacement was not reproduced: a window cannot be driven from a test.

## Fix

A player started by the launcher no longer replaces itself. The launcher sets `MURAMASA_LAUNCHER=1` for it, and the
player ends with status 75 to ask for a restart; its process, and with it its window, ends. The launcher sees that
status, writes "the player asked to start again" to `launcher.log` and starts a new player with its own window still
hidden. A player run on its own (`cargo run -p player`, no launcher) still starts itself again in place. If the new
player cannot start, the launcher window comes back with the reason.

## So that it does not happen again

- `restart_by_exit` (player) is the one place that decides between ending and replacing; a test pins both answers.
- `play::restart_asked` and the launcher's environment are pinned by tests: the player is told who started it, and
  status 75 is the restart (0 and any other status are not).
- The test that no variable is set for the player (postmortem 036) allows this one and nothing else.

- A restart the launcher starts runs without the variables naming files a run records into (`gamedir::RECORDINGS`,
  the same list the player's own restart uses), as the in-place restart always did. CodeRabbit found that the first
  version of the fix handed them on, so a developer's timeline or PCM file was written over by the restart. A test pins
  both commands: the first start keeps them, the restart removes them and nothing else.

Checked in the real window afterwards: the old window goes and the new one opens, with one
`-- the player asked to start again` line in `launcher.log`.
