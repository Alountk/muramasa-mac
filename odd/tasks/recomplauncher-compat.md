# Full RecompLauncher compatibility (small parts)
Objective: meet the Recomp Standards RecompLauncher lists that are cheap: settings in the launcher, logs, mode and pad. Branch: recomplauncher-compat. Delivery: ask-on-risk. Test runner: `cargo test --workspace`.

## Specs
- S1: "antes me gustaria preparar el proyecto con toda la compatibilidad con el lanzador de recomplauncher" (L1). Confirmed scope with "dale": `config` + `settings` in `recomplauncher.json`, logs in `{data}/logs` (last 5 runs), `RECOMPLAUNCHER_MODE` and `RECOMPLAUNCHER_PAD`, docs and a release 0.1.4. Left out on purpose: a VPK input, SDL controllers; no invented `system` or `dumps`.
- S2: `config` names `{data}/settings.txt` as an `ini` file; `settings` rows: Volume (0-10), Full screen, Resolution (window size, 1x-8x), Sharp text, Language. Every key and value is one the player's `Settings::parse` reads (a test pins it).
- S3: Under RecompLauncher (`RECOMPLAUNCHER=1`) the player keeps its output in `{data}/logs/player-<time>.log`, the last 5 runs; unmanaged runs write no log and behave as before.
- S4: `RECOMPLAUNCHER_MODE=bigpicture` starts full screen for that session only (not saved); anything else changes nothing.
- S5: `RECOMPLAUNCHER_PAD=xbox|playstation` sets the controller the controls screen draws before a pad is used; a connected pad still decides afterwards.

## Tasks
- T1 (S3): `gamedir::new_log` + player redirect. Inline. Done; real run: 7 runs with `RECOMPLAUNCHER=1`, 5 logs kept.
- T2 (S4, S5): `gamedir::big_picture`, `settings::Controller::from_launcher`, player wiring. Inline. Done; unit tests only, the full screen start and the drawn pad were not looked at.
- T3 (S2): `config`/`settings` in `recomplauncher.json`, test that its keys are read by `Settings::parse`. Inline. Done; schema 0 errors, round-trip test.
- T4: docs (`docs/recomplauncher.md`, README), CHANGELOG, then release 0.1.4. Inline.

## Log
- L1 (2026-12-22): "antes me gustaria preparar el proyecto con toda la compatibilidad con el lanzador de recomplauncher". Then "dale" to the scope above.
