//! SOLAR TERRACOTTA — a baked clay surface over a glowing crack network; heat
//! pulses travel the seams while motes shimmer up from the kiln floor.
//! Palette: solar-terracotta (#16110e / #dd6b45 / #e8a55c).

pub const EFFECT: super::Effect = super::Effect {
    id: "solar_terracotta",
    name: "Solar Terracotta",
    description: "Kiln-hot clay floor with a pulsing cracked-cell glow network.",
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

    let heat   = clamp(u.p0.x, 0.1, 3.0);
    let crackA = clamp(u.p0.y, 0.0, 2.0);
    let mote_  = clamp(u.p0.z, 0.0, 1.5);
    let bake   = clamp(u.p0.w, 0.0, 1.0);

    let clay_dk = vec3<f32>(0.086, 0.067, 0.055); // #16110e
    let terra   = vec3<f32>(0.867, 0.420, 0.271); // #dd6b45 cursor
    let sand    = vec3<f32>(0.910, 0.647, 0.361); // #e8a55c url

    // kiln clay floor with slow convection mottling
    var col = mix(clay_dk, terra * 0.30, 0.5 + 0.5 * sin(p.x * 2.0) * cos(p.y * 1.6));
    let conv = sin(p.x * 3.0 + t * heat * 0.4) * cos(p.y * 2.6 - t * heat * 0.3);
    col += terra * pow(max(conv, 0.0), 3.0) * (0.10 + 0.10 * bake);

    // cracked-cell network glowing from beneath; cells drift with the churn
    let g = p * 6.0;
    let cell = floor(g);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let c2 = cell + vec2<f32>(f32(ox), f32(oy));
            let hh = hash12(c2);
            let sp = fract(vec2<f32>(hash11(hh * 61.0) + sin(t * heat * 0.1 + hh * 9.0) * 0.05,
                                     hash11(hh * 37.0) + cos(t * heat * 0.1 + hh * 7.0) * 0.05));
            let d = length(c2 + sp - g);
            if (d < d1) { d2 = d1; d1 = d; } else { if (d < d2) { d2 = d; } }
        }
    }
    let crack_e = smoothstep(0.05, 0.0, d2 - d1);
    let pulse = 0.5 + 0.5 * sin(t * heat * 2.0 + hash12(cell) * 40.0);
    col += mix(terra, sand, pulse) * crack_e * crackA * (0.35 + 0.45 * pulse);

    // molten seams stronger toward the bottom of the frame
    col += terra * crack_e * bake * smoothstep(0.6, -1.0, p.y) * 0.3;

    // heat motes shimmering upward off the hot seams
    if (mote_ > 0.05) {
        let mp = p + vec2<f32>(sin(t * 0.6 + p.y * 4.0) * 0.02, -t * 0.07);
        let mc = floor(mp * 10.0);
        let mh = hash12(mc + 21.0);
        if (mh < 0.08 * mote_) {
            let sp3 = fract(vec2<f32>(hash11(mh * 43.0), hash11(mh * 19.0)));
            let d = length(fract(mp * 10.0) - sp3);
            col += sand * exp(-d * 26.0) * (0.5 + 0.5 * sin(t * 5.0 + mh * 80.0));
        }
    }

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Heat churn", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Crack glow", min: 0.0, max: 2.0, def: 1.1 },
        super::EffectParam { name: "Heat motes", min: 0.0, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Bake glow", min: 0.0, max: 1.0, def: 0.6 },
    ],
};
