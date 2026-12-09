//! PLUM GOLD — molten champagne-gold filaments crawling through royal plum darkness,
//! with slow orchid sheen and drifting gold-dust motes. Rich, regal, calm.
//! Palette: plum-gold preset (#140a18 / #d8b26a / #a476c4).

pub const EFFECT: super::Effect = super::Effect {
    id: "plum_gold",
    name: "Plum Gold",
    description: "Liquid gold veins winding through deep royal plum velvet.",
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
    p.y = -p.y; // canopy/sky-up convention
    let t = u.time;

    let flow = clamp(u.p0.x, 0.1, 3.0);   // vein drift speed
    let dens = clamp(u.p0.y, 2.0, 24.0);  // filament density
    let glow = clamp(u.p0.z, 0.2, 2.5);   // gold luminance
    let dustn= clamp(u.p0.w, 0.0, 1.0);   // floating motes

    let plum_bg   = vec3<f32>(0.055, 0.028, 0.075);
    let plum_deep = vec3<f32>(0.145, 0.070, 0.160);
    let gold      = vec3<f32>(0.878, 0.698, 0.360); // #d8b26a
    let orchid    = vec3<f32>(0.643, 0.463, 0.769); // #a476c4

    // velvet base: slow radial breathing between plum tones
    var col = mix(plum_bg, plum_deep, 0.5 + 0.5 * sin(length(p) * 1.4 - t * 0.12));

    // veins: domain-warped sine ridges; gold where the ridge is sharp
    let q = p * dens * 0.35 + vec2<f32>(t * flow * 0.10, -t * flow * 0.06);
    let w1 = sin(q.x * 1.7 + sin(q.y * 2.3 + t * 0.3)) + cos(q.y * 1.3 - q.x * 0.7);
    col += gold * exp(-abs(w1) * 2.6) * glow;

    // hot cores: thinner brighter second octave
    let q2 = p * dens * 0.8 + vec2<f32>(-t * flow * 0.05, t * flow * 0.08) + 17.0;
    let ridge2 = abs(sin(q2.x * 2.1 + sin(q2.y * 1.9)));
    col += mix(gold, vec3<f32>(1.0, 0.93, 0.75), 0.6) * exp(-ridge2 * 9.0) * glow * 0.8;

    // orchid sheen sweep
    let sheen = 0.5 + 0.5 * sin(p.x * 0.8 + p.y * 0.5 + t * 0.1);
    col += orchid * sheen * 0.06;

    // gold-dust motes drifting upward through the veins
    if (dustn > 0.02) {
        let dp = (p + vec2<f32>(0.0, t * 0.03 * flow)) * 9.0;
        let cell = floor(dp);
        let h = hash12(cell);
        if (h < 0.10 * dustn) {
            let sp = fract(vec2<f32>(hash11(h * 91.0), hash11(h * 57.0)));
            let d = length(fract(dp) - sp);
            col += gold * exp(-d * 34.0) * (0.5 + 0.5 * sin(t * 2.0 + h * 40.0));
        }
    }

    col *= smoothstep(2.6, 0.7, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Vein flow", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Filament density", min: 2.0, max: 24.0, def: 9.0 },
        super::EffectParam { name: "Gold glow", min: 0.2, max: 2.5, def: 1.1 },
        super::EffectParam { name: "Gold dust", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
