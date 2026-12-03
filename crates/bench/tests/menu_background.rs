//! The menu background (the "Select Play Style" screen, draw 4 of frame 2200) against a reference.
//!
//! Needs the game's data, which is never committed: set `MURAMASA_REF_DIR` (default `game/menu-ref` at the
//! workspace root) to a folder holding
//! - `1f2f7280_1024x512.rgba`: the texture the game uploaded (RGBA8, level 0);
//! - `draw4.ppm`: the render target after that draw, as the reference interpreter produced it
//!   (1024 wide with the 960x544 viewport at the left, black padding to the right).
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
    let bench = match Bench::new() {
        Ok(b) => b,
        Err(Error::NoAdapter) => {
            eprintln!("no GPU adapter: skipping");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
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
