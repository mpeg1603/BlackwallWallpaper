//! SAKURA BLUSH — pale blossom petals spiral down through muted plum air; big soft
//! bokeh glows breathe behind, everything gentle and low-contrast.
//! Palette: sakura-blush preset (#141013 / #e0aabc / #a17d94).

pub const EFFECT: super::Effect = super::Effect {
    id: "sakura_blush",
    name: "Sakura Blush",
    description: "Petals drifting through a soft blush dusk with bokeh shimmer.",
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

    let fall  = clamp(u.p0.x, 0.1, 3.0);   // petal fall speed
    let count = clamp(u.p0.y, 2.0, 14.0);  // petal cell density
    let blr   = clamp(u.p0.z, 0.0, 1.5);   // bokeh softness/brightness
    let sway  = clamp(u.p0.w, 0.0, 2.0);   // lateral wind

    let bg_top = vec3<f32>(0.075, 0.060, 0.072); // #141013
    let bg_bot = vec3<f32>(0.130, 0.098, 0.115);
    let blush  = vec3<f32>(0.878, 0.667, 0.737); // #e0aabc
    let mauve  = vec3<f32>(0.631, 0.490, 0.580); // #a17d94

    var col = mix(bg_bot, bg_top, smoothstep(-1.0, 1.0, p.y));

    // two parallax layers of very soft bokeh discs
    for (var i = 0; i < 2; i++) {
        let fi = f32(i);
        let sc = 2.5 + fi * 1.7;
        let drift = vec2<f32>(t * (0.02 + fi * 0.015), t * (0.012 + fi * 0.01));
        let cell = floor((p + drift) * sc);
        for (var j = 0; j < 3; j++) {
            let h = hash12(cell + f32(j) * 31.0);
            if (h < 0.16) {
                let sp = fract(vec2<f32>(hash11(h * 97.0 + fi), hash11(h * 61.0 - fi)));
                let d = length(fract((p + drift) * sc) - sp);
                let r = 0.16 + 0.20 * hash11(h * 13.0);
                let soft = smoothstep(r, r * (0.25 - 0.15 * blr), d);
                let tint = mix(mauve, blush, hash11(h * 7.0));
                col += tint * soft * (0.030 + 0.045 * blr)
                     * (0.7 + 0.3 * sin(t * 0.6 + h * 20.0));
            }
        }
    }

    // petals: rotated squashed ellipses, one per cell, spiraling down with sway
    let pp = p * count + vec2<f32>(sin(t * 0.5) * sway, -t * fall);
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let cell = floor(pp) + vec2<f32>(f32(ox), f32(oy));
            let h = hash12(cell * 1.7);
            if (h < 0.30) {
                let sp = fract(vec2<f32>(hash11(h * 53.0), hash11(h * 29.0)));
                var d = pp - cell - sp + 0.5;
                let ang = h * 6.28 + t * (0.5 + h);
                let ca = cos(ang);
                let sa = sin(ang);
                d = vec2<f32>(d.x * ca - d.y * sa, d.x * sa + d.y * ca) / vec2<f32>(0.16, 0.30);
                let petal = smoothstep(1.0, 0.55, length(d));
                let shade = mix(blush, vec3<f32>(0.95, 0.87, 0.90), hash11(h * 5.0));
                col += shade * petal * (0.35 + 0.25 * h);
            }
        }
    }

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0))) * 0.4 + 0.6;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Petal fall", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Petal density", min: 2.0, max: 14.0, def: 7.0 },
        super::EffectParam { name: "Bokeh glow", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Wind sway", min: 0.0, max: 2.0, def: 0.9 },
    ],
};
