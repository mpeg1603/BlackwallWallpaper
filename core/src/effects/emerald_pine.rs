//! EMERALD PINE — vertical trunk silhouettes in deep green gloom; warm-green
//! fireflies weave Lissajous trails while mist pools at the forest floor.
//! Palette: emerald-pine preset (#0c1411 / #6bb398 / #acc7b2).

pub const EFFECT: super::Effect = super::Effect {
    id: "emerald_pine",
    name: "Emerald Pine",
    description: "Deep pine forest with firefly trails weaving between trunks.",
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
    p.y = -p.y; // canopy up
    let t = u.time;

    let trunks = clamp(u.p0.x, 2.0, 18.0);
    let flies  = clamp(u.p0.y, 0.0, 3.0);
    let mist_a = clamp(u.p0.z, 0.0, 1.5);
    let sway   = clamp(u.p0.w, 0.0, 2.0);

    let gloom = vec3<f32>(0.040, 0.070, 0.060); // #0c1411
    let deepg = vec3<f32>(0.075, 0.115, 0.098);
    let leaf  = vec3<f32>(0.420, 0.702, 0.596); // #6bb398
    let paleg = vec3<f32>(0.675, 0.780, 0.698); // #acc7b2

    var col = mix(gloom, deepg, smoothstep(-1.0, 1.0, p.y));

    // slow light shafts through the canopy
    let shaft_ph = sin(p.x * trunks + t * 0.15 * sway);
    col += paleg * pow(max(shaft_ph, 0.0), 6.0) * smoothstep(-0.2, 0.9, p.y) * 0.05;

    // trunk silhouettes: irregular dark vertical bands
    let tx = p.x * trunks;
    let tcell = floor(tx);
    let th = hash11(tcell * 3.7);
    if (th > 0.5) {
        let w = 0.12 + 0.10 * hash11(tcell * 9.1);
        let dx = abs(fract(tx) - 0.5 - (th - 0.75) * 0.5);
        let shade = smoothstep(w, w * 0.6, dx) * (0.35 + 0.4 * th);
        col *= 1.0 - shade * smoothstep(-1.1, -0.4, p.y + 0.2);
    }

    // fireflies on Lissajous paths with short fading trails (disc sampling)
    if (flies > 0.05) {
        let n = i32(min(flies * 3.0, 8.0));
        for (var i = 0; i < 8; i++) {
            if (i >= n) { break; }
            let fi = f32(i);
            let s1 = 0.13 + 0.11 * hash11(fi * 17.0);
            let s2 = 0.17 + 0.09 * hash11(fi * 29.0);
            let ph1 = fi * 2.4;
            for (var k = 0; k < 4; k++) {
                let tk = t - f32(k) * 0.35;
                let tp = vec2<f32>(sin(tk * s1 * 2.0 + ph1), sin(tk * s2 * 2.0 + ph1 * 1.7)) * 0.85;
                col += leaf * exp(-length(p - tp) * (46.0 + f32(k) * 30.0))
                     * (0.5 / (f32(k) + 1.0)) * min(flies, 1.0);
            }
            let pos = vec2<f32>(sin(t * s1 * 2.0 + ph1), sin(t * s2 * 2.0 + ph1 * 1.7)) * 0.85;
            col += mix(leaf, vec3<f32>(0.9, 1.0, 0.85), 0.4) * exp(-length(p - pos) * 60.0)
                 * (0.5 + 0.5 * sin(t * 7.0 + fi));
        }
    }

    // floor mist pooling low
    let mnoise = sin(p.x * 3.0 + t * 0.2) * sin(p.x * 7.0 - t * 0.13);
    col += paleg * smoothstep(-0.35, -0.95, p.y) * (0.5 + 0.5 * mnoise) * mist_a * 0.08;

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Trunk density", min: 2.0, max: 18.0, def: 7.0 },
        super::EffectParam { name: "Fireflies", min: 0.0, max: 3.0, def: 1.2 },
        super::EffectParam { name: "Floor mist", min: 0.0, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Canopy sway", min: 0.0, max: 2.0, def: 0.8 },
    ],
};
