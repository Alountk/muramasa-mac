# Texture packs

A texture pack is the player's own larger version of the game's pictures. The program ships none: a pack is made from
the game, so each player makes theirs and keeps it.

## What is where (beside `settings.txt`)

| Path | What |
| --- | --- |
| `packs/<name>.muratex` | A pack: a zip (xz) of replacements. This is the file to keep or move to another machine. |
| `plugins/<name>/textures/` | The pack `<name>` unpacked: the folder the player reads. The launcher makes and removes it. |
| `textures/` | Replacements put there by hand. They are read first, so they win over the pack. |
| `texture_pack=<name>` in `settings.txt` | The pack in use; no line means the game's own pictures. |

A replacement is a raw RGBA8 file named `<hash>_<w>x<h>_<W>x<H>.rgba`: the fingerprint of the bytes the game's texture
is decoded from, its size, and the size of the replacement (see `crates/render/src/pack.rs`).

## Using one

Put `<name>.muratex` in `packs/`, open the launcher, and choose it on the Graphics page. It is unpacked in the
background; it applies when the game starts. Choosing another pack, or the original, takes the unpacked folder of the
previous one away, but only when its `.muratex` file is there to unpack again.

## With RecompLauncher

RecompLauncher does not open this program's launcher, so there is no Graphics page. The pack is picked beside the game
folder (Add-ons) and passed as `--texture-pack=<file or folder>`. A `.muratex` file is unpacked once into
`cache/texture-packs/<name>~<size>~<date>` beside the settings; if the file changes, the old copy is removed and it is
unpacked again. A folder is read where it is. The option wins over `texture_pack=` in `settings.txt`, and what is in
`textures/` still wins over both. The pack file stays where the player keeps it.

## Getting the game's own pictures

A texture is known by the fingerprint of its bytes in the game's memory when it is drawn, so the pictures can only be
had while the game runs. Start the player with a folder to write them to and play:

```sh
"Muramasa Mac.app/Contents/MacOS/player" --game=<your decrypted game folder> --dump-textures=<folder>
```

Under RecompLauncher there is no terminal: turn on **Save the game's pictures** on the game's page (or put
`dump_textures=true` in `settings.txt`) and they are written to `texture-dump` in the game's data folder. A
`--dump-textures=` folder, when given, is used instead. Turn it off when you have enough: it costs disk and a little speed.

Each picture the game draws is written once, as the game has it (before any replacement or sharpening), named
`<hash>_<w>x<h>.png`. A file already in the folder is never rewritten, so you can play in several sessions into the same
folder. Only what you reach is written: a minute of logos and title gave 56 pictures (46 MB); how much a whole playthrough
gives has not been measured. The folder is yours: it is made from the game, so it is never shared and never goes into the
program, the repository or a release. If it cannot be written, the player says so once and goes on playing.

Beside each picture the player also writes `<hash>_<w>x<h>.regions`: the zones of that sheet the game drew, one
rectangle a line (`left top right bottom`, in texels, the last two not included). Draws that overlap or touch are joined,
and zones from earlier sessions are kept. A sheet that is never drawn in part has one zone, the whole picture.

To make a pack of it, enlarge the pictures with any tool you like, keeping each file's name (`<hash>_<w>x<h>.png`) and
putting the results in one folder, then:

```sh
pngpack <folder of enlarged pictures> <name>.muratex
```

`pngpack` and `texture-studio` are in the application, next to the player (`Muramasa Mac.app/Contents/MacOS/`; from
source, `cargo run --release -p studio --bin pngpack`).

Each picture becomes `<hash>_<w>x<h>_<W>x<H>.rgba` (its new size last) and the pack holds them. Files with other names are
left out; a picture with the right name that cannot be read, or is larger than the player draws (8192 a side, 16 million
texels), stops the pack with its name and changes nothing. What the pack holds is the pictures you made: how good they
look is up to the tool you used. Put the `.muratex` in `packs/` and choose it on the Graphics page, or pass it with
`--texture-pack=`.

## Making a pack, start to end

1. **Get the pictures.** Play with `--dump-textures=<folder>`. Only what you reach is written, so play the parts you want
   sharper (menus, a fight, the title).
2. **Enlarge them.** Any tool: an upscaler, an image editor, or an AI agent (the prompt below). Keep each file's name.
3. **Put them in use.** `texture-studio <folder>` shows each picture with the zones the game draws beside yours, and lets
   you try one at a time, switch it off or undo it. Or skip the window and use `pngpack` (above).
4. **Play with the pack** (`--texture-pack=`, or the Graphics page). The game's own pictures are never changed.

A pack is only your pictures. Do not share one: it is made from the game.

### A prompt for an AI agent (Claude Code, Codex, Antigravity)

Open the agent in an empty folder, copy the dumped pictures into `pictures/`, and give it this:

```text
The folder pictures/ holds PNG files named <hash>_<w>x<h>.png (the hash is 16 hex digits). They are pictures from a
video game I own, dumped on my own machine for my personal use.

Make an enlarged version of each one into enlarged/, with these rules:
- Keep each file name exactly as it is. The pack lookup depends on it.
- Enlarge by a whole factor (2 or 4), never past 8192 pixels on a side or 16 million pixels in all.
- Keep the alpha channel as it is: transparent stays transparent. Save 8-bit RGBA PNG.
- Use an upscaler you can run locally (for example Real-ESRGAN with an anime model for drawn art). Say which one you
  chose and why before you start.
- Pictures that are mostly small pixel icons may look worse enlarged: put those in a list at the end instead of
  enlarging them, and wait for my decision.
- Do not upload the pictures anywhere. Everything runs on this machine.
When done, say how many files went in, how many came out, and which ones you skipped.
```

Then run `pngpack` or open `texture-studio` on the folder, as above. The agent decides the look; check it in the studio
before you play, and switch off what you do not like.

## Making one from raw files

```sh
cargo run --release -p provision --example texpack -- <folder of .rgba files> <name>.muratex
cargo run --release -p provision --example untexpack -- <name>.muratex <folder>   # the way back
```

Only files named as above, of exactly the size their name says, go in. Unpacking takes the same ones and nothing
else, so a pack cannot write outside its folder or grow past what its names say.

## Adding a pack from the launcher

On the Graphics page, **Add texture pack** asks for a `.muratex` file, copies it into the packs folder, chooses it and
unpacks it. The copy waits under another name until it has unpacked, so a pack that is broken changes nothing: the one there
before, and its pictures, stay. Adding a pack with the name of one already there replaces it once the new one has
unpacked. A pack holds at most 8 GiB of pictures, each of at most 16 million texels (4096 x 4096). The Game page names the optional extra
content "DLC content".

## Texture studio

From the application's launcher: **Graphics → Texture studio**. **Open** shows the kept dump (or asks for a folder when
there is none); **Other folder...** asks first, for a dump made elsewhere, such as under RecompLauncher.

With no folder named it opens `texture-dump` in the data folder, the one the `dump_textures` setting fills, when it is there;
else it asks for one.

`texture-studio <folder of the dumped pictures>` (in the application, see above) lists the pictures with
how many zones the game drew in each, shows the game's picture with those zones outlined beside your own version of it,
and keeps your versions apart from the game's pictures, which it never writes. Your versions live in `mine/` of that
folder; **Switch off** moves one to `mine/off/` (the game's picture is used again), **Remove mine** and replacing one put
the old file in `mine/previous/`, and **Undo** brings it back, so every change can be taken back one picture at a time.
**Make the pack** writes `studio-pack.muratex` in the folder from the versions in use; give it to the player with
`--texture-pack=`. Everything stays in your folder.
