//! The GPU picture of a prepared scene against the CPU rasteriser's, the reference. Both draw the same
//! `PreparedScene`, so any difference is the backend's. A machine with no GPU adapter skips these tests.
use gpu::Gpu;
use render::{rasterise_scene, Blend, PreparedDraw, PreparedScene, Texture, Vertex, HEIGHT, WIDTH};

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped: {e}");
            None
        }
    }
}

/// A rectangle of pixels as a fan of two triangles, with one colour and texture coordinates over `0..1`.
fn rect(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    colour: [f32; 4],
    blend: Blend,
    texture: Option<usize>,
) -> PreparedDraw {
    let v = |x, y, u, w| {
        Some(Vertex {
            x,
            y,
            colour,
            uv: [u, w],
        })
    };
    PreparedDraw {
        vertices: vec![
            v(x0, y0, 0.0, 0.0),
            v(x0, y1, 0.0, 1.0),
            v(x1, y1, 1.0, 1.0),
            v(x1, y0, 1.0, 0.0),
        ],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        texture,
        tint: [1.0; 4],
        blend,
        stencil: None,
    }
}

fn full(colour: [f32; 4], blend: Blend) -> PreparedDraw {
    rect(0.0, 0.0, WIDTH as f32, HEIGHT as f32, colour, blend, None)
}

fn assert_close(a: &[u8], b: &[u8], tolerance: u8, what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: size");
    let worst = a
        .iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0);
    assert!(
        worst <= tolerance,
        "{what}: largest channel difference {worst}"
    );
}

fn check(scene: &PreparedScene, what: &str) {
    let Some(gpu) = gpu() else { return };
    let cpu = rasterise_scene(scene);
    let image = gpu.render_image(scene, 1).unwrap();
    assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
    assert_close(&cpu.rgba, &image.rgba, 1, what);
}

#[test]
fn an_empty_scene_is_an_opaque_black_screen() {
    check(&PreparedScene::default(), "empty");
}

#[test]
fn an_opaque_quad_covers_the_screen() {
    let scene = PreparedScene {
        draws: vec![full([0.2, 0.6, 1.0, 1.0], Blend::Alpha)],
        textures: vec![],
    };
    check(&scene, "opaque");
}

#[test]
fn alpha_blending_mixes_with_what_is_there() {
    let scene = PreparedScene {
        draws: vec![
            full([1.0, 1.0, 1.0, 1.0], Blend::Alpha),
            rect(
                100.0,
                80.0,
                700.0,
                400.0,
                [1.0, 0.0, 0.0, 0.5],
                Blend::Alpha,
                None,
            ),
        ],
        textures: vec![],
    };
    check(&scene, "alpha");
}

#[test]
fn add_and_subtract_weight_the_colour_by_alpha() {
    let scene = PreparedScene {
        draws: vec![
            full([0.5, 0.5, 0.5, 1.0], Blend::Alpha),
            rect(
                0.0,
                0.0,
                480.0,
                544.0,
                [0.4, 0.2, 0.0, 0.5],
                Blend::Add,
                None,
            ),
            rect(
                480.0,
                0.0,
                960.0,
                544.0,
                [0.4, 0.2, 0.0, 0.5],
                Blend::Subtract,
                None,
            ),
        ],
        textures: vec![],
    };
    check(&scene, "add and subtract");
}

#[test]
fn a_texture_is_sampled_by_nearest_texel_and_modulated_by_the_colour() {
    // A 4 x 4 texture of four coloured quadrants.
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            rgba.extend_from_slice(&match (x < 2, y < 2) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 255, 128],
            });
        }
    }
    let scene = PreparedScene {
        draws: vec![
            full([0.1, 0.1, 0.1, 1.0], Blend::Alpha),
            rect(
                200.0,
                100.0,
                600.0,
                400.0,
                [1.0, 1.0, 1.0, 1.0],
                Blend::Alpha,
                Some(0),
            ),
            rect(
                620.0,
                100.0,
                900.0,
                300.0,
                [0.5, 1.0, 0.5, 1.0],
                Blend::Alpha,
                Some(0),
            ),
        ],
        textures: vec![Texture {
            width: 4,
            height: 4,
            rgba,
            linear: false,
        }],
    };
    check(&scene, "texture");
}

#[test]
fn a_linear_texture_is_blended_between_texels_as_the_cpu_does() {
    // A 4 x 4 texture of quadrants, stretched to 400 x 300 pixels so that most samples fall between texel centres.
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            rgba.extend_from_slice(&match (x < 2, y < 2) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 255, 255],
            });
        }
    }
    let scene = PreparedScene {
        draws: vec![
            full([0.1, 0.1, 0.1, 1.0], Blend::Alpha),
            rect(
                200.0,
                100.0,
                600.0,
                400.0,
                [1.0, 1.0, 1.0, 1.0],
                Blend::Alpha,
                Some(0),
            ),
        ],
        textures: vec![Texture {
            width: 4,
            height: 4,
            rgba,
            linear: true,
        }],
    };
    // The GPU's filter weights have 8 fractional bits: a few levels of difference are the hardware's, not the rule's.
    let Some(gpu) = gpu() else { return };
    let cpu = rasterise_scene(&scene);
    let image = gpu.render_image(&scene, 1).unwrap();
    assert_close(&cpu.rgba, &image.rgba, 3, "linear texture");
}

#[test]
fn the_tint_multiplies_the_colour() {
    let mut tinted = full([1.0, 1.0, 1.0, 1.0], Blend::Alpha);
    tinted.tint = [0.25, 0.5, 1.0, 1.0];
    check(
        &PreparedScene {
            draws: vec![tinted],
            textures: vec![],
        },
        "tint",
    );
}

#[test]
fn at_twice_the_size_a_pixel_aligned_scene_is_the_cpu_picture_doubled() {
    let Some(gpu) = gpu() else { return };
    let scene = PreparedScene {
        draws: vec![
            full([0.1, 0.2, 0.3, 1.0], Blend::Alpha),
            rect(
                100.0,
                50.0,
                500.0,
                300.0,
                [1.0, 0.5, 0.0, 0.5],
                Blend::Alpha,
                None,
            ),
        ],
        textures: vec![],
    };
    let cpu = rasterise_scene(&scene);
    let image = gpu.render_image(&scene, 2).unwrap();
    assert_eq!((image.width, image.height), (2 * WIDTH, 2 * HEIGHT));
    let mut doubled = Vec::with_capacity(image.rgba.len());
    for y in 0..2 * HEIGHT {
        for x in 0..2 * WIDTH {
            let at = ((y / 2) * WIDTH + x / 2) * 4;
            doubled.extend_from_slice(&cpu.rgba[at..at + 4]);
        }
    }
    assert_close(&doubled, &image.rgba, 1, "scale 2");
}

#[test]
fn a_size_over_the_texture_limit_is_an_error_not_a_panic() {
    let Some(gpu) = gpu() else { return };
    assert!(gpu
        .render_image(&PreparedScene::default(), 1_000_000)
        .is_err());
    assert!(gpu
        .render_image(&PreparedScene::default(), u32::MAX)
        .is_err());
}

#[test]
fn a_texture_the_gpu_cannot_hold_or_that_does_not_match_its_bytes_is_an_error_not_a_panic() {
    let Some(gpu) = gpu() else { return };
    let limit = gpu.device().limits().max_texture_dimension_2d as usize;
    let scene = |textures: Vec<Texture>, texture: Option<usize>| PreparedScene {
        draws: vec![rect(0.0, 0.0, 10.0, 10.0, [1.0; 4], Blend::Alpha, texture)],
        textures,
    };
    let wide = Texture {
        width: limit + 1,
        height: 1,
        rgba: vec![255; 4 * (limit + 1)],
        linear: false,
    };
    assert!(gpu.render_image(&scene(vec![wide], Some(0)), 1).is_err());
    let short = Texture {
        width: 4,
        height: 4,
        rgba: vec![255; 10],
        linear: false,
    };
    assert!(gpu.render_image(&scene(vec![short], Some(0)), 1).is_err());
    let empty = Texture {
        width: 0,
        height: 4,
        rgba: vec![],
        linear: false,
    };
    assert!(gpu.render_image(&scene(vec![empty], Some(0)), 1).is_err());
    assert!(
        gpu.render_image(&scene(vec![], Some(3)), 1).is_err(),
        "a draw naming a texture that is not there"
    );
}

#[test]
fn the_picture_is_fitted_into_a_window_keeping_its_proportions() {
    // Exactly the picture's shape: the whole window.
    assert_eq!(gpu::fit(1920, 1088), [0.0, 0.0, 1920.0, 1088.0]);
    // Wider than the picture: bars at the sides.
    assert_eq!(gpu::fit(2000, 1088), [40.0, 0.0, 1920.0, 1088.0]);
    // Taller than the picture: bars above and below.
    assert_eq!(gpu::fit(1920, 1200), [0.0, 56.0, 1920.0, 1088.0]);
    // A 4K window: 960:544 is a little wider than 16:9, so the picture is 3811 pixels wide (3811.76 floored).
    assert_eq!(gpu::fit(3840, 2160), [14.0, 0.0, 3811.0, 2160.0]);
    assert_eq!(gpu::fit(0, 100), [0.0; 4]);
}
