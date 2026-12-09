//! COBALT STEEL — industrial brushed-metal plating; a broad specular light rakes
//! across the panels while rivets catch it and pale patina drifts in recesses.
//! Palette: cobalt-steel preset (#101418 / #618db5 / #82bdc6).

pub const EFFECT: super::Effect = super::Effect {
    id: "cobalt_steel",
    name: "Cobalt Steel",
    description: "Brushed steel plates with a slow specular sweep and teal rivets.",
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
    let t = u.time;

    let brush  = clamp(u.p0.x, 0.0, 3.0);
    let sheenS = clamp(u.p0.y, 0.0, 2.5);
    let rivet_ = clamp(u.p0.z, 0.0, 1.5);
    let patina = clamp(u.p0.w, 0.0, 1.0);

    let steel_dk = vec3<f32>(0.063, 0.078, 0.094); // #101418
    let steel_lt = vec3<f32>(0.125, 0.149, 0.180);
    let blue     = vec3<f32>(0.380, 0.553, 0.710); // #618db5
    let tealc    = vec3<f32>(0.510, 0.741, 0.776); // #82bdc6

    // brushed-metal grain: stretched hash streaks
    var col = mix(steel_dk, steel_lt, 0.5 + 0.5 * sin(p.y * 1.2));
    let grain = hash12(vec2<f32>(floor(p.x * 40.0), floor(p.y * 90.0))) - 0.5;
    col += vec3<f32>(grain) * 0.05;

    // broad specular sweep raking diagonally
    let sw = sin((p.x * 0.7 + p.y) * 2.2 - t * brush * 0.8);
    col += mix(blue, vec3<f32>(0.85, 0.92, 1.0), 0.6) * pow(max(sw, 0.0), 14.0) * sheenS * 0.35;

    // panel plates with slightly different tone + dark edge lines
    let pan = floor(p * vec2<f32>(2.0, 3.0));
    col *= 0.92 + 0.16 * hash12(pan);
    let pf = fract(p * vec2<f32>(2.0, 3.0));
    let edge = smoothstep(0.015, 0.0, min(min(pf.x, 1.0 - pf.x), min(pf.y, 1.0 - pf.y)));
    col *= 1.0 - edge * 0.4;

    // rivets catching the sweep light
    if (rivet_ > 0.05) {
        let rg = p * vec2<f32>(8.0, 12.0);
        let rc = floor(rg);
        let rh = hash12(rc + 3.3);
        if (rh > 0.72) {
            let rd = length(fract(rg) - 0.5);
            let riv = smoothstep(0.16, 0.10, rd);
            let catch_ = 0.5 + 0.5 * sin(t * brush * 0.8 + rh * 20.0);
            col += tealc * riv * rivet_ * (0.10 + 0.25 * catch_);
        }
    }

    // slow teal patina clouds in the recesses
    let pn = sin(p.x * 1.3 + t * 0.07) * cos(p.y * 1.7 - t * 0.05);
    col += tealc * patina * pow(max(pn, 0.0), 3.0) * 0.05;

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Sweep speed", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Specular sheen", min: 0.0, max: 2.5, def: 1.2 },
        super::EffectParam { name: "Rivets", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Patina drift", min: 0.0, max: 1.0, def: 0.4 },
    ],
};
