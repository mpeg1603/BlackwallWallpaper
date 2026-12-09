//! NORDIC FROST — hex-ish ice crystals nucleate and grow over a deep glacial blue;
//! frost pinpoints sparkle while pale aurora bands drift overhead.
//! Palette: nordic-frost preset (#0d1218 / #99c8e5 / #a4b9d2).

pub const EFFECT: super::Effect = super::Effect {
    id: "nordic_frost",
    name: "Nordic Frost",
    description: "Ice-crystal facets growing across a frost-blue field with slow shimmer.",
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

    let grow  = clamp(u.p0.x, 0.1, 3.0);   // crystal cycle speed
    let dens  = clamp(u.p0.y, 2.0, 16.0);  // facet density
    let spark = clamp(u.p0.z, 0.0, 2.0);   // sparkle intensity
    let aur   = clamp(u.p0.w, 0.0, 1.5);   // pale band brightness

    let deep = vec3<f32>(0.045, 0.065, 0.090); // #0d1218
    let ice  = vec3<f32>(0.600, 0.784, 0.898); // #99c8e5
    let pale = vec3<f32>(0.643, 0.725, 0.824); // #a4b9d2

    var col = deep * (0.9 + 0.1 * sin(p.y * 2.0));

    // jittered crystal cells that grow then fade on a slow shared cycle
    let g = p * dens;
    let cell = floor(g);
    let h = hash12(cell);
    let cyc = fract(t * 0.05 * grow + h);
    let size = smoothstep(0.0, 0.35, cyc) * smoothstep(1.0, 0.65, cyc);
    var d = fract(g) - 0.5 - (vec2<f32>(hash11(h * 31.0), hash11(h * 17.0)) - 0.5) * 0.4;
    d = vec2<f32>(d.x + d.y * 0.5, d.y); // shear into diamond facets
    let dl = length(d) * (1.2 + h);
    let facet = smoothstep(0.42 * size + 0.06, 0.40 * size, dl) * step(0.35, h);

    let sheen = 0.5 + 0.5 * sin((p.x + p.y) * dens * 1.7 + t * 0.4);
    col += ice * facet * (0.10 + 0.10 * sheen);

    // rare frost sparkles inside the field
    let sp_cell = floor(p * dens * 3.0);
    let sh = hash12(sp_cell + 7.0);
    if (sh > 1.0 - 0.02 * spark) {
        let sd2 = length(fract(p * dens * 3.0) - 0.5);
        col += vec3<f32>(0.9, 0.96, 1.0) * exp(-sd2 * 22.0) * spark
             * (0.4 + 0.6 * sin(t * 6.0 + sh * 90.0));
    }

    // pale aurora-ish bands drifting overhead
    let band = sin(p.y * 3.0 + p.x * 1.2 + t * 0.25) * sin(p.y * 5.0 - t * 0.17);
    col += pale * smoothstep(0.55, 0.95, band) * aur * smoothstep(0.1, 0.8, p.y) * 0.10;

    // fine frost grain
    col += vec3<f32>(0.02, 0.026, 0.034) * hash12(floor(frag.xy * 0.7) + floor(t));

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0))) * 0.35 + 0.65;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Crystal cycle", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Facet density", min: 2.0, max: 16.0, def: 7.0 },
        super::EffectParam { name: "Sparkle", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Pale bands", min: 0.0, max: 1.5, def: 0.6 },
    ],
};
