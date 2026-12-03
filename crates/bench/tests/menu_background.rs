//! Draws of the "Select Play Style" menu (frame 2200) against a reference.
//!
//! Needs the game's data, which is never committed: set `MURAMASA_REF_DIR` (default `game/menu-ref` at the
//! workspace root) to a folder holding
//! - `1f2f7280_1024x512.rgba`: the texture the game uploaded (RGBA8, level 0);
//! - `draw4.ppm`: the render target after that draw, as the reference interpreter produced it
//!   (1024 wide with the 960x544 viewport at the left, black padding to the right);
//! - `1f3772c0_512x512.rgba` and `draw5.ppm`: the texture and the target after draw 5 (a glow sprite added over
//!   the background, with vertex colour (0.792157, 1, 1, 1)).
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
