//! CRIMSON NOIR — near-black ink breathes crimson from the edges on a slow
//! heartbeat; tendrils creep inward, rare flare streaks sweep by through film grain.
//! Palette: crimson-noir preset (#0f0c0f / #da5e73 / #f08fa4).

pub const EFFECT: super::Effect = super::Effect {
    id: "crimson_noir",
    name: "Crimson Noir",
    description: "Noir ink field with a beating crimson heart and creeping tendrils.",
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

    let pulseS = clamp(u.p0.x, 0.1, 3.0);
    let tendr  = clamp(u.p0.y, 0.0, 2.0);
    let grainA = clamp(u.p0.z, 0.0, 1.5);
    let flare_ = clamp(u.p0.w, 0.0, 1.5);

    let ink   = vec3<f32>(0.055, 0.043, 0.055); // #0f0c0f
    let crim  = vec3<f32>(0.855, 0.369, 0.451); // #da5e73
    let paleR = vec3<f32>(0.941, 0.561, 0.643); // #f08fa4

    var col = ink * (0.8 + 0.2 * smoothstep(1.2, -0.5, p.y));
    let edge_d = length(p * vec2<f32>(0.7, 1.0));

    // heartbeat: crimson breathes in from the frame edges
    let beat = pow(max(sin(t * pulseS), 0.0), 6.0);
    col += crim * smoothstep(0.6, 2.2, edge_d) * (0.10 + 0.35 * beat);

    // ink tendrils creeping inward from the border
    let q = p * 3.0;
    let warp = sin(q.x * 1.9 + t * 0.2) + cos(q.y * 2.3 - t * 0.17);
    let tendril = exp(-abs(warp) * (5.0 - tendr)) * smoothstep(0.4, 1.8, edge_d);
    col += crim * tendril * (0.16 + 0.20 * tendr) * (0.7 + 0.3 * beat);

    // dim heart glow at center
    let core = exp(-length(p - vec2<f32>(0.0, -0.05)) * 2.4);
    col += mix(crim, paleR, 0.3) * core * (0.10 + 0.18 * beat);

    // rare crimson flare streaks sweeping across
    let ft = floor(t * 0.25);
    let fh = hash11(ft * 7.3);
    if (fh > 0.7 && flare_ > 0.05) {
        let prog = fract(t * 0.25);
        let fx = mix(-2.4, 2.4, prog);
        let fy = (fh - 0.85) * 3.0;
        let streak = exp(-length((p - vec2<f32>(fx, fy)) * vec2<f32>(0.5, 3.5)));
        col += paleR * streak * flare_ * sin(prog * 3.14159) * 0.8;
    }

    // noir film grain + occasional vertical scratch
    col += (hash12(frag.xy * 0.6 + fract(t) * 91.0) - 0.5) * 0.06 * grainA;
    let sc = floor(frag.x / res.x * 40.0);
    if (hash11(sc * 3.1 + floor(t * 2.0)) > 0.985) {
        col += vec3<f32>(0.10, 0.07, 0.08) * grainA;
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Heartbeat", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Tendril reach", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Film grain", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Flares", min: 0.0, max: 1.5, def: 0.7 },
    ],
};
