# 005 Colour-fill program (PR #89)

## Symptom
On "Please press X" the koi that should swim over the moon was a grey rectangle in the top-left corner, the moon
looked dull and the sky washed out to white.

## Cause
Every scene starts with a full-screen triangle (stencil EQUAL, reference 0) drawn by a program that declares `_Color`
(a uniform) and no sampler. Its output is the fragment uniforms' colour, opaque black. The player drew it with the
vertex colour, white, and it painted over the colour buffers.

## Detection
Isolating draws (`MURAMASA_PLAYER_ONLY_DRAWS`) showed draws 0 to 2 alone filled the screen white; the reference's
replay of draw 3 rendered black; the fragment uniforms of that draw were `[0, 0, 0, 1]`; the programs' parameter
tables separated the fill program (`_Color`) from the textured ones (`_Tex`).

## Fix and test
`render::program_fills`: a program that declares a uniform and no sampler takes the fragment uniforms' colour when the
game set them. Tests: `a_program_declaring_only_a_colour_uniform_fills_with_that_colour`,
`a_colour_uniform_program_without_fragment_uniforms_keeps_the_vertex_colour`,
`a_program_with_a_sampler_does_not_fill_even_with_fragment_uniforms`.

## Lesson
Isolate draws and read the uniforms before suspecting the compositing. A wrong first guess here (vertex colour read
as black) was disproved by printing the vertices: they were white.
