//! VIOLET — a slow spiral galaxy of logarithmic density arms in deep violet;
//! hot-pink filaments thread the arms around a warm white core while two
//! star layers twinkle beyond the glare. Palette: violet (#08050f / #ee4684 / #c78cff).

pub const EFFECT: super::Effect = super::Effect {
    id: "violet",
    name: "Violet",
    description: "Spiral violet nebula with hot-pink filaments and a bright core.",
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

    let swirlS = clamp(u.p0.x, 0.0, 3.0); // nebula swirl speed
    let filA   = clamp(u.p0.y, 0.0, 2.0); // hot-pink filament strength
    let starN  = clamp(u.p0.z, 0.0, 1.5); // starfield density brightness
    let coreA  = clamp(u.p0.w, 0.0, 1.5); // galactic core glow

    let ink   = vec3<f32>(0.031, 0.020, 0.059); // #08050f
    let violC = vec3<f32>(0.620, 0.427, 1.000); // #9e6bff-ish nebula violet
    let hotP  = vec3<f32>(0.933, 0.275, 0.518); // #ee4684 cursor pink

    var col = ink;

    // spiral galaxy field: polar coordinates with logarithmic swirl
    let r = length(p) + 1e-4;
    let a = atan2(p.y, p.x);
    let swirl = a + log(max(r, 0.05)) * 2.2 - t * swirlS * 0.1;

    // two-arm density waves: brightness peaks along the arms
    let arm = pow(abs(cos(swirl)), 3.0);
    let falloff = exp(-r * 0.9);
    col += violC * arm * falloff * (0.25 + 0.15 * sin(t * 0.3));

    // hot-pink filaments threading the arms (ridged noise on the swirl phase)
    let filo = abs(sin(swirl * 6.0 + r * 8.0 - t * swirlS * 0.4));
    col += hotP * exp(-filo * 7.0) * falloff * filA * 0.5;

    // galactic core: warm white-violet bloom at center
    let core = exp(-r * r * 9.0);
    col += mix(violC, vec3<f32>(1.0, 0.92, 0.98), 0.5) * core * (0.5 + 0.5 * coreA);

    // starfield: two depth layers twinkling outside the core glare
    for (var i = 0; i < 2; i++) {
        let fi = f32(i);
        let sc = 16.0 + fi * 14.0;
        let stc = floor(p * sc);
        let sh = hash12(stc + fi * 7.0);
        if (sh > 0.94) {
            let sd2 = length(fract(p * sc) - 0.5);
            col += vec3<f32>(0.85, 0.8, 1.0) * exp(-sd2 * 26.0) * starN
                 * (0.3 + 0.7 * sin(t * (2.0 + fi) + sh * 90.0)) * smoothstep(0.15, 0.5, r);
        }
    }

    col *= smoothstep(2.7, 0.9, length(p * vec2<f32>(0.8, 1.0))) * 0.4 + 0.6;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Swirl speed", min: 0.0, max: 3.0, def: 0.7 },
        super::EffectParam { name: "Pink filaments", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Starfield", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Core glow", min: 0.0, max: 1.5, def: 1.0 },
    ],
};
