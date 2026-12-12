//! Post-processing chain: HDR scene target -> bloom -> tonemap -> FXAA.
//!
//! The scene passes render linear HDR (Rgba16Float); bloom runs on a
//! quarter-resolution copy, the tonemap pass applies exposure + ACES into an
//! LDR intermediate, and FXAA composites that into the swapchain rect.

use std::sync::Arc;

use wgpu::util::DeviceExt;

/// Every scene pass outputs linear HDR into this format.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

const BLOOM_SHADER: &str = include_str!("shaders/bloom.wgsl");
const TONEMAP_SHADER: &str = include_str!("shaders/tonemap.wgsl");
const FXAA_SHADER: &str = include_str!("shaders/fxaa.wgsl");

/// Values above this luma start glowing.
const BLOOM_THRESHOLD: f32 = 1.0;
/// Soft-knee width around the threshold.
const BLOOM_KNEE: f32 = 0.5;
/// Blur radius in quarter-res texels.
const BLOOM_RADIUS: f32 = 2.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    data: [f32; 4],
}

/// Screen-space rectangle in physical pixels (origin top-left).
#[derive(Clone, Copy)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub struct PostChain {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bright_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    tonemap_pipeline: wgpu::RenderPipeline,
    fxaa_pipeline: wgpu::RenderPipeline,
    bright_params: wgpu::Buffer,
    blur_params: wgpu::Buffer,
    tonemap_params: wgpu::Buffer,
    fxaa_params: wgpu::Buffer,
    surface_format: wgpu::TextureFormat,
    size: (u32, u32),
    hdr: Option<Arc<wgpu::TextureView>>,
    bright: Option<Arc<wgpu::TextureView>>,
    blurred: Option<Arc<wgpu::TextureView>>,
    ldr: Option<Arc<wgpu::TextureView>>,
    bright_bind: Option<wgpu::BindGroup>,
    blur_bind: Option<wgpu::BindGroup>,
    blur_v_bind: Option<wgpu::BindGroup>,
    tonemap_bind: Option<wgpu::BindGroup>,
    fxaa_bind: Option<wgpu::BindGroup>,
}

impl PostChain {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post layout"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post pipeline layout"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });

        let bloom_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom shader"),
            source: wgpu::ShaderSource::Wgsl(BLOOM_SHADER.into()),
        });
        let tonemap_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tonemap shader"),
            source: wgpu::ShaderSource::Wgsl(TONEMAP_SHADER.into()),
        });
        let fxaa_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fxaa shader"),
            source: wgpu::ShaderSource::Wgsl(FXAA_SHADER.into()),
        });

        let make_pipeline = |module: &wgpu::ShaderModule, entry: &str, label: &str, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: "vs_main",
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: entry,
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };

        let bright_pipeline = make_pipeline(&bloom_module, "fs_bright", "bloom bright", HDR_FORMAT);
        let blur_pipeline = make_pipeline(&bloom_module, "fs_blur_h", "bloom blur h", HDR_FORMAT);
        let blur_v_pipeline = make_pipeline(&bloom_module, "fs_blur_v", "bloom blur v", HDR_FORMAT);
        let tonemap_pipeline = make_pipeline(&tonemap_module, "fs_main", "tonemap", surface_format);
        let fxaa_pipeline = make_pipeline(&fxaa_module, "fs_main", "fxaa", surface_format);

        let make_params = |label: &str| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::bytes_of(&Params { data: [0.0; 4] }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };

        Self {
            layout,
            sampler,
            bright_pipeline,
            blur_pipeline,
            blur_v_pipeline,
            tonemap_pipeline,
            fxaa_pipeline,
            bright_params: make_params("bloom bright params"),
            blur_params: make_params("bloom blur params"),
            tonemap_params: make_params("tonemap params"),
            fxaa_params: make_params("fxaa params"),
            surface_format,
            size: (0, 0),
            hdr: None,
            bright: None,
            blurred: None,
            ldr: None,
            bright_bind: None,
            blur_bind: None,
            blur_v_bind: None,
            tonemap_bind: None,
            fxaa_bind: None,
        }
    }

    /// The HDR view the scene passes should render into. Recreates the whole
    /// chain when the surface size changes.
    pub fn hdr_view(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Arc<wgpu::TextureView> {
        let size = (width.max(1), height.max(1));
        if self.size != size || self.hdr.is_none() {
            let hdr = create_view(device, "hdr scene", size.0, size.1, HDR_FORMAT);
            let bloom_size = ((size.0 / 4).max(1), (size.1 / 4).max(1));
            let bright = create_view(
                device,
                "bloom bright",
                bloom_size.0,
                bloom_size.1,
                HDR_FORMAT,
            );
            let blurred = create_view(device, "bloom blur", bloom_size.0, bloom_size.1, HDR_FORMAT);
            let ldr = create_view(device, "ldr composite", size.0, size.1, self.surface_format);

            let bind = |tex: &wgpu::TextureView,
                        secondary: &wgpu::TextureView,
                        uniform: &wgpu::Buffer,
                        label: &str| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(tex),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(secondary),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            };

            self.bright_bind = Some(bind(&hdr, &hdr, &self.bright_params, "bloom bright bind"));
            self.blur_bind = Some(bind(
                &bright,
                &bright,
                &self.blur_params,
                "bloom blur h bind",
            ));
            self.blur_v_bind = Some(bind(
                &blurred,
                &blurred,
                &self.blur_params,
                "bloom blur v bind",
            ));
            self.tonemap_bind = Some(bind(&hdr, &blurred, &self.tonemap_params, "tonemap bind"));
            self.fxaa_bind = Some(bind(&ldr, &ldr, &self.fxaa_params, "fxaa bind"));

            self.hdr = Some(hdr);
            self.bright = Some(bright);
            self.blurred = Some(blurred);
            self.ldr = Some(ldr);
            self.size = size;
        }
        self.hdr.clone().expect("hdr view created")
    }

    /// Record bloom, tonemap and FXAA into `encoder`. `surface` is the
    /// swapchain view; only `rect` is written there.
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        surface: &wgpu::TextureView,
        rect: Rect,
        exposure: f32,
        bloom: f32,
        fxaa: bool,
        gpu_query_set: Option<&wgpu::QuerySet>,
    ) {
        self.write_params(queue, exposure, bloom, fxaa);
        // Timestamp indices 4..14 are owned by the post chain (begin/end
        // pairs for bright, blur H, blur V, tonemap and FXAA).
        let ts = |begin: u32| {
            gpu_query_set.map(|query_set| wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(begin),
                end_of_pass_write_index: Some(begin + 1),
            })
        };

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom bright pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.bright.as_ref().expect("bloom target"),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: ts(4),
            });
            pass.set_pipeline(&self.bright_pipeline);
            if let Some(bind) = &self.bright_bind {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom blur h pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.blurred.as_ref().expect("blur target"),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: ts(6),
            });
            pass.set_pipeline(&self.blur_pipeline);
            if let Some(bind) = &self.blur_bind {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom blur v pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.bright.as_ref().expect("blur v target"),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: ts(8),
            });
            pass.set_pipeline(&self.blur_v_pipeline);
            if let Some(bind) = &self.blur_v_bind {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tonemap pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.ldr.as_ref().expect("ldr target"),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: ts(10),
            });
            pass.set_viewport(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(rect.x, rect.y, rect.width.max(1), rect.height.max(1));
            pass.set_pipeline(&self.tonemap_pipeline);
            if let Some(bind) = &self.tonemap_bind {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fxaa composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: surface,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.055,
                            g: 0.062,
                            b: 0.078,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: ts(12),
            });
            pass.set_viewport(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(rect.x, rect.y, rect.width.max(1), rect.height.max(1));
            pass.set_pipeline(&self.fxaa_pipeline);
            if let Some(bind) = &self.fxaa_bind {
                pass.set_bind_group(0, bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }
    }

    fn write_params(&self, queue: &wgpu::Queue, exposure: f32, bloom: f32, fxaa: bool) {
        let bright = Params {
            data: [BLOOM_THRESHOLD, BLOOM_KNEE, 0.0, 0.0],
        };
        let blur = Params {
            data: [BLOOM_RADIUS, 0.0, 0.0, 0.0],
        };
        let gamma = if self.surface_format.is_srgb() {
            0.0
        } else {
            1.0
        };
        let tonemap = Params {
            data: [exposure.max(0.001), bloom.max(0.0), gamma, 0.0],
        };
        let fxaa = Params {
            data: [if fxaa { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.bright_params, 0, bytemuck::bytes_of(&bright));
        queue.write_buffer(&self.blur_params, 0, bytemuck::bytes_of(&blur));
        queue.write_buffer(&self.tonemap_params, 0, bytemuck::bytes_of(&tonemap));
        queue.write_buffer(&self.fxaa_params, 0, bytemuck::bytes_of(&fxaa));
    }
}

fn create_view(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> Arc<wgpu::TextureView> {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    Arc::new(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}
