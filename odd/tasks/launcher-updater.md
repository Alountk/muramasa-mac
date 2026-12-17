# launcher-updater
Objective: an Update page in the launcher that checks this repository's GitHub releases and installs the new app in place, like OpenCrown-MAC. Branch: feat/launcher-updater. Delivery: one PR. Runner: cargo test -p provision -p settings -p launcher.

## Specs
- S1: "el pack de texturas no deberia actualizarse ya que es algo externo, no? es el launcher y todo lo del codigo de la aplicacion": only the app (launcher and player) is updated; texture packs, the game, saves and settings are never touched.
- S2: "echa un vistazo como lo hacemos en el proyecto de dragon crowns": releases `v<major>.<minor>.<patch>` of Alountk/muramasa-mac, asset `Muramasa-Mac-<ver>-macos-arm64.zip`; size and SHA-256 from the API checked; an asset with no digest is refused; nothing is installed on any failure.
- S3: The running `Muramasa Mac.app` is replaced in one step, only when it runs from a writable `.app`; the game moved inside it (Contents/Resources/game) goes along; the new programs' signatures are verified first; the launcher restarts.
- S4: A check at start (switch on the page, on by default) and a "Check now" button; a page that says what is installed, what is new, and offers "Download and install" or "Open release page".
- S5: `scripts/make-zip.sh` builds the zip a release carries and prints its size and SHA-256.

## Tasks
- T1 (S2,S3) provision::update: version compare, release parsing, curl download, sha check, install with game kept and rollback. inline.
- T2 (S4) settings `check_updates`; launcher Update tab, state, events. inline.
- T3 (S5) scripts/make-zip.sh, bundle.sh version from Cargo, docs, changelog. inline.

## Log
- L1 (2026-12-17, user): "si, luego quiero implementar un actualizador en el launcher"; "el pack de texturas no deberia actualizarse ya que es algo externo, no? es el launcher y todo lo del codigo de la aplicacion"; "echa un vistazo como lo hacemos en el proyecto de dragon crowns"; "si" (same as OpenCrown: Update page, zip per release, first release v0.1.0, one PR).
