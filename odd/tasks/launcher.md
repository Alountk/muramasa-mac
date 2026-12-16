# Launcher: the installer and the settings move out of the player into a launcher, as in OpenCrown

Objective: a launcher program (new crate) holds everything about installing and configuring; the player stays the clean
runner of the game, keeping the in-game menu. Branch: one `feat/launcher-*` branch per task. Delivery strategy:
`ask-on-risk`. Test runner: `cargo fmt --check; cargo test -q -p <crate>; cargo clippy -q -p <crate> --all-targets`.
Engram mirror (`odd/launcher/tasks`): pending (Engram write is ambiguous_project in this workspace).

## Specs

- S1: "me gustaria que el launcher lo tuviera todo como en opencrown, pero no quiero perder el menu que hicimos dentro del juego."
- S2: "he pensado en que es mejor que hagamos un launche como con opencrown y hagamos esta parte de instalador ahi para dejar el ejecutador del juego limpio"
- S3: (carried from the installer) "todo encapsulado de una carpeta. si se borra la carpeta se borrar todo" — the launcher and the player live in the same `Muramasa Mac.app`.
- S4: (carried) no keys and no decryption in the repository: the launcher runs the tool the user configures. The translation patch is never in the repository.
- Assumptions (confirmed by the user on 2026-12-15, L4): "everything as in OpenCrown" is read as its pages that apply here: Game (choose, check, decrypt, move, translation, Play), Controls, Display (fullscreen, window size, sharp text, language), Audio (volume), Save folder. Not applied, because the project has no such thing: Online (no multiplayer), Report a Bug (no server), Update (no releases yet). The launcher is a Rust window drawn like the first-run screen (winit + wgpu, the game's menu style), not a native AppKit UI. Launcher and player share the settings file in `~/.muramasa-rust`; the launcher starts the player as a second executable in the same bundle, with no arguments: the launcher keeps the chosen folder in `game.txt` beside the settings (as the first-run screen does now) and the player finds the game there, or inside the bundle, as it already does when it is given no arguments. Its first argument stays the `eboot` path, for development. When T2 removes the first-run screen from the player, a player with no game says so and asks to open the launcher. The launcher closes when Play is pressed and opens again when the game ends, so one window shows at a time; it writes the player's output to a log.

- S5: Layout B, top tabs (`docs/design/launcher/b-tabs.html`): the logo top left, the pages as tabs joined to a dark panel with a gold edge, Play bottom right. The other three layouts (A sidebar, C hero, D cards) are kept beside it as the alternatives that were not chosen. The pages are Game, Controls, Display, Audio and Save Folder.

## Tasks

- T1 (S1, S2, S3): `launcher` crate: window, top tabs (layout B) and a Game page that chooses and checks the folder (`install::inspect`) and starts the player on Play. Inline. Done (#161). Also done after it: the add-on content (found in the game folder or chosen with Add-ons, #163), the lag alarm and the JIT by default (#162, #164) and "Report a problem" (#165), which was not in the first plan.
- T2 (S2, S4): move the decrypt tool, M (move into the app) and T (translation) out of the player into the Game page. The player loses `setup`, `decrypt`, `moving`, `translation` and the `zip`/`oxidelta` dependencies. Inline. In slices: (a) `provision` crate holds `decrypt`, `moving`, `translation`, shared with the player for now (refactor/provision-crate); (b) the Game page runs them with buttons Decrypt, Move into the app and Add Spanish (feat/launcher-prepare-the-game); (c) the player drops its first-run screen, `setup` and the dependencies (feat/player-drops-first-run). Done.
- T3 (S1): Display, Audio and Controls pages that read and write the settings file the in-game menu uses; the in-game menu is untouched. Inline. In slices on feat/launcher-settings-crate: (a) the `settings` crate holds `Settings`, `Bindings` and the stepping rules, shared with the player; (b) Display and Audio pages; (c) Controls page, keyboard keys; (d) controller buttons too, read through the new `pads` crate (feat/launcher-gamepad-controls, after the user's L: "deberia mostrar la configuracion con gamepad, no?"). Done.
- T4 (S1): Save folder page: the folder the player saves in (`gamedir::savedata_dir`), what it holds, Open in Finder. Inline. Done (feat/launcher-settings-crate).
- T6 (L6): Display chooses the screen the game opens on, Audio the sound output; both saved by name in the settings file and used by the player. Inline. Done (feat/launcher-monitor-and-audio-output).
- T5 (S3): `scripts/bundle.sh` builds both executables, the launcher is `CFBundleExecutable`, the game still travels in `Contents/Resources/game`. Inline. Done (feat/launcher-in-the-app).

## Log

- L1 (2026-12-15) "no me gusta, he pensado en que es mejor que hagamos un launche como con opencrown y hagamos esta parte de instalador ahi para dejar el ejecutador del juego limpio, no?"
- L2 (2026-12-15) "me gustaria que el launcher lo tuviera todo como en opencrown, pero no quiero perder el menu que hicimos dentro del juego."
- L3 (2026-12-15) Explored: OpenCrown's launcher pages are Game, Controls, Display, Online, Save Folder, Report a Bug and Update; it starts the game as another process and writes its output to a log. Our settings (`menu::Settings`): volume, fullscreen, resolution, sharp text, language, bindings.
- L4 (2026-12-15) The user asked whether it would look like OpenCrown's launcher, "como un programa externo"; answered yes: a separate process and window that starts the game as another process. Asked whether the launcher closes on Play or stays open; the user answered "si me parece perfecto" to the proposal (close on Play, reopen when the game ends) and to the three assumptions.
- L5 (2026-12-15) "podrias hablar con stitch para crear 4 diseños para este launcher? que sean parejos y queden bien con el logo." Stitch generated nothing (two calls timed out, the project stayed empty), so four HTML mockups were made by hand with the game's palette and logo. "hazlos a ver si me convencen". The user chose: "el B".
- L6 (2026-12-16) After trying the pages: "el tema de controls se ha implementado solo si se configura mediante teclado, pero deberia mostrar la configuracion con gamepad, no?" and "despues de arreglar el tema de controls deberiamos poder poner en el display y en audio por donde queremos ver el juego y por que salida de audio queremos que salga el sonido" (T6: monitor and audio output).
