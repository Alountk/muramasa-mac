# 040: the menus' brush font was redrawn in Times New Roman

**Found by:** the player, looking at the menus, and confirmed by drawing the real atlas with the program's code.

**What happened:** the menus' brush font (`other/font2a.ftx`, `font2b.ftx`) came out as Times New Roman, with the dark
rim of the dialogue serif.

**Cause:** the serif atlas was recognised by its layout alone (where `.`, `-`, `I`, `M` and `_` are). The brush font's
Latin page has the same layout, so it was taken for the serif.

**Fix:** an atlas with that layout and nothing dark in it is the brush font (the serif's rim is most of its pixels). Its
Latin cells are drawn with Yuji Boku, shipped with the player, and the rest as brush lettering; it is never drawn with
the serif.

**Test:** `a_font_atlas_with_no_dark_rim_is_the_brush_font`, `the_brush_font_is_not_drawn_with_the_serif`.

**Also found in review:** the app bundle did not carry the font's licence, which every copy of the font must. The
bundle script copies it into `Contents/Resources`
(`the_app_bundle_carries_the_brush_fonts_licence`).
