# Clean-room rules

This project is licensed `MIT OR Apache-2.0`. That is only true if no code here derives from GPL (or otherwise
incompatible) work. These rules protect that.

## Why a strict clean room is not available

The maintainer and the assistant that helped start this project read a large part of Project Nativ (GPL-2.0)
before it began. Anyone who has read that code cannot claim an untouched clean room. So the rule is not "never
saw it" but **"never copy, translate or reproduce it, and write down where every design decision came from."**

## Allowed sources

- The game's own executable and data, which the user owns, inspected with tools we write ourselves.
- Public API headers and symbol/NID databases whose licence is permissive and has been checked (vitasdk: record
  the exact licence of every file used in `docs/SOURCES.md` before relying on it).
- Public hardware documentation (Apple Metal, ARM architecture manuals, Imagination/PowerVR public material).
- Observing the game's behaviour at runtime.

## Forbidden sources

- The source code of Project Nativ (GPL-2.0) and of Vita3K (GPL-3.0): do not copy, translate, port, paraphrase
  line by line, or use as the structure to follow. Their public documentation may be read only if its licence
  allows it, and is then logged in `docs/SOURCES.md`.
- Any Sony proprietary code, firmware or SDK material in this repository.

## Practice

1. Every non-trivial design decision records its source in `docs/SOURCES.md` (a URL, a document, or "measured
   from the game's executable with `<tool>`").
2. If you catch yourself reproducing something from a forbidden source, stop, delete it, and rewrite it from the
   allowed sources. Note it in `docs/SOURCES.md`.
3. Game data and firmware never enter the repository (`.gitignore` enforces the common cases).
