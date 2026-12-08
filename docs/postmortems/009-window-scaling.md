# 009 Window scaling (this PR)

## Symptom
In the window the picture looked blocky and much less defined than the reference runtime's, most on a high-density
display where the 960 x 544 picture is shown at two or more times its size.

## Cause
The GPU backend had a single sampler, nearest texel, for every texture, including the one that carries the finished
picture to the window; and it ignored `Texture::linear`, so the game's own textures were filtered by the CPU renderer
only. A nearest upscale shows every source pixel as a block.

## Detection
Reading the backend (one sampler, `FilterMode::Nearest`) against the filter rule measured in postmortem 007.

## Fix and test
The backend keeps a nearest and a bilinear sampler and each texture picks one (`Texture::linear`); the picture shown
in the window is marked linear. At one pixel to one pixel (the dump, which the CPU renderer draws) bilinear sampling
at pixel centres is the picture itself, which the existing `display_of` tests pin. New:
`a_linear_texture_is_blended_between_texels_as_the_cpu_does` (GPU against CPU, a few levels of tolerance for the
hardware's 8-bit filter weights).

## Lesson
This smooths the upscale; it does not add detail. The reference renders at a multiple of the console's resolution
(and upscales its font textures), so matching its definition needs the scenes drawn at a higher internal
resolution, which is the next step and needs the colour buffers off the CPU renderer.
