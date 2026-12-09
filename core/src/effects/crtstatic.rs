//! CRT STATIC — an old TV with a dying signal: full-frame snow, chroma fringes on
//! the noise, occasional sync-roll bands that shove rows sideways, and a slow hum bar.

pub const EFFECT: super::Effect = super::Effect {
    id: "crtstatic",
    name: "CRT Static",
    description: "Analog TV snow with chroma fringes, sync rolls and a crawling hum bar.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=snow amount y=roll intensity z=hum bar w=warmth
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let t = u.time;

    let snow_amt = clamp(u.p0.x, 0.0, 1.5);
    let roll     = clamp(u.p0.y, 0.0, 1.0);
    let hum      = clamp(u.p0.z, 0.0, 1.0);

    // ---- sync roll: rare windows where a band of rows lurches sideways ----
    let roll_slot  = floor(t * 0.7);
    let roll_phase = fract(t * 0.7);
    let rolling = step(1.0 - 0.35 * roll, hash11(roll_slot)) * (1.0 - smoothstep(0.0, 0.4, roll_phase));
    // the disturbed band sweeps down during a roll event
    let band_center = fract(roll_phase * 2.0) * 1.4 - 0.2;         // in screen-y fraction
    let fy = frag.y / res.y;
    let in_band = smoothstep(0.25, 0.0, abs(fy - band_center));
    var shift_x = rolling * in_band * (hash11(floor(frag.y * 0.15) + roll_slot) - 0.5) * res.x * 0.4 * roll;

    // sample coordinates (shifted rows read snow from a displaced column)
    var sp = vec2<f32>(frag.x + shift_x, frag.y);

    // ---- snow: per-pixel noise at native res, three decorrelated channels ----
    let frame = floor(t * 30.0);                                    // 30fps cadence like tape
    let n_r = hash12(sp + vec2<f32>(frame * 1.7, frame * 0.9));
    let n_g = hash12(sp * 1.01 + vec2<f32>(-frame * 1.3, frame * 2.1));
    let n_b = hash12(sp * 0.99 + vec2<f32>(frame * 2.7, -frame * 1.1));

    // analog softness: blend each channel with its neighbor below (poor-man's blur)
    let snow_r = mix(n_r, hash12(sp + vec2<f32>(0.0, 1.5) + frame), 0.35);
    let snow_g = mix(n_g, hash12(sp + vec2<f32>(0.0, 1.5) - frame * 0.7), 0.35);
    let snow_b = mix(n_b, hash12(sp + vec2<f32>(0.0, 1.5) + frame * 1.3), 0.35);

    // contrast shaping: mostly dark with hot specks (real snow isn't uniform gray)
    var lum = vec3<f32>(snow_r, snow_g, snow_b);
    lum = pow(lum, vec3<f32>(2.2)) * (0.4 + 1.6 * snow_amt);

    // warm/cool tint bias
    let warmth = clamp(u.p0.w, -1.0, 1.0) * 0.5 + 0.5;
    lum *= mix(vec3<f32>(0.85, 0.95, 1.1), vec3<f32>(1.1, 1.0, 0.85), warmth);

    // ---- ghost image: faint dark shapes drifting through the snow (a "channel") ----
    let ghost = sin(sp.x * 0.01 + t * 0.3) * sin(sp.y * 0.008 - t * 0.2)
              + 0.5 * sin((sp.x + sp.y) * 0.006 + t * 0.13);
    lum *= 0.75 + 0.25 * smoothstep(-0.4, 0.8, ghost);

    // ---- hum bar: slow bright horizontal band with soft edges ----
    let hum_y = fract(t * 0.05) * 1.3 - 0.15;
    let hb = exp(-pow((fy - hum_y) * res.y / (res.y * 0.06), 2.0));
    lum += vec3<f32>(0.10, 0.10, 0.11) * hb * hum;

    // ---- rolling disturbance brightens + displaces color ----
    lum.r += in_band * rolling * 0.08 * roll;
    lum.b -= in_band * rolling * 0.05 * roll;

    // scanlines + aperture-grille tint
    let sl = 0.82 + 0.18 * sin(frag.y * 3.14159);
    lum *= sl;
    let ag = fract(frag.x / 3.0);
    lum *= 0.94 + 0.06 * vec3<f32>(smoothstep(0.0, 1.0, ag), smoothstep(0.0, 1.0, abs(ag - 0.5) * 2.0), smoothstep(0.0, 1.0, 1.0 - ag));

    // rounded-corner shading (subtle CRT bulge vignette)
    let p = (2.0 * frag.xy - res) / res.y;
    let vig = clamp(1.0 - 0.45 * pow(dot(p * 0.42, p * 0.42), 1.3), 0.0, 1.0);
    lum *= vig;

    // flicker: whole-frame brightness wobble at low rate
    lum *= 0.96 + 0.04 * sin(t * 7.3) * hash11(floor(t * 5.0));

    return vec4<f32>(clamp(lum, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Snow amount", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Sync roll", min: 0.0, max: 1.0, def: 0.5 },
        super::EffectParam { name: "Hum bar", min: 0.0, max: 1.0, def: 0.6 },
        super::EffectParam { name: "Warmth", min: -1.0, max: 1.0, def: 0.2 },
    ],
};