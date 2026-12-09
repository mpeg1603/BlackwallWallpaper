//! NIGHT CITY — layered procedural skyline: parallax rows of buildings with lit
//! windows, drifting fog bands between layers, blinking aviation beacons and a
//! smoggy neon-tinted sky. Fully procedural silhouettes on normalized coords.

pub const EFFECT: super::Effect = super::Effect {
    id: "nightcity",
    name: "Night City",
    description: "Layered skyline with lit windows, drifting fog and blinking beacons.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=building density y=window glow z=fog w=warmth (0 cool..1 warm)
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, f2.x), mix(c, d, f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        sum += amp * vnoise(q);
        q = q * 2.03 + vec2<f32>(17.3, 9.1);
        amp *= 0.5;
    }
    return sum;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                              // position is top-left origin: flip to math-up
    let t = u.time;

    let density = clamp(u.p0.x, 8.0, 40.0);
    let wglow   = max(u.p0.y, 0.05);
    let fog     = clamp(u.p0.z, 0.0, 1.0);
    let warm    = clamp(u.p0.w, 0.0, 1.0);

    // smoggy sky gradient: deep blue-violet up top, sodium haze at horizon (y ~ -0.35)
    var col = mix(vec3<f32>(0.030, 0.020, 0.060), vec3<f32>(0.10, 0.045, 0.050), smoothstep(0.9, -0.4, p.y));
    col += vec3<f32>(0.16, 0.07, 0.05) * exp(-abs(p.y + 0.32) * 3.4) * (0.5 + warm);

    // faint stars above the smog
    let star = step(0.9988, hash12(floor(frag.xy * 0.35))) * (0.4 + 0.6 * hash12(floor(frag.xy * 0.35) + 7.7));
    col += vec3<f32>(0.5, 0.55, 0.7) * star * smoothstep(0.2, 0.8, p.y) * (0.4 + 0.6 * hash11(frag.x));

    // ---- building layers: far -> near, each darker & taller windows ----
    for (var li = 0; li < 3; li++) {
        let fi = f32(li);
        let depth_k = fi / 2.0;                          // 0 far .. 1 near
        let bw = mix(0.55, 0.95, hash11(fi * 7.1)) / density * 14.0;   // building width scale
        let drift = t * mix(0.004, 0.012, depth_k);     // ultra-slow parallax
        let xw = p.x + drift;

        let bcell = floor(xw / bw);
        let bh = mix(-0.80, -0.04, hash11(bcell * 3.7 + fi * 17.0)) + depth_k * 0.16; // roof height (lower band)
        let in_bldg = step(p.y, bh) ;

        if (in_bldg > 0.5) {
            // facade shade: nearly silhouette, slightly lighter with proximity
            var shade = mix(vec3<f32>(0.016, 0.014, 0.028), vec3<f32>(0.030, 0.024, 0.038), depth_k);

            // windows: lit grid inside the building bounds
            let wcell = vec2<f32>(floor(xw * 26.0), floor((p.y - bh) * 30.0));
            let wf = vec2<f32>(fract(xw * 26.0), fract((p.y - bh) * 30.0)) - 0.5;
            let win = step(abs(wf.x), 0.26) * step(abs(wf.y), 0.30);
            let lit = hash12(wcell + vec2<f32>(fi * 31.7, 5.2));
            if (lit > mix(0.80, 0.62, depth_k)) {       // near buildings light more windows
                let flick = step(0.03, hash12(wcell + floor(t * 0.14)));  // rare toggle
                let wcol = mix(vec3<f32>(0.55, 0.75, 1.0), vec3<f32>(1.0, 0.72, 0.35), step(0.45, hash12(wcell * 1.9 + warm)));
                shade += wcol * win * flick * wglow * mix(0.5, 1.0, lit);
            }

            // aviation beacon on tall roofs
            let roof_d = abs(p.y - bh);
            let near_center = smoothstep(bw * 0.24, 0.0, abs(xw - (bcell + 0.5) * bw));
            if (roof_d < 0.03 && hash11(bcell * 9.1 + fi) > 0.72) {
                let blink = pow(max(sin(t * (1.4 + depth_k) + bcell), 0.0), 18.0);
                shade += vec3<f32>(1.0, 0.10, 0.12) * blink * near_center * 2.0;
            }

            // fog between layers eats contrast with distance (painter's order: near overwrites far)
            let fogk = mix(0.75, 0.25, depth_k) * fog + (1.0 - fog) * 0.25;
            col = mix(col, shade + vec3<f32>(0.06, 0.03, 0.04) * fogk, 1.0);
        } else {
            // sky between buildings keeps a touch of distant fog glow
            col += vec3<f32>(0.05, 0.025, 0.04) * fog * exp(-abs(p.y - bh) * 6.0) * step(0.0, bh);
        }
    }

    // ---- drifting fog band across the mid-ground ----
    let fog_n = fbm(vec2<f32>(p.x * 1.4 + t * 0.03, p.y * 2.6 - t * 0.01));
    col += vec3<f32>(0.10, 0.05, 0.08) * fog_n * fog * exp(-abs(p.y + 0.15) * 2.2);

    // grade + vignette + grain
    col *= vec3<f32>(0.96, 0.94, 1.05);
    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.75, 1.0)));
    col *= mix(0.55, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Building density", min: 8.0, max: 40.0, def: 18.0 },
        super::EffectParam { name: "Window glow", min: 0.2, max: 3.0, def: 1.2 },
        super::EffectParam { name: "Fog", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Warmth", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
