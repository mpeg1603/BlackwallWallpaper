//! GALAXY VORTEX — a slow-rotating spiral galaxy: logarithmic arms of stars and dust,
//! a warm bright core, dark dust lanes carving the arms, faint background starfield.

pub const EFFECT: super::Effect = super::Effect {
    id: "galaxy",
    name: "Galaxy Vortex",
    description: "Rotating spiral galaxy with luminous core and dark dust lanes.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=arm tightness y=rotation speed z=brightness w=dust amount
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1,0)), f2.x),
               mix(hash12(i + vec2<f32>(0,1)), hash12(i + vec2<f32>(1,1)), f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var s = 0.0; var a = 0.5; var q = p;
    for (var i = 0; i < 4; i++) { s += a * vnoise(q); q = q * 2.07 + vec2<f32>(13.1, 7.7); a *= 0.5; }
    return s;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    // slight ellipse tilt so it doesn't read as a flat circle stamp
    let tilt = 0.82;
    p = vec2<f32>(p.x, p.y / tilt);

    let t = u.time;
    let tightness = clamp(u.p0.x, 1.0, 8.0);
    let rot_speed = clamp(u.p0.y, 0.0, 2.0);
    let bright    = max(u.p0.z, 0.1);
    let dust_amt  = clamp(u.p0.w, 0.0, 1.5);

    let r = length(p) + 1e-4;
    let a = atan2(p.y, p.x);

    // differential rotation: inner stars whip around faster (log-spiral phase)
    let spin = t * rot_speed * (0.15 + 0.85 / (r * 3.0 + 0.4));
    // logarithmic spiral coordinate: angle offset grows with log(radius)
    let spiral_a = a - tightness * log(r + 0.05) - spin;

    // ---- arm structure: two arms via cos of doubled spiral phase, noise-broken ----
    let arm_phase = cos(spiral_a * 2.0);
    let arms = smoothstep(0.1, 0.95, arm_phase);

    // clumpy star clouds along the arms (higher frequency = grainier structure)
    let cloud = fbm(vec2<f32>(spiral_a * 7.0, r * 9.0 - t * rot_speed * 0.1) + 11.0);
    var arm_light = arms * arms * (0.25 + 0.75 * cloud);   // squared: tighter arms, darker gaps

    // radial falloff: bright core zone fading into sparse outskirts
    let radial = exp(-r * 3.0);
    var col = vec3<f32>(0.0);

    // arm colors: warm white-yellow near core -> blue-white at the tips (young stars)
    let warm = vec3<f32>(1.0, 0.85, 0.6);
    let cool = vec3<f32>(0.6, 0.75, 1.0);
    col += arm_light * radial * bright * mix(warm, cool, clamp(r * 1.4, 0.0, 1.0));

    // ---- dust lanes: dark noise filaments hugging the inner arm edges ----
    let dust = fbm(vec2<f32>(spiral_a * 5.0 + 3.7, r * 9.0) - t * rot_speed * 0.05);
    let lane = smoothstep(0.45, 0.75, dust) * arms * exp(-r * 1.6);
    col *= 1.0 - clamp(lane * dust_amt, 0.0, 0.85);

    // ---- core: intense warm bulge with subtle pulse ----
    let core = exp(-r * r * 24.0) + 0.35 * exp(-r * 6.0);
    col += vec3<f32>(1.0, 0.9, 0.7) * core * bright * (0.9 + 0.1 * sin(t * 0.8));

    // ---- background starfield (static relative to camera, sparse twinkle) ----
    let bg = p * 25.0;
    let bh = hash12(floor(bg));
    if (bh > 0.988) {
        let d = length(fract(bg) - 0.5);
        col += vec3<f32>(0.9, 0.92, 1.0) * smoothstep(0.10, 0.0, d) * (0.5 + 0.5 * sin(t * 2.0 + bh * 60.0)) * 0.7;
    }

    // star clusters sprinkled along the arms (bright pinpoints)
    let ag = vec2<f32>(spiral_a * 40.0, r * 60.0);
    let ah = hash12(floor(ag));
    if (ah > 0.975 && arm_light > 0.25) {
        let d2 = length(fract(ag) - 0.5);
        col += vec3<f32>(0.9, 0.95, 1.0) * smoothstep(0.14, 0.0, d2) * arm_light * (0.5 + 0.5 * sin(t * 3.0 + ah * 50.0));
    }

    // very faint violet nebulosity haze tying it together
    col += vec3<f32>(0.07, 0.05, 0.12) * fbm(p * 3.0 + t * 0.01) * (1.0 - radial) * 0.35;

    // vignette + dither
    let pp = (2.0 * frag.xy - res) / res.y;
    col *= clamp(1.0 - 0.35 * dot(pp * 0.4, pp * 0.4), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Arm tightness", min: 1.0, max: 8.0, def: 4.0 },
        super::EffectParam { name: "Rotation speed", min: 0.0, max: 2.0, def: 0.7 },
        super::EffectParam { name: "Brightness", min: 0.1, max: 2.5, def: 1.2 },
        super::EffectParam { name: "Dust lanes", min: 0.0, max: 1.5, def: 0.8 },
    ],
};