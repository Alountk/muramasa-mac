# Sources log

One row per design decision or fact the code relies on. Licence column: of the source, checked by us.

| Date | Decision / fact | Source | Licence | Notes |
|---|---|---|---|---|
| 2026-12-03 | Game-facing import surface: 33 libraries, 295 functions, 4 variables; 67 are SceGxm | Measured from the decrypted eboot's SCE module import table with a throwaway script written for this project | n/a (own measurement) | Table layout (SceModuleInfo at `e_entry` = segment<<30 \| offset; SceModuleImport 0x34 bytes) is the public vitasdk module layout; licence of the exact header still to be checked before use |
| 2026-12-03 | Game also loads its own modules: libface, libsmart, libult (plus Sony libc, libfios2) | Listing of the decrypted module set | n/a | Whether to recompile or replace each is open |
| 2026-12-03 | The 67 SceGxm functions the game imports, by name (`docs/game-gxm-imports.md`) | NIDs measured from the game's executable; names from `db/360/SceGxm.yml` of vitasdk/vita-headers (master, pushed 2026-11-11) | MIT (repository licence checked via GitHub: `LICENSE.md`; per-file notices not yet checked) | Downloaded into the gitignored `scratch/`; only function names are reproduced here. Keep the MIT notice if more of that data is ever copied in |
| 2026-12-03 | 64 GXP programs in the game's patched executable; size field at +8; version 0x02000501; sizes 212-687 bytes | Measured from `patch0/eboot.bin.elf` with throwaway scripts written for this project (`docs/gxp-programs.md`) | n/a (own measurement of the user's own copy) | No third-party description of the GXP layout used. The vitasdk headers do not define `SceGxmProgram` |
| 2026-12-03 | Fragment program object word 0 = GXP address; draw 4 of the menu = bilinear texture sample (`81426648`); `81425728` = constant colour (weak) | Observation of the running game via Project Nativ (GPL-2.0) used only as a black-box oracle: sceGxm call trace, guest memory dump, frame capture and software replay output; none of its code was read or copied | n/a (observed behaviour) | `docs/gxp-programs.md`, seventh round; the replay and reference data stay out of the repo (`game/`, gitignored) |
