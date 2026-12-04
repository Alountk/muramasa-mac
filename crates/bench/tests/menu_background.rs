//! Draws of the "Select Play Style" menu (frame 2200) against a reference.
//!
//! Needs the game's data, which is never committed: set `MURAMASA_REF_DIR` (default `game/menu-ref` at the
//! workspace root) to a folder holding
//! - `1f2f7280_1024x512.rgba`: the texture the game uploaded (RGBA8, level 0);
//! - `draw4.ppm`: the render target after that draw, as the reference interpreter produced it
//!   (1024 wide with the 960x544 viewport at the left, black padding to the right);
//! - `1f3772c0_512x512.rgba` and `draw5.ppm`: the texture and the target after draw 5 (a glow sprite added over
//!   the background, with vertex colour (0.792157, 1, 1, 1));
//! - `draw6.ppm` (target after draw 6, same texture) and `1f3b7300_1024x1024.rgba` with `draw166.ppm` and
//!   `draw167.ppm` (targets before and after draw 167): see the blend tests at the end;
//! - `1e484140_512x256.rgba` with `draw514.ppm` and `draw515.ppm` (targets before and after draw 515 of the fight
//!   capture, a V2 sprite);
//! - `1f917200_512x512.rgba` with `draw83.ppm` and `draw84.ppm` (targets before and after draw 84 of the same
//!   capture, a sprite with fog): the last test.
//!
//! Without the folder, or without a GPU adapter, the test reports that and passes.
//!
//! Provenance: the geometry below was read from the decoded vertices of that draw (runtime observation, see
//! docs/SOURCES.md): positions in pixels, texture coordinates in texels, vertex colour (1,1,1,1), and the vertex
//! uniforms 1/406 and -1/230 for the position scale.
use bench::{Bench, Error, Image};
use std::path::PathBuf;

const IDENTITY: &str = "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color; }";
const VIEW_W: usize = 960;

fn ref_dir() -> PathBuf {
    match std::env::var_os("MURAMASA_REF_DIR") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game/menu-ref"),
    }
}

fn read_ppm(bytes: &[u8]) -> (usize, usize, &[u8]) {
    let mut fields = Vec::new();
    let mut pos = 0;
    while fields.len() < 4 {
        while bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let start = pos;
        while !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        fields.push(std::str::from_utf8(&bytes[start..pos]).unwrap().to_string());
    }
    assert_eq!(fields[0], "P6");
    (
        fields[1].parse().unwrap(),
        fields[2].parse().unwrap(),
        &bytes[pos + 1..],
    )
}

fn texel(img: &Image, x: i64, y: i64) -> [f32; 3] {
    let x = x.clamp(0, img.width as i64 - 1) as usize;
    let y = y.clamp(0, img.height as i64 - 1) as usize;
    let o = (y * img.width as usize + x) * 4;
    [
        img.rgba[o] as f32,
        img.rgba[o + 1] as f32,
        img.rgba[o + 2] as f32,
    ]
}

fn bilinear(img: &Image, u: f32, v: f32) -> [f32; 3] {
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b, c, d) = (
        texel(img, x0, y0),
        texel(img, x0 + 1, y0),
        texel(img, x0, y0 + 1),
        texel(img, x0 + 1, y0 + 1),
    );
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] =
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
    }
    out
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

#[test]
fn draw_4_is_the_bilinear_sample_of_its_texture() {
    let dir = ref_dir();
    let (Ok(tex), Ok(reference)) = (
        std::fs::read(dir.join("1f2f7280_1024x512.rgba")),
        std::fs::read(dir.join("draw4.ppm")),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let input = Image::new(1024, 512, tex);
    // The fragment program of this draw only samples; the bench shader is the identity on the sampled texel.
    let shaded = bench.render(IDENTITY, &input).unwrap();
    assert_eq!(shaded.max_diff(&input), Some(0));

    let (w, h, px) = read_ppm(&reference);
    assert_eq!((w, h), (1024, 544));
    let (mut total, mut close) = (0usize, 0usize);
    for py in (0..h).step_by(2) {
        for pxl in (0..VIEW_W).step_by(2) {
            // Screen to the draw's pixel-space position: viewport 480 + 480*x, 272 - 272*y, scale 1/406 and -1/230.
            let ndc_x = (pxl as f32 + 0.5 - 480.0) / 480.0;
            let ndc_y = (272.0 - (py as f32 + 0.5)) / 272.0;
            let (x, y) = (ndc_x / 0.00246305, ndc_y / -0.00434783);
            if !(-429.0..=431.0).contains(&x) || !(-242.0..=242.0).contains(&y) {
                continue;
            }
            let (u, v) = ((x + 429.0) * 1023.94 / 860.0, (y + 242.0) * 512.0 / 484.0);
            let e = bilinear(&shaded, u, v);
            let o = (py * w + pxl) * 3;
            let worst = (0..3)
                .map(|i| (e[i] - px[o + i] as f32).abs())
                .fold(0.0, f32::max);
            total += 1;
            if worst <= 3.0 {
                close += 1;
            }
        }
    }
    assert!(
        total > 100_000,
        "the quad should cover most of the viewport, covered {total}"
    );
    let frac = close as f64 / total as f64;
    assert!(
        frac >= 0.99,
        "only {:.4} of {total} pixels are within 3/255 of the reference",
        frac
    );
}

/// Draw 5 adds a 20x20 sprite (fragment program `814263f0`, the same 6-instruction class as draw 4) over the
/// background of draw 4. Its vertex colour is (0.792157, 1, 1, 1), so this is the draw that tells "texture" from
/// "texture x vertex colour". Geometry read from the draw's decoded vertices: positions x 12.75..33, y -206.75..-187
/// (pixels), texture coordinates u 429..457, v 345..372 (texels); the target blends additively.
#[test]
fn draw_5_modulates_its_texture_by_the_vertex_colour() {
    let dir = ref_dir();
    let (Ok(tex), Ok(before), Ok(after)) = (
        std::fs::read(dir.join("1f3772c0_512x512.rgba")),
        std::fs::read(dir.join("draw4.ppm")),
        std::fs::read(dir.join("draw5.ppm")),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let input = Image::new(512, 512, tex);
    // The candidate shaders: the hand translation of the fragment program, and the plain texture for contrast.
    let modulated = bench
        .render("fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(0.792157, 1.0, 1.0, 1.0); }", &input)
        .unwrap();
    let plain = bench.render(IDENTITY, &input).unwrap();

    let (w, _, bg) = read_ppm(&before);
    let (_, _, res) = read_ppm(&after);
    let mean_error = |sprite: &Image| {
        let (mut total, mut n) = (0.0f32, 0usize);
        for py in 24..54usize {
            for pxl in 490..524usize {
                let ndc_x = (pxl as f32 + 0.5 - 480.0) / 480.0;
                let ndc_y = (272.0 - (py as f32 + 0.5)) / 272.0;
                let (x, y) = (ndc_x / 0.00246305, ndc_y / -0.00434783);
                if !(12.75..=33.0).contains(&x) || !(-206.75..=-187.0).contains(&y) {
                    continue;
                }
                let (u, v) = (
                    429.0 + (x - 12.75) * 28.0 / 20.25,
                    345.0 + (y + 206.75) * 27.0 / 19.75,
                );
                let s = bilinear(sprite, u, v);
                let o = (py * w + pxl) * 3;
                total += (0..3)
                    .map(|i| ((bg[o + i] as f32 + s[i]).min(255.0) - res[o + i] as f32).abs())
                    .fold(0.0, f32::max);
                n += 1;
            }
        }
        assert!(
            n > 500,
            "the sprite should cover about 20x20 pixels, covered {n}"
        );
        total / n as f32
    };
    let (with_colour, without) = (mean_error(&modulated), mean_error(&plain));
    assert!(
        with_colour < 2.0,
        "texture x colour should match the reference closely, mean error {with_colour}"
    );
    assert!(
        with_colour < without * 0.75,
        "the colour must matter: {with_colour} vs {without} without it"
    );
}

/// A textured rectangle as the decoded vertices give it: v1 and v3 are opposite corners; positions are in the
/// draw's pixel space (scaled by 1/406 and -1/230, viewport 480 + 480x, 272 - 272y), uv in texels.
struct Quad {
    p1: (f32, f32),
    p3: (f32, f32),
    uv1: (f32, f32),
    uv3: (f32, f32),
}

fn bilinear4(img: &Image, u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |dx: i64, dy: i64| {
        let px = (x0 as i64 + dx).clamp(0, img.width as i64 - 1) as usize;
        let py = (y0 as i64 + dy).clamp(0, img.height as i64 - 1) as usize;
        let o = (py * img.width as usize + px) * 4;
        [
            img.rgba[o] as f32,
            img.rgba[o + 1] as f32,
            img.rgba[o + 2] as f32,
            img.rgba[o + 3] as f32,
        ]
    };
    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    let mut out = [0.0; 4];
    for i in 0..4 {
        out[i] =
            (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy;
    }
    out
}

/// Mean over the quad's pixels of the worst channel error between `blend(previous, sprite)` and the reference.
fn blend_error(
    sprite: &Image,
    q: &Quad,
    prev: &[u8],
    cur: &[u8],
    w: usize,
    blend: fn([f32; 3], [f32; 4]) -> [f32; 3],
) -> f32 {
    let (x0, x1) = (q.p1.0.min(q.p3.0), q.p1.0.max(q.p3.0));
    let (y0, y1) = (q.p1.1.min(q.p3.1), q.p1.1.max(q.p3.1));
    let (mut total, mut n) = (0.0f32, 0usize);
    for py in 0..544usize {
        for pxl in 0..VIEW_W {
            let ndc_x = (pxl as f32 + 0.5 - 480.0) / 480.0;
            let ndc_y = (272.0 - (py as f32 + 0.5)) / 272.0;
            let (x, y) = (ndc_x / 0.00246305, ndc_y / -0.00434783);
            if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) {
                continue;
            }
            let u = q.uv1.0 + (x - q.p1.0) * (q.uv3.0 - q.uv1.0) / (q.p3.0 - q.p1.0);
            let v = q.uv1.1 + (y - q.p1.1) * (q.uv3.1 - q.uv1.1) / (q.p3.1 - q.p1.1);
            let o = (py * w + pxl) * 3;
            let p = [prev[o] as f32, prev[o + 1] as f32, prev[o + 2] as f32];
            let e = blend(p, bilinear4(sprite, u, v));
            total += (0..3)
                .map(|i| (e[i] - cur[o + i] as f32).abs())
                .fold(0.0, f32::max);
            n += 1;
        }
    }
    assert!(n > 200, "the quad should cover some pixels, covered {n}");
    total / n as f32
}

fn over(p: [f32; 3], s: [f32; 4]) -> [f32; 3] {
    let a = s[3] / 255.0;
    [
        s[0] * a + p[0] * (1.0 - a),
        s[1] * a + p[1] * (1.0 - a),
        s[2] * a + p[2] * (1.0 - a),
    ]
}
fn add_weighted(p: [f32; 3], s: [f32; 4]) -> [f32; 3] {
    let a = s[3] / 255.0;
    [
        (p[0] + s[0] * a).min(255.0),
        (p[1] + s[1] * a).min(255.0),
        (p[2] + s[2] * a).min(255.0),
    ]
}

/// Draw 167 uses fragment program `81426648` (variant V1 of instruction 5) with vertex colour (0, 0, 0, 1) over a
/// 1024x1024 BC3 texture: the shader output is black with the texture's alpha, and the target takes it with
/// ordinary alpha blending (`src x a + dst x (1 - a)`); adding would leave the background unchanged or brighter.
/// Draw 6 uses `814263f0` (V0) with vertex colour (1, 1, 1, 0.501961): the target adds `src x a` instead.
#[test]
fn v1_draw_alpha_blends_and_v0_draw_adds_weighted_by_alpha() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex_a), Ok(prev_a), Ok(cur_a), Ok(tex_b), Ok(prev_b), Ok(cur_b)) = (
        read("1f3b7300_1024x1024.rgba"),
        read("draw166.ppm"),
        read("draw167.ppm"),
        read("1f3772c0_512x512.rgba"),
        read("draw5.ppm"),
        read("draw6.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let shade = |wgsl: &str, tex: Vec<u8>, size: u32| {
        bench.render(wgsl, &Image::new(size, size, tex)).unwrap()
    };

    let black = shade(
        "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(0.0, 0.0, 0.0, 1.0); }",
        tex_a,
        1024,
    );
    let (w, _, prev) = read_ppm(&prev_a);
    let (_, _, cur) = read_ppm(&cur_a);
    let q167 = Quad {
        p1: (20.5, -131.5),
        p3: (175.25, 24.25),
        uv1: (253.0, 0.0),
        uv3: (492.0, 239.0),
    };
    let v1_over = blend_error(&black, &q167, prev, cur, w, over);
    let v1_add = blend_error(&black, &q167, prev, cur, w, add_weighted);
    assert!(
        v1_over < 1.0,
        "V1 draw should alpha-blend, mean error {v1_over}"
    );
    assert!(
        v1_add > 20.0 * v1_over.max(0.05),
        "blend mode must matter for V1: over {v1_over}, add {v1_add}"
    );

    let half = shade(
        "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(1.0, 1.0, 1.0, 0.501961); }",
        tex_b,
        512,
    );
    let (w, _, prev) = read_ppm(&prev_b);
    let (_, _, cur) = read_ppm(&cur_b);
    let q6 = Quad {
        p1: (396.25, -195.75),
        p3: (415.5, -177.0),
        uv1: (429.0, 345.0),
        uv3: (457.0, 372.0),
    };
    let v0_add = blend_error(&half, &q6, prev, cur, w, add_weighted);
    let v0_over = blend_error(&half, &q6, prev, cur, w, over);
    assert!(
        v0_add < 1.0,
        "V0 draw should add src x alpha, mean error {v0_add}"
    );
    assert!(
        v0_over > 20.0 * v0_add.max(0.05),
        "blend mode must matter for V0: add {v0_add}, over {v0_over}"
    );
}

/// A textured parallelogram, for a sprite the game draws rotated or sheared: positions `p1`, `p2`, `p4` (the corners
/// next to `p1`) with their texel coordinates. The vertex program (`81428734`) maps a position to
/// `((x * scale.0 + shift.0) / w, (y * scale.1 + shift.1) / w)`: `scale` is words 0 and 5 of the first uniform
/// rows and `shift` and `w` words 4, 5 and 7 of the second (the menu sprites have `w = 1`).
struct Rhombus {
    p1: (f32, f32),
    p2: (f32, f32),
    p4: (f32, f32),
    uv1: (f32, f32),
    uv2: (f32, f32),
    uv4: (f32, f32),
    shift: (f32, f32),
    scale: (f32, f32),
    w: f32,
}

/// `blend_error` for a `Rhombus`: the texel coordinates come from the affine map fitted to its three corners, and a
/// pixel counts when it lies inside the parallelogram.
fn blend_error_rhombus(
    sprite: &Image,
    q: &Rhombus,
    prev: &[u8],
    cur: &[u8],
    w: usize,
    blend: fn([f32; 3], [f32; 4]) -> [f32; 3],
) -> f32 {
    let (ax, ay) = (q.p2.0 - q.p1.0, q.p2.1 - q.p1.1);
    let (bx, by) = (q.p4.0 - q.p1.0, q.p4.1 - q.p1.1);
    let det = ax * by - ay * bx;
    let (mut total, mut n) = (0.0f32, 0usize);
    for py in 0..544usize {
        for pxl in 0..VIEW_W {
            let ndc_x = (pxl as f32 + 0.5 - 480.0) / 480.0;
            let ndc_y = (272.0 - (py as f32 + 0.5)) / 272.0;
            let (x, y) = (
                (ndc_x * q.w - q.shift.0) / q.scale.0,
                (ndc_y * q.w - q.shift.1) / q.scale.1,
            );
            let (dx, dy) = (x - q.p1.0, y - q.p1.1);
            let (s2, s4) = ((dx * by - dy * bx) / det, (ax * dy - ay * dx) / det);
            if !(-0.001..=1.001).contains(&s2) || !(-0.001..=1.001).contains(&s4) {
                continue;
            }
            let u = q.uv1.0 + s2 * (q.uv2.0 - q.uv1.0) + s4 * (q.uv4.0 - q.uv1.0);
            let v = q.uv1.1 + s2 * (q.uv2.1 - q.uv1.1) + s4 * (q.uv4.1 - q.uv1.1);
            let o = (py * w + pxl) * 3;
            let p = [prev[o] as f32, prev[o + 1] as f32, prev[o + 2] as f32];
            let e = blend(p, bilinear4(sprite, u, v));
            total += (0..3)
                .map(|i| (e[i] - cur[o + i] as f32).abs())
                .fold(0.0, f32::max);
            n += 1;
        }
    }
    assert!(n > 200, "the rhombus should cover some pixels, covered {n}");
    total / n as f32
}

fn subtract_unweighted(p: [f32; 3], s: [f32; 4]) -> [f32; 3] {
    [
        (p[0] - s[0]).max(0.0),
        (p[1] - s[1]).max(0.0),
        (p[2] - s[2]).max(0.0),
    ]
}

fn subtract_weighted(p: [f32; 3], s: [f32; 4]) -> [f32; 3] {
    let a = s[3] / 255.0;
    [
        (p[0] - s[0] * a).max(0.0),
        (p[1] - s[1] * a).max(0.0),
        (p[2] - s[2] * a).max(0.0),
    ]
}

/// Draw 515 of the fight capture uses fragment program `814269c4` (variant V2 of instruction 5) with vertex colour
/// (0.501961, 0.752941, 1, 0.501961) over a 512x256 BC3 texture. The shader output is the same `texture x colour` as
/// for V0 and V1, and the target takes it by subtracting `source.rgb x source.a` (floored at 0): on a white opaque
/// texel the background (108, 81, 156) becomes (44, 0, 28), which is minus (64, 96, 128). Adding or alpha blending
/// the same source fits far worse.
#[test]
fn v2_draw_subtracts_its_source_weighted_by_alpha() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(prev), Ok(cur)) = (
        read("1e484140_512x256.rgba"),
        read("draw514.ppm"),
        read("draw515.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let sprite = bench
        .render(
            "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(0.501961, 0.752941, 1.0, 0.501961); }",
            &Image::new(512, 256, tex),
        )
        .unwrap();
    let (w, _, prev) = read_ppm(&prev);
    let (_, _, cur) = read_ppm(&cur);
    let q = Rhombus {
        p1: (-182.25, -193.5),
        p2: (-155.0, -166.25),
        p4: (-155.0, -220.5),
        uv1: (325.0, 0.0),
        uv2: (325.0, 22.0),
        uv4: (347.0, 0.0),
        shift: (-0.221675, 0.0),
        scale: (0.00246305, -0.00434783),
        w: 1.0,
    };
    let sub = blend_error_rhombus(&sprite, &q, prev, cur, w, subtract_weighted);
    let add = blend_error_rhombus(&sprite, &q, prev, cur, w, add_weighted);
    let alpha = blend_error_rhombus(&sprite, &q, prev, cur, w, over);
    assert!(sub < 2.0, "V2 draw should subtract, mean error {sub}");
    assert!(
        add > 10.0 * sub.max(0.1) && alpha > 10.0 * sub.max(0.1),
        "blend mode must matter for V2: subtract {sub}, add {add}, alpha {alpha}"
    );
}

/// Draw 84 of the fight capture uses fragment program `814277a8` (parameters `_Tex` and `_Fog`, 9 instructions, the
/// last one the V1 word) with vertex program `81428734`. The vertex program multiplies the vertex colour by a tint from
/// its third uniform row, here (0.705882, 0.615686, 0.909804, 1) over a white vertex colour. The fragment program
/// mixes `texture x colour` towards the fog colour (0.639216, 0.568627, 0.74902) by the fog alpha 0.396078 and keeps
/// `texture.a x colour.a` as alpha, which the target takes by ordinary alpha blending (V1). Leaving the fog out
/// misses by about 59/255.
#[test]
fn fog_program_mixes_the_tinted_texture_towards_the_fog_colour() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(prev), Ok(cur)) = (
        read("1f917200_512x512.rgba"),
        read("draw83.ppm"),
        read("draw84.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let render = |wgsl: &str| {
        bench
            .render(wgsl, &Image::new(512, 512, tex.clone()))
            .unwrap()
    };
    let fogged = render(
        "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
            let src = color * vec4<f32>(0.705882, 0.615686, 0.909804, 1.0);
            return vec4<f32>(mix(src.rgb, vec3<f32>(0.639216, 0.568627, 0.74902), 0.396078), src.a);
        }",
    );
    let plain = render(
        "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(0.705882, 0.615686, 0.909804, 1.0); }",
    );
    let (w, _, prev) = read_ppm(&prev);
    let (_, _, cur) = read_ppm(&cur);
    let q = Rhombus {
        p1: (-354.75, -284.5),
        p2: (-354.75, 329.5),
        p4: (-313.0, -284.5),
        uv1: (0.0, 72.0),
        uv2: (233.0, 72.0),
        uv4: (0.0, 0.0),
        shift: (-6.24783, 5.18495),
        scale: (0.0552709, -0.0975652),
        w: 28.05,
    };
    let with_fog = blend_error_rhombus(&fogged, &q, prev, cur, w, over);
    let without = blend_error_rhombus(&plain, &q, prev, cur, w, over);
    assert!(
        with_fog < 1.5,
        "fog program should mix towards the fog colour, mean error {with_fog}"
    );
    assert!(
        without > 10.0 * with_fog.max(0.1),
        "the fog must matter: with {with_fog}, without {without}"
    );
}

/// Draw 1993 of a fight capture taken with F12 (frame 20451) is the only draw seen with a V5 program (`81426af0`, last
/// word `81900a19_60050000`). Its vertex colour is (0.501961, 0.501961, 0.501961, 0.709804) over a 128 x 128 texture
/// with alpha from 0 to 1, and the target loses exactly `texture.rgb x colour.rgb`: neither the texture alpha nor
/// the colour alpha weights it (unlike V2, which subtracts `rgb x alpha`). The fit is on 347 covered pixels of one
/// draw, so this pins the observed draw, not a general rule for V5.
#[test]
fn v5_draw_subtracts_its_source_without_weighting_by_alpha() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(prev), Ok(cur)) = (
        read("1e3c0040_128x128.rgba"),
        read("draw1992_v5.ppm"),
        read("draw1993_v5.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let sprite = bench
        .render(
            "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> { return color * vec4<f32>(0.501961, 0.501961, 0.501961, 0.709804); }",
            &Image::new(128, 128, tex),
        )
        .unwrap();
    let (w, _, prev) = read_ppm(&prev);
    let (_, _, cur) = read_ppm(&cur);
    let q = Rhombus {
        p1: (2.0, 0.25),
        p2: (2.0, 18.25),
        p4: (21.0, 0.25),
        uv1: (56.0, 48.0),
        uv2: (56.0, 64.0),
        uv4: (74.0, 48.0),
        shift: (-0.201133, -0.8),
        scale: (0.00201133, -0.00434783),
        w: 1.0,
    };
    let unweighted = blend_error_rhombus(&sprite, &q, prev, cur, w, subtract_unweighted);
    let weighted = blend_error_rhombus(&sprite, &q, prev, cur, w, subtract_weighted);
    let add = blend_error_rhombus(&sprite, &q, prev, cur, w, add_weighted);
    let alpha = blend_error_rhombus(&sprite, &q, prev, cur, w, over);
    assert!(
        unweighted < 2.0,
        "V5 draw should subtract without alpha, mean error {unweighted}"
    );
    assert!(
        weighted > 10.0 * unweighted.max(0.1) && add > 10.0 * unweighted.max(0.1) && alpha > 10.0 * unweighted.max(0.1),
        "alpha weighting must matter for V5: unweighted {unweighted}, weighted {weighted}, add {add}, alpha {alpha}"
    );
}

/// Draw 526 of a capture of the Load Game screen (frame 1410) is the first draw of a scene that composes onto the main
/// target. It uses vertex program `81428600` (305 bytes: positions arrive in clip space and are not transformed, the
/// texture coordinates are normalised) with fragment program `814283a8` (variant V2, last word `81a00c21_60050000`) and
/// samples the previous scene's target (`0x22c00000`, 1024 x 1024) over a 960 x 96 band at rows 47 to 143, one texel per
/// pixel. The colour is white and opaque, so the colour alpha cannot weigh anything here. The target loses exactly
/// `texture.rgb x colour.rgb`: the alpha stored in that texture, 0.035 in the middle of the band, does not weigh it.
/// Draw 515 above, a V2 draw of another program over a BC3 texture, is weighted by the texture alpha (colour alpha
/// alone misses by 35/255 there). Either `814283a8` ignores the texture alpha, or this texture's alpha is not what the
/// sampler returned (it is a render target read back through guest memory); one draw cannot tell which.
#[test]
fn v2_draw_of_the_load_game_band_subtracts_without_weighting_by_texture_alpha() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(prev), Ok(cur)) = (
        read("22c00000_1024x1024.rgba"),
        read("draw482_load.ppm"),
        read("draw526_load.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let sprite = bench
        .render(IDENTITY, &Image::new(1024, 1024, tex))
        .unwrap();
    let (w, _, prev) = read_ppm(&prev);
    let (_, _, cur) = read_ppm(&cur);
    // vertices 0, 1 and 3 of the fan: clip (-1, 0.827206), (1, 0.827206), (-1, 0.474265); texels (0, 47), (960, 47), (0, 143)
    let q = Rhombus {
        p1: (-1.0, 0.827206),
        p2: (1.0, 0.827206),
        p4: (-1.0, 0.474265),
        uv1: (0.0, 47.0),
        uv2: (960.0, 47.0),
        uv4: (0.0, 143.0),
        shift: (0.0, 0.0),
        scale: (1.0, 1.0),
        w: 1.0,
    };
    let unweighted = blend_error_rhombus(&sprite, &q, prev, cur, w, subtract_unweighted);
    let weighted = blend_error_rhombus(&sprite, &q, prev, cur, w, subtract_weighted);
    let add = blend_error_rhombus(&sprite, &q, prev, cur, w, add_weighted);
    let alpha = blend_error_rhombus(&sprite, &q, prev, cur, w, over);
    assert!(
        unweighted < 1.0,
        "the band should subtract the texture without alpha, mean error {unweighted}"
    );
    assert!(
        weighted > 10.0 * unweighted.max(0.1) && add > 10.0 * unweighted.max(0.1) && alpha > 10.0 * unweighted.max(0.1),
        "texture alpha must not weigh the subtraction: unweighted {unweighted}, weighted {weighted}, add {add}, alpha {alpha}"
    );
}

/// One triangle of a draw: positions (vertex-program input), texel coordinates and vertex colours, for draws whose
/// geometry is not a parallelogram (the fan of five vertices drawn as two triangles, indices 0 1 2 3 4 1). The helper
/// multiplies the sampled texel by the interpolated colour (tint included); a shader that applies the colour itself
/// takes white corners.
struct Tri {
    p: [(f32, f32); 3],
    uv: [(f32, f32); 3],
    col: [[f32; 4]; 3],
}

/// `blend_error_rhombus` for a list of triangles. Pixels within 0.02 of an edge are skipped (the rasteriser's edge
/// rule is not modelled); the texel coordinates are the barycentric blend of the corners.
fn blend_error_tris(
    sprite: &Image,
    tris: &[Tri],
    (shift, scale, w): ((f32, f32), (f32, f32), f32),
    (prev, cur, width): (&[u8], &[u8], usize),
    blend: fn([f32; 3], [f32; 4]) -> [f32; 3],
) -> f32 {
    let (mut total, mut n) = (0.0f32, 0usize);
    for py in 0..544usize {
        for pxl in 0..VIEW_W {
            let ndc_x = (pxl as f32 + 0.5 - 480.0) / 480.0;
            let ndc_y = (272.0 - (py as f32 + 0.5)) / 272.0;
            let (x, y) = (
                (ndc_x * w - shift.0) / scale.0,
                (ndc_y * w - shift.1) / scale.1,
            );
            let hit = tris.iter().find_map(|t| {
                let (ax, ay) = (t.p[1].0 - t.p[0].0, t.p[1].1 - t.p[0].1);
                let (bx, by) = (t.p[2].0 - t.p[0].0, t.p[2].1 - t.p[0].1);
                let det = ax * by - ay * bx;
                let (dx, dy) = (x - t.p[0].0, y - t.p[0].1);
                let (l1, l2) = ((dx * by - dy * bx) / det, (ax * dy - ay * dx) / det);
                let l0 = 1.0 - l1 - l2;
                (l0 >= 0.02 && l1 >= 0.02 && l2 >= 0.02).then(|| {
                    let col: [f32; 4] = std::array::from_fn(|c| {
                        l0 * t.col[0][c] + l1 * t.col[1][c] + l2 * t.col[2][c]
                    });
                    (
                        l0 * t.uv[0].0 + l1 * t.uv[1].0 + l2 * t.uv[2].0,
                        l0 * t.uv[0].1 + l1 * t.uv[1].1 + l2 * t.uv[2].1,
                        col,
                    )
                })
            });
            let Some((u, v, col)) = hit else { continue };
            let o = (py * width + pxl) * 3;
            let p = [prev[o] as f32, prev[o + 1] as f32, prev[o + 2] as f32];
            let texel = bilinear4(sprite, u, v);
            let e = blend(p, std::array::from_fn(|i| texel[i] * col[i]));
            total += (0..3)
                .map(|i| (e[i] - cur[o + i] as f32).abs())
                .fold(0.0, f32::max);
            n += 1;
        }
    }
    assert!(
        n > 200,
        "the triangles should cover some pixels, covered {n}"
    );
    total / n as f32
}

/// Draws 3389 and 3390 of the frame-6738 capture use fragment program `814274b8` with vertex program `81428734`:
/// the 374-byte fog program (`814277a8`, parameters `_Tex` and `_Fog`) with the V0 word as its last instruction. The
/// fog parameter holds (0, 0, 0, 0.376471), so the fog colour is black and the "mix" darkens: the shader output is
/// `texture x colour x (1 - 0.376471)` with alpha `texture.a x colour.a`, and the target takes it additively, weighted
/// by that alpha (V0, as in round nine). Mean errors of 255 on the two draws: 0.20 and 0.30 with this model, 9.7 and 31.4
/// taking the result by alpha blending, 7.7 and 4.8 leaving the fog out.
#[test]
fn v0_fog_program_adds_the_darkened_texture_weighted_by_alpha() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(d3388), Ok(d3389), Ok(d3390)) = (
        read("1e506300_512x512.rgba"),
        read("draw3388_fx.ppm"),
        read("draw3389_fx.ppm"),
        read("draw3390_fx.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let sprite = |col: [f32; 4], fog: f32| {
        let wgsl = format!(
            "fn shade(color: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {{
                let src = color * vec4<f32>({}, {}, {}, {});
                return vec4<f32>(mix(src.rgb, vec3<f32>(0.0), {fog}), src.a);
            }}",
            col[0], col[1], col[2], col[3]
        );
        bench
            .render(&wgsl, &Image::new(512, 512, tex.clone()))
            .unwrap()
    };
    // Vertex uniforms: scale (0.019803, -0.0349565), shift (10.7233, -7.33253), w 10.05.
    let view = (
        (10.7233f32, -7.33253f32),
        (0.019803f32, -0.0349565f32),
        10.05f32,
    );
    let (w, _, before) = read_ppm(&d3388);
    let (_, _, after_a) = read_ppm(&d3389);
    let (_, _, after_b) = read_ppm(&d3390);
    // Draw 3389: colour (1, 0, 0, 0.501961); draw 3390: (0.223529, 0.207843, 0.168627, 1). Fan vertices 0 to 4.
    let a = [
        Tri {
            p: [(0.75, 0.0), (-64.5, -65.5), (-64.5, 65.25)],
            uv: [(392.5, 452.5), (369.0, 429.0), (369.0, 476.0)],
            col: [[1.0; 4]; 3],
        },
        Tri {
            p: [(66.0, 65.25), (66.0, -65.5), (-64.5, -65.5)],
            uv: [(416.0, 476.0), (416.0, 429.0), (369.0, 429.0)],
            col: [[1.0; 4]; 3],
        },
    ];
    let b = [
        Tri {
            p: [(-28.5, -0.5), (-103.0, -9.25), (-49.0, 33.0)],
            uv: [(263.0, 400.5), (229.0, 368.0), (229.0, 433.0)],
            col: [[1.0; 4]; 3],
        },
        Tri {
            p: [(45.75, 8.0), (-8.0, -34.25), (-103.0, -9.25)],
            uv: [(297.0, 433.0), (297.0, 368.0), (229.0, 368.0)],
            col: [[1.0; 4]; 3],
        },
    ];
    let col_a = [1.0, 0.0, 0.0, 0.501961];
    let col_b = [0.223529, 0.207843, 0.168627, 1.0];
    let err = |fog: f32, blend: fn([f32; 3], [f32; 4]) -> [f32; 3]| {
        let ea = blend_error_tris(&sprite(col_a, fog), &a, view, (before, after_a, w), blend);
        // Draw 3390 follows draw 3389, so its "before" is the 3389 result.
        let eb = blend_error_tris(&sprite(col_b, fog), &b, view, (after_a, after_b, w), blend);
        (ea, eb)
    };
    let (ea, eb) = err(0.376471, add_weighted);
    let (na, nb) = err(0.0, add_weighted);
    let (oa, ob) = err(0.376471, over);
    assert!(
        ea < 1.0 && eb < 1.0,
        "additive blending of the darkened texture should fit, mean errors {ea}, {eb}"
    );
    assert!(
        na > 5.0 * ea && nb > 5.0 * eb && oa > 5.0 * ea && ob > 5.0 * eb,
        "no fog ({na}, {nb}) and alpha blending ({oa}, {ob}) must fit far worse than {ea}, {eb}"
    );
}

fn replace(_p: [f32; 3], s: [f32; 4]) -> [f32; 3] {
    [s[0], s[1], s[2]]
}

/// Draw 353 of the F12 capture of frame 23468 uses fragment program `814268a0` (`81426af0` without its final word,
/// parameter `_Tex`) with vertex program `81428734`, over an opaque 512 x 256 texture. The vertex colour fades from
/// (0.471, 0.588, 0.714) at the top corners to black at the bottom ones: the output is `texture x colour`, written to
/// the target (an alpha of 1 cannot tell a replacing write from alpha-over; no draw seen has a fractional texture
/// alpha). Leaving the colour out misses by 10.5 of 255, against 1.5 with it (measured on this draw).
#[test]
fn texture_program_without_a_final_word_writes_texture_times_vertex_colour() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(tex), Ok(d352), Ok(d353)) = (
        read("1f79cf80_512x256.rgba"),
        read("draw352_play.ppm"),
        read("draw353_play.ppm"),
    ) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let sprite = bench.render(IDENTITY, &Image::new(512, 256, tex)).unwrap();
    let view = (
        (-30.1104f32, -6.99181f32),
        (0.0592118f32, -0.104522f32),
        30.05f32,
    );
    let (w, _, prev) = read_ppm(&d352);
    let (_, _, cur) = read_ppm(&d353);
    let top = [0.470588, 0.588235, 0.713726, 1.0];
    let bottom = [0.0, 0.0, 0.0, 1.0];
    let tris = |top: [f32; 4], bottom: [f32; 4]| {
        [
            Tri {
                p: [(224.5, 32.5), (62.5, -24.75), (62.5, 90.0)],
                uv: [(107.5, 46.5), (1.0, 1.0), (1.0, 92.0)],
                col: [top, top, bottom],
            },
            Tri {
                p: [(386.25, 90.0), (386.25, -24.75), (62.5, -24.75)],
                uv: [(214.0, 92.0), (214.0, 1.0), (1.0, 1.0)],
                col: [bottom, top, top],
            },
        ]
    };
    let shaded = blend_error_tris(&sprite, &tris(top, bottom), view, (prev, cur, w), replace);
    let white = [1.0; 4];
    let plain = blend_error_tris(&sprite, &tris(white, white), view, (prev, cur, w), replace);
    assert!(
        shaded < 2.5,
        "the program should write texture x vertex colour, mean error {shaded}"
    );
    assert!(
        plain > 3.0 * shaded,
        "leaving the vertex colour out must fit worse: {plain} against {shaded}"
    );
}

/// Draw 350 of the F12 capture of frame 16553 uses fragment program `81426164` (`81425fac`, the colour-only program,
/// without its final word) with vertex program `81428734`: a band of opaque black vertices. The target takes the
/// colour as written: every pixel inside the band is black, while adding or subtracting black would leave the
/// previous target, which misses by 11.8 of 255 (measured). About 25 draws of this program (four captures) were looked at and all have black, opaque vertices, so alpha is untested.
#[test]
fn colour_program_without_a_final_word_writes_the_vertex_colour() {
    let dir = ref_dir();
    let read = |n: &str| std::fs::read(dir.join(n));
    let (Ok(d349), Ok(d350)) = (read("draw349_fill.ppm"), read("draw350_fill.ppm")) else {
        eprintln!("no reference data in {}: skipping", dir.display());
        return;
    };
    let Some(bench) = bench() else { return };
    let white = bench
        .render(IDENTITY, &Image::new(1, 1, vec![255; 4]))
        .unwrap();
    let view = (
        (-30.1104f32, -7.47561f32),
        (0.0592118f32, -0.104522f32),
        30.05f32,
    );
    let (w, _, prev) = read_ppm(&d349);
    let (_, _, cur) = read_ppm(&d350);
    let black = [0.0, 0.0, 0.0, 1.0];
    let tris = [
        Tri {
            p: [(44.0, 126.0), (-541.0, 85.0), (-541.0, 166.75)],
            uv: [(0.5, 0.5); 3],
            col: [black; 3],
        },
        Tri {
            p: [(629.25, 166.75), (629.25, 85.0), (-541.0, 85.0)],
            uv: [(0.5, 0.5); 3],
            col: [black; 3],
        },
    ];
    let written = blend_error_tris(&white, &tris, view, (prev, cur, w), replace);
    let added = blend_error_tris(&white, &tris, view, (prev, cur, w), add_weighted);
    assert!(
        written < 0.5,
        "the band should be written in the vertex colour, mean error {written}"
    );
    assert!(
        added > 10.0 * written.max(0.1),
        "adding black must not fit: {added} against {written}"
    );
}
