# 038: the Audio output's right arrow stopped at one output, and the screens could not be told apart

## Symptom

On the Audio page the right arrow stopped at "LG FULL HD" while the left arrow went through every output. On the
Display page the screens were listed by names that did not say which was which.

## Cause

macOS lists two sound outputs with the same name ("LG FULL HD" twice). The choice is saved by name and the step looked
the current name up in the list, so from the second one it found the first and stepped from there: the right arrow
landed on the second again, for ever. The left arrow stepped back from the first and so never met the problem. The
screens were named by what the system calls them, which for two alike (or for monitors named by model alone) says
nothing about which is where.

## What changed

- Outputs are listed with a count after the second of two called the same (`settings::label_unique`); the player finds
  the output by the same label, so what is chosen is what plays.
- A screen is listed as its name, its size in pixels and where it is from the main screen ("LG FULL HD (1920x1080,
  right of main)"); two still alike get a count. The launcher writes the list to `launcher.log` (`-- screens: ...`).
- A screen or output saved under the old name reads "(not connected)" until it is chosen again.

- The names were still winit's: on macOS it gives every screen "Monitor #" and the model number ("Monitor #23304"),
  not what System Settings shows. The `displays` crate asks `NSScreen.localizedName` for the display's id, and both
  programs list screens through `displays::describe`. Checked on this Mac: the log now reads "LG Ultra HD (5120x2880,
  main)", "LG FULL HD (1) (1920x1080, right of main)", "LG FULL HD (2) (1920x1080, left of main)".

- Listing every screen with its size and place made the names long; now only screens called the same add where they
  are (`settings::label_screens`), and a name that still does not fit scrolls (`paint::marquee_offset`).

## So that it does not happen again

- A test steps the right arrow through a list with a repeated name and expects every output once, then the system's
  own; another checks that no two listed outputs on the machine share a name.
- Tests pin how a screen is described, for the main screen and for ones to each side.
- Choosing the name by display id is a pure function with a test; the call into AppKit is a thin wrapper, checked by
  reading the `-- screens:` line in `launcher.log`.
