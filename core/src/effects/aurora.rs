//! AURORA — neon northern-lights curtains flowing over a dark ridge silhouette.
//! Layered vertical ray curtains warped by an fbm flow field, green->teal->violet
//! height ramp, starfield sky. Fully procedural; normalized coordinates only.

pub const EFFECT: super::Effect = super::Effect {
    id: "aurora",
    name: "Neon Aurora",
    description: "Flowing aurora curtains with ray striations over a night ridge.",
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

// ---------- hashes / noise ----------

// Dave-Hoskins-style integer-ish hash — no sin(), so it stays stable at any
// coordinate magnitude (the classic fract(sin(dot(...))) trick loses precision
// on NVIDIA once dot products reach thousands of radians).
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, f2.x), mix(c, d, f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        sum += amp * vnoise(q);
        q = q * 2.03 + vec2<f32>(19.7, 7.3);
        amp *= 0.5;
    }
    return sum;
}

// Ridged fbm for the ridge silhouette (sharp peaks).
fn ridge(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.55;
    var q = p;
    for (var i = 0; i < 4; i++) {
        let n = 1.0 - abs(2.0 * vnoise(q) - 1.0);
        sum += amp * n * n;
        q = q * 2.1 + vec2<f32>(3.1, 11.7);
        amp *= 0.5;
    }
    return sum;
}

// ---------- aurora palette ----------

const A_GREEN: vec3<f32> = vec3<f32>(0.10, 1.00, 0.45);
const A_TEAL: vec3<f32> = vec3<f32>(0.15, 0.65, 0.90);
const A_VIOLET: vec3<f32> = vec3<f32>(0.65, 0.20, 0.85);

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalized space: y in [-1,1] (up), x aspect-corrected. Ratio-agnostic.
    let p = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    var q = vec2<f32>(p.x, -p.y);   // +y up for scene math
    let t = u.time * max(u.p0.x, 0.0);   // flow speed (p0.x)
    let intensity = clamp(u.p0.y, 0.2, 2.5); // brightness knob (slot 1)
    let t_raw = u.time;

    // ---- Night sky: deep blue-violet gradient, subtly lifted near horizon ----
    let sky_t = smoothstep(-1.0, 1.0, q.y);
    var col = mix(vec3<f32>(0.020, 0.028, 0.055), vec3<f32>(0.004, 0.006, 0.018), sky_t);

    // ---- Stars (upper sky only) ----
    let star_cell = floor(q * 110.0);
    let star_h = hash12(star_cell);
    let star_on = step(0.988, star_h);
    let twinkle = 0.55 + 0.45 * sin(t_raw * (1.5 + star_h * 5.0) + star_h * 40.0);
    let star_d = length(fract(q * 110.0) - 0.5);
    col += vec3<f32>(0.85, 0.9, 1.0) * star_on * twinkle
         * smoothstep(0.14, 0.0, star_d) * smoothstep(-0.25, 0.25, q.y);

    // ---- Aurora curtains: 3 flow-warped ribbon layers ----
    // Shared domain warp keeps every structure off-axis (organic, no columns).
    let w1 = fbm(q * 1.25 + vec2<f32>(t * 0.06, -t * 0.04));
    let w2 = fbm(q * 1.05 + vec2<f32>(-t * 0.05, t * 0.07) + 9.7);
    let wp = q + 0.5 * vec2<f32>(w1 - 0.5, w2 - 0.5);

    for (var i = 0; i < 3; i++) {
        let fi = f32(i);

        // Wavy centerline (lower edge) of the ribbon at this x.
        let wx = wp.x * (1.05 + 0.40 * fi) + t * (0.10 + 0.05 * fi) + fi * 23.7;
        let cy = -0.38 + 0.34 * fi + 0.68 * (fbm(vec2<f32>(wx, fi * 6.1)) - 0.5);

        let h = q.y - cy; // >0 inside the ribbon (rays rise from its edge)
        if (h < -0.6 || h > 2.6) { continue; }   // far-field cull; fades are negligible at bounds

        // Ray striations in the warped domain => curved rays, never axis-aligned.
        let rays = fbm(vec2<f32>(wp.x * 9.0 + fi * 7.0 + t * (0.22 + 0.08 * fi), wp.y * 1.1));

        // Bright rim hugging the edge (both sides) + body fading upward.
        let edge = exp(-abs(h) * 13.0);
        let up = exp(-max(h, 0.0) * mix(2.0, 3.0, fi / 2.0));

        // Green rim -> teal body -> violet tips.
        let hn = clamp(h * 1.9 + 0.05, 0.0, 1.0);
        var c = mix(A_GREEN, A_TEAL, smoothstep(0.10, 0.60, hn));
        c = mix(c, A_VIOLET, smoothstep(0.55, 0.95, hn));

        // Slow per-layer shimmer; layers additively stack where they overlap.
        let shim = 0.74 + 0.26 * sin(t * (0.55 + 0.21 * fi) + fi * 2.4);
        col += c * (edge * 1.2 + up * (0.40 + 0.60 * rays)) * shim * intensity
             * mix(0.85, 0.50, fi / 2.0);
    }

    // ---- Ridge silhouette across the bottom, faint aurora rim light ----
    let ridge_h = -0.62 + ridge(vec2<f32>(q.x * 1.7 + 4.2, 9.1)) * 0.34;
    if (q.y < ridge_h) {
        let depth = ridge_h - q.y;
        col = vec3<f32>(0.008, 0.010, 0.020);              // near-black silhouette
        col += A_GREEN * exp(-depth * 14.0) * 0.10;        // subtle green rim on peaks
    }

    // ---- Ground haze just above the ridge line ----
    col += vec3<f32>(0.05, 0.20, 0.12) * exp(-abs(q.y - ridge_h) * 18.0) * 0.35;

    // Vignette + dither against banding in the dark gradients.
    let vig = clamp(1.0 - 0.32 * dot(p * 0.5, p * 0.5), 0.0, 1.0);
    col *= vig;
    col += (hash12(frag.xy + fract(t_raw)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Flow speed", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Intensity",   min: 0.2, max: 2.5, def: 1.0 },
    ],
};