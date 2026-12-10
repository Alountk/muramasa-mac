# 019 The save menu at half speed: every texture uploaded every scene

## Symptom
In the save/load menu the game ran at about 34 frames a second (2.8 s of game time per 5 s), with the emulator never
asleep. It was not new: the build before the VFP translation was as slow there.

## Cause
The decoder kept decoded textures between scenes, but handed out a copy of the bytes each time, and the GPU backend
created and uploaded a new texture for every texture of every scene. The menu draws large textures, so copying and
uploading them filled the render thread (70 % busy, most of it in `texture_group` and `memmove`), and the emulator
waited a fifth of its time for the render thread to take the next scene.

## Detection
Player stats (game time behind wall time, nothing slept: class 2), then `sample` on the running game: the render thread
was the busy one, not the translated code.

## Fix
`Texture::rgba` is an `Arc<[u8]>`: the decoder's cache hands out the same allocation while the bytes are unchanged.
The GPU backend keeps the textures it uploaded, by that allocation and the filter, for 120 scenes after their last use,
and uploads only new ones. Measured in the menu: 60 frames a second at 1x after the first seconds (the first upload).

The game closed once in the same session, on a surface configuration the device refused while busy ("Failed to wait
for GPU to come idle before reconfiguring the Surface"); the configuration is now made inside an error scope and tried
again before the next picture.

## Test
`a_texture_used_again_is_uploaded_once_and_new_bytes_are_drawn` (fails with no cache or a key that is not the
allocation) and `unchanged_bytes_give_the_same_decoded_bytes_not_a_copy` (fails when the cache hands out a copy). The
surface retry has no test: it needs a window and a refusal the tests cannot cause.

## Prevention
A slow scene is first sorted into its class with the player stats; for class 2, profile before choosing what to speed
up: here the JIT was not the bottleneck.
