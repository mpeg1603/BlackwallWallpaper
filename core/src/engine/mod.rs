//! Rendering engine: GPU context, per-effect pipelines and frame rendering.
//!
//! Performance rules enforced here:
//! - one full-screen triangle draw call per frame (no vertex buffers)
//! - zero allocations in the render loop (uniforms are a persistent buffer)
//! - time-based animation driven by the caller's clock

pub mod renderer;

/// Error type for engine operations.
#[derive(Debug)]
pub struct EngineError(pub String);

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for EngineError {}

impl From<wgpu::Error> for EngineError {
    fn from(e: wgpu::Error) -> Self {
        EngineError(format!("wgpu: {e}"))
    }
}

impl From<std::io::Error> for EngineError {
    fn from(e: std::io::Error) -> Self {
        EngineError(format!("io: {e}"))
    }
}

/// Shared GPU context: instance, adapter, device and queue.
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// Create a GPU context (prefers Vulkan/high-performance; falls back to any).
    pub fn new() -> Result<Self, EngineError> {
        let mut idesc = wgpu::InstanceDescriptor::new_without_display_handle();
        idesc.backends = wgpu::Backends::all();
        let instance = wgpu::Instance::new(idesc);

        // Try high-performance GPU first, then any adapter (software fallback).
        let primary = pollster::block_on(
            instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            }),
        );
        let adapter = match primary {
            Ok(a) => a,
            Err(e1) => {
                pollster::block_on(
                    instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::None,
                        force_fallback_adapter: true,
                        ..Default::default()
                    }),
                )
                .map_err(|e2| {
                    EngineError(format!("no GPU adapter found ({e1}; fallback: {e2})"))
                })?
            }
        };

        // Ask for real hardware limits, not the Vulkan guaranteed-minimum profile:
        // `Limits::default()` caps 2D/3D texture dimensions at 2048 (the spec's
        // floor), which crashes image wallpapers on any monitor wider than that.
        // We request high-end limits and clamp what the adapter actually grants.
        let wanted = wgpu::Limits {
            max_texture_dimension_2d: 16384,
            max_texture_dimension_3d: 16384,
            max_texture_array_layers: 2048,
            ..wgpu::Limits::downlevel_defaults()
        };
        let limits = adapter.limits();
        let required_limits = wgpu::Limits {
            max_texture_dimension_2d: wanted.max_texture_dimension_2d.min(limits.max_texture_dimension_2d),
            max_texture_dimension_3d: wanted.max_texture_dimension_3d.min(limits.max_texture_dimension_3d),
            max_texture_array_layers: wanted.max_texture_array_layers.min(limits.max_texture_array_layers),
            ..wgpu::Limits::downlevel_defaults()
        };

        // Opt-in GPU telemetry (BLACKWALL_GPU_STATS): request timestamp-query support so the
        // wayland sink can resolve per-frame GPU times, plus mappable-primary-buffers so query
        // results can be read back from a buffer that also carries QUERY_RESOLVE usage. Without
        // the env var this stays empty — identical device creation to before, zero behavior change.
        let mut required_features = wgpu::Features::empty();
        if std::env::var_os("BLACKWALL_GPU_STATS").is_some_and(|v| v != "0") {
            required_features |= adapter.features() & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::MAPPABLE_PRIMARY_BUFFERS);
        }

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("blackwall-device"),
                required_features,
                required_limits,
                ..Default::default()
            },
        ))
        .map_err(|e| EngineError(format!("device request failed: {e}")))?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
        })
    }

    /// Poll the device (keeps readback buffers current without an async runtime).
    pub fn tick(&self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
    }
}

/// Uniform block shared by every effect. 96 bytes, identical layout on the
/// WGSL side (explicit padding — vec2/vec4 have different alignment rules in
/// uniform address space than Rust's natural repr(C) packing). Shaders that
/// only declare through p1 stay a valid prefix view of this buffer: later
/// fields simply extend past their declared struct.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct Uniforms {
    /// Seconds since start. Effects keep internal phase continuity across wraps.
    pub time: f32,
    pub _pad0: f32,
    /// Viewport size in physical pixels (aligned to 8 like a WGSL vec2).
    pub resolution: [f32; 2],
    /// Aspect ratio (width / height).
    pub aspect: f32,
    /// Reserved for future use (seed...).
    pub _pad1: f32,
    /// Alignment pad: WGSL aligns vec4 to 16 in uniform space.
    pub _pad2: [f32; 2],
    /// Per-effect tunable parameters (TUI-adjustable). Meaning is defined by
    /// each effect; shaders read them as p0/p1/p2/p3 vec4s. Unused slots are 0.
    pub params: [f32; 16],
}

impl Default for Uniforms {
    fn default() -> Self {
        Self {
            time: 0.0,
            _pad0: 0.0,
            resolution: [0.0; 2],
            aspect: 1.0,
            _pad1: 0.0,
            _pad2: [0.0; 2],
            params: [0.0; 16],
        }
    }
}

impl Uniforms {
    /// Reset the tunable parameters (call when switching effects).
    pub fn reset_params(&mut self) {
        self.params = [0.0; 16];
    }
}

pub const UNIFORMS_SIZE: std::num::NonZeroU64 =
    unsafe { std::num::NonZeroU64::new_unchecked(std::mem::size_of::<Uniforms>() as u64) };

/// Full-screen-triangle vertex stage (shared by all effects).
const VS_WGSL: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One big triangle covering the whole viewport; no vertex buffers needed.
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}
"#;

/// Create a shader module with full compile-error reporting.
fn create_fs_module(
    ctx: &GpuContext,
    label: &str,
    src: &str,
) -> Result<wgpu::ShaderModule, EngineError> {
    let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&format!("{label}-fs")),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    if let Some(err) = pollster::block_on(scope.pop()) {
        // Pull the detailed naga diagnostics out of the invalid module.
        let info = pollster::block_on(module.get_compilation_info());
        let mut msg = format!("shader '{label}' failed: {err}");
        for m in &info.messages {
            msg.push_str(&format!("\n  [{:?}] {}", m.message_type, m.message));
        }
        return Err(EngineError(msg));
    }
    Ok(module)
}

/// Create a render pipeline for one effect's fragment shader (WGSL source).
/// Returns the pipeline plus its bind-group layout (needed to create bind groups).
pub fn build_pipeline(
    ctx: &GpuContext,
    label: &str,
    fs_wgsl: &str,
    format: wgpu::TextureFormat,
) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout), EngineError> {
    let vs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fullscreen-triangle-vs"),
        source: wgpu::ShaderSource::Wgsl(VS_WGSL.into()),
    });

    let fs = create_fs_module(ctx, label, fs_wgsl)?;

    let bind_layout = ctx
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(&format!("{label}-bgl")),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(UNIFORMS_SIZE),
                },
                count: None,
            }],
        });

    let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&format!("{label}-layout")),
        bind_group_layouts: &[Some(&bind_layout)],
        immediate_size: 0,
    });

    let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vs,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &fs,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    Ok((pipeline, bind_layout))
}

/// Pipeline for image wallpaper blits: uniform @0 + 3D texture @1 + sampler @2
/// in group(0). Returns pipeline + layout so the caller can build its bind
/// group with the uploaded image resources.
pub fn build_image_pipeline(
    ctx: &GpuContext,
    label: &str,
    fs_wgsl: &str,
    format: wgpu::TextureFormat,
) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout), EngineError> {
    let vs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fullscreen-triangle-vs"),
        source: wgpu::ShaderSource::Wgsl(VS_WGSL.into()),
    });

    let fs = create_fs_module(ctx, label, fs_wgsl)?;

    let bind_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(&format!("{label}-bgl")),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(UNIFORMS_SIZE),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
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

    let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&format!("{label}-layout")),
        bind_group_layouts: &[Some(&bind_layout)],
        immediate_size: 0,
    });

    let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vs,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &fs,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    Ok((pipeline, bind_layout))
}

// ------------------------- effects with baked companion resources -------------------------
// Some effects are too expensive to evaluate fully analytically per fragment (e.g.
// retrowave's multi-octave heightfield marched ~100x per pixel). Those bake static parts of
// their math into GPU textures ONCE at pipeline-build time and sample them per frame. The
// effect supplies a builder function (registered in effects::res_builder); the engine wires
// its resources into group(0) at fixed bindings so every render path (live, export, bench)
// gets identical treatment:
//
//   binding 0 : shared Uniforms buffer            (always)
//   binding 1 : texture_2d<f32> "primary"         (only with EffectRes)
//   binding 2 : texture_2d<f32> "secondary"       (only with EffectRes)
//   binding 3 : filtering sampler                 (only with EffectRes)
//   binding 4 : small uniform buffer (effect-defined constants, e.g. bake mapping)

/// GPU-side companion resources for one effect instance, bound at group(0)
/// bindings 1..=4 (see the diagram above). All textures are D2 float-filterable;
/// the aux buffer is a plain uniform block whose layout is defined by the effect.
pub struct EffectRes {
    /// Bound at binding 1 — sampled with `binder.sampler` (e.g. bilinear field fetches).
    pub tex_primary_view: wgpu::TextureView,
    /// Bound at binding 2 — addressed exactly via textureLoad (no sampler involved).
    pub tex_secondary_view: wgpu::TextureView,
    /// Bound at binding 3 — filtering sampler for the primary texture.
    pub sampler: wgpu::Sampler,
    /// Bound at binding 4 — effect-defined constant block (bake mapping etc.).
    pub aux_buffer: wgpu::Buffer,
}

/// Builder signature for [`EffectRes`]-producing effects; see [`crate::effects::res_builder`].
pub type ResBuilder = fn(&GpuContext) -> Result<EffectRes, EngineError>;

/// Bind-group layout entries appended after the shared uniforms entry when an
/// effect has companion resources (bindings 1..=4 in order). Textures are
/// declared NON-filterable on purpose: float32 linear filtering is not
/// guaranteed across adapters (this machine's driver reports it unsupported),
/// so effects sample via explicit textureLoad and stay bit-deterministic.
fn effect_res_layout_entries() -> [wgpu::BindGroupLayoutEntry; 4] {
    [
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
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
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ]
}

/// Build a render pipeline for `effect`, baking any companion GPU resources the
/// effect declares (see [`EffectRes`]) up front. Effects without a registered
/// builder get exactly the uniform-only layout/pipeline [`build_pipeline`] makes.
pub fn build_effect_pipeline(
    ctx: &GpuContext,
    effect: &crate::effects::Effect,
    format: wgpu::TextureFormat,
) -> Result<(wgpu::RenderPipeline, wgpu::BindGroupLayout, Option<EffectRes>), EngineError> {
    let res = match crate::effects::res_builder(effect.id) {
        Some(builder) => Some(builder(ctx)?),
        None => None,
    };

    let vs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("fullscreen-triangle-vs"),
        source: wgpu::ShaderSource::Wgsl(VS_WGSL.into()),
    });
    let fs = create_fs_module(ctx, effect.id, effect.wgsl)?;

    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: Some(UNIFORMS_SIZE),
        },
        count: None,
    }];
    if res.is_some() {
        entries.extend_from_slice(&effect_res_layout_entries());
    }

    let bind_layout = ctx
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(&format!("{}-bgl", effect.id)),
            entries: &entries,
        });

    let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&format!("{}-layout", effect.id)),
        bind_group_layouts: &[Some(&bind_layout)],
        immediate_size: 0,
    });

    let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(effect.id),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vs,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &fs,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });

    Ok((pipeline, bind_layout, res))
}

/// Create the group(0) bind group for a pipeline from [`build_effect_pipeline`],
/// wiring in the effect's companion resources (if any) at bindings 1..=4.
pub fn create_effect_bind_group(
    ctx: &GpuContext,
    ubo: &renderer::SharedUniformBuffer,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    res: Option<&EffectRes>,
) -> wgpu::BindGroup {
    match res {
        None => ubo.create_bind_group(ctx, label, layout),
        Some(r) => ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubo.buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&r.tex_primary_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&r.tex_secondary_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&r.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: r.aux_buffer.as_entire_binding(),
                },
            ],
        }),
    }
}

pub use renderer::{bench_pipeline, OffscreenRenderer, SharedUniformBuffer};

/// Texture format used by the offscreen export/bench paths (universally supported).
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;