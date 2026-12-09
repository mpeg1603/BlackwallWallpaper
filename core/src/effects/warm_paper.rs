//! WARM PAPER — a genuinely light wallpaper: cream stock with fiber grain, slow
//! bleeding watercolor washes with pigment rims, wandering ink brush strokes
//! and a terracotta seal stamp. Palette: warm-paper (#f6f1ea / #9c584b / #7c6450).

pub const EFFECT: super::Effect = super::Effect {
    id: "warm_paper",
    name: "Warm Paper",
    description: "Light theme: watercolor washes and ink strokes on cream paper.",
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

    let inkF   = clamp(u.p0.x, 0.1, 3.0);
    let washA  = clamp(u.p0.y, 0.0, 1.5);
    let fleck_ = clamp(u.p0.z, 0.0, 1.0);
    let sealA  = clamp(u.p0.w, 0.0, 1.0);

    // LIGHT warm paper base (#f6f1ea) with fiber noise
    var col = vec3<f32>(0.965, 0.945, 0.918);
    let fib = hash12(vec2<f32>(floor(p.x * 220.0), floor(p.y * 40.0)));
    col -= vec3<f32>(fib) * 0.03;

    let terra = vec3<f32>(0.612, 0.345, 0.294); // #9c584b cursor
    let ochre = vec3<f32>(0.486, 0.392, 0.314); // #7c6450 url

    // watercolor washes: blend toward diluted pigment (never subtract from the
    // pale paper — subtraction leaves complementary mud on a light bg)
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let sc = 1.4 + fi * 0.5;
        let c = floor(p * sc + fi * 7.0);
        let hh = hash12(c + fi * 13.0);
        if (hh < 0.45 * max(washA, 0.01)) {
            // jitter stays within ~0.35 of its home cell so washes read as one blob
            let sp = (fract(vec2<f32>(hash11(hh * 67.0), hash11(hh * 29.0))) - 0.5) * 0.7 / sc;
            let wd = length(p - ((vec2<f32>(c.x, c.y) + 0.5) / sc + sp));
            let r = 0.24 + 0.10 * hash11(hh * 7.0);
            // fade the wash out at its cell border so neighbor cells can't clip it
            let wf = fract(p * sc + vec2<f32>(fi * 7.0, fi * 7.0));
            let win = smoothstep(0.0, 0.18, min(min(wf.x, 1.0 - wf.x), min(wf.y, 1.0 - wf.y)));
            let body = smoothstep(r, r * 0.4, wd);
            let rim = max(smoothstep(r, r * 0.86, wd) - body * 0.7, 0.0);
            let pigment = mix(terra, ochre, hash11(hh * 3.0));
            let wash_c = mix(vec3<f32>(0.965, 0.945, 0.918), pigment, 0.42); // diluted on paper
            col = mix(col, wash_c, clamp((body * 0.30 + rim * 0.42) * win * washA
                  * (0.85 + 0.15 * sin(t * inkF * 0.2 + hh * 20.0)), 0.0, 1.0));
        }
    }

    // two drifting ink brush strokes: dark sepia blended over the paper
    for (var i = 0; i < 2; i++) {
        let fi = f32(i);
        let ph = t * inkF * 0.1 + fi * 3.0;
        let cy = sin(p.x * (1.1 + fi * 0.6) + ph) * (0.3 - fi * 0.1) - 0.2 + fi * 0.5;
        let dy = abs(p.y - cy);
        let wdt = 0.02 + 0.02 * sin(p.x * 4.0 + ph * 2.0);
        let stroke = smoothstep(wdt, wdt * 0.3, dy) * smoothstep(1.6, 0.8, abs(p.x));
        col = mix(col, vec3<f32>(0.36, 0.26, 0.22), clamp(stroke * (0.5 + 0.2 * fi), 0.0, 1.0));
    }

    // paper flecks: tiny warm-grey specks blended in
    if (fleck_ > 0.05) {
        let fc = floor(p * 30.0);
        let fh = hash12(fc + 99.0);
        if (fh > 0.985) {
            col = mix(col, vec3<f32>(0.55, 0.50, 0.45), fleck_ * 0.6
                 * smoothstep(0.2, 0.05, length(fract(p * 30.0) - 0.5)));
        }
    }

    // terracotta seal stamp bottom-right (y is NOT flipped here: +y is down)
    if (sealA > 0.05) {
        let sp3 = p - vec2<f32>(1.2, 0.7);
        let sq = max(abs(sp3.x), abs(sp3.y));
        let stamp = smoothstep(0.16, 0.14, sq);
        let inner = smoothstep(0.05, 0.03, abs(sq - 0.09));
        col = mix(col, terra, clamp((stamp * 0.35 + inner * 0.45) * sealA, 0.0, 1.0));
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ink flow", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Wash strength", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Paper flecks", min: 0.0, max: 1.0, def: 0.6 },
        super::EffectParam { name: "Seal stamp", min: 0.0, max: 1.0, def: 0.8 },
    ],
};
