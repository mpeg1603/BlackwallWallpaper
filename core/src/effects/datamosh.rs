//! DATA MOSH — retro synthwave "wireframe data landscape", GPU-baked v3: mountains remade as a true regular
//! QUAD LATTICE draped over a Perlin-noise heightfield, ported from the approved retrowave
//! implementation (same pipeline, datamosh identity preserved). 2026-12 GPU-optimization pass:
//! the static part of the heightfield is baked once per pipeline build into an RGBA32F grid
//! (.r/.g = S1/S0 components — see terrain_static); the march / bisection / occlusion probes /
//! crest-capture vertex patch keep calling the SAME terrain_h(xz, mk) signature, whose body is
//! now one bilinear fetch + the analytic sun-valley dip (one exp). The valley reads u.p0.w and
//! is deliberately NEVER baked — every sun-offset value tracks exactly, no rebakes. Everything
//! else (wire shading, traveling pulses, whisper-cyan accents, magenta clamp, sky/floor/post)
//! is byte-identical to the approved analytic version:
//!   * mountains = SMOOTH UNFOLDED long-wavelength Perlin hills (crest tops span many vertices —
//!     never a lone single-vertex spire) plus TWO low-weight folded ridge layers for subtle
//!     undulation, under a multiplicative composition GAIN envelope — NO cone tables. Anchors
//!     adapted to this scene: its sun sits left-of-center, so the tall anchor mass is center-RIGHT
//!     with tall flanking chains either side plus a far blocking wall (analogous to retrowave's),
//!     and a multiplicative gaussian SUN VALLEY carved under the disc's screen column (evaluated
//!     on the projected u = x/z, since datamosh's off-center sun has no fixed world-line corridor)
//!     so the mountains never hide the sun — natural rolling pass between two ranges.
//!     Stretched near-edge taper + gentler longer-Z pedestal + rebalanced row spacing give
//!     SQUARE-ish near-field quads while mid/far drape keeps its perspective compression.
//!   * ONLY quad-cell borders are drawn (row lines at constant depth + column lines at constant
//!     world-X — the shared edges of every cell). Each conceptual cell is two triangles merged
//!     on their longer side, so NO diagonals and no individual triangle shapes are ever drawn;
//!     straight 3D segments projected through this scene's own pinhole camera (the one its floor
//!     grid implies) with finite-segment t∈[0,1] rasterization and a WHOLE-edge occlusion probe —
//!     dangling stubs are structurally impossible. Perspective shrinkage matches the floor grid's
//!     vanishing point by construction; quad tops project smaller than their lower edges.
//!   * crest-capture vertex sampling (own sample + four half-cell neighbours, max taken) keeps
//!     folded chords from sagging below sharp silhouettes; undisplaced quads keep parallel
//!     top/bottom edges — a regular projected lattice in flat areas. NO row-convergence LOD fade:
//!     it caused seam/bare-cap artifacts in rejected iterations and is not needed with fixed-width
//!     AA + occlusion probes. Wires reach EVERY silhouette against sky/sun (zero bare caps).
//! Identity preserved from efa2f7f-era datamosh: magenta wires that clamp to pure magenta on
//! overlap (never white; whisper-cyan checkerboard-parity accents live in the dark violet FACE
//! FILLS only), and traveling data pulses — brightness packets running along each edge's
//! parametric t with per-edge phase hashed from its lattice id, static at flow=0. Banded sun,
//! floor grid + pulses, sky/stars, grain/vignette and all params/metadata are untouched.

use crate::engine::{EffectRes, EngineError, GpuContext};

/// Baked-grid texel size in world units (both axes). Same shipped point as the retrowave
/// trade-off curve (see /tmp/opencode/gpu_opt_retrowave/REPORT.md): residual diff is
/// dominated by thin-structure sensitivity, bench cost is nearly flat across an 8x step
/// range (not bandwidth-bound), so ship the finest affordable step (~103 MiB VRAM at this
/// extent). Overridable via BLACKWALL_BAKE_STEP for QA sweeps.
const BAKE_STEP_DEFAULT: f32 = 0.0625;

/// World extent covered by the `terra` bake. The marched depth range is
/// [MTN_ZNEAR=16, MTN_ZFAR=58]; world-X reach is |q.x|*z with z <= ~64 and |q.x| <= aspect,
/// so ±224 covers every aspect up to ~3.5 (all realistic wallpaper geometries) plus the
/// crest-capture vertex patch's half-cell taps (which reach z ~ [10.6, 63.2] and one cell of
/// X overhang past the marched extent). Samples outside degrade gracefully (clamp-to-edge).
const BAKE_X0: f32 = -224.0;
const BAKE_X1: f32 = 224.0;
const BAKE_Z0: f32 = 8.0;
const BAKE_Z1: f32 = 64.0;

/// WGSL mirror of the struct inside EFFECT.wgsl's //#BAKE_MAP markers; field order/types
/// MUST match (all scalars are 4 bytes — no padding surprises; checked by debug_assert).
#[repr(C)]
struct BakeMap {
    terra_x0: f32,
    terra_z0: f32,
    terra_dx: f32,
    terra_dz: f32,
    terra_w: u32,
    terra_h: u32,
    terra_ux: f32, // 1 / (terra_dx * terra_w) — world-X to normalized-uv scale
    terra_uz: f32, // 1 / (terra_dz * terra_h)
}

/// Bake-pass fragment body: the static heightfield components (S1,S0) at each texel center.
/// Compiled together with the BakeMap decl + the shader's own terrain core (extracted from
/// EFFECT.wgsl between //#BAKE markers — single source of truth; no Uniforms needed because
/// the static field is param-free by construction).
const BAKE_TERRA_MAIN: &str = r#"
@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // `frag.xy` is ALREADY the pixel-center coordinate (texel index + 0.5) — map it
    // directly, so texel j holds f at exactly x0+(j+0.5)*dx: the convention terra_at's
    // sampler math assumes. (Adding another +0.5 here would shift every baked value by a
    // half texel, which bilinear sampling then can't undo.)
    let x = bm.terra_x0 + frag.x * bm.terra_dx;
    let z = bm.terra_z0 + frag.y * bm.terra_dz;
    let s = terrain_static(vec2<f32>(x, z));
    return vec4<f32>(s.r, s.g, 0.0, 1.0);
}
"#;

/// Fullscreen triangle for the bake pass (same shape as the engine's effect VS).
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
    let i = src.find(start).ok_or_else(|| EngineError(format!("datamosh wgsl: missing {start}")))?;
    let j = src.find(end).ok_or_else(|| EngineError(format!("datamosh wgsl: missing {end}")))?;
    if j < i {
        return Err(EngineError("datamosh wgsl: bake markers out of order".into()));
    }
    Ok(&src[i..j + end.len()])
}

/// Assemble the bake-pipeline fragment shader: BakeMap struct + binding-0 decl and the
/// terrain core, both extracted verbatim from EFFECT.wgsl, followed by `main_src`.
fn bake_shader(main_src: &str) -> Result<String, EngineError> {
    let map = extractmarked(EFFECT.wgsl, BAKE_MAP_START, BAKE_MAP_END)?;
    let core = extractmarked(EFFECT.wgsl, BAKE_CORE_START, BAKE_CORE_END)?;
    Ok(format!(
        "{map}\n@group(0) @binding(0) var<uniform> bm: BakeMap;\n{core}\n{main_src}"
    ))
}

/// Build datamosh's baked companion resource: the dense static-heightfield texture (S1,S0
/// channels), rendered once on the GPU with the shader's own analytic terrain code. The
/// sun-valley dip is deliberately NOT baked — it reads u.p0.w and stays analytic per
/// sample at runtime, so every sun-offset value tracks exactly with zero rebakes. Called
/// once per pipeline build — never on the render hot path.
pub fn build_gpu_res(ctx: &GpuContext) -> Result<EffectRes, EngineError> {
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

    debug_assert_eq!(std::mem::size_of::<BakeMap>(), 32); // WGSL struct: eight 4-byte scalars

    let map = BakeMap {
        terra_x0: BAKE_X0,
        terra_z0: BAKE_Z0,
        terra_dx,
        terra_dz,
        terra_w,
        terra_h,
        terra_ux: 1.0 / (terra_dx * terra_w as f32),
        terra_uz: 1.0 / (terra_dz * terra_h as f32),
    };

    let aux_buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("datamosh-bakemap"),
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
    // color-attachment format). .r carries S1, .g carries S0.
    let fmt = wgpu::TextureFormat::Rgba32Float;
    let terra_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("datamosh-terra"),
        size: wgpu::Extent3d { width: terra_w, height: terra_h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });

    // Bake layout: just the shared constant block at binding 0.
    let bake_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("datamosh-bake-bgl"),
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
        label: Some("datamosh-bake-bg"),
        layout: &bake_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: aux_buffer.as_entire_binding(),
        }],
    });

    let vs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("datamosh-bake-vs"),
        source: wgpu::ShaderSource::Wgsl(BAKE_VS.into()),
    });
    let bake_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("datamosh-bake-layout"),
        bind_group_layouts: &[Some(&bake_layout)],
        immediate_size: 0,
    });

    let src = bake_shader(BAKE_TERRA_MAIN)?;
    let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let fs = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("datamosh-bake-terra"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("datamosh-bake-terra"),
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
    {
        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let view = terra_tex.create_view(&wgpu::TextureViewDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("datamosh-bake-terra"),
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
        ctx.queue.submit(Some(encoder.finish()));
    }
    if let Some(err) = pollster::block_on(scope.pop()) {
        return Err(EngineError(format!("datamosh bake 'terra' failed: {err}")));
    }

    // Binding 3's sampler is part of the generic EffectRes layout; datamosh samples via
    // manual textureLoad (binding 1) and never uses it. Binding 2 has no second texture —
    // a spare view of `terra` satisfies the generic bind-group wiring harmlessly.
    let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("datamosh-terra-smp"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });

    Ok(EffectRes {
        tex_primary_view: terra_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        tex_secondary_view: terra_tex.create_view(&wgpu::TextureViewDescriptor::default()),
        sampler,
        aux_buffer,
    })
}

pub const EFFECT: super::Effect = super::Effect {
    id: "datamosh",
    name: "Data Mosh",
    description: "Wireframe data landscape: neon floor grid with traveling data pulses, 3D mesh mountains under a banded violet-magenta retro sun.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=grid density y=data flow speed z=sun radius w=sun x offset
    p1: vec4<f32>, // x=mesh peak amplitude (was 2D ridge height) y=glow/bloom z=grain accent w=stars toggle
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var terra_tex: texture_2d<f32>;

//#BAKE_MAP_START
// Baked-grid mapping constants — filled at runtime from the Rust BakeMap struct
// (world extent, texel size). Also compiled into the bake pass (extracted verbatim —
// single source of truth, baked values cannot drift from the runtime math).
struct BakeMap {
    terra_x0: f32,
    terra_z0: f32,
    terra_dx: f32,
    terra_dz: f32,
    terra_w: u32,
    terra_h: u32,
    terra_ux: f32, // 1 / (terra_dx * terra_w) — world-X to normalized-texel scale
    terra_uz: f32,
}
//#BAKE_MAP_END

@group(0) @binding(4) var<uniform> bm: BakeMap;

// Bilinear fetch of the baked STATIC heightfield components (S1,S0) — see terrain_h for
// the factorization. Manual 4-tap textureLoad on the non-filterable RGBA32F view: float32
// linear filtering is not guaranteed across adapters, and explicit loads are
// bit-deterministic everywhere anyway (~20 ALU/fetch vs hundreds for analytic noise).
fn terra_at(x: f32, z: f32) -> vec2<f32> {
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
    let t00 = textureLoad(terra_tex, vec2<i32>(i0, j0), 0);
    let t10 = textureLoad(terra_tex, vec2<i32>(i1, j0), 0);
    let t01 = textureLoad(terra_tex, vec2<i32>(i0, j1), 0);
    let t11 = textureLoad(terra_tex, vec2<i32>(i1, j1), 0);
    let s1 = mix(mix(t00.r, t10.r, ax), mix(t01.r, t11.r, ax), az);
    let s0 = mix(mix(t00.g, t10.g, ax), mix(t01.g, t11.g, ax), az);
    return vec2<f32>(s1, s0);
}

//#BAKE_CORE_START
// ---------- hashes (fract-only, no sin-dot: stable at any scale) ----------

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// ---------- palette / shared camera ----------

const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.24, 0.58);   // floor grid neon
const WIRE_PINK: vec3<f32> = vec3<f32>(0.96, 0.30, 0.74);   // ridge mesh edges

// The grid floor and the mountains share ONE virtual camera (eye at CAM_H looking
// along +Z with unit focal length): a pixel ray through scene coord q has direction
// (q.x, q.y - hy, 1), so world position at depth z is x = q.x*z, y = CAM_H+(q.y-hy)*z.
// The floor solves the ground crossing from it and the mountain range marches along
// it — that is why mesh lines converge on exactly the grid's vanishing point.
const CAM_H: f32 = 0.34;

// Constant-screen-width AA line at integer cell boundaries of v (width in px).
fn grid_line(v: f32, w_px: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w_px + 1e-4), 0.0, 1.0);
}

// ---------- WIREFRAME QUAD-LATTICE MOUNTAINS — Perlin heightfield + true 3D edges ----------
// The grid branch implies a pinhole camera: eye CAM_H above the ground plane looking down +Z
// with focal length 1 in normalized units. A world point P projects to
//     q(P) = ( P.x/P.z , hy + (P.y - CAM_H)/P.z ),
// the exact inverse of the floor grid's depth mapping — mountain quads therefore converge on
// the SAME vanishing point as the pink grid by construction, and quad top edges project smaller
// than lower edges (cells shrink toward the horizon exactly like the floor's cells do).

const MTN_ZNEAR: f32 = 16.0; // nearest mountain depth (march start; terrain tapers in from here)
const MTN_ZFAR: f32 = 58.0;  // furthest marched depth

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

// ---- Heightfield: smooth hills + low-weight folded undulation under a composition GAIN envelope ----
// TOP LEVEL is SMOOTH UNFOLDED long-wavelength Perlin (0.5+0.5*n, no tent-fold): the main hills
// and valleys are broad rounded rises whose tops span MANY lattice vertices — crest tops are never
// a lone protruding vertex / single-point spire along the skyline (v7's fully-folded family could
// cusp into exactly those; rejected in review, mirrors retrowave v15). TWO shorter-wavelength
// TENT-FOLDED layers ride on top at LOW weight (0.26 / 0.13 vs hill weight 1.0) for subtle ridge
// undulation — "less artificial" character without independent spires; every period stays >= ~4 x
// ~4 lattice cells so no terrain feature is ever smaller than a readable few quads (no sub-cell
// slivers).
// The envelope is a pure multiplicative GAIN (never additive shape): base plateau + three
// gaussian ANCHOR CHAINS — a tall center-right mass, a tall left chain framing the sun's west
// side and a tall right chain — on top of a far-depth wall that raises back rows into a spiky
// blocking range, so sight lines never thread open "streets" to the horizon. Apparent crest
// height is depth-invariant by construction (h proportional to z), so receding chains stack;
// a small perspective PEDESTAL tilted into the near skirt so the mesh drapes continuously into
// the horizon glow line instead of ending in an unlit gap; the pedestal spread and near-edge taper
// are both stretched over longer Z (retrowave v15) so the first visible rows climb gradually —
// near-field quads read SQUARE-ish instead of tall vertical rectangles.

const HCAP: f32 = 0.50;   // world height per unit depth at gain 1 => apparent crest ~ hy + 0.5*gain*h
const PEDW: f32 = 0.13;   // perspective pedestal (apparent): solid skirt fanning down to the glow line

// ---- SUN VALLEY ---- The disc is drawn centered on screen column q.x = sun_x (= u.p0.w, default
// -1 — LEFT of center). proj() maps a world point to q.x = P.x/P.z, so unlike retrowave (whose
// sun sits at q.x=0 and back-projects onto the FIXED world line X=0 at every depth) datamosh's
// screen column fans out with depth: the corridor under the disc is X = q.x * z. The gaussian DIP
// is therefore evaluated against the PROJECTED COLUMN u = x/z instead of raw world-X — it opens a
// valley in exactly the screen space beneath the disc at ALL depths (including the grazing rays
// that would otherwise pierce far-wall crests), follows the sun-offset param, and stays smooth in
// world space: the whole gain envelope (chains + base plateau + far wall) AND the perspective
// pedestal skirt are scaled by it — the skirt matters because even at zero gain it alone draws a
// low ridge across the disc's bottom limb. The noise heightfield keeps rolling inside the
// corridor and the gaussian flanks rise over full-height chains on both sides — a natural pass
// between two ranges, never a notch or crater. SOFT tuning (retrowave t16 approved character):
// floor gain ~34% of full so the Perlin relief keeps ROLLING through the pass with visible quad
// undulation (never a smooth bowl / flattened floor), and the angular width 1.05 ~= 2.5x disc
// radius suppresses a zone comfortably WIDER than the sun — gentle slopes may overlap only the
// disc's lower-edge corners, every band stays readable ("make the sun visible without carving a
// hole"). The pedestal keeps a small floor inside the dip so the near-field drape into the
// horizon glow stays continuous instead of collapsing to dead-flat.
const PED_FLOOR: f32 = 0.25;   // pedestal retained inside the dip core (drape continuity)

// Composition GAIN envelope WITHOUT the valley dip — pure function of world position, so it
// bakes. (Original mtn_gain multiplied this by sun_valley at the end; that factor moved to
// runtime because it reads u.p0.w — see terrain_static/terrain_h factorization below.)
fn mtn_env(xz: vec2<f32>) -> f32 {
    var g = 0.56
          + 1.12 * exp(-pow((xz.x - 15.0) / 15.0, 2.0) - pow((xz.y - 27.0) / 13.5, 2.0))       // tall center-right mass (sun sits left-of-center here)
          + 0.95 * exp(-pow((xz.x + 29.0) / 12.5, 2.0) - pow((xz.y - 25.5) / 12.0, 2.0))       // tall left chain (mostly carved by the sun valley — frames its west rim)
          + 0.88 * exp(-pow((xz.x - 36.0) / 13.0, 2.0) - pow((xz.y - 27.5) / 12.5, 2.0));      // tall right chain
    g += 0.60 * smoothstep(26.0, 58.0, xz.y);   // far wall: back rows tower into a blocking range
    return g;
}

// ---- STATIC heightfield components baked once per pipeline build (this whole region is the
// //#BAKE_CORE the bake passes compile). The full heightfield factors EXACTLY as
//     terrain_h(xz, mk) = mk * ( sun_valley(xz, u.p0.w) * S1(xz) + S0(xz) ),
// obtained by expanding the original expression: the valley dip V multiplies BOTH the
// noise*envelope term and the pedestal skirt's variable part, so it cannot live inside
// either baked channel — everything else (Perlin stack, chains/wall envelope, ramp/taper)
// is parameter- and time-invariant and rides the texture. Grouping differs from the
// original association order at the ulp level only; V itself stays analytic per sample,
// so the live sun-offset param (u.p0.w) tracks EXACTLY — nothing valley-dependent is baked:
//   S1 = nz*z*( HCAP*env*h + (1-PED_FLOOR)*PEDW*ramp )   — the part V scales
//   S0 = nz*z*( PED_FLOOR*PEDW*ramp )                    — pedestal floor inside the dip
fn terrain_static(xz: vec2<f32>) -> vec2<f32> {
    // TOP LEVEL — smooth, UNFOLDED long-wavelength Perlin: the main hills and valleys. C2
    // quintic noise has no creases at all, so hilltops are broad rounded-elegant rises whose
    // tops span many lattice vertices — a tent-fold here could cusp into isolated single-vertex
    // spires, which is exactly what this layer must never produce (wavelengths match the
    // retrowave v15 template; datamosh's anchors live at comparable world scales).
    let hills = 0.5 + 0.5 * pnoise(xz * vec2<f32>(1.0 / 27.0, 1.0 / 13.0) + vec2<f32>(6.1, -2.7));   // [0,1]
    // LOWER LEVELS — shorter-wavelength folded ridges at LOW weight: subtle undulation ON TOP
    // of the hills ("less artificial"), never enough to form independent spires (weights 0.26 /
    // 0.13 vs hill weight 1.0; finest period still >= ~4 x ~4 cells).
    var h = hills
          + 0.26 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 8.5, 1.0 / 5.5) + vec2<f32>(-8.3,  2.9))))
          + 0.13 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 5.6, 1.0 / 5.2) + vec2<f32>(15.9, -6.3))));
    h = h / 1.39;                                        // weighted sum ~[0,1]
    // Pedestal spread over a longer Z (gentler skirt gradient => squarer near-field quads) ...
    let ramp = PEDW * (34.0 / (xz.y + 18.0));
    // ... and the near-edge taper stretched across ~2x more world-Z before height kicks in, so
    // the first visible rows climb gradually instead of rearing up as tall vertical rectangles.
    let nz = smoothstep(MTN_ZNEAR + 0.5, MTN_ZNEAR + 17.0, xz.y);
    let s1 = nz * xz.y * (HCAP * mtn_env(xz) * h + (1.0 - PED_FLOOR) * ramp);
    let s0 = nz * xz.y * (PED_FLOOR * ramp);             // drape-continuity floor inside the dip
    return vec2<f32>(s1, s0);
}
//#BAKE_CORE_END

// ---- SUN VALLEY — RUNTIME ANALYTIC (the one dynamic terrain input; never baked) ----
const VALLEY_A: f32 = 0.66;    // dip depth: fraction of total gain removed at the disc's column (soft — floor keeps ~34%)
const VALLEY_WN: f32 = 1.05;   // gaussian width in PROJECTED columns (u = x/z): wider than the sun (~2.5x its radius)

fn sun_valley(xz: vec2<f32>) -> f32 {
    let col = xz.x / max(xz.y, 1.0);   // screen column of this world point (same projection as pixels)
    return 1.0 - VALLEY_A * exp(-pow((col - u.p0.w) / VALLEY_WN, 2.0));
}

// Full heightfield at runtime: one bilinear fetch of the baked static components + the
// analytic valley dip for the CURRENT sun-offset param (one exp — cheap). Exact for every
// u.p0.w value: the sweep-sensitive part is applied per-sample, never baked in. Every call
// site (march / bisection / occlusion probes / crest-capture vertex patch) keeps using this
// identical signature, so all of that code is unchanged from the analytic original.
fn terrain_h(xz: vec2<f32>, mk: f32) -> f32 {
    let s = terra_at(xz.x, xz.y);   // (S1, S0) static components
    return mk * (sun_valley(xz) * s.r + s.g);
}

// Lattice spacing: slightly denser than the retrowave template per MountainReferences
// msg-21121-img-3's finer web, but rows stay well above the projected-wire readability floor —
// cells NEVER become sub-cell slivers. MTN_SZ rebalanced upward (v7 0.80) exactly as retrowave
// v15 did (0.85 -> 1.30 at columns 0.95): with the smoothed pedestal/taper ramp removing apparent
// rise-per-depth, wider row spacing opens near-field screen cells back toward SQUARE aspect while
// mid/far drape keeps its compression.
const MTN_S: f32 = 0.90;   // vertex column spacing (world X)
const MTN_SZ: f32 = 1.25;  // vertex row spacing (depth Z) — near-field quads ~1:1 width:height

fn proj(P: vec3<f32>, hor: f32) -> vec2<f32> {
    return vec2<f32>(P.x / P.z, hor + (P.y - CAM_H) / P.z);
}

// Occlusion probe for a candidate edge point W: hidden iff terrain blocks the eye->W sight
// line. Five interior samples tested against the exact heightfield (early-out on first
// blocker). Called ONCE PER EDGE at its midpoint by seg_wire — whole-edge coherence, so a
// wire either draws fully vertex-to-vertex or not at all: mid-air stubs are structurally
// impossible.
fn seg_hidden(W: vec3<f32>, mk: f32) -> bool {
    let s = (W.y - CAM_H) / W.z;                 // sight-line slope in scene space
    for (var k = 0; k < 5; k++) {
        let uu = W.z * (f32(k) + 0.9) / 6.4;     // interior depths, skipping eye and endpoint
        if (uu <= MTN_ZNEAR) { continue; }
        if (terrain_h(vec2<f32>(uu * W.x / W.z, uu), mk) > CAM_H + uu * s + 0.015) { return true; }
    }
    return false;
}

// Wire coverage (0..1 post-clamp) contributed by ONE mesh edge V0->V1 at this pixel: distance
// from the pixel to the projected FINITE segment in pixels, analytic AA ramp of fixed pixel
// half-width wpx (uniform weight — wires never thin to hairlines with depth). Beyond a vertex
// the edge does not continue (no floating extensions); the whole-edge occlusion test at the
// midpoint gates draw-vs-skip identically for every pixel. A traveling DATA PULSE modulates the
// core along the edge's parametric t: brightness packets run V0->V1 over time, per-edge phase
// hashed from its lattice id (ph), frozen exactly when flow=0.
fn seg_wire(A: vec2<f32>, B: vec2<f32>, w0: vec3<f32>, w1: vec3<f32>,
            q: vec2<f32>, ppu: f32, wpx: f32, mk: f32, ph: f32) -> f32 {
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
    if (seg_hidden((w0 + w1) * 0.5, mk)) { return 0.0; }   // whole-edge coherence (midpoint probe)
    let fl = clamp(u.p0.y, 0.0, 2.5);                   // data-flow speed (same knob as the floor pulses)
    let trav = pow(max(sin(clamp(tr, 0.0, 1.0) * 6.0 - u.time * fl * 2.4 + ph * 43.0), 0.0), 9.0) * 0.7;
    let core = clamp(1.0 - dc / wpx, 0.0, 1.0);
    let glow = exp(-dc * dc / (wpx * wpx * 6.0)) * 0.24;
    return min(core * (1.0 + trav) + glow, 1.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let px = 2.0 / u.resolution.y;             // one pixel in scene units (y spans [-1,1])
    var q = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    q.y *= -1.0;                               // +y up; horizon in the lower third

    let t = u.time;
    let hy = -0.36;                            // horizon line (scene y)

    let dens   = max(u.p0.x, 0.3);             // grid density
    let flow   = clamp(u.p0.y, 0.0, 2.5);      // data-flow speed (scroll + pulses)
    let sun_r  = clamp(u.p0.z, 0.16, 0.75);    // sun radius (height units)
    let sun_x  = u.p0.w;                       // sun x offset (scene units)
    let ridge_h = max(u.p1.x, 0.02);           // mountain peak amplitude scale
    let glow   = clamp(u.p1.y, 0.0, 2.0);      // bloom / glow amount
    let grain  = clamp(u.p1.z, 0.0, 1.0);      // film-grain + glitch accent
    let stars_on = step(0.5, u.p1.w);          // starfield toggle

    var col = vec3<f32>(0.0);

    if (q.y >= hy) {
        // ================= SKY: near-black purple, sparse stars =================
        let sky_t = clamp((q.y - hy) / 1.6, 0.0, 1.0);
        col = mix(vec3<f32>(0.058, 0.020, 0.082), vec3<f32>(0.010, 0.007, 0.034), smoothstep(0.0, 0.8, sky_t));

        // Sparse stars high in the sky; slow twinkle only (no strobing).
        let cell = floor(q * 70.0);
        let sh = hash12(cell);
        let on = step(0.9935, sh) * stars_on;
        let tw = 0.6 + 0.4 * sin(t * (0.5 + sh * 1.2) + sh * 47.0);
        col += vec3<f32>(0.72, 0.76, 0.95) * on * tw
             * smoothstep(0.20, 0.02, length(fract(q * 70.0) - 0.5))
             * smoothstep(hy + 0.40, hy + 0.75, q.y);

        // ---- Sun: crimson upper-left -> hot-pink lower-right disc, faint cuts.
        // Crisp banded disc straight against the sky — NO outer bloom/halo circle
        // (removed; ref 13). Drawn before the ridge so mountains occlude it.
        let sc = vec2<f32>(sun_x, hy + sun_r * 1.18);
        let d = length(q - sc);

        let in_disc = smoothstep(sun_r, sun_r - px * 2.5, d);
        if (in_disc > 0.0) {
            // OutRun-style vertical gradient: violet crown -> hot magenta middle ->
            // pale icy floor; horizontal cutouts thicken toward the disc bottom.
            // (Colors are linear-space: the swapchain encodes to sRGB on write.)
            let gy = clamp((q.y - (sc.y - sun_r)) / (2.0 * sun_r), 0.0, 1.0);
            var disc = mix(vec3<f32>(0.62, 0.85, 0.92), vec3<f32>(0.88, 0.14, 0.47), smoothstep(0.16, 0.52, gy));
            disc = mix(disc, vec3<f32>(0.40, 0.07, 0.88), smoothstep(0.52, 0.82, gy));

            // Rising slit cuts: gaps widen toward the bottom, solid near the crown;
            // slow upward drift keeps it alive without ever strobing.
            let cell = fract(gy * 10.0 - t * 0.016);
            let gap_w = smoothstep(0.70, 0.32, gy) * 0.58;
            disc = mix(disc, vec3<f32>(0.045, 0.018, 0.10), step(cell, gap_w) * 0.94);

            col = mix(col, disc, in_disc);
        }

        // ---- 3D quad-lattice wireframe range (pipeline notes above) ----
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let slope = q.y - hy;                         // > 0 everywhere in the sky branch

        // March the camera ray P(u) = (u*q.x, CAM_H + u*slope, u), forward depth u.
        // Track gmax = max over samples of (terrain - ray altitude)/u: positive => the
        // ray pierces solid ground (mountain pixel; ~0 at the silhouette), negative =>
        // it clears everything by that projected amount (drives edge AA + ridge rim).
        let ceil_h = CAM_H + 60.0 * min(ridge_h, 2.0);     // above every possible peak tip
        let u_end = min((ceil_h - CAM_H) / max(slope, 1e-4), MTN_ZFAR);
        var hu = -1.0;                                // forward depth of first surface hit (negative = miss)
        var gmax = -1.0e4;                            // clearance metric for silhouette coverage + rim
        if (u_end > MTN_ZNEAR) {
            let du = (MTN_ZFAR - MTN_ZNEAR) / 76.0;   // stride ~0.55 world units — sharp single-vertex
                                                      // summit tips from the folded noise can be narrower
                                                      // than the old cone-era ~1.3u stride, letting steep
                                                      // rays slip BETWEEN spikes and land hu behind the
                                                      // visual silhouette (bare band under the skyline);
                                                      // every fold feature spans >= ~4 world-z, ample headroom
            var ub = MTN_ZNEAR;                       // last sample still above ground
            var u = MTN_ZNEAR;
            loop {
                if (u > u_end) { break; }
                let alt = CAM_H + u * slope;          // ray altitude at depth u
                let hgt = terrain_h(vec2<f32>(u * q.x, u), ridge_h);
                gmax = max(gmax, (hgt - alt) / max(u, 1.0));
                if (alt - hgt < 0.0) {                // first crossing — bisect it precisely
                    var la = ub;
                    var lb = u;
                    for (var b = 0; b < 8; b = b + 1) {
                        let m = 0.5 * (la + lb);
                        let gm = CAM_H + m * slope - terrain_h(vec2<f32>(m * q.x, m), ridge_h);
                        if (gm < 0.0) { lb = m; } else { la = m; }
                    }
                    hu = 0.5 * (la + lb);
                    break;
                }
                ub = u;
                u = u + du;
            }
        }

        // Coverage: hit pixels fully opaque; sky-side misses get ~1px soft band from gmax for clean 4K edges.
        let mtn_a = select(clamp(gmax * ppu / 1.2 + 0.5, 0.0, 1.0), 1.0, hu > 0.0);

        var mtn_col = vec3<f32>(0.0);
        if (hu > 0.0) {
            // ---- true-mesh edge rasterization over a local vertex patch ----
            let wx = hu * q.x;                     // world X of the marched hit point
            let ic = i32(floor(wx / MTN_S));       // lattice column index containing the hit
            let jr = i32(floor(hu / MTN_SZ));      // lattice depth-row index containing it

            // Evaluate a 4x7 patch of surface vertices centred on the hit cell (both edge
            // families draw only from this window). Vertices lie exactly ON y=terrain_h;
            // the segment between neighbours is straight in 3D, so quads chord/sag over
            // ridges exactly like real low-poly geometry.
            var vw: array<vec3<f32>, 32>;          // vertex world positions   (iy*4 + ix)
            var vp: array<vec2<f32>, 32>;          // their scene-space projections
            for (var iy = 0; iy < 7; iy++) {
                let zz = f32(jr - 3 + iy) * MTN_SZ;
                for (var ix = 0; ix < 4; ix++) {
                    let xx = f32(ic - 1 + ix) * MTN_S;
                    let idx = iy * 4 + ix;
                    // Crest capture: sample the surface at the half-cell neighbourhood and take
                    // the max, so folded crest tips that rise between lattice points still get a
                    // wire vertex ON them (flat ground is unaffected — own sample dominates).
                    var hh = terrain_h(vec2<f32>(xx, zz), ridge_h);
                    hh = max(hh, terrain_h(vec2<f32>(xx + MTN_S * 0.5, zz), ridge_h));
                    hh = max(hh, terrain_h(vec2<f32>(xx - MTN_S * 0.5, zz), ridge_h));
                    hh = max(hh, terrain_h(vec2<f32>(xx, zz + MTN_SZ * 0.5), ridge_h));
                    hh = max(hh, terrain_h(vec2<f32>(xx, zz - MTN_SZ * 0.5), ridge_h));
                    vw[idx] = vec3<f32>(xx, hh, zz);
                    vp[idx] = proj(vw[idx], hy);
                }
            }

            // Face fill: datamosh's near-black dark violet with rare hash tints; the efa2f7f-era
            // whisper-cyan checkerboard-parity accent lives HERE (face casts only — geometry is
            // pure magenta wire). Checkerboard parity ((i+j) even/odd alternates between orthogonal
            // neighbours) guarantees adjacent cells can never BOTH light, so no panel clusters form.
            mtn_col = vec3<f32>(0.022, 0.006, 0.045); // base dark violet
            let fh = hash12(vec2<f32>(f32(ic) * 1.79 + 6.2, f32(jr) * 2.43 + 8.9));
            if (fh > 0.87) { mtn_col += vec3<f32>(0.010, 0.035, 0.048); }        // sparse cyan tint
            else if (fh < 0.12) { mtn_col += vec3<f32>(0.038, 0.008, 0.025); }   // magenta accent
            let par_even = step(0.5, fract((f32(ic) + f32(jr)) * 0.5));
            let cell_cy = par_even * step(0.90, hash12(vec2<f32>(f32(ic) * 2.17 + 4.9, f32(jr) * 1.73 + 7.3)));
            if (cell_cy > 0.5) { mtn_col += vec3<f32>(0.006, 0.026, 0.034); }    // whisper teal cast on the dark face only

            // Wireframe: exact distance in PIXELS to each candidate edge's projected finite
            // segment; analytic uniform-weight AA ramp; whole-edge occlusion probe; traveling
            // data pulse along t. Rows and columns ONLY — the quad-cell borders (the merged
            // long edge of each conceptual triangle pair) — so nothing but cell edges is ever
            // drawn: never diagonals, never individual triangles.
            let wpx = max(1.35, u.resolution.y * 0.0016);   // core half-width px (>= ~2.7px @1080p)
            var acc = 0.0;

            // Row family (constant-depth cell borders): straight segs V(i,j)->V(i+1,j). Per-edge
            // pulse phase hashed from the edge's lattice id so packets desynchronize per wire.
            // NOTE: no convergence-based LOD fade here — it erased rows exactly at convex crest
            // tops and the compressed horizon skirt (bare caps / seam artifacts); fixed-width AA +
            // occlusion probes keep dense rows clean on their own.
            for (var iy = 0; iy < 7; iy++) {
                for (var ix = 0; ix < 3; ix++) {
                    let a = iy * 4 + ix;
                    let ph = hash12(vec2<f32>(f32(ic - 1 + ix) * 1.618 + 2.3, f32(jr - 3 + iy) * 2.713 + 5.1));
                    acc += seg_wire(vp[a], vp[a + 1], vw[a], vw[a + 1], q, ppu, wpx, ridge_h, ph);
                }
            }

            // Column family (constant-world-X cell borders): straight segs V(i,j)->V(i,j+1).
            for (var iy = 0; iy < 6; iy++) {
                for (var ix = 0; ix < 4; ix++) {
                    let a = iy * 4 + ix;
                    let ph = hash12(vec2<f32>(f32(ic - 1 + ix) * 1.618 + 11.9, f32(jr - 3 + iy) * 2.713 + 7.7));
                    acc += seg_wire(vp[a], vp[a + 4], vw[a], vw[a + 4], q, ppu, wpx, ridge_h, ph);
                }
            }

            // Overlapping wires clamp to ONE unit of pure magenta — they never accumulate toward
            // white at junctions (single color scaled by a clamped scalar).
            mtn_col += WIRE_PINK * min(acc, 1.0);
        }

        // Composite opaque range over sky/stars/sun (mountains occlude everything).
        col = mix(col, mtn_col, mtn_a);

        // Crisp bright magenta rim right along the silhouette ridge against the sky (ref:
        // peaks get a hot electric outline where they meet the sky). Tight falloffs only —
        // the old wide halo (/3.5 + /14) bloomed over the summit and made tips read as
        // rounded blobs with no wireframe outline.
        let d_out = max(-gmax, 0.0) * ppu;              // px above surface
        col += vec3<f32>(0.98, 0.28, 0.70) * (exp(-d_out / 1.8) * 0.46 + exp(-d_out / 7.0) * 0.12) * (1.0 - mtn_a);

        // Thin horizon haze the ridge stands on.
        col += vec3<f32>(0.85, 0.20, 0.48) * exp(-abs(q.y - hy) * 170.0) * (0.09 + 0.09 * glow);

    } else {
        // ================= FLOOR: receding grid with traveling data pulses ==========
        let z = CAM_H / max(hy - q.y, 1e-3);   // depth toward the vanishing point (shared camera)

        let vz = z * (2.1 * dens) + t * flow * 0.55; // scroll toward viewer
        let vx = q.x * z * (3.0 * dens) + 4.0;       // fan lines from the vanishing point

        let line = max(grid_line(vz, 1.4), grid_line(vx, 1.4) * 0.72);

        // Data pulses: brightness wavelets running toward the camera. Per-column
        // phase offsets make the waves cascade diagonally across the floor.
        let col_id = floor(vx + 0.5);
        let ph = hash12(vec2<f32>(col_id, 3.1));
        let pulse = pow(max(sin((vz - q.x * ph * 7.0) * 0.85), 0.0), 9.0);

        // Depth fade; damp the pulses over lower-center screen for icon readability.
        let fade = exp(-z * 0.32);
        let calm = 1.0 - 0.45 * (1.0 - smoothstep(0.25, 0.95, abs(q.x))) * smoothstep(-0.62, -0.85, q.y);

        col = vec3<f32>(0.030, 0.008, 0.058);
        col += GRID_PINK * line * fade * (0.6 + pulse * flow * 1.5) * calm;

        // Soft pink pool hugging the horizon under the ridge.
        let dh = hy - q.y;
        col += vec3<f32>(0.9, 0.24, 0.54) * exp(-dh * 46.0) * (0.20 + 0.16 * glow);
    }

    // ---- Tape mood: drifting film grain, sparse glitch smear lines, vignette ----
    let g = hash12(frag.xy * vec2<f32>(0.71, 1.13) + vec2<f32>(fract(t * 13.7) * 91.0, fract(t * 7.3) * 57.0));
    col += (g - 0.5) * (0.016 + grain * 0.085);
    let gl = step(0.9975, hash12(vec2<f32>(floor(frag.y / 3.0), floor(t * 0.5))));
    col += vec3<f32>(0.6, 0.2, 0.4) * gl * grain * 0.08;

    let n = vec2<f32>(q.x / max(u.aspect, 0.2), q.y);   // width-normalized -> aspect-stable
    col *= clamp(1.0 - 0.30 * dot(n * vec2<f32>(0.62, 0.52), n * vec2<f32>(0.62, 0.52)), 0.66, 1.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}"#,
    params: &[
        super::EffectParam { name: "Grid density", min: 0.4, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Data flow", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Sun size", min: 0.16, max: 0.75, def: 0.42 },
        super::EffectParam { name: "Sun offset", min: -2.0, max: 2.0, def: -1.0 },
        super::EffectParam { name: "Ridge height", min: 0.05, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glow / bloom", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Grain accent", min: 0.0, max: 1.0, def: 0.35 },
        super::EffectParam { name: "Stars (>=0.5 on)", min: 0.0, max: 1.0, def: 1.0 },
    ],
};