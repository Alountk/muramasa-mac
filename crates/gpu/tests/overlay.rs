//! A picture laid over what a target already holds (the settings menu over the game). A machine with no GPU adapter
//! skips this test.
use gpu::{Gpu, IMAGE_FORMAT};
use render::{Blend, PreparedDraw, PreparedScene, Texture, Vertex, HEIGHT, WIDTH};

fn white_screen() -> PreparedScene {
    let corner = |x: usize, y: usize| {
        Some(Vertex {
            x: x as f32,
            y: y as f32,
            colour: [1.0; 4],
            uv: [0.0; 2],
        })
    };
    PreparedScene {
        draws: vec![PreparedDraw {
            vertices: vec![
                corner(0, 0),
                corner(0, HEIGHT),
                corner(WIDTH, HEIGHT),
                corner(WIDTH, 0),
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            texture: None,
            tint: [1.0; 4],
            blend: Blend::Replace,
            stencil: None,
        }],
        textures: Vec::new(),
    }
}

#[test]
fn an_overlay_blends_with_what_the_target_holds() {
    let Ok(gpu) = Gpu::headless() else {
        eprintln!("skipped: no GPU");
        return;
    };
    let (w, h) = (WIDTH as u32, HEIGHT as u32);
    let target = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: IMAGE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    gpu.draw(&white_screen(), &view).expect("draw");
    // Two texels: the left half of the overlay is half-opaque black, the right half is clear.
    let overlay = Texture {
        width: 2,
        height: 1,
        rgba: vec![0, 0, 0, 128, 0, 0, 0, 0].into(),
        linear: false,
    };
    gpu.draw_over(&overlay, &view, w, h).expect("overlay");
    let image = gpu.read_image(&target, w, h).expect("read");
    let red = |x: usize| image.rgba[(HEIGHT / 2 * WIDTH + x) * 4];
    assert!((126..=128).contains(&red(WIDTH / 4)), "{}", red(WIDTH / 4));
    assert_eq!(red(WIDTH * 3 / 4), 255);
}
