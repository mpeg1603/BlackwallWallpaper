//! PLASMA — classic demo-scene plasma with a modern touch: domain-warped sine
//! field through an IQ cosine palette. Cheap, smooth, endlessly flowing.

pub const EFFECT: super::Effect = super::Effect {
    id: "plasma",
    name: "Plasma Blobs",
    description: "Domain-warped plasma field through a drifting cosine palette.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=scale y=speed z=warp w=palette shift
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// IQ cosine palette: t -> color with phase/amp offsets.
fn palette(t: f32, shift: f32) -> vec3<f32> {
    return 0.5 + 0.5 * cos(6.28318 * (t + vec3<f32>(0.00, 0.33, 0.67)) + shift);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time * max(u.p0.y, 0.0);
    let scale = clamp(u.p0.x, 0.5, 6.0);
    let warp = clamp(u.p0.z, 0.0, 2.0);

    p *= scale;

    // ---- domain warp: two offset sine fields push the sample point around ----
    let w1 = vec2<f32>(
        sin(p.y * 1.3 + t * 0.7) + 0.5 * sin(p.y * 3.1 - t * 0.4),
        cos(p.x * 1.1 - t * 0.6) + 0.5 * cos(p.x * 2.7 + t * 0.5),
    );
    p += w1 * warp;

    // ---- the plasma sum: layered moving sines (the classic stack, tuned) ----
    var v = sin(p.x + t);
    v += sin((p.y * 1.5 + t) * 0.7);                       // was sqrt trick, smoother here
    let cx = p.x + 0.5 * sin(t * 0.3);
    let cy = p.y + 0.5 * cos(t * 0.23);
    v += sin(sqrt(cx * cx + cy * cy) * 1.4 - t * 1.1);     // radial ripple from center
    v += sin((p.x * sin(t * 0.4 / 2.0) + p.y * cos(t * 0.3)) * 1.1);
    v *= 0.5;                                              // roughly [-1,1]

    // ---- second warp pass for marble-like folding ----
    let w2 = vec2<f32>(sin(v * 3.1 + t * 0.5), cos(v * 2.7 - t * 0.4)) * 0.6;
    v += 0.35 * sin((p.x + w2.x) * 2.2 - (p.y + w2.y) * 1.8 + t);

    // map to palette with drifting hue; boost contrast in the mid band
    let col = palette(v * 0.35 + u.time * 0.02, clamp(u.p0.w, 0.0, 6.28));
    var out_col = col * (0.55 + 0.45 * smoothstep(-1.0, 1.0, v));

    // gentle glow where the field is near its extremes (hot spots)
    let hot = pow(abs(v), 3.0);
    out_col += vec3<f32>(1.0, 0.9, 0.8) * hot * 0.15;

    // vignette + dither keep it wallpaper-calm at the edges
    let pp = (2.0 * frag.xy - res) / res.y;
    out_col *= clamp(1.0 - 0.3 * dot(pp * 0.4, pp * 0.4), 0.0, 1.0);
    out_col += (hash12(frag.xy + fract(u.time)) - 0.5) / 200.0;

    return vec4<f32>(clamp(out_col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Scale", min: 0.5, max: 6.0, def: 2.0 },
        super::EffectParam { name: "Speed", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Warp", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Palette shift", min: 0.0, max: 6.28, def: 1.5 },
    ],
};