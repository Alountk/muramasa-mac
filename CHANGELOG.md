# Changelog

All notable changes, newest first, grouped by the day they were merged. The project has no versioned releases yet;
each entry names the pull request. The commit history (`git log`) has the rest.

## 2026-12-28

- The launcher is `0.1.7`: its Graphics page saves the game's pictures and opens the texture studio.
- The Graphics page has **Save the game's pictures**, and the README explains how to make a texture pack step by step.
- The launcher's Graphics page opens the texture studio, on the kept dump or on a folder chosen there.

## 2026-12-22

- The launcher is `0.1.6`: the 0.1.5 application failed its own signature check, so the Update page refused it
  ("nested code is modified or invalid"). The launcher is now signed last and `bundle.sh` checks every program
  (postmortem 044).
- The launcher is `0.1.5`: its zip carries the `dump_textures` setting on RecompLauncher's page and `texture-studio` and `pngpack` inside the application.
- The application now carries `texture-studio` and `pngpack` (`Contents/MacOS`), signed like the player; `pngpack`
  moved from a `provision` example to a binary of the `studio` crate, and the studio opens `texture-dump` by itself.
- A new setting, `dump_textures` (off by default), writes the game's pictures to `texture-dump` in the data folder, and
  RecompLauncher shows it on the game's page, so a player can start a texture pack without a terminal
  (`docs/texture-packs.md`).
- `dist/` is no longer tracked: the 0.1.3 zip and dmg had been committed by mistake in #201 (postmortem 043).
- The launcher is `0.1.4`: its zip carries the settings RecompLauncher shows on the game's page, the per-run log under `logs/`, and the Big Picture and pad options below.
- RecompLauncher: `recomplauncher.json` describes the settings file (`config`) and five settings (volume, full screen,
  resolution, sharp text, language); under RecompLauncher the player keeps a log of each run in `logs/` (last 5), opens
  full screen when `RECOMPLAUNCHER_MODE` is `bigpicture`, and draws the controller `RECOMPLAUNCHER_PAD` names
  (`docs/recomplauncher.md`).

## 2026-12-21

- `pngpack` example: makes a texture pack from a folder of enlarged `<hash>_<w>x<h>.png` pictures, the way back from
  `--dump-textures` (`docs/texture-packs.md`).
- `texture-studio`: a window to see the dumped pictures with the zones the game draws, keep your own versions beside them, switch each off or undo it, and make the pack (`docs/texture-packs.md`).
- Player: `--dump-textures=<folder>` writes each texture the game draws, once, as `<hash>_<w>x<h>.png`, as the game has it
  (the first step of making a texture pack of your own; `docs/texture-packs.md`). Off unless named. Beside each
  picture, `<hash>_<w>x<h>.regions` lists the zones of it the game drew (a rectangle a line: left top right bottom, in
  texels), for the texture studio.
- The launcher is `0.1.3`: the zip has the player's `--dump-textures` (with the zones of each picture) and everything in the next lines; `texture-studio` and `pngpack` are built from source (`docs/texture-packs.md`), not in the app.
- The launcher was `0.1.2`: its zip carried the optional texture pack input in `recomplauncher.json`, F12 screenshots,
  the sharper outlined lettering and the new README.
- Player: `--texture-pack=<.muratex file or folder>` plays with that texture pack. A pack file is unpacked once into
  `cache/texture-packs/` beside the settings; a folder is read where it is. `recomplauncher.json` asks for it as an
  optional input, so under RecompLauncher the player picks the pack once and it stays where they keep it. Without the
  option nothing changes.

## 2026-12-17

- Player: F12 saves a screenshot of the window as a PNG in `screenshots/` beside the settings file
  (`~/.muramasa-mac/screenshots/`, or under `RECOMPLAUNCHER_DATA`), without the system's own capture.
- `scripts/make-dmg.sh` builds a disk image (the application and a link to Applications) for people who download by hand.
  The launcher's Update page and RecompLauncher keep using the zip.
- The launcher is `0.1.1`: the first release whose zip carries `recomplauncher.json`.
- RecompLauncher support (`docs/recomplauncher.md`). `recomplauncher.json` is at the top of every release zip: the
  player picks their decrypted game folder and Play starts the player with `--game=<folder>`. When RecompLauncher starts
  the program (`RECOMPLAUNCHER=1`) everything it writes (settings, saves, trophies, texture packs) goes to
  `RECOMPLAUNCHER_DATA` instead of `~/.muramasa-mac/`, and the launcher never looks for or installs an update. Without
  RecompLauncher nothing changes.
- The folder for saves, trophies, settings and texture packs is now `~/.muramasa-mac/` (it was `~/.muramasa-rust/`).
  Nothing is moved for you. To keep what you have, quit the program and, if `~/.muramasa-mac` does not exist yet, run
  `mv ~/.muramasa-rust ~/.muramasa-mac`. If it exists (the new version already ran), `mv` would put the old folder
  inside it: back up both folders and copy the old contents over with `cp -R ~/.muramasa-rust/. ~/.muramasa-mac/`.
- Launcher: an Update page (`docs/updates.md`). It looks for the newest release of this repository when it opens
  (`check_updates`, on by default) or on **Check now**; **Download and install** fetches
  `Muramasa-Mac-<version>-macos-arm64.zip`, checks its size and SHA-256 against the release, verifies the signatures of
  the new programs and replaces the application in one step, the game inside it going along; if anything fails the
  application is left as it was. Only the application is updated, never the game, saves, settings or texture packs.
  `scripts/make-zip.sh` builds the zip a release carries; the launcher is `0.1.0`.
- Launcher and player: texture packs (`docs/texture-packs.md`). A pack is one compressed file, `packs/<name>.muratex`
  (about nine times smaller than the loose pictures); a new Graphics page chooses it, unpacks it in the background into
  `plugins/<name>/textures/` and the player reads it after the `textures/` folder. `texture_pack` is a new setting.
  `provision` gets `texpack` and two examples to make and unpack a pack. Nothing of the game is in the repository or the
  app: each player makes their own pack.
- Fix: the brush font of the menus is no longer redrawn with Times New Roman; it is drawn with Yuji Boku, a brush
  font that ships with the player (SIL Open Font License) (postmortem 040).

## 2026-12-16

- Player: the names of blades, abilities and items, white letters with a black outline, are now enlarged with sharp
  edges like the rest of the brush lettering.
- Player: textures can be replaced by larger versions of the player's own, read from a `textures/` folder beside the
  settings (raw RGBA named by the hash of the game's bytes and both sizes). Nothing of the game is in the repository.
- Launcher: once Spanish is installed, the Game page shows the translators' page under their names, as a link.
- Docs: the README follows the presentation of the OpenCrown Mac one (title and badges, features, launcher pictures,
  requirements, getting started, controls); `docs/img/` holds the launcher's Controls, Display and Audio pages.
- Launcher: screens with a name of their own are listed by the name alone; only screens called the same say where they
  are ("LG FULL HD (left of main)"). A value too long for its box (selectors, key and button boxes) now runs back and
  forth like a marquee so all of it can be read.
- Fix: screens are listed with the name System Settings shows ("LG Ultra HD"), not winit's "Monitor #23304"; a new
  `displays` crate asks AppKit for it (postmortem 038).
- Fix: on the Audio page the right arrow no longer stops at an output whose name appears twice, and the Display page
  lists screens with their size and place ("LG FULL HD (1920x1080, right of main)") so they can be told apart
  (postmortem 038).
- Launcher: the Controls page draws the controller as the game's menu does (face and top edge), with the buttons of the
  action under the pointer, or waiting for a button, lit. The drawings and the button positions moved to `pads`.
- Launcher: the Display page chooses the screen the game opens on (and where full screen goes) and the Audio page the
  sound output it plays through. Both are saved by name in the settings file (`monitor=`, `audio_device=`; none is the
  system's own) and the player uses them: a name that is no longer there falls back to the system's own, with a line
  in the log. Screens are named by one function shared by both programs (two alike get a count). New `audiodev` crate.
- Launcher: the Controls page shows the controller's buttons beside each key, with the names of the controller connected
  (PlayStation or Xbox), and rebinds them: click the box, press the button. Reading the controllers (gilrs, and the
  system's framework for an Xbox pad on macOS) moved to a `pads` crate shared with the player.
- Launcher: the Controls page rebinds the keyboard keys (click a key, press the new one; Esc cancels; Restore
  defaults), and the Save Folder page shows where the saves are, what they hold and opens the folder in Finder. The save
  folder rule (`MURAMASA_SAVEDATA`, else `~/.muramasa-rust/savedata`) is now one function shared by the player and the
  launcher.
- Launcher: the Display page (full screen, window size, sharp text, language) and the Audio page (volume) edit the
  settings file the player reads, saving at once; Play is on every page. Rules for stepping a setting moved to the
  `settings` crate, shared with the in-game menu.
- The settings file and the key and button mapping live in their own `settings` crate, so the launcher can edit what the
  player reads (launcher T3, no change for the player).
- The menu's restart under the launcher: the player ends with status 75 and the launcher starts a new one, instead of
  the player replacing itself in place, which left the old window open and opened a second game (postmortem 037).
- "Add Spanish" takes the 7z the Muramasa Team's page gives, as it comes: the launcher asks for that file and reads the
  patch out of it in memory (the folder it unpacks to still works in `provision`). Nothing is unpacked on disk.
- The patch's page in the Game page is a link: clicking the line opens it in the browser.
- The app's icon is the logo alone, large, on a white rounded square (`scripts/make-app-icon.swift` makes
  `crates/player/assets/app-icon.png`), so that macOS does not frame it in grey.

## 2026-12-15

- `scripts/bundle.sh` builds both programs into the app: the launcher is what the app opens (`CFBundleExecutable`) and
  it starts the player beside it in `Contents/MacOS`. Both are signed. A test pins the layout.
- The player no longer has a first-run screen. Choosing, decrypting, moving and translating the game belong to the
  launcher; a player with no game shows the logo and says "No game chosen", asking to open Muramasa Mac. Its first
  argument is still the `eboot` path, for development, and it still reads `game.txt` and the game inside the app.
- The launcher's Game page decrypts the console's folder with the configured tool (`MURAMASA_DECRYPT` or `decrypt.txt`),
  moves the game into the app and installs the Spanish translation, with a button each. The work runs on a thread of its
  own; while it runs nothing else is chosen and Play waits. 
- The launcher has a "Report a problem" link: it opens, in the browser, a GitHub issue already filled in with the app's
  version, macOS, chip, memory and the end of `launcher.log`, with the home folder, the user name and the disk names
  taken out. Opening the link hands that report to GitHub, but no issue is published until the person submits it. Each run opens its log with the player's version and whether it
  runs translated blocks; the lag alarm (it falls behind real time) goes to the same log and not to the screen.
- The game's code runs as translated blocks by default (`MURAMASA_JIT=0` runs the interpreter). Without them the game
  fell behind real time from the end of the logos and its sound cut (postmortem 036).

## 2026-12-14

- The Spanish translation is installed from the first-run screen: T asks for the folder of the patch downloaded from
  the Muramasa Team's page (https://tradusquare.es/proyectos/muramasa-rebirth/), applies it to the game's own update
  file, and writes the result beside the settings. The program reads the patch's zip and applies its xdelta itself, so
  nothing has to be installed, and carries none of the patch. The team's credit is shown when it is done. The button
  also names the work that runs ("Moving…", "Installing…") instead of always "Decrypting…" (postmortem 035).
- The installation is one Mac application: `scripts/bundle.sh` builds `Muramasa Mac.app`, and the game, if put in
  `Contents/Resources/game`, travels and is deleted with it; saves, trophies and settings stay in `~/.muramasa-rust`
  (#151). On the first-run screen, M moves the game offered into the app: it is copied, compared, put in place and
  only then is the original removed.
- The project is named **muramasa-mac** (#146). The folder `~/.muramasa-rust/` keeps its name so nothing saved is lost.
- First run: with no game chosen the window asks for it, in the game's menu style, with the logo rising from the
  middle; a folder dropped on the window or chosen with Enter is checked, shown, and remembered once Enter confirms it
  (#147, #148). The Dock shows the project's icon while the player runs.
- The game as it comes off the console (`app/ patch/ addcont/`) is recognised. The player carries no keys and no
  decryption: it runs a tool the user configures (`MURAMASA_DECRYPT`, or `decrypt.txt` beside the settings) as
  `<tool> <console folder> <output folder>` and keeps the output only if it passes the folder check (the required
  files are there and the executables start with the ELF signature; they are not parsed) (#149).

## 2026-12-11

- In-game settings menu (pre-beta): volume, full screen, resolution, enhanced text, language, controls (#134-#137).
- Game controllers (PlayStation, Xbox) with analogue sticks, remapping of keyboard and controller, and a controls
  screen that draws the controller (#139-#143).
- The Muramasa Mac logo is shown while the game loads (#144).
- Trophies: `sceNpTrophyUnlockTrophy` is accepted and the unlocked trophies are kept (#145); an unlock has not been
  seen in real play.
- The game's serif text is redrawn at four times its size and the brush lettering enlarged with a sharp outline
  (#129, #130, #138).
- The reverb bus has its reverberation (#132); native-code loader keeps translated code when memory is remapped (#128).

## 2026-12-10

- Audio: the game is heard. ATRAC9 decoder, bit-exact against the reference decoder (#124); NGS voices, mixing and
  callbacks (#126); output played on the Mac's default device (#123); stalls covered by the sound queue no longer cut
  the sound (#127).
- Save data under `savedata0:` (#111).
- JIT stages 3 and 4: VFP, NEON float, push/pop/ldm/stm, write-back loads and stores, blocks chained without the
  kernel's step loop (#113-#118). Still behind `MURAMASA_JIT=1` (experimental).
- Texture caching in the renderer and the GPU, and faster hashing (#115, #119, #120, #131).

## 2026-12-09

- Colour buffers on the GPU at the window's real pixels; full-screen window; recording of the keys pressed as a pad
  script (#99-#101).
- Experimental block-translating JIT for Thumb code and the first native paths (#104-#108); natively run
  decompression routine (#102).

## 2026-12-08

- The window is drawn on the GPU (winit and wgpu); scenes that feed a texture are drawn first, colour buffers persist
  between scenes, stencil and texture filters are honoured (#80, #84-#98).
- Add-on content is mounted as `addcont0:` and the game offers its add-on selector (#88).
- Emulation runs on a worker thread while the window draws on its own (#91).

## 2026-12-07

- Banded multi-thread software renderer, the game's clock held to the wall clock, every presented frame drawn (#73-#76).
- `crates/gpu`: draws a prepared scene with wgpu at any whole multiple of 960 x 544 (#79).
- Left analogue stick through virtual buttons, scripted pad and picture dumps for repeatable sessions (#68, #77).
- Release profile with fat LTO (#69); audio survey of the game's NGS and AudioOut calls (#71).

## 2026-12-06

- `crates/render`: software renderer that draws the kernel's recorded scenes to PNG (#58-#60).
- `crates/player`: the game in a window with the keyboard as the pad (#62). Interpreter speed work (#63, #64).
- Draw state, vertex layouts and stream bytes are recorded by the kernel (#55-#57).

## 2026-12-05

- `crates/sce`: module information, imports, exports, the unwind index (function list) and relocation records of the
  game's executables (#21-#26).
- `crates/loader`: guest memory and a module loader with relocations (#28, #40).
- `crates/cpu`: Thumb and Thumb-2 interpreter, VFP and NEON (#29-#38, #43), written from the ARM Architecture
  Reference Manual. CPU strategy proposed and decided: `docs/decisions/0001-cpu-execution.md` (#27).
- `crates/kernel`: the system layer: memory blocks, threads, scheduler and synchronisation objects, read-only files,
  system services, the `sceGxm` object model, shader patcher and texture descriptors, null audio devices (#39-#54).
- Inventory of all 299 imported symbols and survey of the executable and its five modules (#24, #25).

## 2026-12-03 to 2026-12-04

- Repository bootstrapped with licences, the clean-room rules and the `sceGxm` import list.
- `crates/gxp`: reader for the game's GXP shader programs (#2, #3).
- `crates/bench`: headless graphics bench; blend modes and fits of the V0, V1, V2 and V5 fragment programs and the
  fog and fill programs, each pinned by a test (#4-#19). Roadmap written (#20).
