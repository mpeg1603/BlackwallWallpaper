//! HYPERSPACE — radial star-warp jump. Log-polar star cells streamed toward the
//! viewer with radial streak stretch, Doppler blue-shift near screen edges and a
//! faint core glow. Purely procedural.

pub const EFFECT: super::Effect = super::Effect {
    id: "hyperspace",
    name: "Hyperspace",
    description: "Radial star-warp jump with streaked stars and Doppler tint.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=star density y=warp speed z=streak w=tint
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// One star layer in log-polar warp space.
fn layer(p: vec2<f32>, t: f32, scale: f32, speed: f32, streak: f32) -> vec3<f32> {
    let r = max(length(p), 1e-3);
    let a = atan2(p.y, p.x);

    // Arc-length coordinate u (stars stay angularly stable) and depth w flowing
    // toward the viewer: log(r) keeps cell density even at all radii.
    let uu = a * r * scale;             // ~arc length -> even spacing in angle*r
    let w  = log(r + 0.02) * (2.5 * scale) - t * speed;

    // Two interleaved grids to break up alignment rows.
    var star = 0.0;
    for (var g = 0.0; g < 2.0; g += 1.0) {
        let off = vec2<f32>(g * 0.5, g * 0.37);
        let cell = floor(vec2<f32>(uu, w) * 6.0 + off);
        let h = hash12(cell + g * 19.19);
        if (h > 0.90) {
            let cuv = fract(vec2<f32>(uu, w) * 6.0 + off) - 0.5;
            // round dot in u, stretched along depth (w) -> radial streaks
            let d = vec2<f32>(cuv.x * 1.6, cuv.y / (1.0 + streak * 9.0));
            star += smoothstep(0.18, 0.0, length(d)) * (0.4 + 0.6 * hash12(cell * 1.3));
        }
    }

    // Doppler tint: blues far from center (moving fastest visually).
    let blue = vec3<f32>(0.55, 0.75, 1.0);
    let white = vec3<f32>(1.0, 0.98, 0.92);
    return mix(white, blue, clamp(r * (0.6 + u.p0.w), 0.0, 1.0)) * star;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time;

    let density = clamp(u.p0.x, 0.5, 4.0);
    let speed   = max(u.p0.y, 0.0) * 3.0 + 0.4;
    let streak  = clamp(u.p0.z, 0.0, 1.0);

    var col = vec3<f32>(0.005, 0.006, 0.012);   // deep space blue-black

    col += layer(p, t, density * 1.0, speed * 1.0, streak) * 1.0;
    col += layer(p + vec2<f32>(3.1, -1.7), t, density * 1.7, speed * 1.6, streak * 0.8) * 0.55;

    // Core: brightening tunnel mouth with slow pulse.
    let r = length(p);
    let core = exp(-r * (5.0 - 1.5 * sin(t * 0.7)));
    col += vec3<f32>(0.6, 0.7, 1.0) * core * 0.35;

    // radial speed lines very close to the edge for extra warp feel
    let a = atan2(p.y, p.x);
    let rays = pow(max(0.0, sin(a * 90.0 + hash11(floor(a * 90.0)) * 6.28)), 40.0);
    col += vec3<f32>(0.4, 0.55, 0.9) * rays * smoothstep(0.7, 1.6, r) * 0.3;

    // vignette + dither
    let vig = clamp(1.0 - 0.35 * dot(p * 0.4, p * 0.4), 0.0, 1.0);
    col *= vig;
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Star density", min: 0.5, max: 4.0, def: 1.6 },
        super::EffectParam { name: "Warp speed", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Streak length", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Doppler tint", min: 0.0, max: 2.0, def: 0.8 },
    ],
};