//! LISSAJOUS — glowing parametric ribbons: several Lissajous curves traced by a
//! luminous head that leaves a fading tail, with additive halo and chromatic
//! fringe. Each curve has its own frequency ratio and phase drift.

pub const EFFECT: super::Effect = super::Effect {
    id: "lissajous",
    name: "Lissajous Ribbons",
    description: "Glowing parametric curves traced by luminous heads with fading tails.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=curve count y=trace speed z=tail length w=glyph scale
    p1: vec4<f32>, // x=glow y=hue spread (0..1)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// One Lissajous curve at parameter s (radians-ish phase along the loop).
fn curve_pos(ci: f32, s: f32) -> vec2<f32> {
    let fx = mix(1.0, 4.0, hash11(ci * 7.3));            // x frequency ratio
    let fy = mix(1.0, 4.0, hash11(ci * 5.9 + 2.2));      // y frequency ratio
    let ph = hash11(ci * 3.1) * 6.28318;
    let drift = u.time * (0.05 + 0.11 * hash11(ci * 11.7)) ; // slow phase breathing so curve morphs
    let a = s * round(fx * 3.0) / 3.0 + ph + drift;
    let b = s * round(fy * 3.0) / 3.0 - ph * 1.7 + drift * 1.3;
    return vec2<f32>(sin(a), sin(b)) * mix(0.45, 0.85, hash11(ci * 9.4));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p /= max(u.p0.w, 0.3);                              // glyph scale

    let tt = u.time;
    let n_curves = i32(clamp(u.p0.x, 1.0, 6.0));
    let speed = clamp(u.p0.y, 0.05, 3.0);
    let tail_len = clamp(u.p0.z, 0.05, 1.0);             // fraction of full loop kept visible

    var col = vec3<f32>(0.008, 0.009, 0.014);            // near-black violet base
    let glowk = max(u.p1.x, 0.2);
    let hue_spread = clamp(u.p1.y, 0.0, 1.0);

    for (var ci_i = 0; ci_i < 6; ci_i++) {
        if (ci_i >= n_curves) { break; }
        let fi = f32(ci_i);

        // head parameter position along its loop
        let head_s = tt * speed * mix(0.5, 1.2, hash11(fi * 17.3));
        let head = curve_pos(fi, head_s);

        // per-curve hue: spread from red through cyan across curves when knob high
        let hu = fract(hue_spread + fi / 6.0 + 0.55);
        let tint = mix(vec3<f32>(1.0), vec3<f32>(0.5 + 0.5 * sin(hu * 6.28318),
                                                   0.5 + 0.5 * sin(hu * 6.28318 + 2.094),
                                                   0.5 + 0.5 * sin(hu * 6.28318 + 4.188)), hue_spread);

        // ---- trace the tail: dense uniform samples walking back from the head ----
        var best_d = 9.9;
        for (var si = 0; si < 36; si++) {
            let frac_s = head_s - f32(si) * mix(0.012, 0.075, tail_len);
            let sp = curve_pos(fi, frac_s);
            // distance from this fragment to the sampled segment approximated by point distance (dense samples)
            let d = length(p - sp);
            best_d = min(best_d, d);
        }

        // line rendering: thin core + wide soft halo around nearest tail point
        let core = exp(-best_d * 90.0);
        let halo = exp(-best_d * 14.0) * 0.5;
        col += tint * (core * 1.6 + halo) * glowk ;

        // bright head bead with chromatic fringe (offset R/B sample rings)
        let hd = length(p - head);
        col += mix(tint, vec3<f32>(1.0), 0.4) * exp(-hd * 55.0) * 2.2 * glowk;
        col += vec3<f32>(1.0, 0.1, 0.2) * exp(-length(p - (head + vec2<f32>(0.014, 0.0))) * 60.0) * 0.5 * glowk;
        col += vec3<f32>(0.1, 0.4, 1.0) * exp(-length(p - (head - vec2<f32>(0.014, 0.0))) * 60.0) * 0.5 * glowk;
    }

    // faint grid ghost so empty space isn't dead
    let g = abs(fract(p.x * 2.0) - 0.5) + abs(fract(p.y * 2.0) - 0.5);
    col += vec3<f32>(0.010, 0.012, 0.020) * smoothstep(0.9, 1.0, g) ;

    let vig = smoothstep(2.6, 0.8, length(p * u.p0.w * vec2<f32>(0.75, 1.0)));
    col *= mix(0.55, 1.0, vig);
    col += (hash12(frag.xy + fract(tt)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Curves", min: 1.0, max: 6.0, def: 3.0 },
        super::EffectParam { name: "Trace speed", min: 0.05, max: 3.0, def: 0.8 },
        super::EffectParam { name: "Tail length", min: 0.05, max: 1.0, def: 0.6 },
        super::EffectParam { name: "Glyph scale", min: 0.4, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glow", min: 0.4, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Hue spread", min: 0.0, max: 1.0, def: 1.0 },
    ],
};
