//! EMBERS — burning brazier ambience: glowing ember particles rise with turbulent
//! sway, cooling from white-yellow to deep red as they climb; a bed of coals at
//! the bottom breathes orange light and heat-haze ripples bend the glow above it.

pub const EFFECT: super::Effect = super::Effect {
    id: "embers",
    name: "Rising Embers",
    description: "Glowing embers rising from a breathing coal bed with heat shimmer.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=ember density y=rise speed z=turbulence w=glow
    p1: vec4<f32>, // x=haze amount y=coal brightness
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

// Ember colour by life: born white-hot -> orange -> dark red -> out.
fn ember_col(life: f32) -> vec3<f32> {
    var c = mix(vec3<f32>(1.0, 0.95, 0.75), vec3<f32>(1.0, 0.45, 0.08), smoothstep(0.0, 0.45, life));
    c = mix(c, vec3<f32>(0.55, 0.06, 0.01), smoothstep(0.45, 0.9, life));
    return c;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                              // flip: coal bed lives at screen bottom
    let t = u.time;

    let dens  = clamp(u.p0.x, 8.0, 96.0);    // columns of embers across the width
    let rise  = max(u.p0.y, 0.05);
    let turb  = clamp(u.p0.z, 0.0, 2.0);     // sway strength
    let glowk = max(u.p0.w, 0.1);
    let haze  = clamp(u.p1.x, 0.0, 1.5);
    let coals = max(u.p1.y, 0.05);

    var col = vec3<f32>(0.010, 0.006, 0.008);   // scorched-dark base

    // ---- heat haze: displace sample coords with rising noise above the coal bed ----
    let bed_y = -0.95;
    var hp = p;
    if (p.y > bed_y) {
        let hn1 = vnoise(vec2<f32>(p.x * 6.0, p.y * 4.0 - t * 0.7));
        let hn2 = vnoise(vec2<f32>(p.x * 14.0 + 9.0, p.y * 8.0 - t * 1.3));
        hp.x += (hn1 - 0.5 + (hn2 - 0.5) * 0.5) * 0.06 * haze * smoothstep(bed_y, bed_y + 0.4, p.y);
    }

    // ---- coal bed: fbm-lit lumps along the bottom that breathe ----
    let cn = vnoise(vec2<f32>(hp.x * 9.0, bed_y * 6.0)) * 0.6 + vnoise(vec2<f32>(hp.x * 21.0, bed_y * 12.0 + 4.0)) * 0.4;
    let breath = 0.75 + 0.25 * sin(t * 0.9) * sin(t * 0.53 + 1.7);
    let bed_band = exp(-abs(p.y - bed_y) * mix(6.0, 14.0, clamp(cn, 0.0, 1.0)));
    col += vec3<f32>(1.0, 0.28, 0.03) * pow(clamp(cn * 1.4 - 0.35, 0.0, 1.0), 2.0) * bed_band * breath * coals * 1.6;
    // ambient up-glow washing the scene from below
    col += vec3<f32>(0.35, 0.08, 0.01) * exp(-(p.y - bed_y + 0.9) * 1.1) * coals * breath * 0.4;

    // ---- ember columns: hashed particles per lane rising with individual lives ----
    var sum = vec3<f32>(0.0);
    let xw = hp.x;
    for (var li = -1; li <= 1; li++) {         // check neighbouring lanes too (sway crosses cells)
        let col_id = floor(xw * dens * 0.5) + f32(li);
        let lane_x = (col_id + 0.5) / (dens * 0.5);          // world x of this ember's origin
        for (var ei = 0; ei < 3; ei++) {
            let fe = f32(ei);
            let seed = col_id * 17.31 + fe * 3.7;
            if (hash11(seed) > mix(0.85, 0.45, dens / 96.0)) { continue; }   // density gate

            // life cycles upward at per-ember speed with an offset phase
            let cyc = fract(t * rise * mix(0.05, 0.12, hash11(seed + 1.3)) + hash11(seed + 7.7));
            let life = cyc;                                  // 0 born .. 1 dead
            var ey = mix(bed_y - 0.05, 1.25, pow(cyc, mix(0.8, 1.15, hash11(seed + 3.1))));

            // turbulent sway grows with altitude; embers zigzag as they heat the air
            let sway = (vnoise(vec2<f32>(seed * 3.3, t * 0.6)) - 0.5)
                     + (vnoise(vec2<f32>(seed * 7.1, t * 1.4)) - 0.5) * 0.5;
            let ex = lane_x + sway * turb * (0.04 + cyc * 0.22);

            // particle size shrinks and flickers as it cools
            let flick = 0.6 + 0.4 * sin(t * mix(6.0, 14.0, hash11(seed + 5.9)) + seed);
            let pr = mix(0.020, 0.004, cyc) * flick;

            let d = length(vec2<f32>(p.x - ex, p.y - ey));
            let body = exp(-pow(d / max(pr, 1e-4), 2.0));
            let halo = exp(-d / (pr * 6.0)) * 0.25;

            // fade in quickly at birth, fade out over the last third of life
            var amax = smoothstep(0.0, 0.04, cyc) * (1.0 - smoothstep(0.62, 1.0, cyc));
            sum += ember_col(life) * (body + halo) * amax;
        }
    }

    col += sum * glowk * 1.8;

    // smoke tint high up: the rising air glows faintly where embers pass (fake)
    let smoke = vnoise(vec2<f32>(p.x * 2.6 + t * 0.05, p.y * 1.8 - t * 0.11));
    col += vec3<f32>(0.045, 0.012, 0.006) * smoke * smoothstep(0.0, 0.9, p.y) * coals;

    let vig = smoothstep(2.5, 0.7, length(vec2<f32>(p.x * 0.8, (p.y + 0.15))));
    col *= mix(0.5, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ember density", min: 8.0, max: 96.0, def: 42.0 },
        super::EffectParam { name: "Rise speed", min: 0.05, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Turbulence", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Glow", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Heat haze", min: 0.0, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Coal brightness", min: 0.05, max: 2.0, def: 1.0 },
    ],
};
