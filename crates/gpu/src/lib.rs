//! The GPU backend: draws a `render::PreparedScene` (vertices shaded and textures decoded on the CPU) with wgpu, at
//! any whole multiple of the game's 960 x 544. The CPU rasteriser in `render` stays the reference the tests compare
//! this against.
//!
//! The blends are the ones the CPU rasteriser applies (`render::Blend`): alpha is `src * a + dst * (1 - a)`, add is
//! `dst + src * a`, subtract is `dst - src * a`, and the target's alpha stays opaque.
use render::{Blend, PreparedScene, HEIGHT, WIDTH};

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
        Ok(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.samplers[usize::from(linear)]),
                },
            ],
        }))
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
        // One bind group per decoded texture, and a white one for draws that do not sample.
        let white = self.texture_group(1, 1, &[255; 4], false)?;
        let groups = scene
            .textures
            .iter()
            .map(|t| {
                let side = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
                self.texture_group(side(t.width), side(t.height), &t.rgba, t.linear)
            })
            .collect::<Result<Vec<_>, _>>()?;
        // All triangles in one buffer, in draw order; `runs` says which draw owns which range.
        let mut bytes: Vec<u8> = Vec::new();
        let mut runs: Vec<(std::ops::Range<u32>, &wgpu::BindGroup, usize)> = Vec::new();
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
                    None => &white,
                    Some(t) => groups
                        .get(t)
                        .ok_or_else(|| format!("a draw names texture {t} of {}", groups.len()))?,
                };
                let pipeline = match draw.blend {
                    Blend::Alpha => 0,
                    Blend::Add => 1,
                    Blend::Subtract => 2,
                    Blend::Replace => 3,
                };
                runs.push((first..count, group, pipeline));
            }
        }
        let buffer = (!bytes.is_empty()).then(|| {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("scene vertices"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&buffer, 0, &bytes);
            buffer
        });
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
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
            if let Some(buffer) = &buffer {
                pass.set_vertex_buffer(0, buffer.slice(..));
                let mut current: Option<usize> = None;
                for (range, group, pipeline) in &runs {
                    if current != Some(*pipeline) {
                        pass.set_pipeline(&self.pipelines[*pipeline]);
                        current = Some(*pipeline);
                    }
                    pass.set_bind_group(0, Some(*group), &[]);
                    pass.draw(range.clone(), 0..1);
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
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
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(row) * u64::from(height),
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
