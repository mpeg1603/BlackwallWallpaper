//! LIGHT TRAILS — long-exposure highway at night: hairline headlight (white-amber)
//! and taillight (red) streaks drift along depth-layered lanes over wet asphalt.
//! Thin cores with a faint halo, long tapered light-painted tails that ease in and
//! fade out softly; calm palette kept deliberately whisper-subtle. Pure gaussian math.

pub const EFFECT: super::Effect = super::Effect {
    id: "lighttrails",
    name: "Light Trails",
    description: "Hairline long-exposure light streaks, long tapering tails over wet asphalt.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=density y=speed z=trail length w=trail width
    p1: vec4<f32>, // x=brightness
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;
    let t = u.time;

    let dens   = clamp(u.p0.x, 1.0, 8.0);     // cars per lane-group multiplier
    let speed  = max(u.p0.y, 0.0);
    let tlen   = clamp(u.p0.z, 0.5, 2.6);     // streak length in units of lane spacing
    let twid   = clamp(u.p0.w, 0.5, 2.6);     // stroke width scale (hairline by default)
    let brt    = max(u.p1.x, 0.0);            // overall brightness
    // cell-scan radius guaranteeing every streak is fully evaluated at this pixel:
    // a car's slot sits inside its own spacing cell (+-0.3 jitter), so scanning K
    // cells each way covers trails up to (K + 0.2) spacings behind the car.
    let kscan  = i32(tlen * 1.25) + 1;

    // wet asphalt base with a subtle perspective sheen toward the bottom
    var col = mix(vec3<f32>(0.010, 0.011, 0.016), vec3<f32>(0.020, 0.018, 0.026), smoothstep(-1.0, 0.6, p.y));
    col += vec3<f32>(0.024, 0.012, 0.017) * exp(-abs(p.y + 0.9) * 3.4);   // horizon sodium haze (tightened)

    // ---- lanes: each has a y band, direction and vehicle cadence ----
    let lane_n = 7;
    for (var li = 0; li < 7; li++) {
        if (f32(li) >= f32(lane_n)) { break; }
        let fi = f32(li);
        let dir = select(-1.0, 1.0, hash11(fi * 3.7) > 0.5);       // half the lanes each way
        // taillights (red) recede one way, headlights (warm white) the other
        let is_tail = dir < 0.0;

        let lane_y = mix(-0.85, 0.75, hash11(fi * 9.1)) ;
        let lane_depth = mix(0.35, 1.0, hash11(fi * 5.3));               // near lanes bigger/faster
        let vbase = dir * (0.25 + lane_depth * 0.8) * speed;

        // hairline lanes: skip the whole car loop unless this pixel is near the line
        let wcore = mix(0.004, 0.011, lane_depth) * twid;
        if (abs(p.y - lane_y) > (wcore + 0.016) * 3.5 + 0.02) { continue; }

        // vehicles on this lane: spaced cells scrolling with the flow
        let spacing = mix(2.4, 4.6, hash11(fi * 7.9)) / dens;
        let xw = p.x - t * vbase;
        let vcell = floor(xw / spacing);

        for (var k = -kscan; k <= kscan; k++) {   // wide enough that tails never clip
            let vid = vcell + f32(k);
            let hv = hash12(vec2<f32>(vid, fi * 13.7));
            if (hv < mix(0.85, 0.4, dens / 8.0)) { continue; }           // density gate

            // car position within its slot + long light-painting tail behind it
            let slot_cx = (vid + 0.5 + (hv - 0.5) * 0.6) * spacing;      // world x of the car
            let streak_len = spacing * tlen * mix(0.7, 1.25, hash12(vec2<f32>(vid, fi)));
            // trail extends BACKWARD from the car (opposite of travel dir);
            // measure in WORLD coords so scrolled cars stay locked to their lanes
            let rel = xw - slot_cx;                                       // world-space offset
            let behind = -rel * dir;                                      // >0 behind the car

            // soft window on BOTH tails: eased start, power fade reaching exactly 0 —
            // no hard start/stop anywhere along the streak.
            let u = behind / max(streak_len, 1e-4);
            let win = smoothstep(0.0, 0.16, u) * pow(max(1.0 - u, 0.0), 1.55);

            // vertical profile: hairline bright core + faint soft halo on one crisp lane line
            let dv = abs(p.y - lane_y);
            let core = exp(-pow(dv / wcore, 2.0) * 1.9);
            let halo = exp(-pow(dv / (wcore + 0.016), 2.0)) * 0.14;

            // lead car: gentle warm bloom riding the same soft ease-in window —
            // one window shapes core, halo and head so no end ever pops abruptly
            let head = exp(-pow(length(vec2<f32>(rel * 1.3, dv)) / (wcore * 2.0), 2.0));
            var bright = win * (core + halo + head * 0.5);

            var tint: vec3<f32>;
            if (is_tail) {
                tint = mix(vec3<f32>(1.0, 0.06, 0.05), vec3<f32>(1.0, 0.45, 0.25), head); // red tail -> orange head glow
            } else {
                tint = mix(vec3<f32>(1.0, 0.85, 0.55), vec3<f32>(0.9, 0.95, 1.0), head);  // amber -> white-blue heads
            }
            col += tint * bright * brt * mix(0.7, 1.2, lane_depth);
        }
    }

    // simple bottom sheen band so trails feel reflected in wet asphalt
    let sheen = exp(-abs(p.y + 0.78) * 5.5) * (0.07 + 0.035 * sin(t * 0.6));
    col += vec3<f32>(0.35, 0.10, 0.08) * sheen;

    // rain sheen: sparse faint diagonal drizzle streaks
    let rain = hash12(vec2<f32>(floor(frag.x * 0.5 + frag.y * 0.2), floor(frag.y * 0.06 - t * 30.0)));
    col += vec3<f32>(0.024) * step(0.996, rain);

    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.75, 1.0)));
    col *= mix(0.6, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Density", min: 1.0, max: 8.0, def: 3.0 },
        super::EffectParam { name: "Speed", min: 0.0, max: 2.5, def: 0.7 },
        super::EffectParam { name: "Trail length", min: 0.5, max: 2.6, def: 1.5 },
        super::EffectParam { name: "Trail width", min: 0.5, max: 2.6, def: 1.0 },
        super::EffectParam { name: "Brightness", min: 0.0, max: 2.0, def: 0.7 },
    ],
};