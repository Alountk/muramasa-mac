# 028: an Xbox controller was drawn as a PlayStation one

## Symptom

With an Xbox One controller connected, the controls screen was expected to show the Xbox drawing and its button names,
but the detection looked at the controller's name, and macOS names that pad just "Controller".

## Cause

`Controller::named` looked for "xbox" in the name. The name is whatever the system reports; the maker's id is the
reliable part.

## How it was found

The user connected an Xbox One pad right after the drawings were merged. The run log showed `-- controller:
Controller`.

## Fix

The drawing is chosen by the maker's id first (Microsoft is an Xbox pad, Sony a PlayStation one), and by the name only
for the rest (`Controller::of`). The table and the cancel hint use the Xbox names (A, B, X, Y, LB, LT, Menu, View) for
that drawing.

## Lesson

A name from the system is for people, not for telling devices apart. The test used the names of the controllers we had
imagined; it needed the values a real one reports.

## Pinned by

`an_xbox_controller_gets_its_own_drawing_and_any_other_the_playstation_one` in `crates/player/src/drawing.rs`, which has
the real values of the user's pad (maker 0x045e, name "Controller").
