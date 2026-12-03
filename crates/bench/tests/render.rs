//! These tests need a GPU: run them outside a sandbox that blocks Metal. Without an adapter they report that and pass.
use bench::{Bench, Error, Image};

fn gradient(w: u32, h: u32) -> Image {
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(&[(x * 40) as u8, (y * 60) as u8, (x * 10 + y * 10) as u8, 255]);
        }
    }
    Image::new(w, h, px)
}

fn bench() -> Option<Bench> {
    match Bench::new() {
        Ok(b) => Some(b),
        Err(Error::NoAdapter) => {
            eprintln!("no GPU adapter: skipping");
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

const IDENTITY: &str = "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color; }";

#[test]
fn identity_shader_returns_the_input_texels() {
    let Some(b) = bench() else { return };
    let input = gradient(4, 3);
    let out = b.render(IDENTITY, &input).unwrap();
    assert_eq!((out.width, out.height), (4, 3));
    assert_eq!(out.max_diff(&input), Some(0));
}

#[test]
fn the_candidate_shader_is_really_used() {
    let Some(b) = bench() else { return };
    let input = gradient(4, 3);
    // Zero the green and blue channels, keep red and alpha.
    let out = b
        .render("fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return vec4<f32>(color.r, 0.0, 0.0, color.a); }", &input)
        .unwrap();
    for (o, i) in out.rgba.chunks(4).zip(input.rgba.chunks(4)) {
        assert_eq!((o[0], o[1], o[2], o[3]), (i[0], 0, 0, i[3]));
    }
}

#[test]
fn an_invalid_shader_is_an_error_not_a_panic() {
    let Some(b) = bench() else { return };
    let r = b.render("fn shade( this is not wgsl", &gradient(2, 2));
    assert!(matches!(r, Err(Error::Gpu(_))));
}

#[test]
fn max_diff_measures_the_largest_channel_difference() {
    let a = Image::new(1, 2, vec![10, 20, 30, 255, 0, 0, 0, 255]);
    let b = Image::new(1, 2, vec![10, 25, 30, 255, 0, 0, 7, 255]);
    assert_eq!(a.max_diff(&b), Some(7));
    assert_eq!(a.max_diff(&a), Some(0));
    assert_eq!(a.max_diff(&Image::new(2, 1, vec![0; 8])), None);
}

#[test]
fn max_diff_rejects_a_buffer_that_does_not_match_its_size() {
    let a = Image::new(1, 1, vec![1, 2, 3, 4]);
    let mut broken = a.clone();
    broken.rgba.clear();
    assert_eq!(a.max_diff(&broken), None);
    assert_eq!(broken.max_diff(&a), None);
    assert_eq!(broken.max_diff(&broken), None);
}

#[test]
fn a_shader_needing_an_extra_binding_is_an_error_not_a_panic() {
    let Some(b) = bench() else { return };
    let src = "@group(0) @binding(1) var<uniform> factor: vec4<f32>;\n\
               fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * factor; }";
    let r = b.render(src, &gradient(2, 2));
    assert!(matches!(r, Err(Error::Gpu(_))), "{r:?}");
}

#[test]
fn max_diff_does_not_overflow_on_huge_dimensions() {
    let huge = Image {
        width: u32::MAX,
        height: u32::MAX,
        rgba: Vec::new(),
    };
    assert_eq!(huge.max_diff(&huge), None);
}

#[test]
#[should_panic(expected = "pixel buffer does not match the size")]
fn new_rejects_huge_dimensions_with_the_same_message_instead_of_overflowing() {
    Image::new(u32::MAX, u32::MAX, Vec::new());
}

#[test]
fn zero_sized_images_still_compare_equal() {
    let a = Image::new(0, 5, Vec::new());
    assert_eq!(a.max_diff(&a.clone()), Some(0));
}
