# 044: 0.1.5 could not be installed by the Update page

**Found by:** updating a 0.1.3 copy to 0.1.5: `nested code is modified or invalid`.

**What happened:** the Update page checks the downloaded application with `codesign --verify --strict` and refused it.
Nothing was changed on the player's disk.

**Cause:** signing the bundle's main program (`launcher`) seals the whole bundle. #204 added `texture-studio` and
`pngpack` to the signing loop after it, so they were re-signed and no longer matched the seal. The check made for #204
verified `pngpack` alone, which passes; the launcher was never verified.

**Fix:** the launcher is signed last, and `bundle.sh` runs the same check as the Update page on every program, so a
broken bundle stops the build. Released as 0.1.6.

**Test:** `the_application_bundle_carries_both_tools_built_and_signed` pins the order and the check.
