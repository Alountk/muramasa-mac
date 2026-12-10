use kernel::{ContextState, DrawCall, VertexAttribute, VertexLayout, VertexStream};
use loader::Memory;
use render::*;

const DATA: u32 = 0x7000_0000;
const FAN: u32 = 0x1000_0000;
const STRIP: u32 = 0x0c00_0000;
const TRIANGLES: u32 = 0;

fn memory() -> Memory {
    let mut m = Memory::new();
    m.map(DATA, 0x4000).unwrap();
    m
}

/// Interleaved vertices: position F32x2 (register 0), colour U8Nx4 (register 4), texture coordinates F32x2
/// (register 8): stride 16.
fn vertices(v: &[([f32; 2], [u8; 4], [f32; 2])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (p, c, uv) in v {
        out.extend(p[0].to_le_bytes());
        out.extend(p[1].to_le_bytes());
        out.extend(c);
        out.extend(uv[0].to_le_bytes());
        out.extend(uv[1].to_le_bytes());
    }
    out
}

fn layout() -> VertexLayout {
    let attribute = |offset, format, count, reg| VertexAttribute {
        stream_index: 0,
        offset,
        format,
        component_count: count,
        reg_index: reg,
    };
    VertexLayout {
        attributes: vec![
            attribute(0, 9, 2, 0),
            attribute(8, 4, 4, 4),
            attribute(12, 9, 2, 8),
        ],
        streams: vec![VertexStream {
            stride: 20,
            index_source: 0,
        }],
    }
}

/// Column-major matrix floats (identity scaled to the screen: x and y pass through as normalised coordinates), the
/// texture-coordinate scale and a tint.
fn uniforms(uv_scale: [f32; 2], tint: [f32; 4]) -> Vec<u8> {
    let mut f = [0.0f32; 22];
    f[0] = 1.0;
    f[5] = 1.0;
    f[10] = 1.0;
    f[15] = 1.0;
    f[16] = uv_scale[0];
    f[17] = uv_scale[1];
    f[18..22].copy_from_slice(&tint);
    f.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn draw(
    primitive: u32,
    indices: &[u32],
    data: Vec<u8>,
    uniforms: Vec<u8>,
    texture: Option<[u32; 4]>,
) -> DrawCall {
    let mut state = ContextState::default();
    state.fragment_textures[0] = texture;
    DrawCall {
        primitive,
        index_format: 0,
        index_data: 0,
        index_count: indices.len() as u32,
        state,
        vertex_program_header: 0,
        fragment_program_header: 0,
        vertex_layout: layout(),
        indices: indices.to_vec(),
        stream_data: vec![data],
        vertex_uniforms: uniforms,
        fragment_uniforms: Vec::new(),
    }
}

const WHITE: [u8; 4] = [255; 4];

/// A quad covering the whole screen (normalised coordinates -1..1), as four vertices.
fn full_quad(colour: [u8; 4]) -> Vec<u8> {
    vertices(&[
        ([-1.0, 1.0], colour, [0.0, 0.0]),
        ([-1.0, -1.0], colour, [0.0, 1.0]),
        ([1.0, -1.0], colour, [1.0, 1.0]),
        ([1.0, 1.0], colour, [1.0, 0.0]),
    ])
}

#[test]
fn an_empty_scene_is_an_opaque_black_screen() {
    let p = render_scene(&[], &memory());
    assert_eq!((p.width, p.height), (WIDTH, HEIGHT));
    assert_eq!(p.pixel(0, 0), [0, 0, 0, 255]);
    assert_eq!(p.pixel(959, 543), [0, 0, 0, 255]);
}

#[test]
fn a_fan_covers_the_screen_through_the_default_viewport() {
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([255, 0, 0, 255]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let p = render_scene(&[d], &memory());
    for (x, y) in [(0, 0), (480, 272), (959, 543), (10, 530)] {
        assert_eq!(p.pixel(x, y), [255, 0, 0, 255], "at {x},{y}");
    }
}

#[test]
fn the_viewport_of_the_draw_places_the_geometry() {
    let mut d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([0, 255, 0, 255]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    // A viewport that maps the quad to the left half of the screen: x 0..480, full height.
    d.state.viewport = Some([240.0, 240.0, 272.0, -272.0, 0.0, 1.0]);
    let p = render_scene(&[d], &memory());
    assert_eq!(p.pixel(100, 100), [0, 255, 0, 255]);
    assert_eq!(p.pixel(700, 100), [0, 0, 0, 255]);
}

#[test]
fn strips_and_lists_make_the_same_quad_as_fans() {
    let quad = |primitive, indices: &[u32]| {
        let d = draw(
            primitive,
            indices,
            full_quad([0, 0, 255, 255]),
            uniforms([0.0, 0.0], [1.0; 4]),
            None,
        );
        render_scene(&[d], &memory())
    };
    let fan = quad(FAN, &[0, 1, 2, 3]);
    assert_eq!(quad(STRIP, &[0, 1, 3, 2]), fan);
    assert_eq!(quad(TRIANGLES, &[0, 1, 2, 0, 2, 3]), fan);
}

#[test]
fn a_primitive_that_is_not_triangles_draws_nothing() {
    let d = draw(
        0x0400_0000,
        &[0, 1, 2, 3],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    assert_eq!(render_scene(&[d], &memory()), Picture::black());
}

#[test]
fn winding_does_not_matter() {
    let a = draw(
        TRIANGLES,
        &[0, 1, 2, 0, 2, 3],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let b = draw(
        TRIANGLES,
        &[2, 1, 0, 3, 2, 0],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    assert_eq!(render_scene(&[a], &memory()), render_scene(&[b], &memory()));
}

#[test]
fn the_tint_alpha_blends_over_what_is_there() {
    let background = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([200, 0, 0, 255]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let overlay = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([0, 0, 200, 255]),
        uniforms([0.0, 0.0], [1.0, 1.0, 1.0, 0.5]),
        None,
    );
    let p = render_scene(&[background, overlay], &memory());
    // Half of each: (200*0 + 200*0.5, 0, 200*0.5 + 0).
    assert_eq!(p.pixel(100, 100), [100, 0, 100, 255]);
}

#[test]
fn a_zero_alpha_draw_leaves_the_screen_alone() {
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([255, 255, 255, 0]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    assert_eq!(render_scene(&[d], &memory()), Picture::black());
}

#[test]
fn a_matrix_scales_and_moves_the_geometry() {
    // Half-size quad moved right: x' = 0.5 x + 0.5 puts it on 0..1 in x, so the right half of the screen.
    let mut f: Vec<f32> = uniforms([0.0, 0.0], [1.0; 4])
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    f[0] = 0.5;
    f[12] = 0.5;
    let u: Vec<u8> = f.iter().flat_map(|x| x.to_le_bytes()).collect();
    let d = draw(FAN, &[0, 1, 2, 3], full_quad(WHITE), u, None);
    let p = render_scene(&[d], &memory());
    assert_eq!(p.pixel(700, 272), [255, 255, 255, 255]);
    assert_eq!(p.pixel(240, 272), [0, 0, 0, 255]);
}

/// A 4 x 4 swizzled BC3 texture of one block: opaque colour `c0` everywhere.
fn solid_texture(m: &mut Memory, colour565: u16) -> [u32; 4] {
    let mut block = vec![255u8, 0, 0, 0, 0, 0, 0, 0];
    block.extend(colour565.to_le_bytes());
    block.extend(0u16.to_le_bytes());
    block.extend([0u8; 4]);
    m.write(DATA, &block).unwrap();
    [1 << 31, (7 << 24) | (2 << 16) | 2, DATA, 0]
}

#[test]
fn a_texture_is_sampled_by_the_scaled_coordinates_and_modulated_by_the_colour() {
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800); // red
                                               // Texture coordinates in texels (0..4) scaled by 1/4 to 0..1.
    let q = vertices(&[
        ([-1.0, 1.0], [255, 255, 255, 255], [0.0, 0.0]),
        ([-1.0, -1.0], [255, 255, 255, 255], [0.0, 4.0]),
        ([1.0, -1.0], [255, 255, 255, 255], [4.0, 4.0]),
        ([1.0, 1.0], [255, 255, 255, 255], [4.0, 0.0]),
    ]);
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        q,
        uniforms([0.25, 0.25], [1.0, 1.0, 1.0, 1.0]),
        Some(words),
    );
    let p = render_scene(&[d], &m);
    assert_eq!(p.pixel(480, 272), [255, 0, 0, 255]);
    // A half-grey vertex colour halves it.
    let q = vertices(&[
        ([-1.0, 1.0], [128, 128, 128, 255], [0.0, 0.0]),
        ([-1.0, -1.0], [128, 128, 128, 255], [0.0, 4.0]),
        ([1.0, -1.0], [128, 128, 128, 255], [4.0, 4.0]),
        ([1.0, 1.0], [128, 128, 128, 255], [4.0, 0.0]),
    ]);
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        q,
        uniforms([0.25, 0.25], [1.0; 4]),
        Some(words),
    );
    let p = render_scene(&[d], &m);
    assert_eq!(p.pixel(480, 272)[0], 128);
}

#[test]
fn a_zero_coordinate_scale_means_the_draw_does_not_sample_its_texture() {
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([0, 255, 0, 255]),
        uniforms([0.0, 0.0], [1.0; 4]),
        Some(words),
    );
    assert_eq!(render_scene(&[d], &m).pixel(480, 272), [0, 255, 0, 255]);
}

#[test]
fn a_program_with_only_a_matrix_samples_its_texture_by_the_coordinates_as_given() {
    // The text draws of the game (vertex program 81425c8c) pass 16 uniform floats, the matrix alone: no coordinate
    // scale and no tint. The coordinates are then used as they are and the tint is white.
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800); // red
    let mut matrix = uniforms([0.0, 0.0], [0.0; 4]);
    matrix.truncate(64);
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([255, 255, 255, 255]),
        matrix,
        Some(words),
    );
    assert_eq!(render_scene(&[d], &m).pixel(480, 272), [255, 0, 0, 255]);
}

#[test]
fn uniforms_that_stop_inside_the_coordinate_scale_do_not_sample() {
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let mut partial = uniforms([0.0, 0.0], [0.0; 4]);
    partial.truncate(68); // the matrix and the first scale float only
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([0, 255, 0, 255]),
        partial,
        Some(words),
    );
    assert_eq!(render_scene(&[d], &m).pixel(480, 272), [0, 255, 0, 255]);
}

#[test]
fn every_row_is_drawn_where_it_belongs_whichever_thread_draws_it() {
    // The picture is drawn in bands of rows on several threads; a gradient down the whole screen shows a band
    // that starts at the wrong row, repeats one or leaves a gap, whatever the number of threads.
    let m = memory();
    let (top, bottom) = ([0, 0, 0, 255], [255, 0, 0, 255]);
    let q = vertices(&[
        ([-1.0, 1.0], top, [0.0, 0.0]),
        ([-1.0, -1.0], bottom, [0.0, 1.0]),
        ([1.0, -1.0], bottom, [1.0, 1.0]),
        ([1.0, 1.0], top, [1.0, 0.0]),
    ]);
    let d = draw(FAN, &[0, 1, 2, 3], q, uniforms([0.0, 0.0], [1.0; 4]), None);
    let p = render_scene(&[d], &m);
    let mut previous = 0u8;
    for y in 0..p.height {
        let expected = 255.0 * (y as f32 + 0.5) / p.height as f32;
        for x in [0, p.width / 2, p.width - 1] {
            let red = p.pixel(x, y)[0];
            assert!(
                (f32::from(red) - expected).abs() <= 1.5,
                "row {y} column {x}: {red} for {expected}"
            );
        }
        assert!(
            p.pixel(10, y)[0] >= previous,
            "row {y} is darker than the one above"
        );
        previous = p.pixel(10, y)[0];
    }
}

#[test]
fn a_transparent_pixel_with_a_nan_colour_channel_still_goes_through_the_blend() {
    // The shortcut for alpha 0 must not skip a NaN colour: `NaN * 0` is NaN, which the blend writes as 0.
    let m = memory();
    let mut layout = layout();
    // Colour as four F32 components (register 4) instead of U8N: stride 8 + 16 + 8.
    layout.attributes[1].format = 9;
    layout.streams[0].stride = 32;
    layout.attributes[2].offset = 24;
    let mut data = Vec::new();
    for ([x, y], uv) in [
        ([-1.0f32, 1.0], [0.0f32, 0.0]),
        ([-1.0, -1.0], [0.0, 1.0]),
        ([1.0, -1.0], [1.0, 1.0]),
        ([1.0, 1.0], [1.0, 0.0]),
    ] {
        for v in [x, y, f32::NAN, 0.0, 0.0, 0.0, uv[0], uv[1]] {
            data.extend(v.to_le_bytes());
        }
    }
    let mut d = draw(
        FAN,
        &[0, 1, 2, 3],
        data,
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    d.vertex_layout = layout;
    let white = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let p = render_scene(&[white, d], &m);
    assert_eq!(p.pixel(480, 272), [0, 255, 255, 255]);
}

#[test]
fn a_draw_with_an_unreadable_texture_or_missing_vertices_is_skipped_without_panicking() {
    let m = memory();
    let words = [1 << 31, (7 << 24) | (2 << 16) | 2, 0x1000_0000, 0];
    // The texture cannot be read: the draw is drawn untextured.
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([0, 0, 255, 255]),
        uniforms([1.0, 1.0], [1.0; 4]),
        Some(words),
    );
    assert_eq!(render_scene(&[d], &m).pixel(480, 272), [0, 0, 255, 255]);
    // Indices past the stream data drop only the triangles that use them: (0, 1, 2) is still drawn, (0, 2, 99) is not.
    let d = draw(
        FAN,
        &[0, 1, 2, 99],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let p = render_scene(&[d], &m);
    assert_eq!(p.pixel(100, 100), [255, 255, 255, 255]);
    assert_eq!(p.pixel(860, 100), [0, 0, 0, 255]);
    // No vertex data at all.
    let mut d = draw(
        FAN,
        &[0, 1, 2],
        Vec::new(),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    d.stream_data = vec![Vec::new()];
    assert_eq!(render_scene(&[d], &m), Picture::black());
}

#[test]
fn pixels_on_the_shared_diagonal_of_two_triangles_are_blended_once() {
    // A quad mapped to the 4 x 4 pixels at the top-left corner: the diagonal runs through the pixel centres.
    let mut d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0, 1.0, 1.0, 0.5]),
        None,
    );
    d.state.viewport = Some([2.0, 2.0, 2.0, -2.0, 0.0, 1.0]);
    let p = render_scene(&[d], &memory());
    for i in 0..4 {
        assert_eq!(p.pixel(i, i), [128, 128, 128, 255], "diagonal pixel {i}");
        assert_eq!(
            p.pixel(3 - i, i),
            [128, 128, 128, 255],
            "anti-diagonal pixel {i}"
        );
    }
    assert_eq!(p.pixel(4, 4), [0, 0, 0, 255]);
}

#[test]
fn a_disabled_viewport_is_not_applied() {
    let mut d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad(WHITE),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    d.state.viewport = Some([2.0, 2.0, 2.0, -2.0, 0.0, 1.0]);
    d.state.viewport_mode = 0x10000;
    // The set viewport would shrink the quad to 4 x 4 pixels; disabled, the default one covers the screen.
    assert_eq!(
        render_scene(&[d], &memory()).pixel(480, 272),
        [255, 255, 255, 255]
    );
}

/// A GXP program of two instructions whose last one is `last` (low word, high word), at `at` in `m`.
fn program(m: &mut Memory, at: u32, last: [u32; 2]) {
    let code = 0x70u32;
    let size = code + 16;
    let mut bytes = vec![0u8; size as usize];
    bytes[..4].copy_from_slice(b"GXP\0");
    let mut put =
        |word: usize, v: u32| bytes[word * 4..word * 4 + 4].copy_from_slice(&v.to_le_bytes());
    put(2, size);
    put(15, 2);
    put(16, code - 0x40);
    put(26, size - 0x68);
    let mut bytes_with_code = bytes;
    bytes_with_code[code as usize + 8..code as usize + 12].copy_from_slice(&last[0].to_le_bytes());
    bytes_with_code[code as usize + 12..code as usize + 16].copy_from_slice(&last[1].to_le_bytes());
    m.write(at, &bytes_with_code).unwrap();
}

/// A grey background, then a grey half-transparent quad drawn with the program at `header`: the centre pixel.
fn blended_centre(last: Option<[u32; 2]>) -> u8 {
    let mut m = memory();
    let header = DATA + 0x1000;
    if let Some(last) = last {
        program(&mut m, header, last);
    }
    let background = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([100, 100, 100, 255]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let mut quad = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad([200, 200, 200, 128]),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    quad.fragment_program_header = if last.is_some() { header } else { 0 };
    render_scene(&[background, quad], &m).pixel(480, 272)[0]
}

#[test]
fn a_program_ending_in_the_v1_word_alpha_blends() {
    assert_eq!(blended_centre(Some([0x6000_0000, 0x81a0_0d21])), 150);
}

#[test]
fn a_program_ending_in_the_v0_word_adds_its_colour_weighted_by_alpha() {
    assert_eq!(blended_centre(Some([0x6000_0000, 0x81a0_0c21])), 200);
}

#[test]
fn a_program_ending_in_the_v2_word_subtracts_its_colour_weighted_by_alpha() {
    assert_eq!(blended_centre(Some([0x6005_0000, 0x81a0_0c21])), 0);
}

#[test]
fn an_unknown_or_unreadable_program_alpha_blends() {
    assert_eq!(blended_centre(Some([0x1234_5678, 0x9abc_def0])), 150);
    assert_eq!(blended_centre(None), 150);
    // A header address that is not mapped.
    let mut m = memory();
    assert_eq!(program_blend(&m, 0x1000_0000), Blend::Alpha);
    // A program whose size runs past the mapped memory.
    m.write(DATA, b"GXP\0").unwrap();
    m.write(DATA + 8, &0x00ff_ffffu32.to_le_bytes()).unwrap();
    assert_eq!(program_blend(&m, DATA), Blend::Alpha);
}

#[test]
fn a_prepared_scene_holds_the_shaded_triangles_and_decodes_each_texture_once() {
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let quad = || {
        vertices(&[
            ([-1.0, 1.0], [255, 255, 255, 255], [0.0, 0.0]),
            ([-1.0, -1.0], [255, 255, 255, 255], [0.0, 4.0]),
            ([1.0, -1.0], [255, 255, 255, 255], [4.0, 4.0]),
            ([1.0, 1.0], [255, 255, 255, 255], [4.0, 0.0]),
        ])
    };
    let sampled = || {
        draw(
            FAN,
            &[0, 1, 2, 3],
            quad(),
            uniforms([0.25, 0.25], [1.0; 4]),
            Some(words),
        )
    };
    let flat = draw(
        FAN,
        &[0, 1, 2, 3],
        quad(),
        uniforms([0.0, 0.0], [1.0; 4]),
        None,
    );
    let scene = prepare_scene(&[sampled(), flat.clone(), sampled()], &m);
    assert_eq!(scene.draws.len(), 3);
    assert_eq!(scene.textures.len(), 1, "one texture, decoded once");
    assert_eq!(scene.draws[0].texture, Some(0));
    assert_eq!(scene.draws[1].texture, None);
    assert_eq!(scene.draws[2].texture, Some(0));
    // A fan of four vertices makes two triangles; positions are in pixels of the 960 x 544 picture, and the
    // coordinates carry the program's scale.
    assert_eq!(scene.draws[0].triangles, vec![[0, 1, 2], [0, 2, 3]]);
    let corner = scene.draws[0].vertices[0].unwrap();
    assert_eq!((corner.x, corner.y), (0.0, 0.0));
    let far = scene.draws[0].vertices[2].unwrap();
    assert_eq!((far.x, far.y, far.uv), (960.0, 544.0, [1.0, 1.0]));
    // Drawing the prepared scene is what rendering the draws gives.
    assert_eq!(
        rasterise_scene(&scene).rgba,
        render_scene(&[sampled(), flat.clone(), sampled()], &m).rgba
    );
}

/// The game's pixel-space projection (a 406 x 230 half-extent) with the coordinate scale and tint of its programs.
fn pixel_projection(uv_scale: f32) -> Vec<u8> {
    let mut f = [0.0f32; 22];
    f[0] = 1.0 / 406.0;
    f[5] = -1.0 / 230.0;
    f[14] = 0.334;
    f[15] = 1.0;
    f[16] = uv_scale;
    f[17] = uv_scale;
    f[18..22].copy_from_slice(&[1.0; 4]);
    f.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn a_program_that_takes_clip_space_positions_ignores_the_pixel_projection() {
    // Measured against the reference runtime (the menu title strips, vertex program 81428600): the positions are
    // already -1..1 and the coordinates already 0..1, so the pixel projection and its coordinate scale are not
    // applied. Through the projection the quad would be about one pixel wide.
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800); // red
    let d = draw(
        FAN,
        &[0, 1, 2, 3],
        full_quad(WHITE),
        pixel_projection(1.0 / 512.0),
        Some(words),
    );
    let p = render_scene(&[d], &m);
    assert_eq!(p.pixel(480, 272), [255, 0, 0, 255]);
    assert_eq!(p.pixel(20, 20), [255, 0, 0, 255]);
    assert_eq!(p.pixel(940, 520), [255, 0, 0, 255]);
}

/// A draw of position-only vertices (the game's stencil passes: no colour, no coordinates).
fn positions_only(points: &[[f32; 2]], indices: &[u32], uniforms: Vec<u8>) -> DrawCall {
    let data: Vec<u8> = points
        .iter()
        .flat_map(|p| p.iter().flat_map(|f| f.to_le_bytes()))
        .collect();
    let mut d = draw(FAN, indices, data, uniforms, None);
    d.vertex_layout = VertexLayout {
        attributes: vec![VertexAttribute {
            stream_index: 0,
            offset: 0,
            format: 9,
            component_count: 2,
            reg_index: 0,
        }],
        streams: vec![VertexStream {
            stride: 8,
            index_source: 0,
        }],
    };
    d
}

#[test]
fn a_position_only_triangle_covering_clip_space_fills_the_screen() {
    // Measured against the reference runtime (vertex program 8142580c, the stencil passes): -1..1 quads and the
    // triangle (-1,-1) (3,-1) (-1,3), with the pixel projection unused.
    let tri = positions_only(
        &[[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]],
        &[0, 1, 2],
        pixel_projection(1.0),
    );
    let quad = positions_only(
        &[[-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0], [1.0, 1.0]],
        &[0, 1, 2, 3],
        pixel_projection(1.0),
    );
    for d in [tri, quad] {
        let p = render_scene(&[d], &memory());
        assert_eq!(p.pixel(480, 272), [255, 255, 255, 255]);
        assert_eq!(p.pixel(20, 20), [255, 255, 255, 255]);
        assert_eq!(p.pixel(940, 520), [255, 255, 255, 255]);
    }
}

#[test]
fn a_position_only_square_in_pixels_still_goes_through_the_pixel_projection() {
    let d = positions_only(
        &[
            [-100.0, 100.0],
            [-100.0, -100.0],
            [100.0, -100.0],
            [100.0, 100.0],
        ],
        &[0, 1, 2, 3],
        pixel_projection(1.0),
    );
    let p = render_scene(&[d], &memory());
    assert_eq!(p.pixel(480, 272), [255, 255, 255, 255]);
    assert_eq!(p.pixel(20, 20), [0, 0, 0, 255]);
}

#[test]
fn a_tiny_position_only_square_in_pixels_is_not_taken_for_clip_space() {
    // About five pixels wide through the pixel projection: it must not grow to fill the screen.
    let d = positions_only(
        &[[-2.0, 2.0], [-2.0, -2.0], [2.0, -2.0], [2.0, 2.0]],
        &[0, 1, 2, 3],
        pixel_projection(1.0),
    );
    let p = render_scene(&[d], &memory());
    assert_eq!(p.pixel(480, 272), [255, 255, 255, 255]);
    assert_eq!(p.pixel(20, 20), [0, 0, 0, 255]);
}

#[test]
fn positions_in_pixels_still_go_through_the_pixel_projection() {
    // The same projection with positions in pixels (+-100): a 200 x 200 square at the centre, as before.
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let q = vertices(&[
        ([-100.0, 100.0], WHITE, [0.0, 0.0]),
        ([-100.0, -100.0], WHITE, [0.0, 4.0]),
        ([100.0, -100.0], WHITE, [4.0, 4.0]),
        ([100.0, 100.0], WHITE, [4.0, 0.0]),
    ]);
    let d = draw(FAN, &[0, 1, 2, 3], q, pixel_projection(0.25), Some(words));
    let p = render_scene(&[d], &m);
    assert_eq!(p.pixel(480, 272), [255, 0, 0, 255]);
    assert_eq!(p.pixel(20, 20), [0, 0, 0, 255]);
}

/// A GXP program with no code whose parameter table holds `entries` (name, category nibble), at `at` in `m`.
fn program_with_parameters(m: &mut Memory, at: u32, entries: &[(&str, u32)]) {
    let mut b = vec![0u8; 0x70];
    b[..4].copy_from_slice(b"GXP\0");
    let names_at = 16 * entries.len();
    let (mut table, mut names) = (Vec::new(), Vec::new());
    for (i, (name, category)) in entries.iter().enumerate() {
        let offset = names_at + names.len() - 16 * i;
        for w in [offset as u32, *category, 1, i as u32] {
            table.extend(w.to_le_bytes());
        }
        names.extend(name.as_bytes());
        names.push(0);
    }
    b.extend(table);
    b.extend(names);
    let size = b.len() as u32;
    let mut put = |word: usize, v: u32| b[word * 4..word * 4 + 4].copy_from_slice(&v.to_le_bytes());
    put(2, size);
    put(9, entries.len() as u32);
    put(26, 0x70 - 0x68);
    m.write(at, &b).unwrap();
}

/// The centre pixel of a white quad over a red texture drawn with a fragment program declaring `entries`.
fn centre_with_program(entries: Option<&[(&str, u32)]>) -> [u8; 4] {
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let header = DATA + 0x1000;
    if let Some(entries) = entries {
        program_with_parameters(&mut m, header, entries);
    }
    let q = vertices(&[
        ([-100.0, 100.0], WHITE, [0.0, 0.0]),
        ([-100.0, -100.0], WHITE, [0.0, 4.0]),
        ([100.0, -100.0], WHITE, [4.0, 4.0]),
        ([100.0, 100.0], WHITE, [4.0, 0.0]),
    ]);
    let mut d = draw(FAN, &[0, 1, 2, 3], q, pixel_projection(0.25), Some(words));
    d.fragment_program_header = if entries.is_some() { header } else { 0 };
    render_scene(&[d], &m).pixel(480, 272)
}

#[test]
fn a_fragment_program_without_a_sampler_ignores_the_bound_texture() {
    // Category 1 is a uniform, 2 a sampler. Measured: the program the logo's brush strokes use declares no sampler
    // and the reference runtime draws flat bands of the vertex colour whatever texture is bound.
    let flat = [("_uColour", 1)];
    assert_eq!(centre_with_program(Some(&flat)), [255, 255, 255, 255]);
}

#[test]
fn a_fragment_program_with_a_sampler_reads_the_bound_texture() {
    let textured = [("_uColour", 1), ("_sTex", 2)];
    assert_eq!(centre_with_program(Some(&textured)), [255, 0, 0, 255]);
}

/// The centre pixel of a white quad drawn with a fragment program declaring `entries` and the fragment uniforms
/// `colour`.
fn centre_filled(entries: &[(&str, u32)], colour: Option<[f32; 4]>) -> [u8; 4] {
    let mut m = memory();
    let header = DATA + 0x1000;
    program_with_parameters(&mut m, header, entries);
    let q = vertices(&[
        ([-100.0, 100.0], WHITE, [0.0, 0.0]),
        ([-100.0, -100.0], WHITE, [0.0, 4.0]),
        ([100.0, -100.0], WHITE, [4.0, 4.0]),
        ([100.0, 100.0], WHITE, [4.0, 0.0]),
    ]);
    let mut d = draw(FAN, &[0, 1, 2, 3], q, pixel_projection(0.25), None);
    d.fragment_program_header = header;
    if let Some(c) = colour {
        d.fragment_uniforms = c.iter().flat_map(|f| f.to_le_bytes()).collect();
    }
    render_scene(&[d], &m).pixel(480, 272)
}

#[test]
fn a_program_declaring_only_a_colour_uniform_fills_with_that_colour() {
    // Measured: the program every scene starts with declares `_Color` alone and the reference runtime draws its
    // full-screen triangle in the uniform's colour, opaque black, whatever the vertices carry.
    let fill = [("_Color", 1)];
    assert_eq!(
        centre_filled(&fill, Some([0.0, 0.0, 0.0, 1.0])),
        [0, 0, 0, 255]
    );
    assert_eq!(
        centre_filled(&fill, Some([0.0, 1.0, 0.0, 1.0])),
        [0, 255, 0, 255]
    );
}

#[test]
fn a_transparent_fill_clears_what_was_drawn_before_it() {
    // Measured: the draw that opens an offscreen scene is a fill of transparent black with no blend state, so it
    // replaces the buffer's contents (colour and alpha); an alpha blend of alpha 0 would leave the last scene's
    // panel behind and the next scene would be drawn over it.
    let mut m = memory();
    let header = DATA + 0x1000;
    program_with_parameters(&mut m, header, &[("_Color", 1)]);
    let quad = || {
        vertices(&[
            ([-100.0, 100.0], WHITE, [0.0, 0.0]),
            ([-100.0, -100.0], WHITE, [0.0, 4.0]),
            ([100.0, -100.0], WHITE, [4.0, 4.0]),
            ([100.0, 100.0], WHITE, [4.0, 0.0]),
        ])
    };
    let earlier = draw(FAN, &[0, 1, 2, 3], quad(), pixel_projection(0.25), None);
    let mut clear = draw(FAN, &[0, 1, 2, 3], quad(), pixel_projection(0.25), None);
    clear.fragment_program_header = header;
    clear.fragment_uniforms = [0.0f32; 4].iter().flat_map(|f| f.to_le_bytes()).collect();
    assert_eq!(
        render_scene(&[earlier, clear], &m).pixel(480, 272),
        [0, 0, 0, 0]
    );
}

#[test]
fn a_colour_uniform_program_without_fragment_uniforms_keeps_the_vertex_colour() {
    assert_eq!(centre_filled(&[("_Color", 1)], None), [255, 255, 255, 255]);
}

#[test]
fn a_fog_only_program_keeps_the_vertex_colour_whatever_its_fragment_uniforms() {
    // The `_Fog` programs blend by the vertex colour's alpha (`docs/gxp-programs.md`); they are not fills.
    assert_eq!(
        centre_filled(&[("_Fog", 1)], Some([0.0, 0.0, 0.0, 1.0])),
        [255, 255, 255, 255]
    );
}

#[test]
fn a_fill_is_not_multiplied_by_the_vertex_tint() {
    let mut m = memory();
    let header = DATA + 0x1000;
    program_with_parameters(&mut m, header, &[("_Color", 1)]);
    let q = vertices(&[
        ([-100.0, 100.0], WHITE, [0.0, 0.0]),
        ([-100.0, -100.0], WHITE, [0.0, 4.0]),
        ([100.0, -100.0], WHITE, [4.0, 4.0]),
        ([100.0, 100.0], WHITE, [4.0, 0.0]),
    ]);
    // A red tint in the vertex uniforms (floats 18 to 21) must not darken a green fill.
    let mut uniforms = pixel_projection(0.25);
    uniforms.resize(22 * 4, 0);
    for (i, v) in [1.0f32, 0.0, 0.0, 1.0].iter().enumerate() {
        uniforms[(18 + i) * 4..(19 + i) * 4].copy_from_slice(&v.to_le_bytes());
    }
    let mut d = draw(FAN, &[0, 1, 2, 3], q, uniforms, None);
    d.fragment_program_header = header;
    d.fragment_uniforms = [0.0f32, 1.0, 0.0, 1.0]
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .collect();
    assert_eq!(render_scene(&[d], &m).pixel(480, 272), [0, 255, 0, 255]);
}

#[test]
fn a_program_with_a_sampler_does_not_fill_even_with_fragment_uniforms() {
    let textured = [("_Color", 1), ("_Tex", 2)];
    assert_eq!(
        centre_filled(&textured, Some([0.0, 0.0, 0.0, 1.0])),
        [255, 255, 255, 255]
    );
}

#[test]
fn a_fragment_program_that_cannot_be_read_still_samples() {
    assert_eq!(centre_with_program(None), [255, 0, 0, 255]);
}

mod offscreen {
    use super::*;
    use kernel::SceneTarget;
    use render::BufferImage;
    use std::collections::HashMap;

    const BUFFER: u32 = 0xa000_0000;

    /// What the scenes drawn into a colour buffer drew, and the buffer's shape.
    struct TargetScene {
        format: u32,
        width: u32,
        height: u32,
        stride: u32,
        draws: Vec<DrawCall>,
    }

    /// The buffer after those draws were drawn onto an empty one.
    fn image(t: TargetScene) -> BufferImage {
        let shape = SceneTarget {
            data: BUFFER,
            format: t.format,
            width: t.width,
            height: t.height,
            stride: t.stride,
        };
        let mut buffer = BufferImage::new(&shape);
        buffer.draw(&prepare_scene(&t.draws, &memory()));
        buffer
    }

    /// The descriptor of a 1024 x 1024 linear four-byte texture at `BUFFER`, as the game binds a colour buffer.
    fn buffer_texture() -> [u32; 4] {
        [0, (3 << 29) | (0x0c << 24) | (1023 << 12) | 1023, BUFFER, 0]
    }

    /// A draw whose every vertex samples texel (480, 272) of a 1024 x 1024 texture.
    fn sampling_centre(words: [u32; 4]) -> DrawCall {
        let q = vertices(&[
            ([-1.0, 1.0], WHITE, [480.0, 272.0]),
            ([-1.0, -1.0], WHITE, [480.0, 272.0]),
            ([1.0, -1.0], WHITE, [480.0, 272.0]),
            ([1.0, 1.0], WHITE, [480.0, 272.0]),
        ]);
        draw(
            FAN,
            &[0, 1, 2, 3],
            q,
            uniforms([1.0 / 1024.0; 2], [1.0; 4]),
            Some(words),
        )
    }

    fn green_screen() -> TargetScene {
        TargetScene {
            format: 0,
            width: 960,
            height: 544,
            stride: 1024,
            draws: vec![draw(
                FAN,
                &[0, 1, 2, 3],
                full_quad([0, 255, 0, 255]),
                uniforms([0.0, 0.0], [1.0; 4]),
                None,
            )],
        }
    }

    #[test]
    fn a_scene_prepared_knowing_only_the_shape_of_the_buffers_resolves_to_the_same_scene() {
        let targets = HashMap::from([(BUFFER, image(green_screen()))]);
        let d = sampling_centre(buffer_texture());
        let direct =
            prepare_scene_with(std::slice::from_ref(&d), &memory(), &|at| targets.get(&at));
        // Only the shape is known while preparing; the picture is read when the scene is resolved.
        let deferred = prepare_scene_deferred(&[d], &memory(), &|at| {
            targets.get(&at).map(BufferImage::shape)
        });
        let placeholder = &deferred.scene().textures[0];
        assert_eq!((placeholder.width, placeholder.height), (1, 1));
        let resolved = deferred.resolve(&|at| targets.get(&at));
        assert_eq!(resolved.textures, direct.textures);
        assert_eq!(rasterise_scene(&resolved).pixel(480, 272), [0, 255, 0, 255]);
    }

    #[test]
    fn a_backend_keeping_the_buffers_reads_the_ones_the_descriptor_reads_row_by_row() {
        let reads = |words: [u32; 4], stride: u32, format: u32| {
            let shape = BufferShape {
                width: 960,
                height: 544,
                stride,
                format,
            };
            prepare_scene_deferred(&[sampling_centre(words)], &memory(), &|at| {
                (at == BUFFER).then_some(shape)
            })
            .buffer_reads(&|at| (at == BUFFER).then_some(shape))
        };
        // The game's own descriptor: 1024 wide, over a buffer whose rows are 1024 pixels.
        assert_eq!(
            reads(buffer_texture(), 1024, 0),
            vec![(
                0,
                BufferRead {
                    address: BUFFER,
                    width: 1024,
                    height: 1024
                }
            )]
        );
        // Rows of another width than the descriptor's: the texels are not the buffer's pixels in place.
        assert!(reads(buffer_texture(), 960, 0).is_empty());
        // Another component order, or Z-order: converted by the CPU path only.
        let mut reordered = buffer_texture();
        reordered[3] = 2 << 28;
        assert!(reads(reordered, 1024, 0).is_empty());
        let mut swizzled = buffer_texture();
        swizzled[1] = (1 << 29) | (0x0c << 24) | (10 << 16) | 10;
        assert!(reads(swizzled, 1024, 0).is_empty());
        // A buffer in another surface byte order.
        assert!(reads(buffer_texture(), 1024, 1 << 20).is_empty());
    }

    #[test]
    fn a_buffer_that_cannot_be_read_as_a_texture_is_decoded_from_memory_when_preparing() {
        // A surface format with another base format than the four-byte colour: not read from the buffer.
        let mut odd = green_screen();
        odd.format = 0x0100_0000;
        let targets = HashMap::from([(BUFFER, image(odd))]);
        let d = sampling_centre(buffer_texture());
        let deferred = prepare_scene_deferred(&[d], &memory(), &|at| {
            targets.get(&at).map(BufferImage::shape)
        });
        // Nothing is waiting for a buffer: the slot holds what the memory gave (here, nothing readable).
        assert!(deferred.scene().draws[0].texture.is_none());
    }

    #[test]
    fn a_texture_that_is_a_colour_buffer_shows_the_scene_that_drew_into_it() {
        let targets = HashMap::from([(BUFFER, image(green_screen()))]);
        let d = sampling_centre(buffer_texture());
        let scene = prepare_scene_with(&[d], &memory(), &|at| targets.get(&at));
        assert_eq!(rasterise_scene(&scene).pixel(480, 272), [0, 255, 0, 255]);
    }

    #[test]
    fn without_a_scene_for_the_buffer_the_texture_is_read_from_memory_as_before() {
        let d = sampling_centre(buffer_texture());
        let scene = prepare_scene_with(&[d], &memory(), &|_| None);
        // The buffer's memory is not mapped: the draw does not sample and keeps its white vertex colour.
        assert_eq!(
            rasterise_scene(&scene).pixel(480, 272),
            [255, 255, 255, 255]
        );
    }

    #[test]
    fn a_scene_that_samples_its_own_buffer_does_not_recurse_forever() {
        let own = TargetScene {
            format: 0,
            width: 960,
            height: 544,
            stride: 1024,
            draws: vec![sampling_centre(buffer_texture())],
        };
        let targets = HashMap::from([(BUFFER, image(own))]);
        let d = sampling_centre(buffer_texture());
        let scene = prepare_scene_with(&[d], &memory(), &|at| targets.get(&at));
        assert_eq!(scene.draws.len(), 1);
    }

    /// A draw filling the pixels `x0..x1` of a 960-wide target, all rows, with `colour`.
    fn columns(x0: f32, x1: f32, colour: [u8; 4]) -> DrawCall {
        let (a, b) = (x0 / 480.0 - 1.0, x1 / 480.0 - 1.0);
        let q = vertices(&[
            ([a, 1.0], colour, [0.0, 0.0]),
            ([a, -1.0], colour, [0.0, 0.0]),
            ([b, -1.0], colour, [0.0, 0.0]),
            ([b, 1.0], colour, [0.0, 0.0]),
        ]);
        draw(FAN, &[0, 1, 2, 3], q, uniforms([0.0, 0.0], [1.0; 4]), None)
    }

    /// A draw whose every vertex samples texel (`x`, `y`) of a 1024 x 1024 texture.
    fn sampling(words: [u32; 4], x: f32, y: f32) -> DrawCall {
        let q = vertices(&[
            ([-1.0, 1.0], WHITE, [x, y]),
            ([-1.0, -1.0], WHITE, [x, y]),
            ([1.0, -1.0], WHITE, [x, y]),
            ([1.0, 1.0], WHITE, [x, y]),
        ]);
        draw(
            FAN,
            &[0, 1, 2, 3],
            q,
            uniforms([1.0 / 1024.0; 2], [1.0; 4]),
            Some(words),
        )
    }

    #[test]
    fn a_buffer_larger_than_the_screen_is_painted_at_its_own_size() {
        // A 1024 x 1024 target whose viewport spans all of it: the corner past the screen's 960 x 544 is drawn.
        let mut filler = draw(
            FAN,
            &[0, 1, 2, 3],
            full_quad([0, 255, 0, 255]),
            uniforms([0.0, 0.0], [1.0; 4]),
            None,
        );
        filler.state.viewport = Some([512.0, 512.0, 512.0, -512.0, 0.0, 1.0]);
        let big = TargetScene {
            format: 0,
            width: 1024,
            height: 1024,
            stride: 1024,
            draws: vec![filler],
        };
        let targets = HashMap::from([(BUFFER, image(big))]);
        let d = sampling(buffer_texture(), 1000.0, 900.0);
        let scene = prepare_scene_with(&[d], &memory(), &|at| targets.get(&at));
        assert_eq!(rasterise_scene(&scene).pixel(480, 272), [0, 255, 0, 255]);
    }

    #[test]
    fn a_texture_wider_than_the_buffers_stride_reads_the_memory_as_rows_of_that_stride() {
        // The target is 960 wide with a stride of 960 pixels, bound as a 1024-wide linear texture: texel (50, 1) is
        // the 1074th pixel in memory, which is pixel (114, 1) of the target.
        let target = TargetScene {
            format: 0,
            width: 960,
            height: 544,
            stride: 960,
            draws: vec![
                columns(0.0, 960.0, [0, 255, 0, 255]),
                columns(100.0, 600.0, [255, 0, 0, 255]),
                columns(600.0, 960.0, [0, 0, 255, 255]),
            ],
        };
        let targets = HashMap::from([(BUFFER, image(target))]);
        let d = sampling(buffer_texture(), 50.0, 1.0);
        let scene = prepare_scene_with(&[d], &memory(), &|at| targets.get(&at));
        assert_eq!(rasterise_scene(&scene).pixel(480, 272), [255, 0, 0, 255]);
    }

    /// A 4 x 4 target (its viewport maps -1..1 onto 4 pixels) whose pixel 2 of row 0 is red and every other pixel
    /// green, as a stride-4 colour buffer.
    fn tiny_target() -> TargetScene {
        let column = |x0: f32, x1: f32, colour: [u8; 4]| {
            let (a, b) = (x0 / 2.0 - 1.0, x1 / 2.0 - 1.0);
            let q = vertices(&[
                ([a, 1.0], colour, [0.0, 0.0]),
                ([a, -1.0], colour, [0.0, 0.0]),
                ([b, -1.0], colour, [0.0, 0.0]),
                ([b, 1.0], colour, [0.0, 0.0]),
            ]);
            let mut d = draw(FAN, &[0, 1, 2, 3], q, uniforms([0.0, 0.0], [1.0; 4]), None);
            d.state.viewport = Some([2.0, 2.0, 2.0, -2.0, 0.0, 1.0]);
            d
        };
        // Row 0 only is checked below: red in column 2, green elsewhere.
        TargetScene {
            format: 0,
            width: 4,
            height: 4,
            stride: 4,
            draws: vec![
                column(0.0, 4.0, [0, 255, 0, 255]),
                column(2.0, 3.0, [255, 0, 0, 255]),
            ],
        }
    }

    /// A draw whose every vertex samples texel (`x`, `y`) of a 4 x 4 texture.
    fn sampling_tiny(words: [u32; 4], x: f32, y: f32) -> DrawCall {
        let q = vertices(&[
            ([-1.0, 1.0], WHITE, [x, y]),
            ([-1.0, -1.0], WHITE, [x, y]),
            ([1.0, -1.0], WHITE, [x, y]),
            ([1.0, 1.0], WHITE, [x, y]),
        ]);
        draw(
            FAN,
            &[0, 1, 2, 3],
            q,
            uniforms([0.25; 2], [1.0; 4]),
            Some(words),
        )
    }

    #[test]
    fn a_swizzled_descriptor_reads_the_buffer_in_z_order() {
        // Texel (1, 0) of a swizzled 4 x 4 texture is the third pixel of the memory: pixel (2, 0) of the buffer.
        let words = [0, (0x0c << 24) | (2 << 16) | 2, BUFFER, 0];
        let targets = HashMap::from([(BUFFER, image(tiny_target()))]);
        let scene = prepare_scene_with(&[sampling_tiny(words, 1.0, 0.0)], &memory(), &|at| {
            targets.get(&at)
        });
        assert_eq!(rasterise_scene(&scene).pixel(480, 272), [255, 0, 0, 255]);
    }

    #[test]
    fn the_component_mapping_of_the_descriptor_applies_to_a_buffer_texture() {
        // Mode 4 (1BGR) makes alpha a constant one: an empty, transparent buffer reads as opaque black and replaces
        // what is under it.
        let empty = TargetScene {
            format: 0,
            width: 4,
            height: 4,
            stride: 4,
            draws: Vec::new(),
        };
        let linear = |mode: u32| {
            [
                0,
                (3 << 29) | (0x0c << 24) | (3 << 12) | 3,
                BUFFER,
                mode << 28,
            ]
        };
        let targets = HashMap::from([(BUFFER, image(empty))]);
        let over_red = |words: [u32; 4]| {
            let red = draw(
                FAN,
                &[0, 1, 2, 3],
                full_quad([255, 0, 0, 255]),
                uniforms([0.0, 0.0], [1.0; 4]),
                None,
            );
            let scene =
                prepare_scene_with(&[red, sampling_tiny(words, 0.0, 0.0)], &memory(), &|at| {
                    targets.get(&at)
                });
            rasterise_scene(&scene).pixel(480, 272)
        };
        assert_eq!(over_red(linear(4)), [0, 0, 0, 255], "1BGR: alpha is one");
        assert_eq!(
            over_red(linear(0)),
            [255, 0, 0, 255],
            "ABGR: the transparent buffer leaves the red"
        );
    }

    #[test]
    fn a_buffer_keeps_what_earlier_scenes_drew_onto_it() {
        // The game's scenes add to the buffer: the second draws the right half and the left half is still there.
        let shape = SceneTarget {
            data: BUFFER,
            format: 0,
            width: 960,
            height: 544,
            stride: 1024,
        };
        let mut buffer = BufferImage::new(&shape);
        buffer.draw(&prepare_scene(
            &[columns(0.0, 480.0, [0, 255, 0, 255])],
            &memory(),
        ));
        buffer.draw(&prepare_scene(
            &[columns(480.0, 960.0, [255, 0, 0, 255])],
            &memory(),
        ));
        assert_eq!(buffer.picture.pixel(100, 100), [0, 255, 0, 255]);
        assert_eq!(buffer.picture.pixel(800, 100), [255, 0, 0, 255]);
    }

    #[test]
    fn showing_a_buffer_draws_its_picture_over_the_black_screen() {
        let shape = SceneTarget {
            data: BUFFER,
            format: 0,
            width: 960,
            height: 544,
            stride: 1024,
        };
        let mut buffer = BufferImage::new(&shape);
        buffer.draw(&prepare_scene(
            &[columns(0.0, 480.0, [0, 255, 0, 255])],
            &memory(),
        ));
        let shown = rasterise_scene(&render::display_of(&buffer));
        assert_eq!(shown.pixel(100, 100), [0, 255, 0, 255]);
        assert_eq!(shown.pixel(800, 100), [0, 0, 0, 255], "never drawn: black");
    }

    #[test]
    fn showing_a_buffer_does_not_weight_the_colour_by_its_coverage_twice() {
        let shape = SceneTarget {
            data: BUFFER,
            format: 0,
            width: 960,
            height: 544,
            stride: 1024,
        };
        let mut buffer = BufferImage::new(&shape);
        // Half-covered red as a transparent buffer holds it: the colour is already weighted by the coverage.
        let i = (100 * 960 + 100) * 4;
        buffer.picture.rgba[i..i + 4].copy_from_slice(&[128, 0, 0, 128]);
        let shown = rasterise_scene(&render::display_of(&buffer));
        assert_eq!(shown.pixel(100, 100), [128, 0, 0, 255]);
    }

    #[test]
    fn drawing_onto_a_buffer_without_pixels_changes_nothing() {
        let shape = SceneTarget {
            data: BUFFER,
            format: 0,
            width: 0,
            height: 544,
            stride: 1024,
        };
        let mut buffer = BufferImage::new(&shape);
        buffer.draw(&prepare_scene(
            &[columns(0.0, 480.0, [0, 255, 0, 255])],
            &memory(),
        ));
        assert!(buffer.picture.rgba.is_empty());
    }

    fn red_screen(format: u32) -> TargetScene {
        TargetScene {
            format,
            draws: vec![draw(
                FAN,
                &[0, 1, 2, 3],
                full_quad([255, 0, 0, 255]),
                uniforms([0.0, 0.0], [1.0; 4]),
                None,
            )],
            ..green_screen()
        }
    }

    fn centre_of(target: TargetScene, words: [u32; 4]) -> [u8; 4] {
        let targets = HashMap::from([(BUFFER, image(target))]);
        let scene =
            prepare_scene_with(&[sampling_centre(words)], &memory(), &|at| targets.get(&at));
        rasterise_scene(&scene).pixel(480, 272)
    }

    #[test]
    fn a_descriptor_that_is_not_four_bytes_a_texel_is_not_fed_by_the_buffer() {
        // A U8 descriptor over a red buffer: the buffer's pixels are not its texels, so the memory (unmapped here:
        // the draw does not sample and keeps its white vertex colour) decides.
        let mut words = buffer_texture();
        words[1] &= !(0x1f << 24); // format U8, the type stays linear
        assert_eq!(centre_of(red_screen(0), words), [255, 255, 255, 255]);
    }

    #[test]
    fn the_surface_format_decides_how_the_descriptor_reads_the_buffers_bytes() {
        // An ARGB colour surface (format 0x00100000) holds red as bytes B, G, R, A. An ARGB descriptor (mode 1) reads
        // red back; an ABGR descriptor (mode 0) reads the same bytes as blue.
        let mut argb = buffer_texture();
        argb[3] = 1 << 28;
        let mut abgr = buffer_texture();
        abgr[3] = 0;
        assert_eq!(centre_of(red_screen(0x0010_0000), argb), [255, 0, 0, 255]);
        assert_eq!(centre_of(red_screen(0x0010_0000), abgr), [0, 0, 255, 255]);
        // The game's own surfaces are ABGR (format 0) and keep reading as before.
        assert_eq!(centre_of(red_screen(0), abgr), [255, 0, 0, 255]);
    }

    #[test]
    fn a_surface_of_another_base_format_is_not_read_as_four_bytes_a_pixel() {
        // F16F16F16F16 (0x01000000) and F16F16 (0x00800000) have no swizzle bit set: they are not ABGR bytes.
        for format in [0x0100_0000, 0x0080_0000, 0x1000_0000] {
            assert_eq!(
                centre_of(red_screen(format), buffer_texture()),
                [255, 255, 255, 255],
                "format {format:#x} falls back to the memory"
            );
        }
    }
}

/// A program whose coordinates come after copies of the position (the game's 9-attribute layout: position, colour,
/// position, colour, coordinates, ...): the coordinates are the attribute that is not a copy.
#[test]
fn coordinates_are_the_attribute_that_is_not_a_copy_of_the_position() {
    let attribute = |stream, offset, format, count, reg| VertexAttribute {
        stream_index: stream,
        offset,
        format,
        component_count: count,
        reg_index: reg,
    };
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    let q = vertices(&[
        ([-0.5, 0.5], WHITE, [0.25, 0.75]),
        ([-0.5, -0.5], WHITE, [0.25, 0.75]),
        ([0.5, -0.5], WHITE, [0.25, 0.75]),
    ]);
    let mut d = draw(
        FAN,
        &[0, 1, 2],
        q.clone(),
        uniforms([1.0, 1.0], [1.0; 4]),
        Some(words),
    );
    d.stream_data = vec![q.clone(), q];
    d.vertex_layout = VertexLayout {
        attributes: vec![
            attribute(0, 0, 9, 2, 0),
            attribute(0, 8, 4, 4, 4),
            attribute(1, 0, 9, 2, 8),
            attribute(1, 8, 4, 4, 12),
            attribute(1, 12, 9, 2, 16),
        ],
        streams: vec![
            VertexStream {
                stride: 20,
                index_source: 0,
            },
            VertexStream {
                stride: 20,
                index_source: 0,
            },
        ],
    };
    let scene = prepare_scene(&[d], &m);
    let v = scene.draws[0].vertices[0].as_ref().expect("vertex 0");
    assert_eq!(v.uv, [0.25, 0.75]);
}

#[test]
fn coordinates_in_another_stream_at_the_position_offset_are_not_taken_for_a_copy() {
    let attribute = |stream, offset, format, count, reg| VertexAttribute {
        stream_index: stream,
        offset,
        format,
        component_count: count,
        reg_index: reg,
    };
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    // Stream 0 holds the position, a colour and a decoy two-component attribute at register 16; stream 1 holds the
    // coordinates, which start at offset 0 like the position does.
    let q = vertices(&[
        ([-0.5, 0.5], WHITE, [0.9, 0.9]),
        ([-0.5, -0.5], WHITE, [0.9, 0.9]),
        ([0.5, -0.5], WHITE, [0.9, 0.9]),
    ]);
    let uv: Vec<u8> = (0..3)
        .flat_map(|_| [0.25f32, 0.75].into_iter().flat_map(f32::to_le_bytes))
        .collect();
    let mut d = draw(
        FAN,
        &[0, 1, 2],
        q.clone(),
        uniforms([1.0, 1.0], [1.0; 4]),
        Some(words),
    );
    d.stream_data = vec![q, uv];
    d.vertex_layout = VertexLayout {
        attributes: vec![
            attribute(0, 0, 9, 2, 0),
            attribute(0, 8, 4, 4, 4),
            attribute(0, 12, 9, 2, 16),
            attribute(1, 0, 9, 2, 8),
        ],
        streams: vec![
            VertexStream {
                stride: 20,
                index_source: 0,
            },
            VertexStream {
                stride: 8,
                index_source: 0,
            },
        ],
    };
    let scene = prepare_scene(&[d], &m);
    let v = scene.draws[0].vertices[0].as_ref().expect("vertex 0");
    assert_eq!(v.uv, [0.25, 0.75]);
}

#[test]
fn coordinates_beginning_at_the_origin_are_not_taken_for_a_position_copy() {
    let attribute = |stream, offset, format, count, reg| VertexAttribute {
        stream_index: stream,
        offset,
        format,
        component_count: count,
        reg_index: reg,
    };
    let mut m = memory();
    let words = solid_texture(&mut m, 0xf800);
    // The game's layout: the position again at register 8, the coordinates at register 16. The first vertex has
    // position (0,0) and coordinates (0,0), so only the later vertices tell the copy from the coordinates.
    let q = vertices(&[
        ([0.0, 0.0], WHITE, [0.0, 0.0]),
        ([100.0, 0.0], WHITE, [1.0, 0.0]),
        ([0.0, 100.0], WHITE, [0.0, 1.0]),
    ]);
    let mut d = draw(
        FAN,
        &[0, 1, 2],
        q.clone(),
        uniforms([1.0, 1.0], [1.0; 4]),
        Some(words),
    );
    d.stream_data = vec![q.clone(), q];
    d.vertex_layout = VertexLayout {
        attributes: vec![
            attribute(0, 0, 9, 2, 0),
            attribute(0, 8, 4, 4, 4),
            attribute(1, 0, 9, 2, 8),
            attribute(1, 12, 9, 2, 16),
        ],
        streams: vec![
            VertexStream {
                stride: 20,
                index_source: 0,
            },
            VertexStream {
                stride: 20,
                index_source: 0,
            },
        ],
    };
    let scene = prepare_scene(&[d], &m);
    let v = scene.draws[0].vertices[1].as_ref().expect("vertex 1");
    assert_eq!(v.uv, [1.0, 0.0]);
}

mod stencil {
    use super::*;
    use kernel::Stencil;

    // `SceGxmStencilFunc` as the game passes it: the function number in bits 25 and up (measured: the reference
    // runtime reads 0x04000000 as EQUAL).
    const NEVER: u32 = 0;
    const EQUAL: u32 = 2 << 25;
    const NOT_EQUAL: u32 = 5 << 25;
    const ALWAYS: u32 = 7 << 25;
    const KEEP: u32 = 0;
    const REPLACE: u32 = 2;
    const INCR: u32 = 3;

    /// A draw of columns `x0..x1` of the 960-wide screen in `colour`, under `stencil`.
    fn columns(x0: f32, x1: f32, colour: [u8; 4], stencil: Option<Stencil>) -> DrawCall {
        let (a, b) = (x0 / 480.0 - 1.0, x1 / 480.0 - 1.0);
        let q = vertices(&[
            ([a, 1.0], colour, [0.0, 0.0]),
            ([a, -1.0], colour, [0.0, 0.0]),
            ([b, -1.0], colour, [0.0, 0.0]),
            ([b, 1.0], colour, [0.0, 0.0]),
        ]);
        let mut d = draw(FAN, &[0, 1, 2, 3], q, uniforms([0.0, 0.0], [1.0; 4]), None);
        if let Some(s) = stencil {
            d.state.front_stencil = s;
            d.state.front_stencil_set = true;
        }
        d
    }

    fn test(func: u32, fail: u32, pass: u32, reference: u32) -> Stencil {
        Stencil {
            func,
            stencil_fail: fail,
            depth_fail: KEEP,
            depth_pass: pass,
            compare_mask: 0xff,
            write_mask: 0xff,
            reference,
        }
    }

    fn render(draws: &[DrawCall]) -> Picture {
        render_scene(draws, &memory())
    }

    #[test]
    fn a_mask_written_by_failing_draws_limits_the_draws_that_test_against_it() {
        // `NEVER` with REPLACE on failure paints no colour and writes the reference: a mask over the left half.
        let mask = columns(
            0.0,
            480.0,
            [255, 0, 0, 255],
            Some(test(NEVER, REPLACE, KEEP, 1)),
        );
        let fill = columns(
            0.0,
            960.0,
            [0, 255, 0, 255],
            Some(test(EQUAL, KEEP, KEEP, 1)),
        );
        let p = render(&[mask, fill]);
        assert_eq!(p.pixel(100, 100), [0, 255, 0, 255], "inside the mask");
        assert_eq!(p.pixel(800, 100), [0, 0, 0, 255], "outside the mask");
    }

    #[test]
    fn not_equal_draws_outside_the_mask_and_the_failing_draw_itself_shows_nothing() {
        let mask = columns(
            0.0,
            480.0,
            [255, 0, 0, 255],
            Some(test(NEVER, REPLACE, KEEP, 1)),
        );
        let fill = columns(
            0.0,
            960.0,
            [0, 255, 0, 255],
            Some(test(NOT_EQUAL, KEEP, KEEP, 1)),
        );
        let p = render(&[mask, fill]);
        assert_eq!(
            p.pixel(100, 100),
            [0, 0, 0, 255],
            "the mask draw shows no colour"
        );
        assert_eq!(p.pixel(800, 100), [0, 255, 0, 255]);
    }

    #[test]
    fn the_pass_operation_changes_the_value_the_next_draw_sees() {
        // A passing draw increments the value (0 -> 1) on the left half; the next draw passes where it is 1.
        let first = columns(
            0.0,
            480.0,
            [255, 0, 0, 255],
            Some(test(ALWAYS, KEEP, INCR, 0)),
        );
        let second = columns(
            0.0,
            960.0,
            [0, 0, 255, 255],
            Some(test(EQUAL, KEEP, KEEP, 1)),
        );
        let p = render(&[first, second]);
        assert_eq!(p.pixel(100, 100), [0, 0, 255, 255]);
        assert_eq!(p.pixel(800, 100), [0, 0, 0, 255]);
    }

    #[test]
    fn the_masks_apply_to_the_comparison_and_the_write() {
        // The value 1 is written under write mask 0x01; a later EQUAL against reference 3 with compare mask 0x01
        // compares 1 with 1 and passes.
        let mut writer = test(NEVER, REPLACE, KEEP, 3);
        writer.write_mask = 0x01;
        let mut reader = test(EQUAL, KEEP, KEEP, 3);
        reader.compare_mask = 0x01;
        let a = columns(0.0, 480.0, [255, 0, 0, 255], Some(writer));
        let b = columns(0.0, 960.0, [0, 255, 0, 255], Some(reader));
        let p = render(&[a, b]);
        assert_eq!(p.pixel(100, 100), [0, 255, 0, 255]);
    }

    #[test]
    fn draws_that_never_set_the_stencil_are_not_tested() {
        // The default stencil function is zero (`NEVER`); a draw that never set one must still draw.
        let p = render(&[columns(0.0, 960.0, [0, 255, 0, 255], None)]);
        assert_eq!(p.pixel(100, 100), [0, 255, 0, 255]);
    }

    #[test]
    fn the_stencil_starts_at_zero_in_every_scene() {
        let fill = columns(
            0.0,
            960.0,
            [0, 255, 0, 255],
            Some(test(EQUAL, KEEP, KEEP, 0)),
        );
        assert_eq!(render(&[fill]).pixel(10, 10), [0, 255, 0, 255]);
    }
}

mod filtering {
    use super::*;

    /// A 4 x 4 pixel square at the top-left of the picture sampling the middle of a 2 x 1 texture, black then white:
    /// the point lies midway between the two texel centres.
    fn middle_pixel(linear: bool) -> [u8; 4] {
        let corner = |x: f32, y: f32| {
            Some(Vertex {
                x,
                y,
                colour: [1.0; 4],
                uv: [0.5, 0.5],
            })
        };
        let scene = PreparedScene {
            draws: vec![PreparedDraw {
                vertices: vec![
                    corner(0.0, 0.0),
                    corner(0.0, 4.0),
                    corner(4.0, 4.0),
                    corner(4.0, 0.0),
                ],
                triangles: vec![[0, 1, 2], [0, 2, 3]],
                texture: Some(0),
                tint: [1.0; 4],
                blend: Blend::Alpha,
                stencil: None,
            }],
            textures: vec![Texture {
                width: 2,
                height: 1,
                rgba: vec![0, 0, 0, 255, 255, 255, 255, 255].into(),
                linear,
            }],
        };
        rasterise_scene(&scene).pixel(2, 2)
    }

    #[test]
    fn a_linear_texture_blends_where_a_nearest_one_cuts() {
        // u = 0.5 of 2 texels is 1.0: the border between them.
        assert_eq!(middle_pixel(true), [128, 128, 128, 255]);
        assert_eq!(middle_pixel(false), [255, 255, 255, 255]);
    }
}

/// A full-screen quad whose vertices carry two sets (position, colour) and one texture coordinate, drawn with the
/// two-set vertex program `81428b94` at `rate`: the first set is `first`, the second `second`, placed by `place`.
/// Returns the pixel at `probe`.
fn morphed_draw(
    first: [u8; 4],
    second: [u8; 4],
    rate: f32,
    regs: [u16; 5],
    place: fn([f32; 2]) -> [f32; 2],
    probe: (usize, usize),
) -> [u8; 4] {
    let attribute = |offset, format, count, reg| VertexAttribute {
        stream_index: 0,
        offset,
        format,
        component_count: count,
        reg_index: reg,
    };
    let corners = [[-1.0f32, 1.0], [-1.0, -1.0], [1.0, -1.0], [1.0, 1.0]];
    let mut data = Vec::new();
    for c in corners {
        for f in c {
            data.extend(f.to_le_bytes());
        }
        data.extend(first);
        data.extend([0u8; 8]);
        for f in place(c) {
            data.extend(f.to_le_bytes());
        }
        data.extend(second);
    }
    let mut d = draw(FAN, &[0, 1, 2, 3], data, Vec::new(), None);
    d.vertex_program_header = 0x8142_8b94;
    d.vertex_layout = VertexLayout {
        attributes: vec![
            attribute(0, 9, 2, regs[0]),
            attribute(8, 4, 4, regs[1]),
            attribute(12, 9, 2, regs[2]),
            attribute(20, 9, 2, regs[3]),
            attribute(28, 4, 4, regs[4]),
        ],
        streams: vec![VertexStream {
            stride: 32,
            index_source: 0,
        }],
    };
    let mut uniforms = pixel_projection(1.0 / 512.0);
    uniforms.extend(rate.to_le_bytes());
    d.vertex_uniforms = uniforms;
    render_scene(&[d], &memory()).pixel(probe.0, probe.1)
}

fn morphed_pixel(first: [u8; 4], second: [u8; 4], rate: f32) -> [u8; 4] {
    morphed_draw(first, second, rate, [0, 4, 8, 12, 16], |c| c, (480, 272))
}

#[test]
fn the_two_set_vertex_program_blends_its_colours_by_the_rate() {
    // Docs round sixteen: `colour = mix(colour1, colour2, rate)` (vertex uniform word 22).
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    assert_eq!(morphed_pixel(red, green, 0.0), [255, 0, 0, 255]);
    assert_eq!(morphed_pixel(red, green, 1.0), [0, 255, 0, 255]);
    assert_eq!(morphed_pixel(red, green, 0.5), [128, 128, 0, 255]);
}

#[test]
fn a_morph_program_with_another_register_order_is_read_by_register() {
    // The measured layout lists registers 0, 4, 8, 12, 16; any other is not blended, it is read as every program is
    // (the first position and colour set), so the second set's colour never shows.
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    assert_eq!(
        morphed_draw(red, green, 1.0, [0, 4, 8, 16, 12], |c| c, (480, 272)),
        [255, 0, 0, 255]
    );
}

#[test]
fn a_morphed_draw_is_not_taken_for_clip_space_from_its_first_set() {
    // The first set spans -1..1, which alone would read as clip space (no matrix). The program blends the sets and
    // goes through the matrix like every sprite program: the second set (x 100..300, y -100..100 pixels, at rate 1)
    // covers pixel (700, 272) under the pixel projection; read as clip coordinates it would be off the picture.
    let (red, green) = ([255, 0, 0, 255], [0, 255, 0, 255]);
    let far = |c: [f32; 2]| [200.0 + 100.0 * c[0], 100.0 * c[1]];
    assert_eq!(
        morphed_draw(red, green, 1.0, [0, 4, 8, 12, 16], far, (700, 272)),
        [0, 255, 0, 255]
    );
}

#[test]
fn the_solid_fill_vertex_program_covers_the_whole_target_whatever_its_uniforms() {
    // Docs round eighteen: `8142580c` has no matrix, its corners of -1..1 are clip coordinates, whatever words the
    // game's uniform buffer holds (measured: through the sprite projection the quad was a few pixels wide and a
    // transparent fill, which replaces the buffer, cleared almost nothing of what the last scene drew).
    let mut m = memory();
    let header = DATA + 0x1000;
    program_with_parameters(&mut m, header, &[("_Color", 1)]);
    let q = || {
        vertices(&[
            ([-1.0, 1.0], WHITE, [0.0, 0.0]),
            ([-1.0, -1.0], WHITE, [0.0, 1.0]),
            ([1.0, -1.0], WHITE, [1.0, 1.0]),
            ([1.0, 1.0], WHITE, [1.0, 0.0]),
        ])
    };
    let earlier = draw(FAN, &[0, 1, 2, 3], q(), pixel_projection(1.0), None);
    // Words the draw's uniform buffer happens to hold: a matrix that would halve the quad if it were applied.
    let mut halving = [0.0f32; 16];
    halving[0] = 0.5;
    halving[5] = 0.5;
    halving[15] = 1.0;
    let halving: Vec<u8> = halving.iter().flat_map(|f| f.to_le_bytes()).collect();
    let mut clear = draw(FAN, &[0, 1, 2, 3], q(), halving, None);
    clear.vertex_program_header = 0x8142_580c;
    clear.fragment_program_header = header;
    clear.fragment_uniforms = [0.0f32; 4].iter().flat_map(|f| f.to_le_bytes()).collect();
    let p = render_scene(&[earlier, clear], &m);
    assert_eq!(p.pixel(100, 100), [0, 0, 0, 0]);
    assert_eq!(p.pixel(900, 500), [0, 0, 0, 0]);
}

/// One copy pass of the opening's radial blur (vertex program 81429f38) as the game hands it: positions in clip space
/// (x -0.704..0.531, the strip of pixels 142..735, all of the height), and in register 4 the coordinates of that strip
/// in the 1024-texel buffer it copies (142/1024 .. 735/1024 and 544/1024). The uniforms hold a small rotation, below
/// the pixel projection's scale, and `scale` at 16..18. The texture is 8 x 1 texels: the first blue, the others red
/// (the strip's coordinates start past the first).
fn blur_copy(scale: f32) -> (DrawCall, Memory) {
    let mut m = memory();
    let mut texels = vec![0u8, 0, 255, 255];
    for _ in 1..8 {
        texels.extend([255u8, 0, 0, 255]);
    }
    m.write(DATA, &texels).unwrap();
    let words = [0, 3 << 29 | 0x0c << 24 | 7 << 12, DATA, 0];
    let corners = [
        ([-0.70416665f32, 1.0f32], [0.13867188f32, 0.0f32]),
        ([0.53125, 1.0], [0.71777344, 0.0]),
        ([0.53125, -1.0], [0.71777344, 0.53125]),
        ([-0.70416665, -1.0], [0.13867188, 0.53125]),
    ];
    let data: Vec<u8> = corners
        .iter()
        .flat_map(|(p, uv)| p.iter().chain(uv).flat_map(|f| f.to_le_bytes()))
        .collect();
    let mut f = [0.0f32; 22];
    f[..6].copy_from_slice(&[
        0.0016481049,
        -0.0032310644,
        0.0,
        0.0,
        -0.001830406,
        -0.0029092631,
    ]);
    f[13..16].copy_from_slice(&[0.9971013, 0.334, 1.0]);
    f[16..18].copy_from_slice(&[scale, scale]);
    f[18..22].copy_from_slice(&[1.0; 4]);
    let uniforms = f.iter().flat_map(|x| x.to_le_bytes()).collect();
    let mut d = draw(FAN, &[0, 1, 2, 3], data, uniforms, Some(words));
    let attribute = |offset, reg_index| VertexAttribute {
        stream_index: 0,
        offset,
        format: 9,
        component_count: 2,
        reg_index,
    };
    d.vertex_layout = VertexLayout {
        attributes: vec![attribute(0, 0), attribute(8, 4)],
        streams: vec![VertexStream {
            stride: 16,
            index_source: 0,
        }],
    };
    (d, m)
}

/// The strip the copy covers shows the red texels from top to bottom; nothing is drawn outside it.
fn assert_strip(p: &Picture) {
    for (x, y) in [(150, 2), (440, 272), (725, 540)] {
        assert_eq!(p.pixel(x, y), [255, 0, 0, 255], "({x}, {y})");
    }
    for (x, y) in [(130, 272), (750, 272)] {
        assert_eq!(p.pixel(x, y), [0, 0, 0, 255], "({x}, {y})");
    }
}

#[test]
fn a_clip_space_copy_with_its_coordinates_in_register_4_lands_where_its_positions_say() {
    // Taken through the matrix of its uniforms, the quad was three pixels wide and its coordinates were read as a
    // colour: the work buffer kept old pictures, and the sweep showed repeated blocks.
    let (d, m) = blur_copy(1.0 / 512.0);
    assert_strip(&render_scene(&[d], &m));
}

#[test]
fn a_copy_with_its_coordinates_in_register_4_samples_whatever_its_scale_words_hold() {
    // In some frames of the sweep (the pass over the top 339 rows) the words at 16..18 are zero. They are no scale
    // for this program, whose coordinates are already 0..1: read as "does not sample", the pass drew white into the
    // work buffer and the screen showed a grey band over its top.
    let (d, m) = blur_copy(0.0);
    assert_strip(&render_scene(&[d], &m));
}
