//! HYPERSPACE v2 — wormhole / warp-drive tunnel flight. Not a flat starfield:
//! the camera sits inside a twisting tube of light. Streaks stream past with
//! angular swirl that tightens toward the vanishing point, a nebula skin wraps
//! the tunnel walls, Doppler pushes blue-white at the core, and the Accent knob
//! re-tints the whole drive from ice-blue through magenta to emerald.

pub const EFFECT: super::Effect = super::Effect {
    id: "hyperspace",
    name: "Wormhole Drive",
    description:
        "Flight through a twisting wormhole tube — streaming light streaks, nebula walls, accent-tinted core.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=warp speed y=swirl z=streak density w=accent (0..5)
    p1: vec4<f32>, // x=tunnel radius feel, y=nebula amount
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

// Six named accents; indices clamp into this range.
const ACCENT_COUNT: f32 = 6.0;

// Accent ramps per named accent index (slots: 0 = core glow, 1 = wall/streak tint).
fn accent_rgb(i: i32, slot: i32) -> vec3<f32> {
    // slots: 0 = core glow, 1 = wall/streak tint
    if (i == 0) { if (slot == 0) { return vec3<f32>(0.75, 0.90, 1.00); } return vec3<f32>(0.25, 0.45, 0.85); } // ice
    if (i == 1) { if (slot == 0) { return vec3<f32>(1.00, 0.75, 0.95); } return vec3<f32>(0.75, 0.15, 0.60); } // magenta
    if (i == 2) { if (slot == 0) { return vec3<f32>(0.80, 1.00, 0.85); } return vec3<f32>(0.15, 0.70, 0.40); } // emerald
    if (i == 3) { if (slot == 0) { return vec3<f32>(1.00, 0.85, 0.60); } return vec3<f32>(0.85, 0.45, 0.10); } // amber
    if (i == 4) { if (slot == 0) { return vec3<f32>(0.85, 0.80, 1.00); } return vec3<f32>(0.45, 0.30, 0.90); } // violet
    if (slot == 0) { return vec3<f32>(1.00, 0.65, 0.60); } return vec3<f32>(0.80, 0.15, 0.20);                  // crimson
}

fn accent_core(pal: f32) -> vec3<f32> {
    let lo = i32(floor(pal));
    let hi = min(lo + 1, i32(ACCENT_COUNT) - 1);
    return mix(accent_rgb(lo, 0), accent_rgb(hi, 0), pal - floor(pal));
}
fn accent_wall(pal: f32) -> vec3<f32> {
    let lo = i32(floor(pal));
    let hi = min(lo + 1, i32(ACCENT_COUNT) - 1);
    return mix(accent_rgb(lo, 1), accent_rgb(hi, 1), pal - floor(pal));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;   // y in [-1,1], x aspect-scaled

    let t      = u.time;
    let speed  = max(u.p0.x, 0.0);           // warp multiplier
    let swirl  = clamp(u.p0.y, 0.0, 2.0);    // tube twist
    let dens   = clamp(u.p0.z, 0.5, 4.0);    // streak density
    let accent = clamp(u.p0.w, 0.0, ACCENT_COUNT - 1.0);
    let radius = max(u.p1.x, 0.35);          // tunnel throat (smaller = wider feel)

    let core_tint = accent_core(accent);
    let wall_tint = accent_wall(accent);

    // Polar coords around the vanishing point; slight drift so it feels flown, not pinned.
    let drift = vec2<f32>(sin(t * 0.11) * 0.16, cos(t * 0.09) * 0.12);
    var q = p - drift;
    let r = max(length(q), 1e-4);
    let ang = atan2(q.y, q.x);

    // ---- depth: 1/r is the classic tunnel coordinate; motion flows OUTWARD (toward viewer) ----
    let depth = 0.35 / r + t * speed * 1.6;          // grows with time => streaks rush outward

    // ---- swirl: twist angle more tightly near the throat, relaxing outside ----
    let twist = ang + swirl * (3.2 / (r * 2.2 + 0.3)) + swirl * t * 0.25;

    // ---- tunnel-wall nebula skin (fbm stretched along depth => long smears) ----
    // The angular coordinate must be sampled periodically: `ang` from atan2 jumps by
    // -2*pi across the ray left of the vanishing point, and feeding raw twist into fbm
    // made noise values differ on either side of that ray => a hard rectangular cutoff
    // along the left edge. Both components now carry trig functions of twist (a closed
    // loop in noise space, ~2*pi*1.7 units per revolution — same density as before),
    // with depth streamed in as an offset so the walls still smear and rush outward.
    let wall_uv = vec2<f32>(cos(twist) * 1.7 + depth * 0.21,
                            sin(twist) * 1.7 - depth * 0.13);
    let neb = fbm(wall_uv * 1.6 + vec2<f32>(0.0, t * speed * 0.08));
    let neb2 = fbm(wall_uv * 4.0 - vec2<f32>(t * 0.05, 0.0));

    // ---- streaming streaks: hashed angular lanes x depth bands, stretched radially ----
    // The lane coordinate carries a depth-proportional phase: as depth streams outward
    // the lanes rotate => every streak corkscrews along the tube wall (the wormhole cue).
    var streak = 0.0;
    // Integer lane count so one full revolution spans exactly `lanes` cells in lane_f;
    // together with the wrapped hash below this makes lane identity (and therefore
    // brightness/phase) identical on both sides of the atan2 branch cut — no seam ray.
    let lanes = max(round(dens * 26.0), 8.0);             // angular lane count around the tube
    let lane_f = (twist / 6.28318 + depth * 0.055 * swirl) * lanes;
    let lane_raw = floor(lane_f);
    let la = fract(lane_f) - 0.5;
    // wrap the lane index into [0, lanes) so ids match across the ±pi cut (pmod for negatives)
    let lane = lane_raw - lanes * floor(lane_raw / lanes);
    let lh = hash11(lane * 7.13 + 3.1);               // per-lane brightness/phase

    // streak exists on ~40% of lanes; position within depth cycles fast outward
    if (lh > 0.6) {
        let cyc = fract(depth * (0.5 + lh) + lh * 7.0);         // 0..1 along the tube
        // radial stretch: brightness peak that lengthens with speed
        let stretch = mix(0.13, 0.52, clamp(speed * 0.4, 0.0, 1.0));
        let s = smoothstep(stretch, 0.0, abs(cyc - 0.5))         // along-depth profile
              * smoothstep(0.30, 0.02, abs(la));                 // across-lane thinness
        streak = s * mix(0.4, 1.6, hash11(lane * 3.7));
    }

    // ---- compose ----
    let throat_glow = exp(-r * 8.0 / radius) * 1.2;                 // tight core at the vanishing point
    let wall_shape = pow(clamp(neb * 0.62 + neb2 * 0.34 - 0.12, 0.0, 1.0), 1.5) * 1.7;
    // faceted tube feel: faint angular banding on the wall
    let facets = 0.85 + 0.15 * sin(twist * 9.0);
    let wall_light = wall_shape * facets * smoothstep(0.10, 0.75, r);      // walls brighter away from core

    var col = vec3<f32>(0.004, 0.005, 0.012);                       // deep space base
    col += wall_tint * wall_light * (0.5 + 0.9 * speed * 0.25);     // nebula tube walls
    col += mix(wall_tint, vec3<f32>(1.0), 0.35) * streak;           // streaming streaks
    col += mix(core_tint, vec3<f32>(1.0), 0.35) * throat_glow * (1.1 + 0.5 * sin(t * 2.2));

    // Doppler: inner region shifts toward blue-white hot, outer keeps accent hue
    let dop = smoothstep(0.7, 0.05, r);
    col += vec3<f32>(0.80, 0.88, 1.0) * pow(dop, 4.0) * (0.22 + throat_glow * 0.6);

    // subtle radial motion-blur feel: fade the very outer rim (tunnel mouth darkness)
    col *= smoothstep(2.3, 0.9, r * radius + 0.55) * 0.92 + 0.08;

    // faint grain so gradients don't band on OLED
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Warp speed", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Swirl", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Streak density", min: 0.5, max: 4.0, def: 1.6 },
        super::EffectParam { name: "Accent", min: 0.0, max: 5.0, def: 0.0 },
        super::EffectParam { name: "Throat radius", min: 0.35, max: 2.0, def: 1.0 },
    ],
};
