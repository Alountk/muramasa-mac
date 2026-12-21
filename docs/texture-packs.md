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

## Making one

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
