# 024: the loading screen slowed the game down

## Symptom

Now and then the screen for loading a game ran slower than real time.

## Cause

The menu draws into an offscreen buffer and reads it back as a 1024 x 1024 texture several times each frame. At a
window of four times the game's size that texture is 4096 x 4096, and a new one was made for every read: 64 MB to
clear and then 33 MB to copy into, each time.

## How it was found

Running unpaced, the emulator kept 0.8 to 1.1 times real time on that menu and several times more elsewhere. It was
waiting for the render thread, which was waiting for the GPU. Drawing at half the size was four times faster, yet the
scenes covered little of the picture; a sample of the render thread showed it clearing textures.

## Fix

Each buffer keeps the textures it is read through, one for each of the last four sizes, and copies into them again
(`Gpu::resolve`). The part
outside the buffer is never written, so it stays clear.

Measured on the menu, unpaced, three runs each: 0.92 to 1.08 times real time before, 3.63 to 3.74 after. The play
style screen went from about 1.4 to 4.8.

## Pinned by

`a_buffer_read_again_at_the_same_size_reuses_its_texture_with_the_new_picture` in
`crates/gpu/tests/against_cpu.rs`.
