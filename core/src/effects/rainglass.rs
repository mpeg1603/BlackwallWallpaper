//! RAIN ON GLASS — night bokeh seen through a wet window: static droplet cells that
//! refract the blurred lights behind them, plus a few slow runner drops with trails.

pub const EFFECT: super::Effect = super::Effect {
    id: "rainglass",
    name: "Rain on Glass",
    description: "Droplets refracting night bokeh through a window, with slow runners.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=droplet density y=bokeh scale z=runner count w=tint warmth
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// Blurred night-city bokeh field (sampled directly + through droplet normals).
fn bokeh(q: vec2<f32>, scale: f32) -> vec3<f32> {
    var col = vec3<f32>(0.004, 0.005, 0.012);                   // near-black night blue

    let g = q * scale;
    let id = floor(g);
    // sparse warm/cool light blobs on a jittered grid
    for (var oy: f32 = -1.0; oy <= 1.0; oy += 1.0) {
        for (var ox: f32 = -1.0; ox <= 1.0; ox += 1.0) {
            let cell = id + vec2<f32>(ox, oy);
            let h = hash12(cell * 1.13 + 47.0);
            if (h > 0.82) {                                       // ~18% of cells carry a light
                let pos = cell + vec2<f32>(hash12(cell + 1.7), hash12(cell + 3.1));
                let rad = mix(0.07, 0.26, hash12(cell + 5.9));
                let d = length(g - pos);
                // soft disc with a slightly brighter rim (real bokeh signature)
                let disc = smoothstep(rad, rad * 0.55, d);
                let rim = smoothstep(rad * 0.25, 0.0, abs(d - rad * 0.8)) * 0.5;
                // palette: mostly warm sodium, some cool office light, rare red tail light
                var tint = vec3<f32>(1.0, 0.62, 0.25);
                if (h > 0.94) { tint = vec3<f32>(0.45, 0.7, 1.0); }
                if (h > 0.985) { tint = vec3<f32>(1.0, 0.2, 0.15); }
                // slow brightness breathing so the city feels alive
                let breathe = 0.75 + 0.25 * sin(u.time * (0.3 + h) + h * 40.0);
                col += tint * (disc + rim) * mix(0.16, 0.55, hash12(cell + 9.3)) * breathe;
            }
        }
    }
    // heavy blur illusion: very faint low-freq ambience (kept dark for contrast)
    col += vec3<f32>(0.012, 0.011, 0.02) * (0.5 + 0.5 * sin(q.x * 1.3 + q.y * 0.9));
    return col;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // pixel coords normalized to ~[0..res.y/aspect] so droplets keep physical size
    var q = frag.xy / res.y;
    let t = u.time;

    let density = clamp(u.p0.x, 4.0, 60.0);
    let bscale  = max(u.p0.y, 1.0) * 3.0;
    let runners = floor(clamp(u.p0.z, 0.0, 6.0));

    // -------- background (unrefracted) --------
    var col = bokeh(q + vec2<f32>(0.0, t * 0.004), bscale);   // very slow drift (glass vibration)

    // -------- static droplet layer --------
    // Droplets: hashed cells; each has radius, position jitter and a fake surface normal
    // derived from the offset between pixel and droplet center -> refraction & lensing.
    let cg = q * density;
    let cid = floor(cg);
    for (var oy: f32 = 0.0; oy <= 1.0; oy += 1.0) {
        for (var ox: f32 = 0.0; ox <= 1.0; ox += 1.0) {
            let cell = cid + vec2<f32>(ox, oy);
            let h = hash12(cell * 2.7 + 11.0);
            if (h > 0.42) { continue; }                          // ~30% cells hold a drop

            let center = cell + vec2<f32>(hash12(cell + 1.3), hash12(cell + 2.9));
            let rad = mix(0.12, 0.42, pow(hash12(cell + 7.7), 1.5)) * (density / 24.0);
            let dv = cg - center;                                // vector in cell units
            let d = length(dv);
            if (d > rad) { continue; }

            // surface normal approximation (z of hemisphere) -> refraction offset
            let n = dv / max(rad, 1e-4);
            let nz = sqrt(max(0.0, 1.0 - dot(n, n)));
            let refr = bokeh(q + n * rad * 0.35 / density * bscale * 0.6 + vec2<f32>(0.0, t * 0.004), bscale);

            // lensed interior: brighter toward the far edge (total internal reflection)
            let inner = smoothstep(rad, rad * 0.4, d);
            col = mix(col, refr * 1.25 + vec3<f32>(0.02), inner * 0.85);

            // specular highlight: fixed light direction (upper-left of each drop)
            let spec = pow(max(0.0, dot(normalize(vec3<f32>(n * 0.8, nz)), normalize(vec3<f32>(-0.4, 0.5, 0.75)))), 24.0);
            col += vec3<f32>(1.0, 0.95, 0.9) * spec * 0.9;

            // dark meniscus at the lower-right rim gives volume
            let rim_dark = smoothstep(rad * 0.75, rad, d) * smoothstep(0.2, 0.8, n.y + 0.3);
            col *= 1.0 - rim_dark * 0.35;
        }
    }

    // -------- runner drops: a few big drops sliding down with wobble + trails --------
    for (var i: f32 = 0.0; i < 6.0; i += 1.0) {
        if (i >= runners) { break; }
        let rh = hash11(i * 13.7 + 3.1);
        // each runner has its own x lane, fall speed and wobble phase
        let rx = fract(rh * 7.31) + 0.5 * (fract(hash12(vec2<f32>(i, t * 0.0))) - 0.5);
        let speed = mix(0.05, 0.16, hash11(i * 5.1));
        let ry = 1.3 - fract(t * speed + rh) * 1.6;              // top to bottom in screen space
        let wobble_x = rx + 0.02 * sin(ry * 30.0 + i);
        let d = length((q - vec2<f32>(wobble_x, ry)) * vec2<f32>(1.4, 1.0));
        let rad = mix(0.012, 0.03, rh);

        if (d < rad) {
            // bigger lensed drop with strong highlight
            let n = normalize((q - vec2<f32>(wobble_x, ry)) / rad);
            let refr = bokeh(q + n * 0.01, bscale);
            col = mix(col, refr * 1.35 + vec3<f32>(0.03), smoothstep(rad, rad * 0.3, d));
            col += vec3<f32>(1.0) * pow(max(0.0, -n.y * 0.5 + 0.5), 30.0) * 1.1;
        } else if (d < rad * 3.0) {
            // soft damp halo around the runner (isotropic — no banding)
            col += vec3<f32>(0.02, 0.022, 0.03) * smoothstep(rad * 3.0, rad, d);
        }
    }

    // -------- glass grain + vignette --------
    let warm = clamp(u.p0.w, -1.0, 1.0);
    col *= mix(vec3<f32>(0.9, 0.95, 1.1), vec3<f32>(1.1, 1.0, 0.9), warm * 0.5 + 0.5);
    let pp = (2.0 * frag.xy - res) / res.y;
    col *= clamp(1.0 - 0.4 * dot(pp * 0.42, pp * 0.42), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Droplet density", min: 4.0, max: 60.0, def: 22.0 },
        super::EffectParam { name: "Bokeh scale", min: 1.0, max: 8.0, def: 3.0 },
        super::EffectParam { name: "Runners", min: 0.0, max: 6.0, def: 3.0 },
        super::EffectParam { name: "Warmth", min: -1.0, max: 1.0, def: 0.25 },
    ],
};