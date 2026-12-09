//! MAUVE MIST — soft fog octaves drift sideways through dim violet air; pink
//! blooms breathe within the haze while faint stars show above.
//! Palette: mauve-mist preset (#0e0d11 / #d97a9f / #9a8ccc).

pub const EFFECT: super::Effect = super::Effect {
    id: "mauve_mist",
    name: "Mauve Mist",
    description: "Layered mauve fog drifting over a star-flecked dusk.",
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

    let drift   = clamp(u.p0.x, 0.0, 3.0);
    let octaves = clamp(u.p0.y, 1.0, 4.0);
    let bloomA  = clamp(u.p0.z, 0.0, 1.5);
    let stars_  = clamp(u.p0.w, 0.0, 1.0);

    let night  = vec3<f32>(0.055, 0.051, 0.067); // #0e0d11
    let mauveC = vec3<f32>(0.486, 0.431, 0.541);
    let pinkB  = vec3<f32>(0.851, 0.478, 0.624); // #d97a9f
    let lilac  = vec3<f32>(0.604, 0.549, 0.800); // #9a8ccc

    var col = night + mauveC * 0.10 * smoothstep(-1.0, 1.2, p.y);

    // layered drifting mist (rotated octave stack of sine products)
    var mist = 0.0;
    var amp = 0.55;
    var q = p * 1.6;
    for (var i = 0; i < 4; i++) {
        let fi = f32(i);
        if (fi >= octaves) { break; }
        let dirx = sin(t * drift * (0.05 + fi * 0.03) + fi * 2.1);
        let n = sin(q.x * (1.4 + fi) + dirx * 3.0) * cos(q.y * (1.8 - fi * 0.3) - t * drift * 0.06);
        mist += n * amp;
        q = vec2<f32>(q.x * 1.9 + q.y * 0.4, q.y * 1.7 - q.x * 0.3) + 5.0;
        amp *= 0.55;
    }
    let mist_b = smoothstep(0.0, 0.9, mist * 0.5 + 0.5);
    col += mix(mauveC, lilac, mist_b) * mist_b * (0.14 + 0.06 * sin(t * 0.2));

    // pink blooms breathing at hashed spots (windowed at cell borders so the
    // gaussian tail can't get hard-clipped by neighbor cells)
    if (bloomA > 0.05) {
        let bg = p * 2.2;
        let bc = floor(bg);
        let bh = hash12(bc + 11.0);
        if (bh < 0.30 * bloomA) {
            let bsp = fract(vec2<f32>(hash11(bh * 71.0), hash11(bh * 39.0))) - 0.5;
            let bd = length(bg - (bc + bsp));
            let breathe = 0.5 + 0.5 * sin(t * 0.5 + bh * 30.0);
            let wf = fract(bg);
            let win = smoothstep(0.0, 0.22, min(min(wf.x, 1.0 - wf.x), min(wf.y, 1.0 - wf.y)));
            col += pinkB * exp(-bd * bd * (14.0 - 6.0 * breathe)) * bloomA * 0.22 * win;
        }
    }

    // faint stars above the mist line
    if (stars_ > 0.05) {
        let stc = floor(p * 24.0);
        let sh = hash12(stc + 77.0);
        if (sh > 0.965) {
            col += vec3<f32>(0.8, 0.75, 0.9) * exp(-length(fract(p * 24.0) - 0.5) * 30.0)
                 * stars_ * smoothstep(0.0, 0.6, p.y) * (0.4 + 0.6 * sin(t * 3.0 + sh * 80.0));
        }
    }

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Mist drift", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Fog layers", min: 1.0, max: 4.0, def: 3.0 },
        super::EffectParam { name: "Pink blooms", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Stars", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
