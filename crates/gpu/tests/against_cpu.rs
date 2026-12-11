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
            rgba: rgba.into(),
            linear: false,
        }],
    };
    check(&scene, "texture");
}

#[test]
fn a_texture_used_again_is_uploaded_once_and_new_bytes_are_drawn() {
    let Some(gpu) = gpu() else { return };
    let scene = |rgba: [u8; 4]| PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: vec![Texture {
            width: 1,
            height: 1,
            rgba: rgba.to_vec().into(),
            linear: false,
        }],
    };
    let red = scene([255, 0, 0, 255]);
    let pixel = |image: &gpu::Image| image.rgba[..4].to_vec();
    assert_eq!(pixel(&gpu.render_image(&red, 1).unwrap()), [255, 0, 0, 255]);
    let after_first = gpu.texture_uploads();
    // The same decoded texture in later scenes (the decoder hands out the same bytes) is not uploaded again.
    let again = PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: red.textures.clone(),
    };
    for _ in 0..3 {
        assert_eq!(
            pixel(&gpu.render_image(&again, 1).unwrap()),
            [255, 0, 0, 255]
        );
    }
    assert_eq!(gpu.texture_uploads(), after_first);
    // Bytes decoded anew are uploaded, and drawn.
    let blue = scene([0, 0, 255, 255]);
    assert_eq!(
        pixel(&gpu.render_image(&blue, 1).unwrap()),
        [0, 0, 255, 255]
    );
    assert_eq!(gpu.texture_uploads(), after_first + 1);
}

#[test]
fn the_same_bytes_read_as_another_shape_are_drawn_in_that_shape() {
    let Some(gpu) = gpu() else { return };
    let bytes: std::sync::Arc<[u8]> = vec![255, 0, 0, 255, 0, 0, 255, 255].into();
    let scene = |width: usize, height: usize| PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: vec![Texture {
            width,
            height,
            rgba: bytes.clone(),
            linear: false,
        }],
    };
    let top_right = |image: &gpu::Image| image.rgba[(10 * WIDTH + 900) * 4..][..4].to_vec();
    // Red then blue side by side, then the same bytes as a column: red above blue.
    assert_eq!(
        top_right(&gpu.render_image(&scene(2, 1), 1).unwrap()),
        [0, 0, 255, 255]
    );
    assert_eq!(
        top_right(&gpu.render_image(&scene(1, 2), 1).unwrap()),
        [255, 0, 0, 255]
    );
}

#[test]
fn uploads_over_the_byte_budget_let_the_oldest_go() {
    let Some(gpu) = gpu() else { return };
    gpu.set_upload_budget(16);
    let scene = |rgba: &std::sync::Arc<[u8]>| PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: vec![Texture {
            width: 1,
            height: 1,
            rgba: rgba.clone(),
            linear: false,
        }],
    };
    let textures: Vec<std::sync::Arc<[u8]>> = (0..5u8).map(|i| vec![i, 0, 0, 255].into()).collect();
    for t in &textures {
        gpu.render_image(&scene(t), 1).unwrap();
    }
    assert!(
        gpu.uploaded_bytes() <= 16,
        "{} bytes kept",
        gpu.uploaded_bytes()
    );
    // The first one was let go: drawing it again uploads it again.
    let before = gpu.texture_uploads();
    gpu.render_image(&scene(&textures[0]), 1).unwrap();
    assert_eq!(gpu.texture_uploads(), before + 1);
}

#[test]
fn a_lower_budget_lets_uploads_go_at_once_and_a_failed_scene_keeps_to_it() {
    let Some(gpu) = gpu() else { return };
    let texture = |i: u8| Texture {
        width: 1,
        height: 1,
        rgba: vec![i, 0, 0, 255].into(),
        linear: false,
    };
    let scene = |textures: Vec<Texture>| PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures,
    };
    for i in 0..4 {
        gpu.render_image(&scene(vec![texture(i)]), 1).unwrap();
    }
    assert_eq!(gpu.uploaded_bytes(), 16);
    gpu.set_upload_budget(8);
    assert!(
        gpu.uploaded_bytes() <= 8,
        "{} bytes kept",
        gpu.uploaded_bytes()
    );
    // Scenes whose last texture cannot be drawn: the ones uploaded before it still keep to the budget.
    let broken = Texture {
        width: 2,
        height: 2,
        rgba: vec![0; 4].into(),
        linear: false,
    };
    for i in 10..14 {
        assert!(gpu
            .render_image(&scene(vec![texture(i), broken.clone()]), 1)
            .is_err());
    }
    assert!(
        gpu.uploaded_bytes() <= 8,
        "{} bytes kept",
        gpu.uploaded_bytes()
    );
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
            rgba: rgba.into(),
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
        rgba: vec![255; 4 * (limit + 1)].into(),
        linear: false,
    };
    assert!(gpu.render_image(&scene(vec![wide], Some(0)), 1).is_err());
    let short = Texture {
        width: 4,
        height: 4,
        rgba: vec![255; 10].into(),
        linear: false,
    };
    assert!(gpu.render_image(&scene(vec![short], Some(0)), 1).is_err());
    let empty = Texture {
        width: 0,
        height: 4,
        rgba: vec![].into(),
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

// The colour buffers kept on the GPU, against the CPU rasteriser drawing onto a transparent picture.

use gpu::GpuBuffer;
use render::{rasterise_onto, Picture, StencilTest};

fn buffer(gpu: &Gpu) -> GpuBuffer {
    gpu.new_buffer(WIDTH as u32, HEIGHT as u32, 1).unwrap()
}

/// The scenes drawn one after another onto a buffer by each backend, compared with every channel.
fn check_buffer(scenes: &[PreparedScene], what: &str) {
    let Some(gpu) = gpu() else { return };
    let target = buffer(&gpu);
    let mut cpu = Picture::transparent(WIDTH, HEIGHT);
    for scene in scenes {
        gpu.draw_onto(&target, scene, &[]).unwrap();
        cpu = rasterise_onto(scene, cpu);
    }
    let image = gpu.read_buffer(&target).unwrap();
    assert_close(&cpu.rgba, &image.rgba, 2, what);
}

#[test]
fn a_new_buffer_is_transparent_black() {
    let Some(gpu) = gpu() else { return };
    let image = gpu.read_buffer(&buffer(&gpu)).unwrap();
    assert!(image.rgba.iter().all(|b| *b == 0));
}

#[test]
fn a_buffer_keeps_the_coverage_of_what_is_drawn_into_it() {
    let scene = PreparedScene {
        draws: vec![
            rect(
                100.0,
                100.0,
                500.0,
                400.0,
                [0.9, 0.2, 0.1, 0.5],
                Blend::Alpha,
                None,
            ),
            rect(
                300.0,
                50.0,
                700.0,
                300.0,
                [0.1, 0.8, 0.9, 0.5],
                Blend::Alpha,
                None,
            ),
            rect(
                0.0,
                0.0,
                200.0,
                200.0,
                [0.5, 0.5, 0.5, 0.4],
                Blend::Add,
                None,
            ),
            rect(
                150.0,
                150.0,
                350.0,
                350.0,
                [0.5, 0.5, 0.5, 0.4],
                Blend::Subtract,
                None,
            ),
        ],
        textures: vec![],
    };
    check_buffer(&[scene], "coverage");
}

#[test]
fn a_fill_replaces_what_the_buffer_held_and_the_next_scene_adds_to_the_rest() {
    let first = PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0, 0.0, 0.0, 1.0],
            Blend::Alpha,
            None,
        )],
        textures: vec![],
    };
    let second = PreparedScene {
        draws: vec![
            rect(
                200.0,
                100.0,
                600.0,
                400.0,
                [0.0, 0.0, 0.0, 0.0],
                Blend::Replace,
                None,
            ),
            rect(
                300.0,
                200.0,
                400.0,
                300.0,
                [0.0, 1.0, 0.0, 0.5],
                Blend::Alpha,
                None,
            ),
        ],
        textures: vec![],
    };
    check_buffer(&[first, second], "fill");
}

fn stencilled(draw: PreparedDraw, test: StencilTest) -> PreparedDraw {
    PreparedDraw {
        stencil: Some(test),
        ..draw
    }
}

#[test]
fn the_stencil_test_and_its_operations_are_the_cpu_rasterisers() {
    let test = |func, stencil_fail, depth_pass, reference| StencilTest {
        func,
        stencil_fail,
        depth_pass,
        compare_mask: 0xff,
        write_mask: 0xff,
        reference,
    };
    // A shape written to the stencil (REPLACE with reference 3), then draws under every comparison, which each
    // see 3 inside the shape and 0 outside, and increment or invert what they pass or fail.
    for func in 0..=7 {
        let draws = vec![
            stencilled(
                rect(
                    100.0,
                    100.0,
                    500.0,
                    400.0,
                    [0.0, 0.0, 0.0, 0.0],
                    Blend::Alpha,
                    None,
                ),
                test(7, 0, 2, 3),
            ),
            stencilled(
                rect(
                    0.0,
                    0.0,
                    960.0,
                    544.0,
                    [0.2, 0.9, 0.3, 1.0],
                    Blend::Alpha,
                    None,
                ),
                test(func, 3, 6, 2),
            ),
            stencilled(
                rect(
                    0.0,
                    0.0,
                    960.0,
                    544.0,
                    [0.9, 0.1, 0.1, 0.5],
                    Blend::Alpha,
                    None,
                ),
                test(func, 5, 3, 4),
            ),
        ];
        check_buffer(
            &[PreparedScene {
                draws,
                textures: vec![],
            }],
            &format!("stencil function {func}"),
        );
    }
}

#[test]
fn the_stencil_starts_at_zero_in_every_scene() {
    let toggle = |reference| {
        stencilled(
            rect(0.0, 0.0, 960.0, 544.0, [0.0; 4], Blend::Alpha, None),
            StencilTest {
                func: 7,
                stencil_fail: 0,
                depth_pass: 2,
                compare_mask: 0xff,
                write_mask: 0xff,
                reference,
            },
        )
    };
    let equal_zero = |colour| {
        stencilled(
            rect(0.0, 0.0, 960.0, 544.0, colour, Blend::Alpha, None),
            StencilTest {
                func: 2,
                stencil_fail: 0,
                depth_pass: 0,
                compare_mask: 0xff,
                write_mask: 0xff,
                reference: 0,
            },
        )
    };
    let first = PreparedScene {
        draws: vec![toggle(1), equal_zero([1.0, 0.0, 0.0, 1.0])],
        textures: vec![],
    };
    // Nothing is left of the first scene's stencil: the second draws where it would not have.
    let second = PreparedScene {
        draws: vec![equal_zero([0.0, 0.0, 1.0, 1.0])],
        textures: vec![],
    };
    check_buffer(&[first, second], "stencil per scene");
}

#[test]
fn a_buffer_read_as_a_texture_is_its_picture_with_transparent_black_where_it_is_smaller() {
    let Some(gpu) = gpu() else { return };
    let source = buffer(&gpu);
    let painted = PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [0.8, 0.3, 0.1, 1.0],
            Blend::Alpha,
            None,
        )],
        textures: vec![],
    };
    gpu.draw_onto(&source, &painted, &[]).unwrap();
    // A 1024 x 1024 texture of a 960 x 544 buffer, drawn over the whole of another buffer.
    let texture = gpu.resolve(&source, 1024, 1024).unwrap();
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let reader = PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            1024.0,
            1024.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: vec![Texture {
            width: 1,
            height: 1,
            rgba: vec![0; 4].into(),
            linear: false,
        }],
    };
    let target = buffer(&gpu);
    gpu.draw_onto(&target, &reader, &[(0, &view)]).unwrap();
    let image = gpu.read_buffer(&target).unwrap();
    // The reader maps uv 0..1 of its 1024 square to 1024 pixels of the 960 x 544 target, and the texture's top
    // left 960 x 544 is painted, so the buffer shows the painted colour all over.
    let at = |x: usize, y: usize| &image.rgba[(y * WIDTH + x) * 4..][..4];
    assert!(
        at(10, 10)[0] > 200 && at(10, 10)[3] == 255,
        "{:?}",
        at(10, 10)
    );
}

#[test]
fn reading_back_a_picture_over_the_buffer_limit_is_an_error_not_a_panic() {
    let Some(gpu) = gpu() else { return };
    // 4 bytes a pixel, rows padded to 256: more than any device's buffer limit allows in one staging buffer.
    let limit = gpu.device().limits().max_buffer_size;
    let width = 16384u32;
    let height = u32::try_from(limit / u64::from(width * 4) + 1).unwrap();
    let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    assert!(gpu.read_image(&texture, width, height).is_err());
}

/// Every pixel of a picture repeated `scale` times across and down.
fn enlarged(picture: &Picture, scale: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(picture.rgba.len() * scale * scale);
    for y in 0..picture.height {
        let row: Vec<u8> = (0..picture.width)
            .flat_map(|x| {
                let at = (y * picture.width + x) * 4;
                std::iter::repeat_n(picture.rgba[at..at + 4].to_vec(), scale).flatten()
            })
            .collect();
        for _ in 0..scale {
            out.extend_from_slice(&row);
        }
    }
    out
}

#[test]
fn a_buffer_at_two_and_four_times_is_the_cpu_picture_enlarged_where_the_scene_is_pixel_aligned() {
    let Some(gpu) = gpu() else { return };
    let test = |func, reference| StencilTest {
        func,
        stencil_fail: 0,
        depth_pass: 2,
        compare_mask: 0xff,
        write_mask: 0xff,
        reference,
    };
    // Whole-pixel rectangles under alpha, add, subtract and a fill, with a stencil shape, over two scenes.
    let first = PreparedScene {
        draws: vec![
            rect(
                100.0,
                100.0,
                500.0,
                400.0,
                [0.9, 0.2, 0.1, 0.5],
                Blend::Alpha,
                None,
            ),
            stencilled(
                rect(200.0, 150.0, 600.0, 450.0, [0.0; 4], Blend::Alpha, None),
                test(7, 1),
            ),
            stencilled(
                rect(
                    0.0,
                    0.0,
                    960.0,
                    544.0,
                    [0.2, 0.9, 0.3, 0.6],
                    Blend::Add,
                    None,
                ),
                test(2, 1),
            ),
        ],
        textures: vec![],
    };
    let second = PreparedScene {
        draws: vec![
            rect(
                300.0,
                50.0,
                700.0,
                300.0,
                [0.5, 0.5, 0.5, 0.4],
                Blend::Subtract,
                None,
            ),
            rect(400.0, 200.0, 440.0, 240.0, [0.0; 4], Blend::Replace, None),
        ],
        textures: vec![],
    };
    let mut cpu = Picture::transparent(WIDTH, HEIGHT);
    for scene in [&first, &second] {
        cpu = rasterise_onto(scene, cpu);
    }
    for scale in [2u32, 4] {
        let target = gpu.new_buffer(WIDTH as u32, HEIGHT as u32, scale).unwrap();
        for scene in [&first, &second] {
            gpu.draw_onto(&target, scene, &[]).unwrap();
        }
        let image = gpu.read_buffer(&target).unwrap();
        assert_eq!(
            (image.width, image.height),
            (WIDTH * scale as usize, HEIGHT * scale as usize)
        );
        assert_close(
            &enlarged(&cpu, scale as usize),
            &image.rgba,
            2,
            &format!("at {scale} times"),
        );
    }
}

#[test]
fn a_buffer_read_as_a_texture_keeps_its_scale() {
    let Some(gpu) = gpu() else { return };
    let source = gpu.new_buffer(WIDTH as u32, HEIGHT as u32, 4).unwrap();
    let painted = PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            480.0,
            544.0,
            [0.8, 0.3, 0.1, 1.0],
            Blend::Alpha,
            None,
        )],
        textures: vec![],
    };
    gpu.draw_onto(&source, &painted, &[]).unwrap();
    let texture = gpu.resolve(&source, 1024, 1024).unwrap();
    // 1024 game pixels at four times each.
    assert_eq!((texture.width(), texture.height()), (4096, 4096));
}

#[test]
fn a_buffer_rescaled_keeps_its_picture_and_its_alpha() {
    let Some(gpu) = gpu() else { return };
    let small = gpu.new_buffer(WIDTH as u32, HEIGHT as u32, 1).unwrap();
    let scene = PreparedScene {
        draws: vec![
            rect(
                100.0,
                100.0,
                500.0,
                400.0,
                [0.9, 0.2, 0.1, 0.5],
                Blend::Alpha,
                None,
            ),
            rect(
                300.0,
                50.0,
                700.0,
                300.0,
                [0.1, 0.8, 0.9, 1.0],
                Blend::Alpha,
                None,
            ),
        ],
        textures: vec![],
    };
    gpu.draw_onto(&small, &scene, &[]).unwrap();
    let big = gpu.rescaled(&small, 2).unwrap();
    assert_eq!(big.size(), (2 * WIDTH as u32, 2 * HEIGHT as u32));
    let (a, b) = (
        gpu.read_buffer(&small).unwrap(),
        gpu.read_buffer(&big).unwrap(),
    );
    // Away from edges every pixel of the small picture is the four pixels of the big one.
    for (x, y) in [(150usize, 150usize), (400, 120), (600, 250), (20, 20)] {
        let from = &a.rgba[(y * WIDTH + x) * 4..][..4];
        let to = &b.rgba[((2 * y) * (2 * WIDTH) + 2 * x) * 4..][..4];
        assert_close(from, to, 2, &format!("pixel {x},{y}"));
    }
}

#[test]
fn the_largest_scale_fits_the_texture_limit_and_a_resolved_texture_can_be_read_back() {
    let Some(gpu) = gpu() else { return };
    let limit = gpu.device().limits().max_texture_dimension_2d;
    let top = gpu.max_scale();
    assert!(top >= 1 && top * WIDTH as u32 <= limit && top * HEIGHT as u32 <= limit);
    assert!(gpu
        .new_buffer(WIDTH as u32, HEIGHT as u32, top + limit)
        .is_err());
    let source = buffer(&gpu);
    let texture = gpu.resolve(&source, 64, 64).unwrap();
    let image = gpu.read_image(&texture, 64, 64).unwrap();
    assert_eq!((image.width, image.height), (64, 64));
}

/// The redrawn text atlases are 4096 x 4096 (64 MiB): the game switches between several, and uploading one again
/// each time it comes back is a pause.
#[test]
fn several_large_atlases_stay_uploaded_also_when_unused_for_a_while() {
    let Some(gpu) = gpu() else { return };
    let scene = |texture: &Texture| PreparedScene {
        draws: vec![rect(
            0.0,
            0.0,
            960.0,
            544.0,
            [1.0; 4],
            Blend::Alpha,
            Some(0),
        )],
        textures: vec![texture.clone()],
    };
    let atlases: Vec<Texture> = (0..3u8)
        .map(|i| Texture {
            width: 4096,
            height: 4096,
            rgba: vec![i; 4096 * 4096 * 4].into(),
            linear: true,
        })
        .collect();
    for atlas in &atlases {
        gpu.render_image(&scene(atlas), 1).unwrap();
    }
    let uploads = gpu.texture_uploads();
    gpu.render_image(&scene(&atlases[0]), 1).unwrap();
    assert_eq!(gpu.texture_uploads(), uploads, "all three are kept");
    let small = Texture {
        width: 1,
        height: 1,
        rgba: vec![255; 4].into(),
        linear: false,
    };
    for _ in 0..150 {
        gpu.render_image(&scene(&small), 1).unwrap();
    }
    let uploads = gpu.texture_uploads();
    gpu.render_image(&scene(&atlases[1]), 1).unwrap();
    assert_eq!(gpu.texture_uploads(), uploads, "kept while unused");
}

/// The game reads some buffers as textures several times a frame: a new 4096 x 4096 texture each time, cleared and
/// then copied into, was more than the GPU kept up with.
#[test]
fn a_buffer_read_again_at_the_same_size_reuses_its_texture_with_the_new_picture() {
    let Some(gpu) = gpu() else { return };
    let source = buffer(&gpu);
    let paint = |colour| PreparedScene {
        draws: vec![rect(0.0, 0.0, 960.0, 544.0, colour, Blend::Alpha, None)],
        textures: vec![],
    };
    gpu.draw_onto(&source, &paint([1.0, 0.0, 0.0, 1.0]), &[])
        .unwrap();
    let first = gpu.resolve(&source, 1024, 1024).unwrap();
    gpu.draw_onto(&source, &paint([0.0, 0.0, 1.0, 1.0]), &[])
        .unwrap();
    let second = gpu.resolve(&source, 1024, 1024).unwrap();
    assert_eq!(first, second, "the same texture");
    let image = gpu.read_image(&second, 1024, 1024).unwrap();
    assert_eq!(&image.rgba[..4], &[0, 0, 255, 255]);
    // Where the texture is larger than the buffer it stays transparent black.
    assert_eq!(&image.rgba[(1000 * 1024 + 10) * 4..][..4], &[0, 0, 0, 0]);
    // Another size is another texture.
    let other = gpu.resolve(&source, 512, 512).unwrap();
    assert_eq!((other.width(), other.height()), (512, 512));
}

/// The sizes a buffer is read at come from the game: only the last few are kept.
#[test]
fn a_buffer_read_at_many_sizes_keeps_only_the_last_ones() {
    let Some(gpu) = gpu() else { return };
    let source = buffer(&gpu);
    let read = |height| gpu.resolve(&source, 64, height).unwrap();
    let (first, second) = (read(1), read(2));
    for height in 3..=4 {
        read(height);
    }
    // Used again, so it is no longer the oldest.
    assert_eq!(read(1), first);
    read(5);
    assert_eq!(read(1), first, "used recently: kept");
    assert_ne!(read(2), second, "the least recently used: dropped");
}
