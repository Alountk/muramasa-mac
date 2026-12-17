# 041: launcher tests that made a texture pack shared one source folder

**Found by:** a launcher test that failed now and then (`Invalid argument` writing the picture a pack is made from),
seen once in a run and reproduced by running the suite in a loop.

**What happened:** tests that call `make_pack` with the same pack name (`a-look`) made the pack from the same folder,
`pack-src-a-look`. Each call empties that folder first, so a test running at the same time could remove it, or fill it,
under another one. The suite passed or failed by luck.

**Cause:** the helper named its source folder after the pack, not after the test, and tests run in parallel. The same
mistake as the update tests' shared zip folder.

**Fix:** the source folder is made inside the test's own data folder, beside its settings file.

**Test:** the launcher suite run 40 times in a row with no failure (it failed within 5 runs before).
