# Updating the application

The launcher's **Update** page keeps the application (`Muramasa Mac.app`: the launcher and the player) up to date from
this repository's GitHub releases. Only the application changes. The game moved inside it goes along; the saves, the
settings, the logs and the texture packs live in `~/.muramasa-rust/` and are never touched.

## What it does

- When the launcher opens (switch it off with **Check at start**) or on **Check now** it asks GitHub for the newest
  release, with `curl`. The tab shows `Update *` when that release is newer than the version running.
- **Download and install** downloads `Muramasa-Mac-<version>-macos-arm64.zip` and checks its size and SHA-256 against
  what the release's API says. A release whose file has no digest is refused.
- It unpacks the zip beside the application, verifies the signature of the new launcher and player, and swaps the
  application in one step: the old one is set aside, the new one put in its place, the game folder
  (`Contents/Resources/game`) moved into it, and the old one removed. If any step fails the old application, game
  included, is put back and the page says why.
- Then the new application opens and the old one ends. The first launch of an application that is not notarised may ask
  for confirmation, as the first one did.

- One update runs at a time (a lock file beside the application, released if the launcher dies). The application keeps
  the name it has, whatever the zip's application is called. A game that is a link is moved as a link.
- An update interrupted halfway leaves the old application in `.Muramasa Mac.update/old.app`. The next update puts it
  back, or brings its game into the application that is there; if that cannot be done it stops and says where the game
  is. Nothing in that folder is deleted while it holds a game.

It needs the launcher to run from a `.app` in a folder you can write to. Run from the source tree (`cargo run`) the page
only says what is new and offers the release page.

## Versions

Releases are tagged `v<major>.<minor>.<patch>` (`v0.1.0`), and the version is the launcher's in
`crates/launcher/Cargo.toml`, which `scripts/bundle.sh` also writes into the application. Versions are compared by number
(`0.10.0` is newer than `0.9.9`); a tag that is not a version is ignored.

## Making a release

1. Raise `version` in `crates/launcher/Cargo.toml` and add the changelog entry.
2. `scripts/make-zip.sh` builds the application in a fresh folder (so no game comes along) and prints the zip's size and
   SHA-256.
3. Create the release `v<version>` on GitHub with that zip attached, named exactly as the script printed it.
