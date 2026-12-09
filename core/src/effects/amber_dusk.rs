//! AMBER DUSK — a low amber sun melting into stacked warm-haze strata; heat shimmer
//! wobbles the horizon while embers rise from the dune silhouettes.
//! Palette: amber-dusk preset (#14100e / #e39a2e / #c9744a).

pub const EFFECT: super::Effect = super::Effect {
    id: "amber_dusk",
    name: "Amber Dusk",
    description: "Layered desert dusk: amber sun sinking through warm haze bands.",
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
fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up
    let t = u.time;

    let haze  = clamp(u.p0.x, 0.2, 3.0);   // band softness/density
    let sun_y0= clamp(u.p0.y, -0.6, 1.2);  // base sun altitude (sinks over time)
    let shim  = clamp(u.p0.z, 0.0, 2.0);   // heat shimmer strength
    let emb   = clamp(u.p0.w, 0.0, 1.0);   // ember specks

    let night = vec3<f32>(0.055, 0.040, 0.030); // #14100e
    let dune  = vec3<f32>(0.130, 0.098, 0.075);
    let amber = vec3<f32>(0.890, 0.604, 0.180); // #e39a2e
    let rust  = vec3<f32>(0.788, 0.455, 0.290); // #c9744a

    // sun sinks slowly on a long loop
    let sy = sun_y0 - 0.10 * (0.5 + 0.5 * sin(t * 0.05));
    let sd = length((p - vec2<f32>(0.18, sy)) * vec2<f32>(0.9, 1.15));

    var col = mix(night, dune, smoothstep(-0.9, 0.5, p.y + sy * 0.4));

    // sun disc with shimmer-wobbled edge + corona
    let wob = shim * 0.012 * sin(p.x * 26.0 + t * 3.0) * smoothstep(0.6, -0.2, p.y);
    let disc = smoothstep(0.30 + wob, 0.27 + wob, sd);
    col += mix(rust, amber, disc) * disc * 1.25;
    col += amber * exp(-sd * 3.2) * (0.30 + 0.08 * sin(t * 1.7));

    // warm haze strata drifting near the horizon
    let band_ph = p.y * (7.0 * haze) + t * 0.10 + sin(p.x * 2.0 + t * 0.2) * 0.35 * shim;
    let bands = smoothstep(0.2, 0.9, sin(band_ph * 3.14159));
    let horizon_w = smoothstep(0.75, -0.15, abs(p.y - sy + 0.12));
    col += mix(rust, amber, bands) * bands * horizon_w * 0.16;

    // two dune silhouette ridges at the bottom
    let r1 = -0.55 + 0.10 * sin(p.x * 1.3 + 2.0) + 0.04 * sin(p.x * 3.7);
    let r2 = -0.72 + 0.08 * sin(p.x * 1.9 - 1.0);
    col = mix(col, night * 0.8, smoothstep(0.015, -0.01, p.y - r1));
    col = mix(col, night * 0.55, smoothstep(0.015, -0.01, p.y - r2));

    // embers rising from the dune line
    if (emb > 0.02) {
        let cp = p + vec2<f32>(sin(t * 0.4 + p.y * 3.0) * 0.03, -t * 0.06);
        let cell = floor(cp * 14.0);
        let h = hash12(cell);
        if (h < 0.05 * emb) {
            let sp = fract(vec2<f32>(hash11(h * 71.0), hash11(h * 33.0)));
            let d = length(fract(cp * 14.0) - sp);
            col += amber * exp(-d * 30.0) * smoothstep(-0.8, 0.2, p.y)
                 * (0.6 + 0.4 * sin(t * 3.0 + h * 50.0));
        }
    }

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.75, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Haze bands", min: 0.2, max: 3.0, def: 1.2 },
        super::EffectParam { name: "Sun altitude", min: -0.6, max: 1.2, def: 0.15 },
        super::EffectParam { name: "Heat shimmer", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Embers", min: 0.0, max: 1.0, def: 0.4 },
    ],
};
