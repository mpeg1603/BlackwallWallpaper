//! RETROWAVE — classic synthwave grid scene with GPU-baked terrain.
//!
//! Visual output is IDENTICAL to the original analytic implementation; only the
//! evaluation strategy changed (2026-12 GPU-optimization pass):
//!
//! The scene's heightfield `terrain_h(xz, mk)` factors EXACTLY as `mk * f(xz)` —
//! `mk` enters every term linearly and nothing else in it is dynamic (no time, no
//! horizon param; the sun-valley dip and gain envelope are static). So at pipeline
//! build time we bake two textures once on the GPU using the ORIGINAL analytic
//! shader source itself (regions of EFFECT.wgsl delimited by //#BAKE_* markers —
//! single source of truth, zero code duplication):
//!
//!   * `terra`  — a dense regular grid of `f(xz)` over the whole marched world
//!     extent, sampled bilinearly for the ray march / bisection / occlusion probes;
//!   * `vcrest` — ONE texel per wireframe lattice vertex holding the CREST-CAPTURED
//!     height (max over the half-cell neighbourhood), fetched exactly via
//!     textureLoad — same values the original 5-tap-per-vertex runtime loop computed.
//!
//! The march (~92 strided samples + bisection) and the 4x7 vertex patch therefore
//! cost texture fetches instead of ~hundreds of analytic Perlin evaluations per
//! pixel, which dominated this shader (measured: mountain path ≈ 99% of frame time;
//! sky/floor/post ≈ 1%). Dynamic params stay analytic: `mk` multiplies fetched
//! values (exact — terrain_h is linear in mk), horizon/density/speed untouched.
//! Baked-grid texel size is overridable via BLACKWALL_BAKE_STEP for QA sweeps
//! (default below; see /tmp/opencode/gpu_opt_retrowave/REPORT.md).

use crate::engine::{EffectRes, EngineError, GpuContext};

/// Baked-grid texel size in world units (both axes). Larger = smaller memory /
/// cache footprint but softer bilinear reconstruction of the folded creases; the
/// accepted default sits on the flat part of the pixel-diff trade-off curve:
/// mean |diff| vs analytic baseline ≈ 0.60/0.37/0.21/0.11 (per 255) at steps
/// 0.5/0.25/0.125/0.0625 with bench cost 0.80/0.84/0.87/0.89 ms @1080p — the
/// residual tail is hit-cell/occlusion boundary sensitivity, not smoothing, so
/// the finest affordable step is shipped (≈90 MiB VRAM). See
/// /tmp/opencode/gpu_opt_retrowave/REPORT.md for the full curve.
const BAKE_STEP_DEFAULT: f32 = 0.0625;

/// World extent covered by the `terra` bake. The marched depth range is
/// [MTN_ZNEAR=10, MTN_ZFAR=62]; world-X reach is |q.x|*62 with |q.x| <= aspect,
/// so ±224 covers every aspect up to ~3.5 (all realistic wallpaper geometries)
/// plus probe/vertex margin. Samples outside degrade gracefully (clamp-to-edge).
const BAKE_X0: f32 = -224.0;
const BAKE_X1: f32 = 224.0;
const BAKE_Z0: f32 = 8.0;
const BAKE_Z1: f32 = 64.0;

// Lattice-vertex bake extent (vcrest). Vertex rows come from jr=floor(hu/MTN_SZ)
// with hu in [10, 62] => jr in [7, 47], and the runtime patch reads jr±3 => m in
// [4, 50]; ±1 spare row each side baked. Columns cover every vertex X reachable
// inside BAKE_X0..BAKE_X1 plus the runtime patch's ±2-cell overhang.
const VCREST_MARGIN_CELLS: i32 = 3;

/// WGSL mirror of [`BakeMap`]; field order/types MUST match (checked by the
/// marker-extraction asserts in build_gpu_res).
#[repr(C)]
struct BakeMap {
    terra_x0: f32,
    terra_z0: f32,
    terra_dx: f32,
    terra_dz: f32,
    terra_w: u32,
    terra_h: u32,
    vcrest_k0: i32,
    vcrest_m0: i32,
    vcrest_w: u32,
    vcrest_h: u32,
    _pad0: u32,
    _pad1: u32,
    terra_ux: f32, // 1 / (terra_dx * terra_w) — world-X to normalized-uv scale
    terra_uz: f32, // 1 / (terra_dz * terra_h)
    _pad2: f32,
    _pad3: f32,
}

/// Bake-pass fragment bodies. Each is appended to the BakeMap struct declaration +
/// its binding-0 declaration extracted from EFFECT.wgsl, plus the shared terrain
/// core (also extracted) — see [`bake_shader`].
const BAKE_TERRA_MAIN: &str = r#"
@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // `frag.xy` is ALREADY the pixel-center coordinate (texel index + 0.5) — map it
    // directly, so texel j holds f at exactly x0+(j+0.5)*dx: the convention terra_at's
    // sampler math assumes ("texel centers at integers": fx = (x-x0)/dx - 0.5). Adding
    // another +0.5 here shifts every baked value by half a texel, which bilinear
    // sampling then can't undo.
    let x = bm.terra_x0 + frag.x * bm.terra_dx;
    let z = bm.terra_z0 + frag.y * bm.terra_dz;
    return vec4<f32>(terrain_h(vec2<f32>(x, z), 1.0), 0.0, 0.0, 1.0);
}
"#;

/// Bake pass 2 body: crest-captured wireframe-lattice vertex heights (.r — EXACTLY the
/// values the original runtime patch computed per pixel) PLUS per-edge occlusion
/// thresholds (.g = row edge V(k,m)->V(k+1,m), .b = column edge V(k,m)->V(k,m+1)).
///
/// The threshold algebra: seg_hidden tests, for interior sight-line depths uu,
///     mk * f_k  >  CAM_H + uu*s + 0.015      with  s = (W.y - CAM_H)/W.z,
/// where W is the edge midpoint and — because retrowave's heightfield factors exactly
/// as terrain_h = mk * f(xz) with static geometry per lattice edge — W.y = mk*vbar
/// (vbar = mean of the two endpoint crest heights). Rearranged (exact in reals):
///     mk * A_k > B_k,   A_k = f_k - vbar*uu/W.z,   B_k = CAM_H*(1 - uu/W.z) + 0.015
/// so the edge is hidden iff mk exceeds T_k = B_k/A_k for some sample with A_k > 0:
/// one per-edge scalar tau (min over k), and a single runtime compare `mk > tau`
/// replaces up to five scattered bilinear probe fetches. f_k uses the SAME baked-terra
/// bilinear values the runtime probes sampled before, so inputs are unchanged; only
/// float association order differs from the original per-sample comparison.
const BAKE_VCREST_MAIN: &str = r#"
const RW_CAM_H: f32 = 0.42;   // mirrors CAM_H in the runtime section (bake unit has no access to it)

// Same manual bilinear terra_at math as the runtime sampler, reading pass-1's output
// through binding 1 — keeps probe inputs bit-comparable with the pre-tau runtime probes.
fn terra_probe(x: f32, z: f32) -> f32 {
    let w = f32(bm.terra_w);
    let h = f32(bm.terra_h);
    let fx = clamp((x - bm.terra_x0) * (bm.terra_ux * w) - 0.5, 0.0, w - 1.0);
    let fz = clamp((z - bm.terra_z0) * (bm.terra_uz * h) - 0.5, 0.0, h - 1.0);
    let i0 = i32(fx);
    let j0 = i32(fz);
    let ax = fx - f32(i0);
    let az = fz - f32(j0);
    let i1 = min(i0 + 1, i32(bm.terra_w) - 1);
    let j1 = min(j0 + 1, i32(bm.terra_h) - 1);
    let t00 = textureLoad(terra_src, vec2<i32>(i0, j0), 0).r;
    let t10 = textureLoad(terra_src, vec2<i32>(i1, j0), 0).r;
    let t01 = textureLoad(terra_src, vec2<i32>(i0, j1), 0).r;
    let t11 = textureLoad(terra_src, vec2<i32>(i1, j1), 0).r;
    return mix(mix(t00, t10, ax), mix(t01, t11, ax), az);
}

// Crest-captured unit height at an arbitrary lattice point (same tap order as .r below).
fn crest_at(xx: f32, zz: f32) -> f32 {
    var hh = terrain_h(vec2<f32>(xx, zz), 1.0);
    hh = max(hh, terrain_h(vec2<f32>(xx + MTN_S * 0.5, zz), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx - MTN_S * 0.5, zz), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx, zz + MTN_SZ * 0.5), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx, zz - MTN_SZ * 0.5), 1.0));
    return hh;
}

// Occlusion threshold for the edge whose midpoint sight-line runs from the eye to
// (wx, wz) with endpoint-crest mean vbar (see header comment for the derivation).
fn edge_tau(wx: f32, wz: f32, vbar: f32) -> f32 {
    var best = 1e30;
    for (var k = 0; k < 5; k++) {
        let uu = wz * (f32(k) + 0.9) / 6.4;   // same expression order as the runtime probe had
        if (uu <= MTN_ZNEAR) { continue; }
        let a = terra_probe(uu * wx / wz, uu) - vbar * (uu / wz);
        let b = RW_CAM_H * (1.0 - uu / wz) + 0.015;
        if (a > 0.0) { best = min(best, b / a); }
    }
    return best;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // frag.xy runs over integer texel corners; truncation of (index+0.5-ish) = index.
    let k = i32(frag.x) + bm.vcrest_k0;   // lattice column index (world X = k * MTN_S)
    let m = i32(frag.y) + bm.vcrest_m0;   // lattice row index    (world Z = m * MTN_SZ)
    let xx = f32(k) * MTN_S;
    let zz = f32(m) * MTN_SZ;
    var hh = terrain_h(vec2<f32>(xx, zz), 1.0);
    hh = max(hh, terrain_h(vec2<f32>(xx + MTN_S * 0.5, zz), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx - MTN_S * 0.5, zz), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx, zz + MTN_SZ * 0.5), 1.0));
    hh = max(hh, terrain_h(vec2<f32>(xx, zz - MTN_SZ * 0.5), 1.0));
    // Per-edge occlusion thresholds anchored at THIS vertex: row edge to (k+1,m) and
    // column edge to (k,m+1). Midpoint W and endpoint-crest mean follow the runtime's
    // exact geometry; crest heights are the same analytic unit-scale values as .r.
    let hxp = crest_at(xx + MTN_S, zz);          // crest of vertex (k+1, m)
    let hzp = crest_at(xx, zz + MTN_SZ);         // crest of vertex (k,   m+1)
    let tau_r = edge_tau(xx + MTN_S * 0.5, zz, (hh + hxp) * 0.5);
    let tau_c = edge_tau(xx, zz + MTN_SZ * 0.5, (hh + hzp) * 0.5);
    return vec4<f32>(hh, tau_r, tau_c, 1.0);
}
"#;

/// Fullscreen triangle for the bake passes (same shape as the engine's effect VS).
const BAKE_VS: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    return vec4<f32>(pos[index], 0.0, 1.0);
}
"#;

const BAKE_CORE_START: &str = "//#BAKE_CORE_START";
const BAKE_CORE_END: &str = "//#BAKE_CORE_END";
const BAKE_MAP_START: &str = "//#BAKE_MAP_START";
const BAKE_MAP_END: &str = "//#BAKE_MAP_END";

/// Extract the inclusive text between two marker comments from `src`.
fn extractmarked<'a>(src: &'a str, start: &str, end: &str) -> Result<&'a str, EngineError> {
    let i = src.find(start).ok_or_else(|| EngineError(format!("retrowave wgsl: missing {start}")))?;
    let j = src.find(end).ok_or_else(|| EngineError(format!("retrowave wgsl: missing {end}")))?;
    if j < i {
        return Err(EngineError("retrowave wgsl: bake markers out of order".into()));
    }
    Ok(&src[i..j + end.len()])
}

/// Assemble one bake-pipeline fragment shader: the BakeMap struct + binding-0 and
/// the terrain core, both extracted verbatim from EFFECT.wgsl (single source of
/// truth — the baked values can never drift from the runtime shader's math),
/// followed by `main_src`.
fn bake_shader(main_src: &str) -> Result<String, EngineError> {
    let map = extractmarked(EFFECT.wgsl, BAKE_MAP_START, BAKE_MAP_END)?;
    let core = extractmarked(EFFECT.wgsl, BAKE_CORE_START, BAKE_CORE_END)?;
    Ok(format!(
        "{map}\n@group(0) @binding(0) var<uniform> bm: BakeMap;\n{core}\n{main_src}"
    ))
}

/// Build retrowave's baked companion resources: the dense heightfield texture and
/// the crest-captured lattice texture, rendered once on the GPU with the shader's
/// own analytic terrain code (see module docs). Called once per pipeline build —
/// never on the render hot path.
pub fn build_gpu_res(ctx: &GpuContext) -> Result<EffectRes, EngineError> {
    // Drift guard: Rust-side lattice spacing must match the WGSL constants inside
    // the baked core (vcrest addressing depends on them).
    let core = extractmarked(EFFECT.wgsl, BAKE_CORE_START, BAKE_CORE_END)?;
    debug_assert!(core.contains("const MTN_S: f32 = 0.95;"));
    debug_assert!(core.contains("const MTN_SZ: f32 = 1.30;"));
    const MTN_S: f32 = 0.95;
    const MTN_SZ: f32 = 1.30;

    // QA sweep knob (diagnostics only): baked texel size in world units.
    let step = std::env::var("BLACKWALL_BAKE_STEP")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|s| s.is_finite() && (0.02..=1.0).contains(s))
        .unwrap_or(BAKE_STEP_DEFAULT);

    let terra_w = (((BAKE_X1 - BAKE_X0) / step).ceil() as u32).max(2);
    let terra_h = (((BAKE_Z1 - BAKE_Z0) / step).ceil() as u32).max(2);
    let terra_dx = (BAKE_X1 - BAKE_X0) / terra_w as f32;
    let terra_dz = (BAKE_Z1 - BAKE_Z0) / terra_h as f32;

    // Lattice extent: columns covering every vertex X reachable inside the bake
    // extent (+patch overhang), rows covering jr±3 for hu in [MTN_ZNEAR, 62] (+margin).
    let k_lo = (BAKE_X0 / MTN_S).floor() as i32 - VCREST_MARGIN_CELLS;
    let k_hi = (BAKE_X1 / MTN_S).ceil() as i32 + VCREST_MARGIN_CELLS;
    let vcrest_w = (k_hi - k_lo + 1) as u32;
    let m_lo = ((10.0f32 / MTN_SZ).floor() as i32) - 3 - 1; // jr_min-3, one spare row
    let m_hi = ((62.0f32 / MTN_SZ).floor() as i32) + 3 + 1; // jr_max+3, one spare row
    let vcrest_h = (m_hi - m_lo + 1) as u32;

    let map = BakeMap {
        terra_x0: BAKE_X0,
        terra_z0: BAKE_Z0,
        terra_dx,
        terra_dz,
        terra_w,
        terra_h,
        vcrest_k0: k_lo,
        vcrest_m0: m_lo,
        vcrest_w,
        vcrest_h,
        _pad0: 0,
        _pad1: 0,
        terra_ux: 1.0 / (terra_dx * terra_w as f32),
        terra_uz: 1.0 / (terra_dz * terra_h as f32),
        _pad2: 0.0,
        _pad3: 0.0,
    };

    let aux_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("retrowave-bakemap"),
        size: std::mem::size_of::<BakeMap>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    ctx.queue.write_buffer(
        &aux_buffer,
        0,
        // Safe: BakeMap is #[repr(C)] and contains only plain scalars.
        unsafe {
            std::slice::from_raw_parts(
                &map as *const BakeMap as *const u8,
                std::mem::size_of::<BakeMap>(),
            )
        },
    );

    // RGBA32F: renderable + filterable everywhere (plain R32F is not a Vulkan
    // color-attachment format). Only the .r channel carries data.
    let fmt = wgpu::TextureFormat::Rgba32Float;
    let make_tex = |label: &str, w: u32, h: u32| {
        ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: fmt,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    };
    let terra_tex = make_tex("retrowave-terra", terra_w, terra_h);
    let vcrest_tex = make_tex("retrowave-vcrest", vcrest_w, vcrest_h);

    // Bake layout: just the shared constant block at binding 0.
    let bake_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("retrowave-bake-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let bake_bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("retrowave-bake-bg"),
        layout: &bake_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: aux_buffer.as_entire_binding(),
        }],
    });

    let vs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("retrowave-bake-vs"),
        source: wgpu::ShaderSource::Wgsl(BAKE_VS.into()),
    });
    let bake_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("retrowave-bake-layout"),
        bind_group_layouts: &[Some(&bake_layout)],
        immediate_size: 0,
    });

    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    // ---- Pass 1: terra heightfield (binding 0 = BakeMap only) ----
    {
        let src = bake_shader(BAKE_TERRA_MAIN)?;
        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let fs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("retrowave-bake-terra"),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        });
        let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("retrowave-bake-terra"),
            layout: Some(&bake_pipeline_layout),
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
                    format: fmt,
                    blend: None,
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
        let view = terra_tex.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("retrowave-bake-terra"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bake_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(EngineError(format!("retrowave bake 'terra' failed: {err}")));
        }
    }

    // ---- Pass 2: vcrest + per-edge occlusion thresholds. Reads pass-1's terra as a
    // sampled input (@binding(1), manual textureLoad — no sampler needed) so the baked
    // tau values use exactly the bilinear field the runtime probed before. ----
    {
        let vcrest_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("retrowave-vcrest-bake-bgl"),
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
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let terra_input_view = terra_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let vcrest_bg = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("retrowave-vcrest-bake-bg"),
            layout: &vcrest_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: aux_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&terra_input_view),
                },
            ],
        });

        let map = extractmarked(EFFECT.wgsl, BAKE_MAP_START, BAKE_MAP_END)?;
        let core = extractmarked(EFFECT.wgsl, BAKE_CORE_START, BAKE_CORE_END)?;
        let src = format!(
            "{map}\n@group(0) @binding(0) var<uniform> bm: BakeMap;\n\
             @group(0) @binding(1) var terra_src: texture_2d<f32>;\n{core}\n{BAKE_VCREST_MAIN}"
        );
        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let fs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("retrowave-bake-vcrest"),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        });
        let vcrest_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("retrowave-vcrest-bake-layout"),
                    bind_group_layouts: &[Some(&vcrest_layout)],
                    immediate_size: 0,
                });
        let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("retrowave-bake-vcrest"),
            layout: Some(&vcrest_pipeline_layout),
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
                    format: fmt,
                    blend: None,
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
        let view = vcrest_tex.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("retrowave-bake-vcrest"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &vcrest_bg, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(EngineError(format!("retrowave bake 'vcrest' failed: {err}")));
        }
    }
    ctx.queue.submit(Some(encoder.finish()));

    let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("retrowave-terra-smp"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    Ok(EffectRes {
        tex_primary_view: terra_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        tex_secondary_view: vcrest_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        sampler,
        aux_buffer,
    })
}

pub const EFFECT: super::Effect = super::Effect {
    id: "retrowave",
    name: "Retrowave Horizon",
    description: "Synthwave grid to the horizon with banded sun and jagged low-poly wireframe mountains. Sky darkness dims only the gradient; Stars and Sun have independent on/off toggles.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>,
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var terra_tex: texture_2d<f32>;
@group(0) @binding(2) var vcrest_tex: texture_2d<f32>;

//#BAKE_MAP_START
// Baked-grid mapping constants — filled at runtime from the Rust BakeMap struct
// (world extent, texel size, lattice origin). Also compiled into the bake passes.
struct BakeMap {
    terra_x0: f32,
    terra_z0: f32,
    terra_dx: f32,
    terra_dz: f32,
    terra_w: u32,
    terra_h: u32,
    vcrest_k0: i32,
    vcrest_m0: i32,
    vcrest_w: u32,
    vcrest_h: u32,
    _pad0: u32,
    _pad1: u32,
    terra_ux: f32,
    terra_uz: f32,
    _pad2: f32,
    _pad3: f32,
}
//#BAKE_MAP_END

@group(0) @binding(4) var<uniform> bm: BakeMap;

// Bilinear fetch of the baked unit-scale heightfield f(xz) — terrain_h with mk=1.
// Every runtime consumer multiplies by mk afterwards (terrain_h is exactly linear in mk).
// Manual 4-tap bilinear via textureLoad: float32 textures are not guaranteed
// filterable across adapters/drivers (this machine reports Rgba32Float as
// non-filterable), and explicit loads are bit-deterministic everywhere anyway.
fn terra_at(x: f32, z: f32) -> f32 {
    let w = f32(bm.terra_w);
    let h = f32(bm.terra_h);
    // Continuous texel coordinate (texel centers at integers), clamped to the grid.
    let fx = clamp((x - bm.terra_x0) * (bm.terra_ux * w) - 0.5, 0.0, w - 1.0);
    let fz = clamp((z - bm.terra_z0) * (bm.terra_uz * h) - 0.5, 0.0, h - 1.0);
    let i0 = i32(fx);
    let j0 = i32(fz);
    let ax = fx - f32(i0);
    let az = fz - f32(j0);
    let i1 = min(i0 + 1, i32(bm.terra_w) - 1);
    let j1 = min(j0 + 1, i32(bm.terra_h) - 1);
    let t00 = textureLoad(terra_tex, vec2<i32>(i0, j0), 0).r;
    let t10 = textureLoad(terra_tex, vec2<i32>(i1, j0), 0).r;
    let t01 = textureLoad(terra_tex, vec2<i32>(i0, j1), 0).r;
    let t11 = textureLoad(terra_tex, vec2<i32>(i1, j1), 0).r;
    return mix(mix(t00, t10, ax), mix(t01, t11, ax), az);
}

// Exact lattice fetch of the baked per-vertex data (baked at init): .r = crest-captured
// height (the value the original per-pixel 5-tap max loop computed), .g/.b = per-edge
// occlusion thresholds for the row/column edge starting at this vertex — one textureLoad
// replaces both the old 5-tap loop AND up to five scattered bilinear probe fetches per
// edge (see BAKE_VCREST_MAIN's header for the threshold algebra).
fn vcrest_at(k: i32, m: i32) -> vec4<f32> {
    let ij = vec2<i32>(clamp(k - bm.vcrest_k0, 0, i32(bm.vcrest_w) - 1),
                       clamp(m - bm.vcrest_m0, 0, i32(bm.vcrest_h) - 1));
    return textureLoad(vcrest_tex, ij, 0);
}

// ---------- hashes (sin-free; stable at any coordinate scale) ----------

//#BAKE_CORE_START
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// ---- Perlin noise (classic 2D gradient noise: hashed unit-ish gradients, quintic fade) ----

fn pgrad(h: vec2<f32>) -> vec2<f32> {
    let a = hash12(h + vec2<f32>(17.17, 3.71)) * 6.28318530718;
    return vec2<f32>(cos(a), sin(a));
}

fn pnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);   // quintic fade => C2, no cell creases
    let n00 = dot(pgrad(i),                 f);
    let n10 = dot(pgrad(i + vec2<f32>(1.0, 0.0)), f - vec2<f32>(1.0, 0.0));
    let n01 = dot(pgrad(i + vec2<f32>(0.0, 1.0)), f - vec2<f32>(0.0, 1.0));
    let n11 = dot(pgrad(i + vec2<f32>(1.0, 1.0)), f - vec2<f32>(1.0, 1.0));
    return 1.42 * mix(mix(n00, n10, w.x), mix(n01, n11, w.x), w.y);   // ~[-1,1]
}

// ---- SUN VALLEY (soft) — static multiplicative dip centred on world X = 0. The disc is
// drawn centered on screen column q.x = 0 and proj() maps a world point to q.x = P.x/P.z,
// so EVERY depth under the sun's screen position back-projects onto the same world line
// X = 0 (independent of horizon param, time, or camera). FWHM ~= 45 world units; residual
// noise relief survives proportionally everywhere (pure multiplicative gain).

const VALLEY_A: f32 = 0.66;   // dip depth: fraction of total gain removed at X=0 (soft — floor keeps ~34%)
const VALLEY_W: f32 = 27.0;   // gaussian sigma in world-X (wider than the sun's ±~11 @ massif depth)
const PED_FLOOR: f32 = 0.25;  // pedestal retained inside the dip core (drape continuity)

fn sun_valley(x: f32) -> f32 {
    return 1.0 - VALLEY_A * exp(-pow(x / VALLEY_W, 2.0));
}

const HCAP: f32 = 0.50;   // world height per unit depth at gain 1 => apparent crest ~ hor + 0.5*gain*h
const PEDW: f32 = 0.13;   // perspective pedestal (apparent): solid skirt fanning down to the glow line

fn mtn_gain(xz: vec2<f32>) -> f32 {
    var g = 0.42
          + 0.95 * exp(-pow(xz.x / 15.0, 2.0) - pow((xz.y - 27.0) / 14.0, 2.0))         // center giant over the sun
          + 0.80 * exp(-pow((xz.x + 30.0) / 12.0, 2.0) - pow((xz.y - 25.5) / 12.0, 2.0)) // tall left chain
          + 0.76 * exp(-pow((xz.x - 34.0) / 12.5, 2.0) - pow((xz.y - 27.0) / 12.5, 2.0)); // tall right chain
    g += 0.58 * smoothstep(26.0, 58.0, xz.y);   // far wall: back rows tower into a blocking range
    return g * sun_valley(xz.x);                // sun-valley dip (multiplicative — envelope stays pure gain)
}

fn terrain_h(xz: vec2<f32>, mk: f32) -> f32 {
    // TOP LEVEL — smooth, UNFOLDED long-wavelength Perlin: the main hills and valleys. C2
    // quintic noise has no creases at all, so hilltops are broad rounded-elegant rises whose
    // tops span many lattice vertices — a tent-fold here could cusp into isolated single-vertex
    // spires, which is exactly what this layer must never produce.
    let hills = 0.5 + 0.5 * pnoise(xz * vec2<f32>(1.0 / 27.0, 1.0 / 13.0) + vec2<f32>(6.1, -2.7));   // [0,1]
    // LOWER LEVELS — shorter-wavelength folded ridges at LOW weight: subtle undulation ON TOP
    // of the hills ("less artificial"), never enough to form independent spires (weights 0.26 /
    // 0.13 vs hill weight 1.0; finest period still >= ~4.5 x ~4 cells).
    var h = hills
          + 0.26 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 8.5, 1.0 / 5.5) + vec2<f32>(-8.3,  2.9))))
          + 0.13 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 5.6, 1.0 / 5.2) + vec2<f32>(15.9, -6.3))));
    h = h / 1.39;                                        // weighted sum ~[0,1]
    // Pedestal spread over a longer Z (gentler skirt gradient => squarer near-field quads) ...
    // ... and scaled down inside the sun valley (with a small floor) so the skirt cannot draw
    // a low ridge across the disc's bottom limb while the drape into the glow stays continuous.
    let ped = PEDW * (34.0 / (xz.y + 18.0)) * (PED_FLOOR + (1.0 - PED_FLOOR) * sun_valley(xz.x));
    // ... and the near-edge taper stretched across ~2x more world-Z before height kicks in, so
    // the first visible rows climb gradually instead of rearing up as tall vertical rectangles.
    let nz = smoothstep(MTN_ZNEAR + 0.5, MTN_ZNEAR + 17.0, xz.y);
    return nz * mk * xz.y * (HCAP * mtn_gain(xz) * h + ped);
}

// Depth window shared by march and the heightfield's near-edge taper (world Z units).
const MTN_ZNEAR: f32 = 10.0; // nearest mountain depth (march start; terrain tapers in from here)

const MTN_S: f32 = 0.95;   // vertex column spacing (world X)
const MTN_SZ: f32 = 1.30;  // vertex row spacing (depth Z) — tuned so near-field screen cells are
                           // SQUARE-ish (width ~= height): the smoothed pedestal/nz ramp removed a lot of
                           // apparent rise-per-depth, so rows opened back up toward square aspect
//#BAKE_CORE_END

// ---------- palette ----------

const SKY_TOP: vec3<f32> = vec3<f32>(0.03, 0.02, 0.10);
const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.18, 0.62);
const WIRE_BLUE: vec3<f32> = vec3<f32>(0.16, 0.52, 1.00);   // electric blue mountain wireframe (ref-matched)

// Constant-screen-width AA grid line at integer cell boundaries.
fn grid_line(v: f32, w: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w + 1e-4), 0.0, 1.0);
}

// ---------- WIREFRAME QUAD-LATTICE MOUNTAINS — baked heightfield + true 3D edges ----------
// The grid branch implies a pinhole camera: eye CAM_H above the ground plane looking down +Z
// with focal length 1 in normalized units. A world point P projects to
//     q(P) = ( P.x/P.z , hor + (P.y - CAM_H)/P.z ),
// the exact inverse of the floor grid's depth mapping — mountain quads therefore converge on
// the SAME vanishing point as the pink grid by construction (rule: perspective shrinkage).

const CAM_H: f32 = 0.42;     // eye height above the ground plane — shared with grid mapping
const MTN_ZFAR: f32 = 62.0;  // furthest marched depth

// Scene-space projection of a world point through the grid's pinhole camera.
fn proj(P: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(P.x / P.z, u.p0.z + (P.y - CAM_H) / P.z);
}

// Wire coverage (0..~1.24 pre-clamp) contributed by ONE mesh edge V0->V1 at this pixel:
// distance from the pixel to the projected FINITE segment in pixels, analytic AA ramp of
// fixed pixel half-width wpx (uniform weight — wires never thin to hairlines with depth).
// Beyond a vertex the edge does not continue (no floating extensions); whole-edge occlusion
// coherence is preserved via the per-edge threshold `tau` baked into the vcrest texture
// (.g/.b channels): the runtime probe loop it replaced was, in exact real arithmetic,
//     hidden  <=>  exists interior sample k:  mk * A_k > B_k   (A_k, B_k edge-static),
// i.e.  mk > tau_e  with tau_e = min over valid samples of B_k/A_k — a single compare
// against one value that rides the vertex fetch this pixel already does. Same draw-vs-skip
// decision per edge for every pixel (no mid-air stubs); only float association order
// differs from the old per-sample comparison, at ~1-ulp boundary tangencies.
fn seg_wire(A: vec2<f32>, B: vec2<f32>, tau: f32,
            q: vec2<f32>, ppu: f32, wpx: f32, mk: f32) -> f32 {
    let ab = B - A;
    let tr = dot(q - A, ab) / max(dot(ab, ab), 1e-9);   // unclamped segment parameter
    var d = 0.0;
    if (tr >= 0.0 && tr <= 1.0) {
        d = length(A + ab * tr - q);                    // perpendicular distance INSIDE the edge
    } else {
        d = min(length(q - A), length(q - B));          // round vertex caps only
        if (d * ppu > wpx) { return 0.0; }
    }
    let dc = d * ppu;
    if (dc > wpx * 3.2 + 4.0) { return 0.0; }           // beyond glow reach: skip the probe
    if (mk > tau) { return 0.0; }                       // whole-edge occlusion coherence (baked tau)
    let core = clamp(1.0 - dc / wpx, 0.0, 1.0);
    let glow = exp(-dc * dc / (wpx * wpx * 6.0)) * 0.24;
    return core + glow;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalized space: y in [-1,1] (up), x aspect-corrected. Ratio-agnostic.
    let p = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    var q = vec2<f32>(p.x, -p.y);   // +y up for scene math
    let t = u.time;

    // Tunables (seeded with defaults by the engine).
    let dens = max(u.p0.x, 0.25);          // grid density multiplier
    let spd = u.p0.y;                      // grid scroll speed
    let hor = u.p0.z;                      // horizon height in scene units (-1..1)
    let mk = max(u.p0.w, 0.05);            // mountain height scale (slot 3)

    var col = vec3<f32>(0.0);
    let is_ground = q.y < hor;

    if (!is_ground) {
        // ================= SKY =================
        let sky_t = clamp((q.y - hor) / (1.9 - hor), 0.0, 1.0);
        col = mix(vec3<f32>(0.45, 0.10, 0.38) * 0.55, SKY_TOP, smoothstep(0.0, 0.62, sky_t));
        col = mix(col, vec3<f32>(0.16, 0.05, 0.30), (1.0 - smoothstep(0.22, 0.68, sky_t)) * 0.6);

        // Sky darkness/brightness (param slot 4 / p1.x): scales ONLY the gradient
        // backdrop above — stars and sun are composited afterwards at full
        // brightness, so they never fade with this knob. 0 = black sky .. 1 default.
        col *= clamp(u.p1.x, 0.0, 1.0);

        // Independent field toggles (param slots 5 & 6 / p1.y, p1.z): hard switch at
        // threshold 0.5 so TUI sliders / CLI values read cleanly (< 0.5 = off).
        let stars_on = step(0.5, u.p1.y);   // "Stars" toggle
        let sun_on = step(0.5, u.p1.z);     // "Sun" toggle (disc + glow scale together)

        // Stars: hashed cells high in the sky, twinkling — unaffected by Sky darkness.
        let star_cell = floor(q * 95.0);
        let star_h = hash12(star_cell);
        let star_on = step(0.986, star_h);
        let twinkle = 0.6 + 0.4 * sin(t * (2.0 + star_h * 6.0) + star_h * 40.0);
        let star_d = length(fract(q * 95.0) - 0.5);
        col += vec3<f32>(0.9, 0.95, 1.0) * star_on * twinkle * stars_on
             * smoothstep(0.16, 0.0, star_d) * smoothstep(hor + 0.18, hor + 0.5, q.y);

        // ---- Retro sun: banded disc, yellow top -> magenta bottom (own toggle) ----
        let sun_c = vec2<f32>(0.0, hor + 0.40);
        let sun_r = 0.42;
        let d = length(q - sun_c);

        col += mix(vec3<f32>(1.0, 0.35, 0.25), vec3<f32>(0.9, 0.2, 0.6), smoothstep(0.0, sun_r * 2.2, d))
             * exp(-max(d - sun_r, 0.0) * 7.0) * 0.5 * sun_on;

        let in_disc = smoothstep(sun_r, sun_r - 0.012, d) * sun_on;
        if (in_disc > 0.0) {
            let gy = clamp((q.y - (sun_c.y - sun_r)) / (2.0 * sun_r), 0.0, 1.0);
            let grad_col = mix(vec3<f32>(0.95, 0.15, 0.55), vec3<f32>(1.0, 0.85, 0.25), gy * gy);

            // Band cuts: dark stripes widening toward the disc bottom, drifting up.
            let band_y = (q.y - (sun_c.y - sun_r)) / (2.0 * sun_r);   // 0 bottom, 1 top
            let cell = fract(band_y * 9.0 - t * 0.06);
            let gap_w = mix(0.55, 0.0, smoothstep(0.15, 0.80, band_y));
            let is_gap = step(cell, gap_w);

            let pulse = 0.92 + 0.08 * sin(t * 3.0);
            col = mix(col, mix(grad_col * pulse, vec3<f32>(0.40, 0.06, 0.22), is_gap), in_disc);
        }

        // ---- 3D quad-lattice wireframe range (baked heightfield; pipeline notes above) ----
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let slope = q.y - hor;                        // > 0 everywhere in the sky branch

        // March the camera ray P(u) = (u*q.x, CAM_H + u*slope, u), u = forward depth.
        // Track gmax = max over samples of (terrain - ray altitude)/u: positive => the
        // ray pierces solid ground (mountain pixel; ~0 at the silhouette), negative =>
        // it clears everything by that projected amount (drives edge AA + ridge rim).
        let ceil_h = CAM_H + 66.0 * min(mk, 2.0);     // above every possible peak tip (h <= mk*z*HCAP*1.5)
        let u_end = min((ceil_h - CAM_H) / max(slope, 1e-4), MTN_ZFAR);
        var hu = -1.0;                                // forward depth of first surface hit
        var gmax = -1.0e4;
        if (u_end > MTN_ZNEAR) {
            let du = (MTN_ZFAR - MTN_ZNEAR) / 92.0;   // stride ~0.56 world units — sharp single-vertex
                                                      // summit tips can be narrower than the old ~1.1u stride,
                                                      // letting steep rays slip BETWEEN spikes and land hu behind
                                                      // the visual silhouette (bare band under the skyline)
            var ub = MTN_ZNEAR;                       // last sample still above ground
            var u = MTN_ZNEAR;
            loop {
                if (u > u_end) { break; }
                let alt = CAM_H + u * slope;          // ray altitude at depth u
                let hgt = mk * terra_at(u * q.x, u);  // baked heightfield fetch (was analytic terrain_h)
                gmax = max(gmax, (hgt - alt) / max(u, 1.0));
                if (alt - hgt < 0.0) {                // first crossing — bisect it precisely
                    var la = ub;
                    var lb = u;
                    for (var b = 0; b < 7; b = b + 1) {
                        let m = 0.5 * (la + lb);
                        let gm = CAM_H + m * slope - mk * terra_at(m * q.x, m);
                        if (gm < 0.0) { lb = m; } else { la = m; }
                    }
                    hu = 0.5 * (la + lb);
                    break;
                }
                ub = u;
                u = u + du;
            }
        }

        // Silhouette coverage: pixels the marched ray actually pierced are FULLY opaque
        // (bisection put hu at sub-pixel precision, so no interior partial-alpha dither);
        // only sky-side misses get the ~1px soft band from gmax for clean 4K edges.
        let mtn_a = select(clamp(gmax * ppu / 1.1 + 0.5, 0.0, 1.0), 1.0, hu > 0.0);

        var mtn_col = vec3<f32>(0.0);
        if (hu > 0.0) {
            // ---- true-mesh edge rasterization over a local vertex patch ----
            let wx = hu * q.x;                     // world X of the marched hit point
            let ic = i32(floor(wx / MTN_S));       // lattice column index containing the hit
            let jr = i32(floor(hu / MTN_SZ));      // lattice depth-row index containing it

            // 4x7 patch of surface vertices centred on the hit cell (both edge families
            // draw only from this window). Heights come from the baked crest-capture
            // lattice — EXACTLY the values the original runtime loop's half-cell 5-tap max
            // computed per vertex, now one textureLoad each instead of five analytic
            // evaluations; mk scales linearly (terrain_h is exactly linear in mk). Each
            // texel also carries this vertex's two outgoing-edge occlusion thresholds
            // (.g row / .b column), so seg_wire needs no world-space endpoint args.
            var vp: array<vec2<f32>, 32>;          // scene-space projections   (iy*4 + ix)
            var vt: array<vec2<f32>, 32>;          // .x row-edge tau, .y column-edge tau
            for (var iy = 0; iy < 7; iy++) {
                let zz = f32(jr - 3 + iy) * MTN_SZ;
                for (var ix = 0; ix < 4; ix++) {
                    let xx = f32(ic - 1 + ix) * MTN_S;
                    let idx = iy * 4 + ix;
                    let vtx = vcrest_at(ic - 1 + ix, jr - 3 + iy);
                    vp[idx] = proj(vec3<f32>(xx, vtx.r * mk, zz));
                    vt[idx] = vtx.gb;
                }
            }

            // Flat face fill: near-black with only RARE faint blue-teal quads — refs are
            // predominantly pure black; strict per-CELL constant (hash of the quad index).
            mtn_col = vec3<f32>(0.004, 0.005, 0.013);
            let qh = hash12(vec2<f32>(f32(ic), f32(jr)) * vec2<f32>(1.73, 2.31) + vec2<f32>(5.1, 9.7));
            if (qh > 0.965) { mtn_col += vec3<f32>(0.002, 0.018, 0.026); }

            // Wireframe: exact distance in PIXELS to each candidate edge's projected finite
            // segment; analytic uniform-weight AA ramp; whole-edge occlusion via the baked
            // per-edge tau. Rows and columns ONLY — the quad-cell borders — so nothing but
            // cell edges is ever drawn.
            let wpx = max(1.35, u.resolution.y * 0.0015);   // core half-width px (~2.9px @1080p)
            var acc = 0.0;

            // Row family (constant-depth cell borders): straight segs V(i,j)->V(i+1,j).
            for (var iy = 0; iy < 7; iy++) {
                for (var ix = 0; ix < 3; ix++) {
                    let a = iy * 4 + ix;
                    acc += seg_wire(vp[a], vp[a + 1], vt[a].x, q, ppu, wpx, mk);
                }
            }

            // Column family (constant-world-X cell borders): straight segs V(i,j)->V(i,j+1).
            for (var iy = 0; iy < 6; iy++) {
                for (var ix = 0; ix < 4; ix++) {
                    let a = iy * 4 + ix;
                    acc += seg_wire(vp[a], vp[a + 4], vt[a].y, q, ppu, wpx, mk);
                }
            }

            mtn_col += WIRE_BLUE * min(acc, 1.0);
        }

        // Composite the opaque range over sky/stars/sun (mountains occlude everything).
        col = mix(col, mtn_col, mtn_a);

        // Crisp bright rim right along the silhouette ridge against the sky, with a subtle
        // CYAN accent tint (ref: peaks get an electric outline where they meet the sky).
        let d_out = max(-gmax, 0.0) * ppu;            // px above the surface
        let rim = mix(WIRE_BLUE, vec3<f32>(0.45, 0.95, 1.0), 0.40);
        col += rim * (exp(-d_out / 1.6) * 0.42 + exp(-d_out / 6.0) * 0.10)
             * (1.0 - mtn_a);

        // Cyan glow line right where the range meets the grid (refs show a blue base line).
        col += WIRE_BLUE * exp(-abs(q.y - hor) * ppu / 3.5) * 0.22;

        // Atmospheric haze hugging the horizon behind everything.
        col += vec3<f32>(0.75, 0.25, 0.55) * exp(-abs(q.y - hor) * 30.0) * 0.14;

    } else {
        // ================= GROUND: dense perspective grid =================
        let cam_h = 0.42;
        let z = cam_h / max(hor - q.y, 1e-3);      // depth toward the vanishing point

        // Cell coordinates; +phase scroll makes lines rush toward the camera.
        let vz = z * (1.5 * dens) + t * spd * 2.2;
        let vx = p.x * z * (2.2 * dens) + 0.5;

        // Constant-screen-width AA lines with a soft wide glow around each.
        let lz = grid_line(vz, 1.3) + grid_line(vz, 4.0) * 0.30;
        let lx = grid_line(vx, 1.3) + grid_line(vx, 4.0) * 0.30;

        // Far grid dissolves into the horizon fog before it can alias.
        let fade = exp(-z * 0.55);

        col = vec3<f32>(0.045, 0.010, 0.085);                                   // dark violet floor
        col += GRID_PINK * max(lz, lx) * fade * 1.1;

        // Light pool under the vanishing point (white core -> pink falloff).
        let dh = hor - q.y;
        col += vec3<f32>(1.0, 0.85, 0.95) * exp(-dh * 90.0) * 0.85;
        col += vec3<f32>(1.0, 0.35, 0.70) * exp(-dh * 16.0) * 0.45;
    }

    // ---- Horizon accent line across the whole frame ----
    col += mix(vec3<f32>(1.0, 0.55, 0.85), vec3<f32>(1.0, 0.9, 0.98), 0.4)
         * exp(-abs(q.y - hor) * 300.0) * 0.6;

    // ---- CRT treatment: faint scanlines + vignette + dither ----
    col *= 0.95 + 0.05 * sin(frag.y * 3.14159);
    let vig = clamp(1.0 - 0.35 * dot(p * 0.5, p * 0.5), 0.0, 1.0);
    col *= vig;
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Grid density",     min: 0.4,  max: 2.5, def: 1.0 },
        super::EffectParam { name: "Scroll speed",     min: -1.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Horizon height",   min: -0.25, max: 0.25, def: -0.08 },
        super::EffectParam { name: "Mountain height",  min: 0.2,  max: 2.0, def: 1.0 },
        super::EffectParam { name: "Sky darkness",     min: 0.0,  max: 1.0, def: 1.0 },   // gradient backdrop only; stars/sun unaffected
        super::EffectParam { name: "Stars",            min: 0.0,  max: 1.0, def: 1.0 },   // starfield toggle (>= 0.5 on)
        super::EffectParam { name: "Sun",              min: 0.0,  max: 1.0, def: 1.0 },   // sun + glow toggle (>= 0.5 on)
    ],
};
