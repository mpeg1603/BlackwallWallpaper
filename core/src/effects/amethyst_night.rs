//! AMETHYST NIGHT — near-black amethyst air laced with a faint glowing vein web;
//! electric magenta arcs strike at intervals, jagged and fast-decaying, blooming
//! where they land. Palette: amethyst-night (#06040a / #f556c8 / #df80ff).

pub const EFFECT: super::Effect = super::Effect {
    id: "amethyst_night",
    name: "Amethyst Night",
    description: "Electric magenta storm arcs cracking through a violet vein-web.",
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

    let arcs   = clamp(u.p0.x, 0.1, 3.0); // storm arc rate
    let webA   = clamp(u.p0.y, 0.0, 2.0); // vein-web visibility
    let glowA  = clamp(u.p0.z, 0.2, 2.5); // overall magenta luminance
    let drift_ = clamp(u.p0.w, 0.0, 1.5); // slow field drift

    let ink   = vec3<f32>(0.024, 0.016, 0.039); // #06040a
    let mag   = vec3<f32>(0.961, 0.337, 0.784); // #f556c8 cursor
    let lila  = vec3<f32>(0.875, 0.502, 1.000); // #df80ff url

    var col = ink * (0.9 + 0.1 * sin(p.y * 2.0));

    // electric vein web: domain-warped ridges glowing faintly all the time
    let q = p * 2.6 + vec2<f32>(t * drift_ * 0.05, -t * drift_ * 0.04);
    let wv = sin(q.x * 2.1 + sin(q.y * 1.7 + t * 0.2)) + cos(q.y * 2.6 - q.x * 0.8);
    col += lila * exp(-abs(wv) * (4.5 - webA)) * webA * 0.35 * glowA;

    // storm arcs: branching-ish jagged lightning strikes at intervals — drawn as
    // fast-decaying polylines sampled along segments with discUnion-style falloff
    let slot = floor(t * arcs);
    for (var s = 0; s < 3; s++) {
        let fs_ = f32(s);
        let sh = hash12(vec2<f32>(slot - fs_, 7.7));
        if (sh > 0.55) { // this slot fires an arc on one of three lanes
            let age = fract(t * arcs);
            let fade = exp(-age * 6.0);
            // zigzag path from top edge toward a hashed target point
            let tgt = vec2<f32>((hash11(sh * 31.0) - 0.5) * 2.4, (hash11(sh * 17.0) - 0.5) * 1.6);
            for (var k = 0; k < 8; k++) {
                let fk = f32(k);
                let tt0 = fk / 8.0;
                let tt1 = (fk + 1.0) / 8.0;
                // jitter per segment endpoint keeps the bolt jagged, stable within a slot
                let j0 = vec2<f32>(hash12(vec2<f32>(slot - fs_, fk)), hash12(vec2<f32>(fk, slot))) - 0.5;
                let j1 = vec2<f32>(hash12(vec2<f32>(slot - fs_, fk + 1.0)), hash12(vec2<f32>(fk + 1.0, slot))) - 0.5;
                let a = mix(vec2<f32>(tgt.x * 0.2, 1.1), tgt, tt0) + j0 * 0.28;
                let b = mix(vec2<f32>(tgt.x * 0.2, 1.1), tgt, tt1) + j1 * 0.28;
                // closest point on segment a->b (disc sampling avoided: analytic seg dist)
                let ab = b - a;
                let h = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-5), 0.0, 1.0);
                let dseg = length(p - (a + ab * h));
                col += mix(mag, vec3<f32>(1.0, 0.9, 1.0), 0.3) * exp(-dseg * 40.0) * fade * glowA;
            }
            // strike bloom at the target when fresh
            col += mag * exp(-length(p - tgt) * 5.0) * fade * fade * glowA;
        }
    }

    // amethyst depth: faint violet nebula clouds at the frame edges
    let nb = sin(p.x * 1.2 + t * 0.06) * cos(p.y * 1.5 - t * 0.05);
    col += lila * pow(max(nb, 0.0), 3.0) * smoothstep(0.8, 2.2, length(p)) * glowA * 0.2;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Arc rate", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Vein web", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Storm glow", min: 0.2, max: 2.5, def: 1.1 },
        super::EffectParam { name: "Field drift", min: 0.0, max: 1.5, def: 0.6 },
    ],
};
