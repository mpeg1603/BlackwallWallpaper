//! PINK VIOLET — two counter-dancing neon ribbons (magenta + cyan) weave across
//! the frame with trailing echoes; their crossings surge bright white-violet.
//! Palette: pink-violet (#07050a / #f24987 / #52c8e0).

pub const EFFECT: super::Effect = super::Effect {
    id: "pink_violet",
    name: "Pink Violet",
    description: "Duotone synth ribbons: magenta and cyan dancing through each other.",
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

    let ribbonS = clamp(u.p0.x, 0.1, 3.0); // ribbon dance speed
    let widthA  = clamp(u.p0.y, 0.2, 2.5); // ribbon thickness
    let interA  = clamp(u.p0.z, 0.0, 1.5); // interference shimmer at crossings
    let grain_  = clamp(u.p0.w, 0.0, 1.0); // fine duotone grain

    let ink   = vec3<f32>(0.027, 0.020, 0.039); // #07050a
    let magP  = vec3<f32>(0.949, 0.286, 0.529); // #f24987 cursor
    let cyanC = vec3<f32>(0.322, 0.784, 0.878); // #52c8e0 url

    var col = ink;

    // magenta ribbon: a wide sine band dancing vertically
    let ph1 = t * ribbonS;
    let y1 = sin(p.x * 1.4 + ph1) * 0.35 + sin(p.x * 2.9 - ph1 * 0.7) * 0.12;
    let d1 = abs(p.y - y1);
    let w1 = 0.05 / max(widthA, 0.2);
    // soft-edged band with bright core line
    col += magP * (smoothstep(w1 * 3.0, w1, d1) * 0.35 + exp(-d1 * 46.0) * 0.8);

    // cyan ribbon counter-dancing; where they cross the mix goes bright violet-white
    let y2 = -sin(p.x * 1.7 - ph1 * 0.9) * 0.35 + sin(p.x * 2.3 + ph1 * 0.6) * 0.10;
    let d2 = abs(p.y - y2);
    col += cyanC * (smoothstep(w1 * 3.0, w1, d2) * 0.35 + exp(-d2 * 46.0) * 0.8);

    // crossing interference: brightness surge where both ribbons overlap
    let cross = smoothstep(w1 * 4.0, 0.0, d1) * smoothstep(w1 * 4.0, 0.0, d2);
    col += mix(magP, cyanC, 0.5) * vec3<f32>(1.4, 1.2, 1.6) * cross * interA;

    // trailing echo ribbons: same curves sampled at earlier phases, dimmer
    for (var i = 1; i <= 2; i++) {
        let fi = f32(i);
        let tp = t - fi * 0.5;
        let ey1 = sin(p.x * 1.4 + tp * ribbonS) * 0.35 + sin(p.x * 2.9 - tp * ribbonS * 0.7) * 0.12;
        col += magP * exp(-abs(p.y - ey1) * 30.0) * (0.16 / fi);
        let ey2 = -sin(p.x * 1.7 - tp * ribbonS * 0.9) * 0.35 + sin(p.x * 2.3 + tp * ribbonS * 0.6) * 0.10;
        col += cyanC * exp(-abs(p.y - ey2) * 30.0) * (0.16 / fi);
    }

    // fine duotone grain keeps the gradients from banding on cheap panels
    col += vec3<f32>(hash12(frag.xy * 0.7 + fract(t))) * 0.015 * (grain_ + 0.3);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ribbon speed", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Ribbon width", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Cross shimmer", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Grain", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
