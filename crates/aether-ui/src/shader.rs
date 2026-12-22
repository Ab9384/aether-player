use aether_engine::VideoFrameBuffer;
use bytemuck::{Pod, Zeroable};
use iced::mouse;
use iced::widget::shader::{self, wgpu, Viewport};
use iced::Rectangle;

const LIQUID_GLASS_WGSL: &str = include_str!("../../../assets/shaders/liquid_glass.wgsl");

/// Defines a single floating Liquid Glass region in logical window coordinates.
#[derive(Debug, Clone, Copy, Default)]
pub struct GlassRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub opacity: f32,
    pub active: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    resolution: [f32; 2],
    texel_size: [f32; 2],
    time: f32,
    has_video: f32,
    hud_opacity: f32,
    blur_offset: f32,
    ambient_color: [f32; 4],
    glass_rect_0: [f32; 4],
    glass_meta_0: [f32; 4],
    glass_rect_1: [f32; 4],
    glass_meta_1: [f32; 4],
    glass_rect_2: [f32; 4],
    glass_meta_2: [f32; 4],
    glass_rect_3: [f32; 4],
    glass_meta_3: [f32; 4],
}

/// `iced::widget::shader::Program` driving the live video + Dual-Kawase Liquid Glass viewport.
#[derive(Debug, Clone)]
pub struct VideoGlassProgram {
    pub frame_buffer: VideoFrameBuffer,
    pub time_secs: f32,
    pub hud_opacity: f32,
    pub ambient_rgb: [f32; 3],
    pub regions: [GlassRegion; 4],
}

#[derive(Debug, Clone)]
pub struct VideoGlassPrimitive {
    frame_buffer: VideoFrameBuffer,
    time_secs: f32,
    hud_opacity: f32,
    ambient_rgb: [f32; 3],
    regions: [GlassRegion; 4],
}

impl<Message> shader::Program<Message> for VideoGlassProgram {
    type State = ();
    type Primitive = VideoGlassPrimitive;

    fn draw(
        &self,
        _state: &Self::State,
        _cursor: mouse::Cursor,
        _bounds: Rectangle,
    ) -> Self::Primitive {
        VideoGlassPrimitive {
            frame_buffer: self.frame_buffer.clone(),
            time_secs: self.time_secs,
            hud_opacity: self.hud_opacity,
            ambient_rgb: self.ambient_rgb,
            regions: self.regions,
        }
    }
}

struct GlassGpuPipeline {
    down_pipeline: wgpu::RenderPipeline,
    up_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform_buf: wgpu::Buffer,
    video_tex: wgpu::Texture,
    video_view: wgpu::TextureView,
    video_size: (u32, u32),
    last_frame_gen: u64,
    has_video: bool,
    blur_a_tex: wgpu::Texture,
    blur_a_view: wgpu::TextureView,
    blur_b_tex: wgpu::Texture,
    blur_b_view: wgpu::TextureView,
    blur_size: (u32, u32),
}

impl GlassGpuPipeline {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("aether-liquid-glass-wgsl"),
            source: wgpu::ShaderSource::Wgsl(LIQUID_GLASS_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("aether-glass-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("aether-glass-pipeline-layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let make_pipeline = |label: &str, entry: &str, fmt: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_fullscreen",
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: entry,
                    targets: &[Some(wgpu::ColorTargetState {
                        format: fmt,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        };

        let blur_fmt = wgpu::TextureFormat::Rgba8Unorm;
        let down_pipeline = make_pipeline("kawase-down", "fs_kawase_down", blur_fmt);
        let up_pipeline = make_pipeline("kawase-up", "fs_kawase_up", blur_fmt);
        let composite_pipeline = make_pipeline("glass-composite", "fs_composite", target_format);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("aether-linear-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("aether-glass-uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (video_tex, video_view) = create_rgba_texture(device, 2, 2, "aether-video-tex", false);
        let (blur_a_tex, blur_a_view) = create_rgba_texture(device, 320, 180, "aether-blur-a", true);
        let (blur_b_tex, blur_b_view) = create_rgba_texture(device, 320, 180, "aether-blur-b", true);

        Self {
            down_pipeline,
            up_pipeline,
            composite_pipeline,
            bind_group_layout,
            sampler,
            uniform_buf,
            video_tex,
            video_view,
            video_size: (2, 2),
            last_frame_gen: 0,
            has_video: false,
            blur_a_tex,
            blur_a_view,
            blur_b_tex,
            blur_b_view,
            blur_size: (320, 180),
        }
    }

    fn ensure_video_texture(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self.video_size != (width, height) {
            let (tex, view) = create_rgba_texture(device, width, height, "aether-video-tex", false);
            self.video_tex = tex;
            self.video_view = view;
            self.video_size = (width, height);
        }
        let bw = (width / 4).clamp(64, 640);
        let bh = (height / 4).clamp(36, 360);
        if self.blur_size != (bw, bh) {
            let (ta, va) = create_rgba_texture(device, bw, bh, "aether-blur-a", true);
            let (tb, vb) = create_rgba_texture(device, bw, bh, "aether-blur-b", true);
            self.blur_a_tex = ta;
            self.blur_a_view = va;
            self.blur_b_tex = tb;
            self.blur_b_view = vb;
            self.blur_size = (bw, bh);
        }
    }

    fn make_bind_group(
        &self,
        device: &wgpu::Device,
        src_view: &wgpu::TextureView,
        blur_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("aether-glass-bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(blur_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

fn create_rgba_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    label: &str,
    render_target: bool,
) -> (wgpu::Texture, wgpu::TextureView) {
    let mut usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    if render_target {
        usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

impl shader::Primitive for VideoGlassPrimitive {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        storage: &mut shader::Storage,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        if !storage.has::<GlassGpuPipeline>() {
            storage.store(GlassGpuPipeline::new(device, format));
        }
        let Some(pipeline) = storage.get_mut::<GlassGpuPipeline>() else {
            return;
        };

        if let Some((gen, w, h, rgba)) = self.frame_buffer.read_if_newer(pipeline.last_frame_gen) {
            pipeline.ensure_video_texture(device, w, h);
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &pipeline.video_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            pipeline.last_frame_gen = gen;
            pipeline.has_video = true;
        }

        let scale = viewport.scale_factor() as f32;
        let phys_w = (bounds.width * scale).max(1.0);
        let phys_h = (bounds.height * scale).max(1.0);
        let (bw, bh) = pipeline.blur_size;

        let pack = |r: GlassRegion| -> ([f32; 4], [f32; 4]) {
            (
                [r.x * scale, r.y * scale, r.width * scale, r.height * scale],
                [
                    r.radius * scale,
                    r.opacity,
                    if r.active { 1.0 } else { 0.0 },
                    0.0,
                ],
            )
        };
        let (r0, m0) = pack(self.regions[0]);
        let (r1, m1) = pack(self.regions[1]);
        let (r2, m2) = pack(self.regions[2]);
        let (r3, m3) = pack(self.regions[3]);

        let uniforms = Uniforms {
            resolution: [phys_w, phys_h],
            texel_size: [1.0 / (bw as f32).max(1.0), 1.0 / (bh as f32).max(1.0)],
            time: self.time_secs,
            has_video: if pipeline.has_video { 1.0 } else { 0.0 },
            hud_opacity: self.hud_opacity,
            blur_offset: 2.25,
            ambient_color: [
                self.ambient_rgb[0],
                self.ambient_rgb[1],
                self.ambient_rgb[2],
                1.0,
            ],
            glass_rect_0: r0,
            glass_meta_0: m0,
            glass_rect_1: r1,
            glass_meta_1: m1,
            glass_rect_2: r2,
            glass_meta_2: m2,
            glass_rect_3: r3,
            glass_meta_3: m3,
        };
        queue.write_buffer(&pipeline.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        // Cache bind groups for render() by storing a lightweight struct in storage.
        let bg_down = pipeline.make_bind_group(device, &pipeline.video_view, &pipeline.blur_b_view);
        let bg_up = pipeline.make_bind_group(device, &pipeline.blur_a_view, &pipeline.video_view);
        let bg_comp = pipeline.make_bind_group(device, &pipeline.video_view, &pipeline.blur_b_view);
        storage.store(GlassBindGroups {
            bg_down,
            bg_up,
            bg_comp,
        });
    }

    fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        storage: &shader::Storage,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let (Some(pipeline), Some(bgs)) = (
            storage.get::<GlassGpuPipeline>(),
            storage.get::<GlassBindGroups>(),
        ) else {
            return;
        };

        // Pass 1: Dual-Kawase Downsample (video -> blur_a)
        if pipeline.has_video {
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("aether-kawase-down-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &pipeline.blur_a_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipeline.down_pipeline);
                pass.set_bind_group(0, &bgs.bg_down, &[]);
                pass.draw(0..3, 0..1);
            }

            // Pass 2: Dual-Kawase Upsample (blur_a -> blur_b)
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("aether-kawase-up-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &pipeline.blur_b_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&pipeline.up_pipeline);
                pass.set_bind_group(0, &bgs.bg_up, &[]);
                pass.draw(0..3, 0..1);
            }
        }

        // Pass 3: Main Viewport + Refractive Liquid Glass Composite
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("aether-glass-composite-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_scissor_rect(
                clip_bounds.x,
                clip_bounds.y,
                clip_bounds.width.max(1),
                clip_bounds.height.max(1),
            );
            pass.set_pipeline(&pipeline.composite_pipeline);
            pass.set_bind_group(0, &bgs.bg_comp, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

struct GlassBindGroups {
    bg_down: wgpu::BindGroup,
    bg_up: wgpu::BindGroup,
    bg_comp: wgpu::BindGroup,
}
