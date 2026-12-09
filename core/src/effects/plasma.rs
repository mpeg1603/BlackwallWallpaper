//! PLASMA v2 — same flowing domain-warped field, but colorized through named
//! tri-color palettes the user can blend live: the Palette knob crossfades
//! between six hand-picked stops (each 3 colors), and a Tint/Hue slider rotates
//! chroma for fine-tuning without leaving the palette family.

pub const EFFECT: super::Effect = super::Effect {
    id: "plasma",
    name: "Plasma Blobs",
    description:
        "Domain-warped plasma through six named tri-color palettes (Palette knob blends between them).",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=scale y=speed z=warp w=palette (0..5 continuous)
    p1: vec4<f32>, // x=tint/hue rotation (-1..1), y=intensity
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// Six named palettes as three anchor colors each (shadow / midtone / highlight).
const PAL_COUNT: f32 = 6.0;

fn pal_color(idx: f32, slot: i32) -> vec3<f32> {
    let i = i32(idx);
    // 0 Inferno, 1 Deep Sea, 2 Neon City, 3 Forest Night, 4 Ultraviolet, 5 Ember
    if (i == 0) {
        if (slot == 0) { return vec3<f32>(0.05, 0.00, 0.02); }
        if (slot == 1) { return vec3<f32>(0.75, 0.08, 0.05); }
        return vec3<f32>(1.00, 0.75, 0.15);
    }
    if (i == 1) {
        if (slot == 0) { return vec3<f32>(0.00, 0.03, 0.08); }
        if (slot == 1) { return vec3<f32>(0.02, 0.35, 0.45); }
        return vec3<f32>(0.55, 0.95, 0.85);
    }
    if (i == 2) {
        if (slot == 0) { return vec3<f32>(0.06, 0.00, 0.10); }
        if (slot == 1) { return vec3<f32>(0.85, 0.10, 0.55); }
        return vec3<f32>(0.20, 0.85, 1.00);
    }
    if (i == 3) {
        if (slot == 0) { return vec3<f32>(0.01, 0.04, 0.01); }
        if (slot == 1) { return vec3<f32>(0.15, 0.45, 0.10); }
        return vec3<f32>(0.80, 0.95, 0.35);
    }
    if (i == 4) {
        if (slot == 0) { return vec3<f32>(0.05, 0.00, 0.09); }
        if (slot == 1) { return vec3<f32>(0.45, 0.05, 0.80); }
        return vec3<f32>(0.95, 0.40, 1.00);
    }
    if (slot == 0) { return vec3<f32>(0.06, 0.01, 0.00); }
    if (slot == 1) { return vec3<f32>(0.80, 0.25, 0.02); }
    return vec3<f32>(1.00, 0.85, 0.45);
}

// Palette lookup with smooth blending across the knob range.
fn palette_blend(pal: f32, t01: f32) -> vec3<f32> {
    let lo = floor(pal);
    let hi = min(lo + 1.0, PAL_COUNT - 1.0);
    let f = pal - lo;
    // each anchor mapped through a smooth ramp of the field value
    let a = mix(pal_color(lo, 0), pal_color(hi, 0), f);
    let b = mix(pal_color(lo, 1), pal_color(hi, 1), f);
    let c = mix(pal_color(lo, 2), pal_color(hi, 2), f);
    return select(mix(b, c, (t01 - 0.5) * 2.0), mix(a, b, t01 * 2.0), t01 < 0.5);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time * max(u.p0.y, 0.0);
    let scale = clamp(u.p0.x, 0.5, 6.0);
    let warp = clamp(u.p0.z, 0.0, 2.0);
    let pal = clamp(u.p0.w, 0.0, PAL_COUNT - 1.0);
    let tint = clamp(u.p1.x, -1.0, 1.0);
    let bright = max(u.p1.y, 0.05);

    p *= scale;

    // ---- domain warp ----
    let w1 = vec2<f32>(
        sin(p.y * 1.3 + t * 0.7) + 0.5 * sin(p.y * 3.1 - t * 0.4),
        cos(p.x * 1.1 - t * 0.6) + 0.5 * cos(p.x * 2.7 + t * 0.5),
    );
    p += w1 * warp;

    // ---- plasma sum ----
    var v = sin(p.x + t);
    v += sin((p.y * 1.5 + t) * 0.7);
    let cx = p.x + 0.5 * sin(t * 0.3);
    let cy = p.y + 0.5 * cos(t * 0.23);
    v += sin(sqrt(cx * cx + cy * cy) * 1.4 - t * 1.1);
    v += sin((p.x * sin(t * 0.4 / 2.0) + p.y * cos(t * 0.3)) * 1.1);
    v *= 0.5;

    // second warp pass for marble folding
    let w2 = vec2<f32>(sin(v * 3.1 + t * 0.5), cos(v * 2.7 - t * 0.4)) * 0.6;
    v += 0.35 * sin((p.x + w2.x) * 2.2 - (p.y + w2.y) * 1.8 + t);

    // ---- colorize through the blended palette ----
    let t01 = clamp(v * 0.42 + 0.5, 0.0, 1.0);
    var out_col = palette_blend(pal, t01) * bright;

    // tint: negative cools toward cyan-gray, positive warms toward amber
    let lum = dot(out_col, vec3<f32>(0.299, 0.587, 0.114));
    if (tint < 0.0) {
        out_col = mix(out_col, vec3<f32>(lum) * vec3<f32>(0.75, 0.95, 1.15), -tint);
    } else {
        out_col = mix(out_col, vec3<f32>(lum) * vec3<f32>(1.15, 0.95, 0.70), tint);
    }

    // hot-spot glow near field extremes keeps it lively without breaking palette
    let hot = pow(abs(v), 3.0);
    out_col += mix(vec3<f32>(1.0), normalize(out_col + vec3<f32>(1e-4)), 0.5) * hot * 0.12;

    // vignette + dither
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
        super::EffectParam { name: "Palette", min: 0.0, max: 5.0, def: 0.0 },
        super::EffectParam { name: "Tint (cool-warm)", min: -1.0, max: 1.0, def: 0.0 },
        super::EffectParam { name: "Intensity", min: 0.2, max: 2.5, def: 1.0 },
    ],
};
