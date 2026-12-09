//! ARCTIC LIGHT — a genuinely light wallpaper: pale arctic sky where blue-teal
//! aurora veils are subtracted like watercolor, dawn warmth below,
//! cool-shaded snowflakes drifting down. Palette: arctic-light (#f2f5fa / #2c6ecb / #0e728b).

pub const EFFECT: super::Effect = super::Effect {
    id: "arctic_light",
    name: "Arctic Light",
    description: "Light theme: cool aurora veils and shaded snow on pale sky.",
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

    let curtain= clamp(u.p0.x, 0.1, 3.0);
    let intens = clamp(u.p0.y, 0.2, 2.5);
    let snowA  = clamp(u.p0.z, 0.0, 2.0);
    let dawn   = clamp(u.p0.w, 0.0, 1.0);

    // LIGHT theme: pale arctic sky gradient (#f2f5fa family)
    var col = mix(vec3<f32>(0.878, 0.906, 0.945), vec3<f32>(0.949, 0.961, 0.980),
                  smoothstep(-1.0, 1.0, p.y));

    // veil tints: pale-sky-safe watercolor washes (mix toward, never subtract —
    // subtracting saturated color from a near-white bg leaves complementary mud)
    let blueV = vec3<f32>(0.596, 0.714, 0.898); // diluted #2c6ecb on pale sky
    let tealV = vec3<f32>(0.573, 0.753, 0.800); // diluted #0e728b

    // aurora curtains as cool veils washed over the pale sky
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let ph = t * curtain * (0.15 + fi * 0.06) + fi * 2.4;
        let cx = sin(p.y * (2.0 + fi) + ph) * 0.3 + sin(p.x * 1.5 - ph) * 0.15;
        let dx = abs(p.x - cx - (fi - 1.0) * 0.4);
        let sheet = exp(-dx * (5.0 + fi * 1.6)) * smoothstep(-0.2, 0.7, p.y);
        let stri = 0.6 + 0.4 * sin(p.x * 30.0 + ph * 4.0 + fi);
        let amt = clamp(sheet * stri * intens * (0.55 - fi * 0.10), 0.0, 1.0);
        col = mix(col, mix(blueV, tealV, hash11(fi * 7.0)), amt * 0.85);
    }

    // subtle dawn warmth at the horizon
    col = mix(col, vec3<f32>(0.93, 0.88, 0.84), dawn * smoothstep(0.3, -1.0, p.y) * 0.5);

    // snow: soft cool-grey dots so they read on the pale background
    if (snowA > 0.05) {
        let sp2 = p * vec2<f32>(6.0, 4.0);
        for (var i = 0; i < 2; i++) {
            let fi = f32(i);
            let fallp = sp2 + vec2<f32>(sin(t * 0.4 + fi) * 0.3, -t * (0.5 + fi * 0.3));
            let cell = floor(fallp);
            for (var j = 0; j < 2; j++) {
                let h = hash12(cell + f32(j) * 17.0 + fi);
                if (h < 0.10 * snowA) {
                    let sp = fract(vec2<f32>(hash11(h * 83.0), hash11(h * 41.0)));
                    let d = length(fract(fallp) - sp);
                    col = mix(col, vec3<f32>(0.62, 0.68, 0.78), smoothstep(0.09, 0.05, d) * 0.45);
                }
            }
        }
    }

    col *= 1.0 - 0.10 * smoothstep(1.0, 2.4, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Curtain sway", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Aurora intensity", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Snowfall", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Dawn warmth", min: 0.0, max: 1.0, def: 0.4 },
    ],
};
