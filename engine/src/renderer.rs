//! wgpu renderer: lit primitives + ground grid, rendered into a viewport rect.
//!
//! The editor drives the frame: it acquires the swapchain texture, asks this
//! module to draw the scene into a sub-rectangle of it, and then overlays egui.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Camera;
use crate::math::{Vec3, frustum_planes};
use crate::mesh::{self, MeshData, Vertex};
use crate::scene::{MeshSource, Primitive, Scene, Transform};

/// Pixel rectangle inside the swapchain (origin top-left).
#[derive(Clone, Copy, Debug)]
pub struct ViewportRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ViewportRect {
    pub fn is_valid(&self) -> bool {
        self.width >= 1.0 && self.height >= 1.0
    }

    pub fn aspect(&self) -> f32 {
        self.width / self.height.max(1.0)
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    light_color: [f32; 4],
    ambient_sky: [f32; 4],
    ambient_ground: [f32; 4],
    point_pos: [f32; 4],
    point_color: [f32; 4],
    spot_dir: [f32; 4],
    spot_color: [f32; 4],
    fog: [f32; 4],
    /// x = exposure (radiance multiplier before tonemapping), yzw reserved.
    post: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectUniform {
    model: [[f32; 4]; 4],
    color: [f32; 4],
    /// x = metallic, y = roughness, z = normal scale, w = AO
    params: [f32; 4],
    emission: [f32; 4],
    /// x = uv scale, y = uv scale, z = uv offset x, w = uv offset y
    uv_transform: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LineVertex {
    position: [f32; 3],
    color: [f32; 3],
}

const SCENE_SHADER: &str = include_str!("shaders/scene.wgsl");

const LINE_SHADER: &str = include_str!("shaders/line.wgsl");
const PARTICLE_SHADER: &str = include_str!("shaders/particle.wgsl");
const SKIN_SHADER: &str = include_str!("shaders/skin.wgsl");
const SHADOW_SHADER: &str = include_str!("shaders/shadow.wgsl");
const SKY_SHADER: &str = include_str!("shaders/sky.wgsl");

/// Identifies a GPU mesh: an analytic primitive or a scene asset index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeshKey {
    Primitive(Primitive),
    Asset(u32),
}

struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    vertex_count: u32,
    edge_buffer: wgpu::Buffer,
    edge_count: u32,
    /// Local-space bounding radius around the origin, used for screen-size
    /// LOD selection.
    radius: f32,
}

/// Timestamp indices in the GPU query set: begin/end pairs for the shadow
/// pass, the main scene pass and the seven post passes (SSAO + blur, bloom
/// bright + two blurs, tonemap, FXAA).
const TS_COUNT: u32 = 18;
const GPU_READBACK_SLOTS: usize = 4;

/// One staging slot for asynchronous timestamp readback.
/// State: 0 idle, 1 copied (waiting for poll), 2 mapping, 3 ready.
struct GpuReadback {
    buffer: Arc<wgpu::Buffer>,
    ticks: Arc<Mutex<[u64; TS_COUNT as usize]>>,
    state: Arc<Mutex<u8>>,
}

pub struct Renderer {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    /// Present modes the surface supports, used for the runtime VSync toggle.
    present_modes: Vec<wgpu::PresentMode>,

    post: crate::post::PostChain,

    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    object_buffer: wgpu::Buffer,
    object_stride: u64,
    max_objects: u32,

    scene_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    wireframe_pipeline: wgpu::RenderPipeline,
    particle_pipeline: wgpu::RenderPipeline,
    particle_buffer: wgpu::Buffer,
    particle_capacity: u32,
    hud_pipeline: wgpu::RenderPipeline,
    hud_bind_group: wgpu::BindGroup,
    hud_uniform_buffer: wgpu::Buffer,
    hud_instance_buffer: wgpu::Buffer,
    hud_quad_buffer: wgpu::Buffer,
    hud_index_buffer: wgpu::Buffer,
    hud_capacity: u32,
    skin_pipeline: wgpu::RenderPipeline,
    bone_buffer: wgpu::Buffer,
    skin_bind_group: wgpu::BindGroup,
    skin_vertex_buffer: wgpu::Buffer,
    skin_index_buffer: wgpu::Buffer,
    skin_index_count: u32,
    skin_capacity: u32,
    shadow_pipeline: wgpu::RenderPipeline,
    #[allow(dead_code)] // kept alive so `shadow_view` stays valid.
    shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    shadow_uniform_buffer: wgpu::Buffer,
    shadow_bind_group: wgpu::BindGroup,
    shadow_pass_bind_group: wgpu::BindGroup,
    sky_pipeline: wgpu::RenderPipeline,
    tex_bind_group: wgpu::BindGroup,
    tex_bind_group_layout: wgpu::BindGroupLayout,
    tex_sampler: wgpu::Sampler,
    default_tex_view: wgpu::TextureView,
    default_normal_view: wgpu::TextureView,
    default_orm_view: wgpu::TextureView,
    default_emissive_view: wgpu::TextureView,
    debug_view: u32,
    tex_wrap: bool,
    indirect_buffer: wgpu::Buffer,

    meshes: HashMap<MeshKey, Vec<GpuMesh>>,

    // Reused per-frame scratch (culling/grouping/instancing). Taking these
    // out of `self` at the start of draw_scene keeps the hot path free of
    // heap churn after the first frames.
    scratch_candidates: Vec<(usize, nex_native::Aabb, Transform)>,
    scratch_cull_flags: Vec<bool>,
    scratch_aabbs: Vec<nex_native::Aabb>,
    scratch_visible: Vec<(usize, ObjectUniform)>,
    scratch_groups: HashMap<(MeshKey, u32), Vec<ObjectUniform>>,
    scratch_group_order: Vec<(MeshKey, u32)>,
    scratch_group_pool: Vec<Vec<ObjectUniform>>,
    scratch_draws: Vec<((MeshKey, u32), u32, u32)>,
    scratch_instances: Vec<ObjectUniform>,

    gpu_query_set: Option<wgpu::QuerySet>,
    gpu_resolve_buffer: Option<wgpu::Buffer>,
    gpu_readbacks: Vec<GpuReadback>,
    gpu_readback_cursor: usize,
    gpu_period_ns: f32,

    grid_buffer: wgpu::Buffer,
    grid_vertices: u32,
    grid_visible: bool,

    depth_view: Option<wgpu::TextureView>,
    depth_size: (u32, u32),

    pub wireframe: bool,
    /// Whether the FXAA composite pass runs (scene renders offscreen).
    pub fxaa: bool,
    /// HDR bloom intensity added before tonemapping (0 disables it).
    pub bloom: f32,
    /// Radiance multiplier applied before tonemapping (1.0 = neutral).
    pub exposure: f32,
    /// Screen-space AO strength: 0 disables the composite, 1 is full
    /// strength (default 0.6).
    pub ssao: f32,
    pub stats: RenderStats,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub triangles: u32,
    pub vertices: u32,
    /// Entities submitted to the GPU after frustum culling.
    pub visible_entities: u32,
    /// Entities culled by the frustum.
    pub culled_entities: u32,
    /// CPU time spent encoding the scene passes this frame, in milliseconds
    /// (excludes GPU execution and editor UI).
    pub cpu_ms: f32,
    /// GPU time of the shadow pass (last resolved frame), in milliseconds.
    pub gpu_shadow_ms: f32,
    /// GPU time of the main scene pass, in milliseconds.
    pub gpu_scene_ms: f32,
    /// GPU time of the SSAO + blur passes, in milliseconds.
    pub gpu_ssao_ms: f32,
    /// GPU time of the bloom bright + both blur passes, in milliseconds.
    pub gpu_bloom_ms: f32,
    /// GPU time of the tonemap pass, in milliseconds.
    pub gpu_tonemap_ms: f32,
    /// GPU time of the FXAA composite pass, in milliseconds.
    pub gpu_fxaa_ms: f32,
}

impl RenderStats {
    /// Sum of the measured GPU pass times (0 when timestamps are unavailable).
    pub fn gpu_total_ms(&self) -> f32 {
        self.gpu_shadow_ms
            + self.gpu_scene_ms
            + self.gpu_ssao_ms
            + self.gpu_bloom_ms
            + self.gpu_tonemap_ms
            + self.gpu_fxaa_ms
    }
}

impl Renderer {
    pub async fn new(window: Arc<Window>) -> anyhow::Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| anyhow::anyhow!("no suitable GPU adapter"))?;

        let required_features = if adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    required_features,
                    ..Default::default()
                },
                None,
            )
            .await?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let world = crate::scene::World::default();
        let sun = world.sun_dir();
        let globals = Globals {
            view_proj: crate::math::mat_identity(),
            camera_pos: [0.0, 0.0, 0.0, 1.0],
            light_dir: [sun.x, sun.y, sun.z, 1.0],
            light_color: [
                world.sun_color[0],
                world.sun_color[1],
                world.sun_color[2],
                world.sun_intensity,
            ],
            ambient_sky: [
                world.ambient_sky[0],
                world.ambient_sky[1],
                world.ambient_sky[2],
                1.0,
            ],
            ambient_ground: [
                world.ambient_ground[0],
                world.ambient_ground[1],
                world.ambient_ground[2],
                1.0,
            ],
            point_pos: [0.0, 3.0, 0.0, 1.0],
            point_color: [
                world.point_color[0],
                world.point_color[1],
                world.point_color[2],
                if world.point_enabled {
                    world.point_power
                } else {
                    0.0
                },
            ],
            spot_dir: {
                let yaw = world.spot_yaw.to_radians();
                let pitch = world.spot_pitch.to_radians();
                [
                    yaw.sin() * pitch.cos(),
                    pitch.sin(),
                    -yaw.cos() * pitch.cos(),
                    1.0,
                ]
            },
            spot_color: [
                world.spot_color[0],
                world.spot_color[1],
                world.spot_color[2],
                if world.spot_enabled {
                    world.spot_power
                } else {
                    0.0
                },
            ],
            fog: [
                world.fog_color[0],
                world.fog_color[1],
                world.fog_color[2],
                world.fog_density,
            ],
            post: [1.0, 0.0, 0.0, 0.0],
        };
        let globals_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::bytes_of(&globals),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let max_objects = 1024u32;
        // Per-instance vertex buffer (model + color + params + emission).
        let object_stride = std::mem::size_of::<ObjectUniform>() as u64;
        let object_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instance buffer"),
            size: object_stride * max_objects as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals bind group"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });

        let scene_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("scene shader"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("line shader"),
            source: wgpu::ShaderSource::Wgsl(LINE_SHADER.into()),
        });

        let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tex layout"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let tex_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene tex layout"),
            bind_group_layouts: &[&globals_layout, &shadow_layout, &tex_layout],
            push_constant_ranges: &[],
        });

        let _scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene pipeline layout"),
            bind_group_layouts: &[&globals_layout, &shadow_layout],
            push_constant_ranges: &[],
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("line pipeline layout"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });

        let depth_format = wgpu::TextureFormat::Depth32Float;
        let depth_stencil = Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let vertex_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2];
        // Per-instance attributes: model (4x vec4) + color + params + emission.
        let instance_attrs = wgpu::vertex_attr_array![
            4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4,
            8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4
        ];
        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene pipeline"),
            layout: Some(&tex_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: "vs_main",
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: object_stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attrs,
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::post::HDR_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: depth_stencil.clone(),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let line_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grid pipeline"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &line_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &line_attrs,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::post::HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Wireframe overlay pipeline: draws mesh edges on top of the scene with
        // depth test LessEqual and no depth write.
        let wireframe_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("wireframe pipeline"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &line_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &line_attrs,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::post::HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // --- Particle pipeline (unlit camera-facing quads) -------------------
        let particle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particle shader"),
            source: wgpu::ShaderSource::Wgsl(PARTICLE_SHADER.into()),
        });
        let particle_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle layout"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });
        let particle_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particle pipeline"),
            layout: Some(&particle_layout),
            vertex: wgpu::VertexState {
                module: &particle_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 7 * 4,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &particle_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::post::HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let particle_capacity = 4096;
        let particle_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle buffer"),
            size: (particle_capacity as u64) * 7 * 4 * 6,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // --- HUD text pipeline (screen-space glyph quads into swapchain) ----
        let hud_capacity = 8192u32;
        let hud_atlas = crate::hud::generate_atlas();
        let hud_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hud atlas"),
            size: wgpu::Extent3d {
                width: crate::hud::ATLAS_COLS * 8,
                height: crate::hud::ATLAS_ROWS * 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &hud_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &hud_atlas,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(crate::hud::ATLAS_COLS * 8 * 4),
                rows_per_image: Some(crate::hud::ATLAS_ROWS * 8),
            },
            wgpu::Extent3d {
                width: crate::hud::ATLAS_COLS * 8,
                height: crate::hud::ATLAS_ROWS * 8,
                depth_or_array_layers: 1,
            },
        );
        let hud_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hud sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let hud_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hud layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let hud_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud uniforms"),
            size: 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hud_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud bind group"),
            layout: &hud_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: hud_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &hud_texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&hud_sampler),
                },
            ],
        });
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud shader"),
            source: wgpu::ShaderSource::Wgsl(crate::hud::HUD_SHADER.into()),
        });
        let hud_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud pipeline layout"),
            bind_group_layouts: &[&hud_layout],
            push_constant_ranges: &[],
        });
        let hud_instance_stride = std::mem::size_of::<crate::hud::HudInstance>() as u64;
        let hud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud pipeline"),
            layout: Some(&hud_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &hud_shader,
                entry_point: "vs_main",
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2],
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: hud_instance_stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 0,
                                shader_location: 2,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 8,
                                shader_location: 3,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 16,
                                shader_location: 4,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 24,
                                shader_location: 5,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x4,
                                offset: 32,
                                shader_location: 6,
                            },
                        ],
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hud_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let hud_quad_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hud quad"),
            contents: bytemuck::cast_slice(&[
                0.0f32, 0.0, 0.0, 0.0, //
                1.0, 0.0, 1.0, 0.0, //
                1.0, 1.0, 1.0, 1.0, //
                0.0, 1.0, 0.0, 1.0,
            ]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let hud_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hud indices"),
            contents: bytemuck::cast_slice(&[0u32, 1, 2, 0, 2, 3]),
            usage: wgpu::BufferUsages::INDEX,
        });
        let hud_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud instances"),
            size: hud_capacity as u64 * hud_instance_stride,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // --- GPU skinning pipeline -------------------------------------------
        let skin_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("skin shader"),
            source: wgpu::ShaderSource::Wgsl(SKIN_SHADER.into()),
        });
        let skin_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bone_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bone buffer"),
            size: 64 * 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let skin_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("skin bind group"),
            layout: &skin_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: bone_buffer.as_entire_binding(),
            }],
        });
        let skin_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skin pipeline layout"),
            bind_group_layouts: &[&globals_layout, &skin_layout],
            push_constant_ranges: &[],
        });
        let skin_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("skin pipeline"),
            layout: Some(&skin_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &skin_shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 11 * 4 + 16 + 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x3,
                        3 => Float32x2,
                        4 => Uint32x4,
                        5 => Float32x4
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &skin_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let skin_capacity = 4096;
        let skin_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin vertex buffer"),
            size: (skin_capacity as u64) * (11 * 4 + 16 + 16),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let skin_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("skin index buffer"),
            size: (skin_capacity as u64) * 4,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // --- Shadow mapping resources ----------------------------------------
        // Keep in sync with the texel size in shaders/scene.wgsl (PCF taps).
        let shadow_size = 2048u32;
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: shadow_size,
                height: shadow_size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow sampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light uniform"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow bind group"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: shadow_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        let shadow_pass_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow pass bind group"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: shadow_uniform_buffer.as_entire_binding(),
            }],
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow shader"),
            source: wgpu::ShaderSource::Wgsl(SHADOW_SHADER.into()),
        });
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow pipeline layout"),
                bind_group_layouts: &[&globals_layout],
                push_constant_ranges: &[],
            });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: "vs_main",
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attrs,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: object_stride,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attrs,
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky shader"),
            source: wgpu::ShaderSource::Wgsl(SKY_SHADER.into()),
        });
        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky layout"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky pipeline"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: "vs_main",
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::post::HDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let tex_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tex sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // 1x1 white default texture.
        let default_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("default white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &default_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let default_tex_view = default_tex.create_view(&wgpu::TextureViewDescriptor::default());
        // Flat normal map (128,128,255).
        let default_normal = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("default normal"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &default_normal,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[128, 128, 255, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let default_normal_view =
            default_normal.create_view(&wgpu::TextureViewDescriptor::default());
        // Default ORM (255,255,0) and emissive (0,0,0).
        let default_orm = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("default orm"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &default_orm,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 0, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let default_orm_view = default_orm.create_view(&wgpu::TextureViewDescriptor::default());
        let default_emissive = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("default emissive"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &default_emissive,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 0, 0, 255],
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let default_emissive_view =
            default_emissive.create_view(&wgpu::TextureViewDescriptor::default());
        let tex_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tex bind group"),
            layout: &tex_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&default_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&default_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&default_orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&default_emissive_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&tex_sampler),
                },
            ],
        });
        let _tex_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene tex layout"),
            bind_group_layouts: &[&globals_layout, &shadow_layout, &tex_layout],
            push_constant_ranges: &[],
        });

        let indirect_capacity = 1024u32;
        let indirect_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("indirect args"),
            size: (indirect_capacity as u64) * 20,
            usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut meshes = HashMap::new();
        meshes.insert(
            MeshKey::Primitive(Primitive::Cube),
            vec![upload_mesh(&device, &mesh::cube(0.5, [1.0, 1.0, 1.0]))],
        );
        meshes.insert(
            MeshKey::Primitive(Primitive::Sphere),
            vec![
                upload_mesh(&device, &mesh::sphere(0.5, 48, 32, [1.0, 1.0, 1.0])),
                upload_mesh(&device, &mesh::sphere(0.5, 24, 16, [1.0, 1.0, 1.0])),
                upload_mesh(&device, &mesh::sphere(0.5, 12, 8, [1.0, 1.0, 1.0])),
            ],
        );
        meshes.insert(
            MeshKey::Primitive(Primitive::Plane),
            vec![upload_mesh(&device, &mesh::plane(1.0, [1.0, 1.0, 1.0]))],
        );

        let grid: Vec<LineVertex> = mesh::grid_lines(20, 1.0)
            .into_iter()
            .map(|v| LineVertex {
                position: [v[0], v[1], v[2]],
                color: [v[3], v[4], v[5]],
            })
            .collect();
        let grid_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid buffer"),
            contents: bytemuck::cast_slice(&grid),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let post = crate::post::PostChain::new(&device, format);

        // Optional GPU pass timestamps (shadow / scene / bloom / tonemap /
        // FXAA). Ring of staging buffers resolves asynchronously so the
        // frame never stalls waiting for the GPU.
        let gpu_period_ns = queue.get_timestamp_period();
        let (gpu_query_set, gpu_resolve_buffer, gpu_readbacks) =
            if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
                let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("gpu pass timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: TS_COUNT,
                });
                let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("gpu timestamp resolve"),
                    size: TS_COUNT as u64 * 8,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                let readbacks = (0..GPU_READBACK_SLOTS)
                    .map(|i| GpuReadback {
                        buffer: Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some(&format!("gpu timestamp readback {i}")),
                            size: TS_COUNT as u64 * 8,
                            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                            mapped_at_creation: false,
                        })),
                        ticks: Arc::new(Mutex::new([0; TS_COUNT as usize])),
                        state: Arc::new(Mutex::new(0)),
                    })
                    .collect();
                (Some(query_set), Some(resolve_buffer), readbacks)
            } else {
                (None, None, Vec::new())
            };

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            surface,
            config,
            present_modes: caps.present_modes.clone(),
            post,
            globals_buffer,
            globals_bind_group,
            object_buffer,
            object_stride,
            max_objects,
            scene_pipeline,
            line_pipeline,
            wireframe_pipeline,
            particle_pipeline,
            particle_buffer,
            particle_capacity,
            hud_pipeline,
            hud_bind_group,
            hud_uniform_buffer,
            hud_instance_buffer,
            hud_quad_buffer,
            hud_index_buffer,
            hud_capacity,
            skin_pipeline,
            bone_buffer,
            skin_bind_group,
            skin_vertex_buffer,
            skin_index_buffer,
            skin_index_count: 0,
            skin_capacity,
            shadow_pipeline,
            shadow_texture,
            shadow_view,
            shadow_uniform_buffer,
            shadow_bind_group,
            shadow_pass_bind_group,
            sky_pipeline,
            tex_bind_group,
            tex_bind_group_layout: tex_layout,
            tex_sampler,
            default_tex_view,
            default_normal_view,
            default_orm_view,
            default_emissive_view,
            debug_view: 0,
            tex_wrap: true,
            indirect_buffer,
            meshes,
            scratch_candidates: Vec::new(),
            scratch_cull_flags: Vec::new(),
            scratch_aabbs: Vec::new(),
            scratch_visible: Vec::new(),
            scratch_groups: HashMap::new(),
            scratch_group_order: Vec::new(),
            scratch_group_pool: Vec::new(),
            scratch_draws: Vec::new(),
            scratch_instances: Vec::new(),
            gpu_query_set,
            gpu_resolve_buffer,
            gpu_readbacks,
            gpu_readback_cursor: 0,
            gpu_period_ns,
            grid_buffer,
            grid_vertices: grid.len() as u32,
            grid_visible: true,
            depth_view: None,
            depth_size: (0, 0),
            wireframe: false,
            fxaa: true,
            bloom: 0.35,
            exposure: 1.0,
            ssao: 0.6,
            stats: RenderStats::default(),
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Whether the surface currently blocks on vertical sync (FIFO present).
    pub fn vsync(&self) -> bool {
        self.config.present_mode == wgpu::PresentMode::Fifo
    }

    /// Toggle vertical sync at runtime. When VSync is requested but the
    /// surface has no FIFO mode we keep the current mode; when it is disabled
    /// we prefer Mailbox (no tearing, no blocking) and fall back to Immediate.
    pub fn set_vsync(&mut self, enabled: bool) {
        let mode = if enabled {
            wgpu::PresentMode::Fifo
        } else if self.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else if self.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::Fifo
        };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Whether GPU pass timestamps are available on this adapter.
    pub fn gpu_timestamps_enabled(&self) -> bool {
        self.gpu_query_set.is_some()
    }

    fn timestamp_writes(&self, begin: u32) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        self.gpu_query_set
            .as_ref()
            .map(|query_set| wgpu::RenderPassTimestampWrites {
                query_set,
                beginning_of_pass_write_index: Some(begin),
                end_of_pass_write_index: Some(begin + 1),
            })
    }

    /// Poll asynchronous GPU timestamp readbacks and fold any finished slot
    /// into `stats`. Call once per submitted frame; never blocks.
    pub fn poll_gpu_times(&mut self) {
        if self.gpu_query_set.is_none() || self.gpu_readbacks.is_empty() {
            return;
        }
        self.device.poll(wgpu::Maintain::Poll);
        for slot in &self.gpu_readbacks {
            let mut state = slot.state.lock().unwrap();
            match *state {
                1 => {
                    *state = 2;
                    drop(state);
                    let slice = slot.buffer.slice(..);
                    let callback_buffer = slot.buffer.clone();
                    let ticks = slot.ticks.clone();
                    let callback_state = slot.state.clone();
                    slice.map_async(wgpu::MapMode::Read, move |result| {
                        if result.is_ok() {
                            let callback_slice = callback_buffer.slice(..);
                            let data = callback_slice.get_mapped_range();
                            let mut values = [0u64; TS_COUNT as usize];
                            for (i, value) in values.iter_mut().enumerate() {
                                let start = i * 8;
                                if let Some(bytes) = data.get(start..start + 8) {
                                    *value = u64::from_le_bytes(bytes.try_into().unwrap());
                                }
                            }
                            drop(data);
                            *ticks.lock().unwrap() = values;
                            callback_buffer.unmap();
                        }
                        *callback_state.lock().unwrap() = if result.is_ok() { 3 } else { 0 };
                    });
                }
                3 => {
                    let ticks = *slot.ticks.lock().unwrap();
                    *state = 0;
                    drop(state);
                    let ms = |begin: u32, end: u32| -> f32 {
                        let b = ticks[begin as usize];
                        let e = ticks[end as usize];
                        if e > b {
                            ((e - b) as f64 * f64::from(self.gpu_period_ns) / 1_000_000.0) as f32
                        } else {
                            0.0
                        }
                    };
                    self.stats.gpu_shadow_ms = ms(0, 1);
                    self.stats.gpu_scene_ms = ms(2, 3);
                    self.stats.gpu_ssao_ms = if self.ssao > 0.0 {
                        ms(14, 15) + ms(16, 17)
                    } else {
                        0.0
                    };
                    self.stats.gpu_bloom_ms = ms(4, 5) + ms(6, 7) + ms(8, 9);
                    self.stats.gpu_tonemap_ms = ms(10, 11);
                    self.stats.gpu_fxaa_ms = ms(12, 13);
                }
                _ => {}
            }
        }
    }

    fn ensure_depth(&mut self) {
        let size = (self.config.width, self.config.height);
        if self.depth_view.is_some() && self.depth_size == size {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        self.depth_view = Some(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        self.depth_size = size;
    }

    /// Grow the per-instance vertex buffer when the scene has more entities
    /// than the initial capacity. Previously entities past the cap were
    /// silently dropped, which made large-scene benchmarks misleading.
    fn ensure_object_capacity(&mut self, needed: u32) {
        if needed <= self.max_objects {
            return;
        }
        let capacity = needed.next_power_of_two();
        self.object_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instance buffer"),
            size: self.object_stride * capacity as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.max_objects = capacity;
    }

    /// Draw the scene into `target`, restricted to `rect` (physical pixels).
    pub fn draw_scene(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        scene: &Scene,
        camera: &Camera,
        rect: ViewportRect,
        particles: &[crate::particles::Particle],
    ) {
        // Keep the last resolved GPU timings across the per-frame reset:
        // readback is asynchronous, so a frame may have no fresh slot yet.
        let prev_gpu = (
            self.stats.gpu_shadow_ms,
            self.stats.gpu_scene_ms,
            self.stats.gpu_bloom_ms,
            self.stats.gpu_tonemap_ms,
            self.stats.gpu_fxaa_ms,
        );
        self.stats = RenderStats::default();
        self.stats.gpu_shadow_ms = prev_gpu.0;
        self.stats.gpu_scene_ms = prev_gpu.1;
        self.stats.gpu_bloom_ms = prev_gpu.2;
        self.stats.gpu_tonemap_ms = prev_gpu.3;
        self.stats.gpu_fxaa_ms = prev_gpu.4;
        if !rect.is_valid() {
            return;
        }
        let cpu_start = std::time::Instant::now();
        // Scene passes render linear HDR; the post chain blurs bloom, tonemaps
        // and (optionally) FXAA-composites into the swapchain.
        let scene_target = self
            .post
            .hdr_view(&self.device, self.config.width, self.config.height);
        self.ensure_depth();

        let x = rect.x.max(0.0).floor() as u32;
        let y = rect.y.max(0.0).floor() as u32;
        let width =
            (rect.width.floor() as u32).clamp(1, self.config.width.saturating_sub(x).max(1));
        let height =
            (rect.height.floor() as u32).clamp(1, self.config.height.saturating_sub(y).max(1));

        let aspect = width as f32 / height as f32;
        let projection = camera.projection(aspect);
        let world = &scene.world;
        let sun = world.sun_dir();
        let globals = Globals {
            view_proj: camera.view_projection(aspect),
            camera_pos: {
                let p = camera.position();
                // w = 1 means the target is linear and needs manual gamma;
                // 0 means an sRGB target that encodes in hardware.
                let gamma = if self.config.format.is_srgb() {
                    0.0
                } else {
                    1.0
                };
                [p.x, p.y, p.z, gamma]
            },
            light_dir: [sun.x, sun.y, sun.z, 1.0],
            light_color: [
                world.sun_color[0],
                world.sun_color[1],
                world.sun_color[2],
                world.sun_intensity,
            ],
            ambient_sky: [
                world.ambient_sky[0],
                world.ambient_sky[1],
                world.ambient_sky[2],
                1.0,
            ],
            ambient_ground: [
                world.ambient_ground[0],
                world.ambient_ground[1],
                world.ambient_ground[2],
                1.0,
            ],
            point_pos: [0.0, 3.0, 0.0, self.debug_view as f32],
            point_color: [
                world.point_color[0],
                world.point_color[1],
                world.point_color[2],
                if world.point_enabled {
                    world.point_power
                } else {
                    0.0
                },
            ],
            spot_dir: {
                let yaw = world.spot_yaw.to_radians();
                let pitch = world.spot_pitch.to_radians();
                [
                    yaw.sin() * pitch.cos(),
                    pitch.sin(),
                    -yaw.cos() * pitch.cos(),
                    if self.tex_wrap { 1.0 } else { 0.0 },
                ]
            },
            spot_color: [
                world.spot_color[0],
                world.spot_color[1],
                world.spot_color[2],
                if world.spot_enabled {
                    world.spot_power
                } else {
                    0.0
                },
            ],
            fog: [
                world.fog_color[0],
                world.fog_color[1],
                world.fog_color[2],
                world.fog_density,
            ],
            post: [self.exposure.max(0.001), 0.0, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // --- Frustum culling -------------------------------------------------
        // Build an AABB per visible entity from its transform and a unit half
        // extent, then cull against the 6 frustum planes (C++ hot path when
        // available, pure-Rust fallback otherwise).
        let planes = frustum_planes(camera.view_projection(aspect));
        let needed = scene.entities.len().min(u32::MAX as usize) as u32;
        self.ensure_object_capacity(needed);
        let limit = scene.entities.len().min(self.max_objects as usize);
        let mut candidates = std::mem::take(&mut self.scratch_candidates);
        candidates.clear();
        for (i, e) in scene.entities.iter().enumerate().take(limit) {
            if !e.visible {
                continue;
            }
            // Resolve the world transform once; it used to be recomputed
            // (including parent composition) for the instance uniform.
            let wt = scene.world_transform(i);
            let c = wt.position;
            // Circumsphere radius from the mesh's real bounding radius and the
            // largest world scale axis, so imported models of any size cull
            // correctly instead of assuming a unit cube.
            let key = if scene.edit_meshes.contains_key(&i) {
                MeshKey::Asset(u32::MAX - i as u32)
            } else {
                match e.mesh {
                    MeshSource::Primitive(p) => MeshKey::Primitive(p),
                    MeshSource::Asset(a) => MeshKey::Asset(a),
                }
            };
            // Make sure imported assets are uploaded before culling so their
            // real bounds are known on the first frame.
            if !self.meshes.contains_key(&key) && matches!(key, MeshKey::Asset(_)) {
                let _ = self.ensure_mesh(scene, key);
            }
            let mesh_radius = self
                .meshes
                .get(&key)
                .and_then(|chain| chain.first())
                .map(|gpu| gpu.radius)
                .unwrap_or(0.5);
            let max_scale = wt
                .scale
                .to_array()
                .iter()
                .fold(0.0f32, |acc, s| acc.max(s.abs()));
            let radius = (mesh_radius * max_scale).max(1e-4);
            let aabb = nex_native::Aabb::new(
                [c.x - radius, c.y - radius, c.z - radius],
                [c.x + radius, c.y + radius, c.z + radius],
            );
            candidates.push((i, aabb, wt));
        }

        let mut cull_flags = std::mem::take(&mut self.scratch_cull_flags);
        cull_flags.clear();
        cull_flags.resize(candidates.len(), false);
        let mut aabbs = std::mem::take(&mut self.scratch_aabbs);
        aabbs.clear();
        aabbs.extend(candidates.iter().map(|(_, b, _)| *b));
        let visible_count = nex_native::cull_aabbs(&planes, &aabbs, &mut cull_flags);
        self.stats.culled_entities = candidates.len() as u32 - visible_count as u32;
        self.stats.visible_entities = visible_count as u32;

        let mut visible = std::mem::take(&mut self.scratch_visible);
        visible.clear();
        for ((i, _, wt), ok) in candidates.iter().zip(cull_flags.iter()) {
            if !*ok {
                continue;
            }
            let e = &scene.entities[*i];
            visible.push((
                *i,
                ObjectUniform {
                    model: wt.matrix(),
                    color: [e.color[0], e.color[1], e.color[2], 1.0],
                    params: [e.metallic, e.roughness, e.normal_scale, e.ao],
                    emission: [e.emission[0], e.emission[1], e.emission[2], 1.0],
                    uv_transform: [e.uv_scale[0], e.uv_scale[1], e.uv_offset[0], e.uv_offset[1]],
                },
            ));
        }
        self.scratch_candidates = candidates;
        self.scratch_cull_flags = cull_flags;
        self.scratch_aabbs = aabbs;

        // Group instances by mesh key (preserving first-seen order) for
        // instanced draws: one draw call per mesh, N instances.
        let mut group_order = std::mem::take(&mut self.scratch_group_order);
        group_order.clear();
        let mut groups = std::mem::take(&mut self.scratch_groups);
        let mut group_pool = std::mem::take(&mut self.scratch_group_pool);
        let cam_pos = camera.position();
        for (entity_index, obj) in &visible {
            let entity = &scene.entities[*entity_index];
            let key = if scene.edit_meshes.contains_key(entity_index) {
                MeshKey::Asset(u32::MAX - *entity_index as u32)
            } else {
                match entity.mesh {
                    MeshSource::Primitive(p) => MeshKey::Primitive(p),
                    MeshSource::Asset(i) => MeshKey::Asset(i),
                }
            };
            // Screen-size LOD: the distance is measured from the camera to
            // the world position, and thresholds scale with the object's
            // bounding radius (mesh radius × world scale), so a huge model
            // keeps detail until it is actually small on screen.
            let world = &obj.model;
            let dist = (Vec3::new(world[3][0], world[3][1], world[3][2]) - cam_pos).length();
            let max_scale = (0..3)
                .map(|c| (world[c][0].powi(2) + world[c][1].powi(2) + world[c][2].powi(2)).sqrt())
                .fold(0.0f32, f32::max);
            let mesh_radius = self
                .meshes
                .get(&key)
                .and_then(|chain| chain.first())
                .map(|gpu| gpu.radius)
                .unwrap_or(0.5);
            let lod = crate::lod::select(dist, (mesh_radius * max_scale).max(0.05));
            let gkey = (key, lod);
            match groups.get_mut(&gkey) {
                Some(list) => list.push(*obj),
                None => {
                    group_order.push(gkey);
                    let mut list = group_pool.pop().unwrap_or_default();
                    list.push(*obj);
                    groups.insert(gkey, list);
                }
            }
        }

        // Write instances contiguously and record (key, lod, start, count).
        // Upload once at the end: one write_buffer per entity is a driver
        // round-trip per object and dominates CPU time on large scenes.
        let mut draws = std::mem::take(&mut self.scratch_draws);
        draws.clear();
        let mut instance_data = std::mem::take(&mut self.scratch_instances);
        instance_data.clear();
        let mut slot = 0u32;
        for gkey in &group_order {
            let list = &groups[gkey];
            let start = slot;
            for obj in list {
                instance_data.push(*obj);
                slot += 1;
            }
            draws.push((*gkey, start, list.len() as u32));
        }
        if !instance_data.is_empty() {
            self.queue
                .write_buffer(&self.object_buffer, 0, bytemuck::cast_slice(&instance_data));
        }
        self.scratch_instances = instance_data;

        // --- Shadow pass: render scene depth from the sun --------------------
        // `sun` points *towards* the light, so place the shadow camera that way.
        let mut center = Vec3::ZERO;
        let mut center_count = 0u32;
        for e in &scene.entities {
            if e.visible {
                center += e.transform.position;
                center_count += 1;
            }
        }
        let center = center / center_count.max(1) as f32;
        let light_pos = center + sun * 30.0;
        let light_view = crate::math::mat_look_at(light_pos, center, Vec3::Y);
        let light_proj = crate::math::mat_ortho(-20.0, 20.0, -20.0, 20.0, 0.1, 80.0);
        let light_view_proj = crate::math::mat_mul(light_proj, light_view);
        self.queue.write_buffer(
            &self.shadow_uniform_buffer,
            0,
            bytemuck::cast_slice(&light_view_proj),
        );
        {
            let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.timestamp_writes(0),
                occlusion_query_set: None,
            });
            shadow_pass.set_pipeline(&self.shadow_pipeline);
            shadow_pass.set_bind_group(0, &self.shadow_pass_bind_group, &[]);
            for ((key, _lod), start, count) in &draws {
                let Some(chain) = self.meshes.get(key) else {
                    continue;
                };
                let gpu = &chain[0];
                let vbuf = gpu.vertex_buffer.slice(..);
                let ibuf = gpu.index_buffer.slice(..);
                let ic = gpu.index_count;
                shadow_pass.set_vertex_buffer(0, vbuf);
                shadow_pass.set_vertex_buffer(
                    1,
                    self.object_buffer.slice(
                        *start as u64 * self.object_stride
                            ..(*start + *count) as u64 * self.object_stride,
                    ),
                );
                shadow_pass.set_index_buffer(ibuf, wgpu::IndexFormat::Uint32);
                shadow_pass.draw_indexed(0..ic, 0, 0..*count);
                self.stats.draw_calls += 1;
            }
        }

        let depth_view = self.depth_view.as_ref().expect("depth view created");

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &scene_target,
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
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: self.timestamp_writes(2),
        });

        pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
        pass.set_scissor_rect(x, y, width, height);

        // Sky gradient (fullscreen).
        pass.set_pipeline(&self.sky_pipeline);
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.draw(0..3, 0..1);
        self.stats.draw_calls += 1;

        pass.set_pipeline(&self.line_pipeline);
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        if self.grid_visible {
            pass.set_vertex_buffer(0, self.grid_buffer.slice(..));
            pass.draw(0..self.grid_vertices, 0..1);
            self.stats.draw_calls += 1;
        }

        // --- Instanced scene draw --------------------------------------------
        pass.set_pipeline(&self.scene_pipeline);
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_bind_group(1, &self.shadow_bind_group, &[]);
        pass.set_bind_group(2, &self.tex_bind_group, &[]);
        // Instance buffer covers all instances; per-group indirect args select the range.
        pass.set_vertex_buffer(1, self.object_buffer.slice(..));
        let mut group_index = 0u32;
        for ((key, lod), start, count) in &draws {
            // Ensure the mesh (and edited mesh) is uploaded.
            if !self.meshes.contains_key(key) {
                // Try edited mesh upload for edit keys.
                if let MeshKey::Asset(idx) = key {
                    let entity_index = (u32::MAX - *idx) as usize;
                    if let Some(em) = scene.edit_meshes.get(&entity_index) {
                        let data = em.to_mesh_data();
                        let gpu = upload_mesh(&self.device, &data);
                        self.meshes.insert(*key, vec![gpu]);
                    }
                }
                if !self.meshes.contains_key(key) {
                    self.ensure_mesh(scene, *key);
                }
            }
            let Some(chain) = self.meshes.get(key) else {
                continue;
            };
            // Clamp LOD to available levels.
            let gpu = &chain[(*lod as usize).min(chain.len() - 1)];
            // Indirect args: index_count, instance_count, first_index, base_vertex, first_instance.
            let args: [u32; 5] = [gpu.index_count, *count, 0, 0, *start];
            self.queue.write_buffer(
                &self.indirect_buffer,
                group_index as u64 * 20,
                bytemuck::cast_slice(&args),
            );
            pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
            pass.set_index_buffer(gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed_indirect(&self.indirect_buffer, group_index as u64 * 20);
            self.stats.draw_calls += 1;
            self.stats.triangles += gpu.index_count / 3 * *count;
            self.stats.vertices += gpu.vertex_count * *count;
            group_index += 1;
        }

        // --- Wireframe overlay ------------------------------------------------
        if self.wireframe {
            pass.set_pipeline(&self.wireframe_pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            for (entity_index, _) in visible.iter() {
                let Some(entity) = scene.entities.get(*entity_index) else {
                    continue;
                };
                let key = if scene.edit_meshes.contains_key(entity_index) {
                    MeshKey::Asset(u32::MAX - *entity_index as u32)
                } else {
                    match entity.mesh {
                        MeshSource::Primitive(p) => MeshKey::Primitive(p),
                        MeshSource::Asset(i) => MeshKey::Asset(i),
                    }
                };
                let Some(gpu) = self.meshes.get(&key).and_then(|v| v.first()) else {
                    continue;
                };
                if gpu.edge_count == 0 {
                    continue;
                }
                pass.set_vertex_buffer(0, gpu.edge_buffer.slice(..));
                pass.draw(0..gpu.edge_count, 0..1);
                self.stats.draw_calls += 1;
            }
        }

        // --- Particles -------------------------------------------------------
        if !particles.is_empty() {
            let _cam = camera.position();
            let right = camera.right();
            let up = camera.up();
            let mut verts: Vec<[f32; 7]> = Vec::with_capacity(particles.len() * 6);
            for p in particles.iter().take(self.particle_capacity as usize) {
                let c = crate::particles::ParticleSystem::particle_color_alpha(p);
                let s = p.size;
                let p0 = p.position;
                let corners = [
                    p0 - right * s - up * s,
                    p0 + right * s - up * s,
                    p0 + right * s + up * s,
                    p0 - right * s - up * s,
                    p0 + right * s + up * s,
                    p0 - right * s + up * s,
                ];
                for corner in corners {
                    verts.push([corner.x, corner.y, corner.z, c[0], c[1], c[2], c[3]]);
                }
            }
            if !verts.is_empty() {
                self.queue
                    .write_buffer(&self.particle_buffer, 0, bytemuck::cast_slice(&verts));
                pass.set_pipeline(&self.particle_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.particle_buffer.slice(..));
                pass.draw(0..verts.len() as u32, 0..1);
                self.stats.draw_calls += 1;
            }
        }

        drop(pass);

        // --- Bloom + tonemap + FXAA ------------------------------------------
        self.post.record(
            &self.device,
            encoder,
            &self.queue,
            target,
            self.depth_view.as_ref().expect("depth view created"),
            projection,
            crate::post::Rect {
                x,
                y,
                width: width.max(1),
                height: height.max(1),
            },
            self.exposure,
            self.bloom,
            self.fxaa,
            self.ssao,
            self.gpu_query_set.as_ref(),
        );
        self.stats.draw_calls += if self.ssao > 0.0 { 7 } else { 5 };

        // Resolve this frame's pass timestamps into the next idle staging
        // slot; poll_gpu_times() maps it asynchronously after submit.
        if let (Some(query_set), Some(resolve)) = (&self.gpu_query_set, &self.gpu_resolve_buffer) {
            // The SSAO passes are skipped when the effect is off, and a
            // resolve may not include timestamps that were never written.
            let used = if self.ssao > 0.0 { TS_COUNT } else { 14 };
            encoder.resolve_query_set(query_set, 0..used, resolve, 0);
            let slot_count = self.gpu_readbacks.len();
            let start = self.gpu_readback_cursor;
            let slot_idx = (0..slot_count).find_map(|offset| {
                let idx = (start + offset) % slot_count;
                (*self.gpu_readbacks[idx].state.lock().unwrap() == 0).then_some(idx)
            });
            if let Some(idx) = slot_idx {
                *self.gpu_readbacks[idx].state.lock().unwrap() = 1;
                encoder.copy_buffer_to_buffer(
                    resolve,
                    0,
                    &self.gpu_readbacks[idx].buffer,
                    0,
                    used as u64 * 8,
                );
                self.gpu_readback_cursor = (idx + 1) % slot_count;
            }
        }

        // Return scratch buffers for the next frame.
        for (_, mut list) in groups.drain() {
            list.clear();
            group_pool.push(list);
        }
        self.scratch_groups = groups;
        self.scratch_group_order = group_order;
        self.scratch_group_pool = group_pool;
        self.scratch_draws = draws;
        self.scratch_visible = visible;

        self.stats.cpu_ms = cpu_start.elapsed().as_secs_f32() * 1000.0;
    }

    /// Draw HUD text lines (pixel coords, top-left origin) into a swapchain
    /// target. Call after `draw_scene` within the same encoder, before
    /// submit/present; lines beyond the instance capacity are truncated.
    pub fn draw_hud(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        lines: &[crate::hud::HudLine],
    ) {
        let mut instances = crate::hud::layout_instances(lines);
        instances.truncate(self.hud_capacity as usize);
        if instances.is_empty() {
            return;
        }
        let viewport: [f32; 2] = [self.config.width as f32, self.config.height as f32];
        self.queue
            .write_buffer(&self.hud_uniform_buffer, 0, bytemuck::cast_slice(&viewport));
        self.queue.write_buffer(
            &self.hud_instance_buffer,
            0,
            bytemuck::cast_slice(&instances),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hud pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.hud_pipeline);
        pass.set_bind_group(0, &self.hud_bind_group, &[]);
        pass.set_vertex_buffer(0, self.hud_quad_buffer.slice(..));
        pass.set_vertex_buffer(1, self.hud_instance_buffer.slice(..));
        pass.set_index_buffer(self.hud_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..instances.len() as u32);
    }

    /// Copy the given texture to a readback buffer (RGBA8). Call before present.
    pub fn read_texture(&self, texture: &wgpu::Texture, buf: &mut Vec<u8>) -> (u32, u32) {
        let w = texture.width();
        let h = texture.height();
        let bpr = (w * 4 + 255) & !255;
        let out = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("readback enc"),
            });
        enc.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &out,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = out.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        while rx.try_recv().is_err() {
            let _ = self.device.poll(wgpu::Maintain::Wait);
        }
        let _ = rx.recv();
        let data = slice.get_mapped_range();
        buf.clear();
        for row in 0..h {
            let start = (row * bpr) as usize;
            buf.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        out.unmap();

        // The swapchain is commonly BGRA on Windows, while PNG consumers expect
        // RGBA. Normalise channel order so `--screenshot` output has correct colors.
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in buf.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        (w, h)
    }

    /// Replace the ORM map (R=AO, G=roughness, B=metallic).
    pub fn set_orm_texture(&mut self, rgba: &[u8], w: u32, h: u32) {
        self.set_aux_texture(rgba, w, h, true);
    }

    /// Replace the emissive map.
    pub fn set_emissive_texture(&mut self, rgba: &[u8], w: u32, h: u32) {
        self.set_aux_texture(rgba, w, h, false);
    }

    fn set_aux_texture(&mut self, rgba: &[u8], w: u32, h: u32, is_orm: bool) {
        let w = w.max(1);
        let h = h.max(1);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(if is_orm { "orm map" } else { "emissive map" }),
            size: wgpu::Extent3d {
                width: w,
                height: h,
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
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let (orm_view, em_view) = if is_orm {
            (&view, &self.default_emissive_view)
        } else {
            (&self.default_orm_view, &view)
        };
        let new_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tex bind group"),
            layout: &self.tex_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.default_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.default_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(em_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
            ],
        });
        self.tex_bind_group = new_bind_group;
        if is_orm {
            self.default_orm_view = view;
        } else {
            self.default_emissive_view = view;
        }
    }

    /// Replace the base-color texture (RGBA8, sRGB-encoded) with a generated
    /// mip chain. The sRGB format makes the GPU decode to linear in-shader,
    /// which is what the PBR pipeline expects.
    pub fn set_texture(&mut self, rgba: &[u8], w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        let mips = (w.max(h) as f32).log2().floor() as u32 + 1;
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("base color"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Write mip 0.
        self.queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        // Generate lower mips by 2x box downsample.
        let mut cur_w = w as usize;
        let mut cur_h = h as usize;
        let mut cur: Vec<u8> = rgba.to_vec();
        for mip in 1..mips {
            let nw = (cur_w / 2).max(1);
            let nh = (cur_h / 2).max(1);
            let mut next = vec![0u8; nw * nh * 4];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let x0 = (x * 2).min(cur_w - 1);
                        let y0 = (y * 2).min(cur_h - 1);
                        let x1 = (x * 2 + 1).min(cur_w - 1);
                        let y1 = (y * 2 + 1).min(cur_h - 1);
                        let s = cur[(y0 * cur_w + x0) * 4 + c] as u32
                            + cur[(y0 * cur_w + x1) * 4 + c] as u32
                            + cur[(y1 * cur_w + x0) * 4 + c] as u32
                            + cur[(y1 * cur_w + x1) * 4 + c] as u32;
                        next[(y * nw + x) * 4 + c] = (s / 4) as u8;
                    }
                }
            }
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &tex,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &next,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * nw as u32),
                    rows_per_image: Some(nh as u32),
                },
                wgpu::Extent3d {
                    width: nw as u32,
                    height: nh as u32,
                    depth_or_array_layers: 1,
                },
            );
            cur = next;
            cur_w = nw;
            cur_h = nh;
        }
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let new_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tex bind group"),
            layout: &self.tex_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.default_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.default_orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.default_emissive_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
            ],
        });
        self.tex_bind_group = new_bind_group;
        self.default_tex_view = view;
    }

    /// Replace the tangent-space normal map (RGBA8).
    pub fn set_normal_texture(&mut self, rgba: &[u8], w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("normal map"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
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
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let new_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tex bind group"),
            layout: &self.tex_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.default_tex_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.default_orm_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.default_emissive_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.tex_sampler),
                },
            ],
        });
        self.tex_bind_group = new_bind_group;
        self.default_normal_view = view;
    }

    /// Upload and draw a skinned mesh with GPU skinning.
    pub fn draw_skinned(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        camera: &Camera,
        rect: ViewportRect,
        skinned: &crate::rig::SkinnedMesh,
        skeleton: &crate::rig::Skeleton,
    ) {
        if !rect.is_valid() {
            return;
        }
        self.ensure_depth();

        let aspect = rect.aspect();
        let view_proj = crate::math::mat_mul(camera.projection(aspect), camera.view());
        let cp = camera.position();
        let globals = Globals {
            view_proj,
            camera_pos: [cp.x, cp.y, cp.z, 1.0],
            light_dir: [-0.4, -0.5, -0.6, 0.0],
            light_color: [1.0, 0.95, 0.85, 1.0],
            ambient_sky: [0.5, 0.6, 0.8, 1.0],
            ambient_ground: [0.2, 0.2, 0.25, 1.0],
            point_pos: [0.0, 3.0, 0.0, 1.0],
            point_color: [1.0, 0.9, 0.7, 0.0],
            spot_dir: [0.0, -1.0, 0.0, 0.0],
            spot_color: [0.0, 0.0, 0.0, 0.0],
            fog: [0.55, 0.62, 0.75, 0.015],
            post: [self.exposure.max(0.001), 0.0, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // Bone matrices.
        let mats = skeleton.skinning_matrices();
        let mut bone_data = [[0.0f32; 4]; 64 * 4];
        for (i, m) in mats.iter().take(64).enumerate() {
            for c in 0..4 {
                for r in 0..4 {
                    bone_data[i * 4 + c][r] = m[c][r];
                }
            }
        }
        self.queue
            .write_buffer(&self.bone_buffer, 0, bytemuck::cast_slice(&bone_data));

        // Interleave vertices (default skin binding for any missing entry).
        let default_skin = crate::rig::SkinVertex::default();
        let verts: Vec<SkinnedVertex> = skinned
            .mesh
            .vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let s = skinned.skin.get(i).unwrap_or(&default_skin);
                SkinnedVertex {
                    pos: v.position,
                    nrm: v.normal,
                    color: v.color,
                    uv: v.uv,
                    joints: s.joints.map(|j| j as u32),
                    weights: s.weights,
                }
            })
            .take(self.skin_capacity as usize)
            .collect();
        if verts.is_empty() || skinned.mesh.indices.is_empty() {
            return;
        }
        let indices: Vec<u32> = skinned
            .mesh
            .indices
            .iter()
            .copied()
            .take(self.skin_capacity as usize)
            .collect();
        self.queue
            .write_buffer(&self.skin_vertex_buffer, 0, bytemuck::cast_slice(&verts));
        self.queue
            .write_buffer(&self.skin_index_buffer, 0, bytemuck::cast_slice(&indices));
        self.skin_index_count = indices.len() as u32;

        let depth = self.depth_view.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("skin pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.skin_pipeline);
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_bind_group(1, &self.skin_bind_group, &[]);
        pass.set_vertex_buffer(0, self.skin_vertex_buffer.slice(..));
        pass.set_index_buffer(self.skin_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.skin_index_count, 0, 0..1);
        self.stats.draw_calls += 1;
        self.stats.triangles += self.skin_index_count / 3;
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SkinnedVertex {
    pos: [f32; 3],
    nrm: [f32; 3],
    color: [f32; 3],
    uv: [f32; 2],
    joints: [u32; 4],
    weights: [f32; 4],
}

fn upload_mesh(device: &wgpu::Device, data: &MeshData) -> GpuMesh {
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh vertices"),
        contents: bytemuck::cast_slice(&data.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh indices"),
        contents: bytemuck::cast_slice(&data.indices),
        usage: wgpu::BufferUsages::INDEX,
    });

    // Build a unique edge list from the triangle indices for wireframe overlay.
    let edge_indices = mesh::edge_indices(&data.indices);
    let edge_vertices: Vec<LineVertex> = edge_indices
        .iter()
        .map(|&i| {
            let v = data.vertices[i as usize];
            LineVertex {
                position: v.position,
                color: [0.85, 0.85, 0.95],
            }
        })
        .collect();
    let edge_count = edge_vertices.len() as u32;
    let edge_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("mesh edges"),
        contents: bytemuck::cast_slice(&edge_vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });

    GpuMesh {
        vertex_buffer,
        index_buffer,
        index_count: data.index_count(),
        vertex_count: data.vertex_count(),
        edge_buffer,
        edge_count,
        radius: bounding_radius(data),
    }
}

/// Farthest vertex from the origin: a conservative bounding-sphere radius.
fn bounding_radius(data: &MeshData) -> f32 {
    data.vertices
        .iter()
        .map(|v| {
            let [x, y, z] = v.position;
            (x * x + y * y + z * z).sqrt()
        })
        .fold(0.0f32, f32::max)
}

impl Renderer {
    /// Rebuild the ground grid with a new half-extent.
    pub fn set_grid_step(&mut self, step: i32) {
        let grid = mesh::grid_lines(step, 1.0);
        self.grid_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("grid"),
                contents: bytemuck::cast_slice(&grid),
                usage: wgpu::BufferUsages::VERTEX,
            });
        self.grid_vertices = grid.len() as u32;
    }

    /// Set debug view: 0=off, 1=albedo, 2=normal, 3=roughness, 4=metallic, 5=emission.
    pub fn set_debug_view(&mut self, v: u32) {
        self.debug_view = v;
    }

    /// Toggle texture wrap (repeat vs clamp).
    pub fn set_tex_wrap(&mut self, on: bool) {
        self.tex_wrap = on;
    }

    /// Toggle the ground grid.
    pub fn set_grid(&mut self, visible: bool) {
        self.grid_visible = visible;
    }

    pub fn grid_visible(&self) -> bool {
        self.grid_visible
    }

    /// Toggle wireframe overlay.
    pub fn set_wireframe(&mut self, enabled: bool) {
        self.wireframe = enabled;
    }

    /// Upload mesh data for a scene asset ahead of the first draw, with
    /// automatically generated LOD levels for distance rendering. Returns the
    /// number of uploaded levels.
    pub fn preload_asset(&mut self, index: u32, data: &MeshData) -> usize {
        let levels = crate::lod::lod_chain(data);
        self.preload_asset_levels(index, &levels)
    }

    /// Upload a precomputed LOD chain (for imports that decimated on a
    /// worker thread). Returns the number of uploaded levels.
    pub fn preload_asset_levels(&mut self, index: u32, levels: &[MeshData]) -> usize {
        let chain: Vec<GpuMesh> = levels
            .iter()
            .map(|d| upload_mesh(&self.device, d))
            .collect();
        let count = chain.len();
        self.meshes.insert(MeshKey::Asset(index), chain);
        count
    }

    /// Drop cached asset meshes (after re-importing a file).
    pub fn invalidate_asset(&mut self, index: u32) {
        self.meshes.remove(&MeshKey::Asset(index));
    }

    fn ensure_mesh(&mut self, scene: &Scene, key: MeshKey) -> bool {
        if self.meshes.contains_key(&key) {
            return true;
        }
        // Build a LOD chain: high-detail near, low-detail far.
        let lods: Vec<MeshData> = match key {
            MeshKey::Primitive(p) => match p {
                Primitive::Cube => vec![mesh::cube(0.5, [1.0; 3])],
                Primitive::Sphere => vec![
                    mesh::sphere(0.5, 48, 32, [1.0; 3]),
                    mesh::sphere(0.5, 24, 16, [1.0; 3]),
                    mesh::sphere(0.5, 12, 8, [1.0; 3]),
                ],
                Primitive::Plane => vec![mesh::plane(1.0, [1.0; 3])],
                Primitive::Cone => vec![mesh::cone(0.5, 1.0, 32, [1.0; 3])],
                Primitive::Torus => vec![mesh::torus(0.7, 0.2, 32, 12, [1.0; 3])],
                Primitive::Terrain => vec![mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3])],
                Primitive::Cylinder => vec![mesh::cylinder(0.5, 1.0, 24, [1.0; 3])],
                Primitive::Capsule => vec![mesh::capsule(0.5, 1.5, 24, 16, [1.0; 3])],
            },
            MeshKey::Asset(i) => {
                let Some(asset) = scene.assets.get(i as usize) else {
                    return false;
                };
                match crate::gltf_import::load(std::path::Path::new(&asset.path)) {
                    Ok(data) => crate::lod::lod_chain(&data),
                    Err(e) => {
                        log::error!("failed to load asset '{}': {e}", asset.path);
                        return false;
                    }
                }
            }
        };
        let chain: Vec<GpuMesh> = lods.iter().map(|d| upload_mesh(&self.device, d)).collect();
        self.meshes.insert(key, chain);
        true
    }

    pub fn camera_ray(&self, camera: &Camera, rect: ViewportRect, u: f32, v: f32) -> Vec3 {
        // `u`/`v` are `0..1` inside the viewport rect.
        let ndc_x = u * 2.0 - 1.0;
        let ndc_y = 1.0 - v * 2.0;
        camera.screen_ray(ndc_x, ndc_y, rect.aspect())
    }
}
