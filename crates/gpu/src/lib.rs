//! The GPU backend: draws a `render::PreparedScene` (vertices shaded and textures decoded on the CPU) with wgpu, at
//! any whole multiple of the game's 960 x 544. The CPU rasteriser in `render` stays the reference the tests compare
//! this against.
//!
//! The blends are the ones the CPU rasteriser applies (`render::Blend`): alpha is `src * a + dst * (1 - a)`, add is
//! `dst + src * a`, subtract is `dst - src * a`, and the target's alpha stays opaque.
//!
//! [`GpuBuffer`]s are the game's colour buffers kept on the GPU at a whole multiple of their size: [`Gpu::draw_onto`]
//! adds a scene to one (with the stencil test of its draws and the alpha the CPU rasteriser accumulates, so a later
//! draw can sample the buffer), [`Gpu::resolve`] makes the texture such a draw reads, and [`Gpu::snapshot`] and
//! [`Gpu::show`] put a buffer's picture in a window.
use render::{Blend, PreparedScene, StencilTest, HEIGHT, WIDTH};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The texture format of the images [`Gpu::render_image`] returns and of the pipelines [`Gpu::headless`] builds.
pub const IMAGE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The largest rectangle with the picture's 960:544 proportions that fits a `width` x `height` target, centred, as
/// `[x, y, width, height]`. An empty target gets an empty rectangle.
pub fn fit(width: u32, height: u32) -> [f32; 4] {
    let (w, h) = (width as f32, height as f32);
    if w <= 0.0 || h <= 0.0 {
        return [0.0; 4];
    }
    let scale = (w / WIDTH as f32).min(h / HEIGHT as f32);
    let (fw, fh) = (WIDTH as f32 * scale, HEIGHT as f32 * scale);
    [
        ((w - fw) / 2.0).floor(),
        ((h - fh) / 2.0).floor(),
        fw.floor(),
        fh.floor(),
    ]
}

/// A screen's pass starts from opaque black.
const CLEAR: wgpu::LoadOp<wgpu::Color> = wgpu::LoadOp::Clear(wgpu::Color::BLACK);

/// A scene of one rectangle covering the 960 x 544 picture with `texture`.
fn full_screen(texture: render::Texture, blend: Blend) -> PreparedScene {
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let corner = |x: f32, y: f32| {
        Some(render::Vertex {
            x,
            y,
            colour: [1.0; 4],
            uv: [x / w, y / h],
        })
    };
    PreparedScene {
        draws: vec![render::PreparedDraw {
            vertices: vec![
                corner(0.0, 0.0),
                corner(0.0, h),
                corner(w, h),
                corner(w, 0.0),
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            texture: Some(0),
            tint: [1.0; 4],
            blend,
            stencil: None,
        }],
        textures: vec![texture],
    }
}

/// One corner of a triangle as the shader reads it: pixel position, texture coordinates, colour with the tint.
const VERTEX_BYTES: usize = 32;

pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    pipelines: [wgpu::RenderPipeline; 4],
    layout: wgpu::BindGroupLayout,
    /// The nearest-texel sampler and the bilinear one: a texture says which it is read with.
    samplers: [wgpu::Sampler; 2],
    pipeline_layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    /// The pipelines that draw into [`GpuBuffer`]s, made when a draw first needs them: one per blend and stencil
    /// state.
    buffer_pipelines: Mutex<PipelineCache>,
    /// The textures uploaded for recent scenes, so a texture the game keeps binding is uploaded once.
    uploads: Mutex<UploadCache>,
}

/// How many scenes a texture stays uploaded after the last one that used it.
const UPLOAD_KEEP_SCENES: u64 = 120;
/// A texture this large (the redrawn text atlases) stays until the budget needs its room: uploading it again when it
/// comes back is a pause.
const UPLOAD_LARGE: usize = 16 << 20;
/// At most this many bytes of uploaded textures are kept (the least recently used go first): pictures that are new
/// every scene (the CPU rasteriser's) would otherwise pile up for `UPLOAD_KEEP_SCENES` scenes.
const UPLOAD_BUDGET: usize = 384 << 20;

/// Uploaded textures by the allocation of their bytes (the decoder hands out the same allocation for the same
/// decoded texture), their size and their filter. The entry keeps the allocation alive, so its address cannot be reused for other
/// bytes while it is cached.
#[derive(Default)]
struct UploadCache {
    entries: HashMap<(usize, usize, usize, bool), Uploaded>,
    /// The bytes of the textures kept, and the most they may be.
    bytes: usize,
    budget: usize,
    /// Scenes built so far.
    scenes: u64,
    /// Textures uploaded so far.
    uploads: u64,
}

impl UploadCache {
    /// Lets the least recently used uploads go until the kept bytes are within the budget.
    fn keep_to_budget(&mut self) {
        while self.bytes > self.budget {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_scene)
                .map(|(k, _)| *k)
            else {
                break;
            };
            let gone = self.entries.remove(&oldest).expect("listed");
            self.bytes -= gone.bytes.len();
        }
    }
}

struct Uploaded {
    bytes: Arc<[u8]>,
    group: wgpu::BindGroup,
    last_scene: u64,
}

/// How many buffer pipelines are kept before the cache starts again.
const MAX_BUFFER_PIPELINES: usize = 256;

/// The pipelines for buffers by blend index and stencil state.
type PipelineCache = HashMap<(usize, Option<StencilKey>), Arc<wgpu::RenderPipeline>>;

/// The format of the colour buffers: the game's four bytes a pixel, in the order the CPU rasteriser keeps them.
const BUFFER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How many sizes of itself a buffer keeps as textures. The game reads a buffer at one or two; the limit is for
/// what it could ask, at 64 MB a texture.
const RESOLVED_KEPT: usize = 4;

/// A colour buffer of the game kept on the GPU, at a whole multiple of its size.
pub struct GpuBuffer {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    stencil: wgpu::TextureView,
    scale: u32,
    width: u32,
    height: u32,
    /// The textures [`Gpu::resolve`] has copied this buffer into, one per size, the most recently used last.
    resolved: Mutex<Vec<wgpu::Texture>>,
}

impl GpuBuffer {
    /// The size of the buffer in game pixels.
    pub fn game_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The size of the buffer in pixels of the GPU.
    pub fn size(&self) -> (u32, u32) {
        (self.width * self.scale, self.height * self.scale)
    }
}

/// What [`Gpu::build`] makes of a scene: its draws as runs over one vertex buffer.
struct Built {
    groups: Vec<wgpu::BindGroup>,
    vertices: Option<wgpu::Buffer>,
    runs: Vec<Run>,
}

struct Run {
    range: std::ops::Range<u32>,
    group: usize,
    blend: usize,
    stencil: Option<StencilTest>,
}

/// The part of a stencil test a pipeline is built with; the reference is set per draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StencilKey {
    func: u32,
    stencil_fail: u32,
    depth_pass: u32,
    compare_mask: u8,
    write_mask: u8,
}

/// A picture read back from the GPU: row-major RGBA8.
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Gpu {
    /// A device of its own with no window, drawing into [`IMAGE_FORMAT`] images. An error names why no adapter or
    /// device could be had.
    pub fn headless() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .map_err(|e| format!("no GPU adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("muramasa gpu"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("no GPU device: {e}"))?;
        Ok(Gpu::new(device, queue, IMAGE_FORMAT))
    }

    /// A backend that draws into targets of `format` with an existing device (the player's window surface).
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Gpu {
        let module = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let sampler = |filter: wgpu::FilterMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        let samplers = [
            sampler(wgpu::FilterMode::Nearest),
            sampler(wgpu::FilterMode::Linear),
        ];
        let pipeline = |blend: Blend| {
            let colour = match blend {
                Blend::Alpha => wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                    operation: wgpu::BlendOperation::Add,
                },
                Blend::Add => wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                Blend::Subtract => wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::SrcAlpha,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::ReverseSubtract,
                },
                Blend::Replace => wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::Zero,
                    operation: wgpu::BlendOperation::Add,
                },
            };
            // The target is an opaque picture for the window: its alpha is kept for every blend, `Replace` included
            // (the CPU rasteriser, which draws the offscreen buffers, does replace alpha).
            let alpha = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("scene draws"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_BYTES as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState { color: colour, alpha }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = [
            pipeline(Blend::Alpha),
            pipeline(Blend::Add),
            pipeline(Blend::Subtract),
            pipeline(Blend::Replace),
        ];
        Gpu {
            device,
            queue,
            format,
            pipelines,
            layout,
            samplers,
            pipeline_layout,
            module,
            buffer_pipelines: Mutex::new(HashMap::new()),
            uploads: Mutex::new(UploadCache {
                budget: UPLOAD_BUDGET,
                ..UploadCache::default()
            }),
        }
    }

    /// The device and queue, for a caller that shares them (the window surface).
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// A texture and its bind group; a size of zero, over the GPU's limit, or not matching the bytes is an error.
    fn texture_group(
        &self,
        width: u32,
        height: u32,
        rgba: &[u8],
        linear: bool,
    ) -> Result<wgpu::BindGroup, String> {
        let limit = self.device.limits().max_texture_dimension_2d;
        // Dimensions first: only a size within the limit has a byte count that cannot overflow.
        let fits = width != 0
            && height != 0
            && width <= limit
            && height <= limit
            && rgba.len() as u64 == u64::from(width) * u64::from(height) * 4;
        if !fits {
            return Err(format!(
                "a {width}x{height} texture of {} bytes cannot be drawn (the GPU's limit is {limit} pixels)",
                rgba.len()
            ));
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Ok(self.view_group(&view, linear))
    }

    /// The bind group of a scene texture: the one uploaded already for the same bytes, or a new upload.
    fn uploaded_group(&self, t: &render::Texture) -> Result<wgpu::BindGroup, String> {
        let key = (
            Arc::as_ptr(&t.rgba).cast::<u8>() as usize,
            t.width,
            t.height,
            t.linear,
        );
        let mut cache = self.uploads.lock().expect("upload cache");
        let scene = cache.scenes;
        if let Some(entry) = cache.entries.get_mut(&key) {
            entry.last_scene = scene;
            return Ok(entry.group.clone());
        }
        let side = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let group = self.texture_group(side(t.width), side(t.height), &t.rgba, t.linear)?;
        cache.uploads += 1;
        cache.bytes += t.rgba.len();
        cache.entries.insert(
            key,
            Uploaded {
                bytes: Arc::clone(&t.rgba),
                group: group.clone(),
                last_scene: scene,
            },
        );
        Ok(group)
    }

    /// Ends a scene's uploads: textures no scene has used for a while are let go.
    fn forget_old_uploads(&self) {
        let mut cache = self.uploads.lock().expect("upload cache");
        cache.scenes += 1;
        let now = cache.scenes;
        let mut freed = 0;
        cache.entries.retain(|_, e| {
            let keep = e.bytes.len() >= UPLOAD_LARGE || now - e.last_scene <= UPLOAD_KEEP_SCENES;
            if !keep {
                freed += e.bytes.len();
            }
            keep
        });
        cache.bytes -= freed;
        cache.keep_to_budget();
    }

    /// Sets how many bytes of uploaded textures are kept at most (384 MiB unless set).
    pub fn set_upload_budget(&self, bytes: usize) {
        let mut cache = self.uploads.lock().expect("upload cache");
        cache.budget = bytes;
        cache.keep_to_budget();
    }

    /// The bytes of the uploaded textures kept for later scenes.
    pub fn uploaded_bytes(&self) -> usize {
        self.uploads.lock().expect("upload cache").bytes
    }

    /// How many scene textures have been uploaded to the GPU so far (a texture used again is not uploaded again).
    pub fn texture_uploads(&self) -> u64 {
        self.uploads.lock().expect("upload cache").uploads
    }

    /// The bind group that reads `view` with the nearest-texel sampler, or the bilinear one when `linear`.
    fn view_group(&self, view: &wgpu::TextureView, linear: bool) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.samplers[usize::from(linear)]),
                },
            ],
        })
    }

    /// Draws `scene` into `target` (cleared to opaque black first), whose format is the one this backend was made for;
    /// the 960 x 544 picture fills the whole target.
    pub fn draw(&self, scene: &PreparedScene, target: &wgpu::TextureView) -> Result<(), String> {
        self.draw_in(scene, target, None)
    }

    /// Draws `scene` into a `width` x `height` target keeping the picture's proportions: the largest centred
    /// rectangle that fits (see [`fit`]) gets the picture, the rest stays black.
    pub fn draw_fitted(
        &self,
        scene: &PreparedScene,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        self.draw_in(scene, target, Some(fit(width, height)))
    }

    fn draw_in(
        &self,
        scene: &PreparedScene,
        target: &wgpu::TextureView,
        viewport: Option<[f32; 4]>,
    ) -> Result<(), String> {
        self.draw_with(scene, &[], target, viewport, CLEAR)
    }

    /// Lays `picture` over what `target` already holds, blended by its alpha, over the same rectangle the game's
    /// picture takes in a `width` x `height` target.
    pub fn draw_over(
        &self,
        picture: &render::Texture,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let scene = full_screen(picture.clone(), Blend::Alpha);
        let viewport = Some(fit(width, height));
        self.draw_with(&scene, &[], target, viewport, wgpu::LoadOp::Load)
    }

    /// Draws `scene` into the screen `target`, reading the textures named in `sources` (a slot of
    /// `scene.textures` and the view to read in its place) from the views instead of from the scene.
    fn draw_with(
        &self,
        scene: &PreparedScene,
        sources: &[(usize, &wgpu::TextureView)],
        target: &wgpu::TextureView,
        viewport: Option<[f32; 4]>,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Result<(), String> {
        let built = self.build(scene, sources)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some([x, y, w, h]) = viewport {
                pass.set_viewport(x, y, w, h, 0.0, 1.0);
            }
            if let Some(buffer) = &built.vertices {
                pass.set_vertex_buffer(0, buffer.slice(..));
                let mut current: Option<usize> = None;
                for run in &built.runs {
                    if current != Some(run.blend) {
                        pass.set_pipeline(&self.pipelines[run.blend]);
                        current = Some(run.blend);
                    }
                    pass.set_bind_group(0, Some(&built.groups[run.group]), &[]);
                    pass.draw(run.range.clone(), 0..1);
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// The bind groups, the vertex buffer and the runs of a scene's draws.
    fn build(
        &self,
        scene: &PreparedScene,
        sources: &[(usize, &wgpu::TextureView)],
    ) -> Result<Built, String> {
        // One bind group per texture, and a white one at the end for draws that do not sample.
        let groups = scene
            .textures
            .iter()
            .enumerate()
            .map(|(slot, t)| match sources.iter().find(|(s, _)| *s == slot) {
                Some((_, view)) => Ok(self.view_group(view, t.linear)),
                None => self.uploaded_group(t),
            })
            .collect::<Result<Vec<_>, _>>();
        // Also when a texture failed: the uploads made before it count against the budget.
        self.forget_old_uploads();
        let mut groups = groups?;
        let white = groups.len();
        groups.push(self.texture_group(1, 1, &[255; 4], false)?);
        // All triangles in one buffer, in draw order; a run says which draw owns which range.
        let mut bytes: Vec<u8> = Vec::new();
        let mut runs: Vec<Run> = Vec::new();
        let mut count = 0u32;
        for draw in &scene.draws {
            let first = count;
            for [i, j, k] in &draw.triangles {
                if let (Some(a), Some(b), Some(c)) =
                    (draw.vertices[*i], draw.vertices[*j], draw.vertices[*k])
                {
                    for v in [a, b, c] {
                        let colour = [
                            v.colour[0] * draw.tint[0],
                            v.colour[1] * draw.tint[1],
                            v.colour[2] * draw.tint[2],
                            v.colour[3] * draw.tint[3],
                        ];
                        for f in [
                            v.x, v.y, v.uv[0], v.uv[1], colour[0], colour[1], colour[2], colour[3],
                        ] {
                            bytes.extend_from_slice(&f.to_le_bytes());
                        }
                        count += 1;
                    }
                }
            }
            if count > first {
                let group = match draw.texture {
                    None => white,
                    Some(t) if t < white => t,
                    Some(t) => return Err(format!("a draw names texture {t} of {white}")),
                };
                let blend = match draw.blend {
                    Blend::Alpha => 0,
                    Blend::Add => 1,
                    Blend::Subtract => 2,
                    Blend::Replace => 3,
                };
                runs.push(Run {
                    range: first..count,
                    group,
                    blend,
                    stencil: draw.stencil,
                });
            }
        }
        let vertices = (!bytes.is_empty()).then(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene vertices"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&buffer, 0, &bytes);
            buffer
        });
        Ok(Built {
            groups,
            vertices,
            runs,
        })
    }

    /// The largest whole multiple of the game's 960 x 544 a colour buffer can be drawn at on this GPU.
    pub fn max_scale(&self) -> u32 {
        let limit = self.device.limits().max_texture_dimension_2d;
        (limit / WIDTH as u32).min(limit / HEIGHT as u32).max(1)
    }

    /// A colour buffer of `width` x `height` game pixels kept on the GPU at `scale` times that size, transparent black
    /// and with a cleared stencil, to be drawn into with [`Gpu::draw_onto`]. A size over the GPU's limit is an error.
    pub fn new_buffer(&self, width: u32, height: u32, scale: u32) -> Result<GpuBuffer, String> {
        // The vertex shader maps the game's 960 x 544 onto the target, so that is the one size drawn into.
        if (width, height) != (WIDTH as u32, HEIGHT as u32) {
            return Err(format!(
                "a {width}x{height} buffer is not drawn on the GPU: only {WIDTH}x{HEIGHT}"
            ));
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        let size = |n: u32| n.checked_mul(scale).filter(|s| (1..=limit).contains(s));
        let (Some(w), Some(h)) = (size(width), size(height)) else {
            return Err(format!(
                "a {width}x{height} buffer at {scale} times is over this GPU's texture limit of {limit} pixels"
            ));
        };
        let extent = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("colour buffer"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: BUFFER_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let stencil = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("stencil"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Stencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear buffer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        self.queue.submit(Some(encoder.finish()));
        Ok(GpuBuffer {
            texture,
            view,
            stencil: stencil.create_view(&wgpu::TextureViewDescriptor::default()),
            scale,
            width,
            height,
            resolved: Mutex::default(),
        })
    }

    /// The pipeline that draws with `blend` (an index into the blends) and `stencil` into a buffer.
    fn buffer_pipeline(
        &self,
        blend: usize,
        stencil: Option<StencilKey>,
    ) -> Arc<wgpu::RenderPipeline> {
        let mut cache = self.buffer_pipelines.lock().expect("pipeline cache");
        if let Some(p) = cache.get(&(blend, stencil)) {
            return p.clone();
        }
        let factor = |src, dst| wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        };
        use wgpu::BlendFactor as F;
        // The colour as the CPU rasteriser blends it, and the alpha it keeps for a later draw that samples the buffer:
        // coverage accumulates under alpha blending and add, stays under subtract, and is replaced by a fill.
        let (colour, alpha) = match blend {
            0 => (
                factor(F::SrcAlpha, F::OneMinusSrcAlpha),
                factor(F::One, F::OneMinusSrcAlpha),
            ),
            1 => (factor(F::SrcAlpha, F::One), factor(F::One, F::One)),
            2 => (
                wgpu::BlendComponent {
                    operation: wgpu::BlendOperation::ReverseSubtract,
                    ..factor(F::SrcAlpha, F::One)
                },
                factor(F::Zero, F::One),
            ),
            _ => (factor(F::One, F::Zero), factor(F::One, F::Zero)),
        };
        let op = |n: u32| match n {
            1 => wgpu::StencilOperation::Zero,
            2 => wgpu::StencilOperation::Replace,
            3 => wgpu::StencilOperation::IncrementClamp,
            4 => wgpu::StencilOperation::DecrementClamp,
            5 => wgpu::StencilOperation::Invert,
            6 => wgpu::StencilOperation::IncrementWrap,
            7 => wgpu::StencilOperation::DecrementWrap,
            _ => wgpu::StencilOperation::Keep,
        };
        let (face, read_mask, write_mask) = match stencil {
            Some(k) => (
                wgpu::StencilFaceState {
                    compare: match k.func {
                        0 => wgpu::CompareFunction::Never,
                        1 => wgpu::CompareFunction::Less,
                        2 => wgpu::CompareFunction::Equal,
                        3 => wgpu::CompareFunction::LessEqual,
                        4 => wgpu::CompareFunction::Greater,
                        5 => wgpu::CompareFunction::NotEqual,
                        6 => wgpu::CompareFunction::GreaterEqual,
                        _ => wgpu::CompareFunction::Always,
                    },
                    fail_op: op(k.stencil_fail),
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: op(k.depth_pass),
                },
                u32::from(k.compare_mask),
                u32::from(k.write_mask),
            ),
            // No stencil test: every fragment passes and the stencil is left as it is.
            None => (wgpu::StencilFaceState::IGNORE, 0xff, 0),
        };
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("buffer draws"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: VERTEX_BYTES as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: BUFFER_FORMAT,
                        blend: Some(wgpu::BlendState { color: colour, alpha }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Stencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask,
                        write_mask,
                    },
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        let pipeline = Arc::new(pipeline);
        // The stencil states come from the game's draws: a cache that only grew would keep every state ever seen.
        // The few a game uses fit; past the bound the cache starts again (the pipelines in use stay alive in their
        // passes).
        if cache.len() >= MAX_BUFFER_PIPELINES {
            cache.clear();
        }
        cache.insert((blend, stencil), pipeline.clone());
        pipeline
    }

    /// Draws `scene` onto what `buffer` holds, as the game's scenes add to the buffer they draw into: the stencil
    /// starts at zero for every scene. `sources` names textures of the scene to read from views in place of the
    /// scene's own (a texture that is another colour buffer).
    pub fn draw_onto(
        &self,
        buffer: &GpuBuffer,
        scene: &PreparedScene,
        sources: &[(usize, &wgpu::TextureView)],
    ) -> Result<(), String> {
        let built = self.build(scene, sources)?;
        let Some(vertices) = &built.vertices else {
            return Ok(());
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene onto buffer"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &buffer.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &buffer.stencil,
                    depth_ops: None,
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_vertex_buffer(0, vertices.slice(..));
            for run in &built.runs {
                let key = run.stencil.map(|s| StencilKey {
                    func: s.func,
                    stencil_fail: s.stencil_fail,
                    depth_pass: s.depth_pass,
                    compare_mask: s.compare_mask,
                    write_mask: s.write_mask,
                });
                pass.set_pipeline(&self.buffer_pipeline(run.blend, key));
                if let Some(s) = run.stencil {
                    pass.set_stencil_reference(u32::from(s.reference));
                }
                pass.set_bind_group(0, Some(&built.groups[run.group]), &[]);
                pass.draw(run.range.clone(), 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// The top left `width` x `height` game pixels of `buffer` as a texture of that many pixels (times the buffer's
    /// scale), transparent where the buffer is smaller: the texture a draw reads when it samples the buffer.
    /// The texture belongs to the buffer: only read it. Asking again for the same size usually gives the same one
    /// with the buffer's picture of then, so draw with it before asking again.
    pub fn resolve(
        &self,
        buffer: &GpuBuffer,
        width: u32,
        height: u32,
    ) -> Result<wgpu::Texture, String> {
        let limit = self.device.limits().max_texture_dimension_2d;
        let size = |n: u32| {
            n.checked_mul(buffer.scale)
                .filter(|s| (1..=limit).contains(s))
        };
        let (Some(w), Some(h)) = (size(width), size(height)) else {
            return Err(format!(
                "a {width}x{height} texture of a buffer is over this GPU's limit"
            ));
        };
        // A new texture has to be cleared where the copy does not reach (64 MB for a 4096 x 4096 one), so they
        // are kept and copied into again. What lies outside the buffer is never written and stays clear.
        let texture = {
            let mut kept = buffer.resolved.lock().unwrap_or_else(|e| e.into_inner());
            let texture = match kept.iter().position(|t| (t.width(), t.height()) == (w, h)) {
                Some(at) => kept.remove(at),
                None => {
                    if kept.len() == RESOLVED_KEPT {
                        kept.remove(0);
                    }
                    self.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("buffer as texture"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: BUFFER_FORMAT,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    })
                }
            };
            kept.push(texture.clone());
            texture
        };
        let (bw, bh) = buffer.size();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_texture(
            buffer.texture.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d {
                width: w.min(bw),
                height: h.min(bh),
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        Ok(texture)
    }

    /// `buffer` redrawn at `scale` times the game's size, as a new buffer: what it holds is enlarged (or reduced) with
    /// the bilinear filter, colour and alpha as they are. The stencil is not kept (it starts at zero in every scene).
    pub fn rescaled(&self, buffer: &GpuBuffer, scale: u32) -> Result<GpuBuffer, String> {
        let target = self.new_buffer(buffer.width, buffer.height, scale)?;
        let corner = |x: f32, y: f32| {
            Some(render::Vertex {
                x,
                y,
                colour: [1.0; 4],
                uv: [x / WIDTH as f32, y / HEIGHT as f32],
            })
        };
        let (w, h) = (WIDTH as f32, HEIGHT as f32);
        let scene = PreparedScene {
            draws: vec![render::PreparedDraw {
                vertices: vec![
                    corner(0.0, 0.0),
                    corner(0.0, h),
                    corner(w, h),
                    corner(w, 0.0),
                ],
                triangles: vec![[0, 1, 2], [0, 2, 3]],
                texture: Some(0),
                tint: [1.0; 4],
                blend: Blend::Replace,
                stencil: None,
            }],
            textures: vec![render::Texture {
                width: 1,
                height: 1,
                rgba: vec![0; 4].into(),
                linear: true,
            }],
        };
        self.draw_onto(&target, &scene, &[(0, &buffer.view)])?;
        Ok(target)
    }

    /// A copy of what `buffer` holds now, which later draws into the buffer do not change: the picture to show.
    pub fn snapshot(&self, buffer: &GpuBuffer) -> wgpu::Texture {
        let (w, h) = buffer.size();
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: BUFFER_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_texture(
            buffer.texture.as_image_copy(),
            texture.as_image_copy(),
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        texture
    }

    /// Shows a picture (a [`Gpu::snapshot`]) in a `width` x `height` target keeping its proportions, as the game's
    /// screen: the colour as it is, opaque, over black.
    pub fn show(
        &self,
        picture: &wgpu::TextureView,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let unread = render::Texture {
            width: 1,
            height: 1,
            rgba: vec![0; 4].into(),
            linear: true,
        };
        let scene = full_screen(unread, Blend::Replace);
        let viewport = Some(fit(width, height));
        self.draw_with(&scene, &[(0, picture)], target, viewport, CLEAR)
    }

    /// What `buffer` holds, read back at its own size (the game's size times its scale).
    pub fn read_buffer(&self, buffer: &GpuBuffer) -> Result<Image, String> {
        let (w, h) = buffer.size();
        self.read_image(&buffer.texture, w, h)
    }

    /// Reads the first `width` x `height` pixels of a 4-bytes-a-pixel `texture` (made with `COPY_SRC`) back to the
    /// CPU, in the texture's own channel order.
    pub fn read_image(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Image, String> {
        let target = texture;
        // Rows of the copy are padded to 256 bytes.
        let row = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        // One staging buffer holds the whole picture: a picture over the device's buffer limit is an error here,
        // not a validation panic from the allocation.
        let bytes = u64::from(row) * u64::from(height);
        let limit = self.device.limits().max_buffer_size;
        if bytes > limit {
            return Err(format!(
                "a {width}x{height} picture needs {bytes} bytes to read back, over this GPU's buffer limit of {limit}"
            ));
        }
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = sender.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("GPU poll: {e}"))?;
        receiver
            .recv()
            .map_err(|e| format!("GPU readback: {e}"))?
            .map_err(|e| format!("GPU readback: {e}"))?;
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| format!("GPU readback: {e}"))?;
        let mut rgba = Vec::with_capacity((4 * width * height) as usize);
        for y in 0..height as usize {
            let start = y * row as usize;
            rgba.extend_from_slice(&mapped[start..start + 4 * width as usize]);
        }
        drop(mapped);
        readback.unmap();
        Ok(Image {
            width: width as usize,
            height: height as usize,
            rgba,
        })
    }

    /// Draws `scene` at `scale` times the game's 960 x 544 and reads the picture back (a headless backend only). A
    /// size over the GPU's texture limit is an error, not a panic.
    pub fn render_image(&self, scene: &PreparedScene, scale: u32) -> Result<Image, String> {
        assert!(scale >= 1, "scale is a whole number of at least 1");
        assert_eq!(
            self.format, IMAGE_FORMAT,
            "render_image needs a backend made for IMAGE_FORMAT"
        );
        let limit = self.device.limits().max_texture_dimension_2d;
        let size = |base: usize| {
            u32::try_from(base)
                .ok()
                .and_then(|b| b.checked_mul(scale))
                .filter(|n| *n <= limit)
        };
        let (Some(width), Some(height)) = (size(WIDTH), size(HEIGHT)) else {
            return Err(format!(
                "a picture at {scale} times {WIDTH}x{HEIGHT} is over this GPU's texture limit of {limit} pixels"
            ));
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: IMAGE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.draw(
            scene,
            &target.create_view(&wgpu::TextureViewDescriptor::default()),
        )?;
        self.read_image(&target, width, height)
    }
}
