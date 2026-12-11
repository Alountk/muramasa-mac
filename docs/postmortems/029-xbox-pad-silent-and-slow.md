# 029: an Xbox controller did nothing, then opened the menu a second late

## Symptom

With an Xbox One controller connected (USB), the player drew it and logged `-- controller: Controller`, but no button
did anything. Once its buttons arrived, Menu and View had to be held for about a second to open the menu, where
Options and Share on a PlayStation pad were instant.

## Cause

Two separate things:

1. macOS gives the buttons of an Xbox pad to its GameController framework and nothing to the HID interface `gilrs`
   reads: the pad connects, and every press is lost (a trace of `gilrs` events showed only `Connected`). Its firmware
   version also differs from the one in the mapping database, so `gilrs` had no mapping for it either.
2. The system had a gesture on the View button (the framework calls it "Options") and held its press back until it knew
   which gesture it was. Menu and View arrived 550 ms apart when pressed together.

## How it was found

The user connected the pad. `MURAMASA_TRACE_PAD` (added for this) showed no events from `gilrs`; a probe of the
framework showed the buttons arriving. A second trace with times showed the 550 ms gap, and after the player claimed
the gesture (`preferredSystemGestureState`, as it already did for the Home button) the gap was 8 to 24 ms.

## Fix

Xbox controllers on macOS are read through the framework (`crates/player/src/native_pad.rs`) and what `gilrs` says of
a Microsoft pad is ignored. The player claims the system gesture of every button that has one, not only Home.

## Lesson

A controller that is detected is not a controller that works: look at the events themselves (`MURAMASA_TRACE_PAD`)
before looking at mappings. And a delay that is the same twice (550 and 566 ms) is not a person.

## Pinned by

`what_went_down_or_up_between_two_snapshots_is_reported` in `crates/player/src/native_pad.rs` and
`an_xbox_controller_read_natively_plays_and_works_the_menu` in `crates/player/src/window.rs`. Reading the framework and
claiming a gesture need the system and a pad, so they have no test; the traces above are their evidence.
