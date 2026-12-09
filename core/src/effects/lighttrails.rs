//! LIGHT TRAILS — long-exposure highway at night: streams of headlight (white-amber)
//! and taillight (red) streaks race across depth-layered lanes over wet asphalt,
//! with soft bokeh halos and a faint rain sheen. Pure per-pixel gaussian math.

pub const EFFECT: super::Effect = super::Effect {
    id: "lighttrails",
    name: "Light Trails",
    description: "Long-exposure traffic streaks racing over wet asphalt in layered lanes.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=traffic density y=speed z=trail length w=glow
    p1: vec4<f32>,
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
    let tlen   = clamp(u.p0.z, 0.05, 1.0);    // streak length fraction of screen
    let glowk  = max(u.p0.w, 0.05);

    // wet asphalt base with a subtle perspective sheen toward the bottom
    var col = mix(vec3<f32>(0.010, 0.011, 0.016), vec3<f32>(0.020, 0.018, 0.026), smoothstep(-1.0, 0.6, p.y));
    col += vec3<f32>(0.03, 0.015, 0.02) * exp(-abs(p.y + 0.9) * 2.0);   // horizon sodium haze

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

        // vehicles on this lane: spaced cells scrolling with the flow
        let spacing = mix(2.4, 4.6, hash11(fi * 7.9)) / dens;
        let xw = p.x - t * vbase;
        let vcell = floor(xw / spacing);

        for (var k = 0; k < 3; k++) {           // up to 3 cars per visible cell neighborhood
            let fk = f32(k) - 1.0;
            let vid = vcell + fk;
            let hv = hash12(vec2<f32>(vid, fi * 13.7));
            if (hv < mix(0.85, 0.4, dens / 8.0)) { continue; }           // density gate

            // car position within its slot + streak stretching behind it
            let slot_cx = (vid + 0.5 + (hv - 0.5) * 0.6) * spacing;      // world x of the car
            let streak_len = tlen * spacing * mix(1.2, 3.4, hash12(vec2<f32>(vid, fi)));
            // trail extends BACKWARD from the car (opposite of travel dir);
            // measure in WORLD coords so scrolled cars stay locked to their lanes
            let rel = xw - slot_cx;                                       // world-space offset
            let behind = -rel * dir;                                      // >0 behind the car
            let in_streak = step(0.0, behind) * step(behind, streak_len);

            // vertical profile: thin bright core + halo, thickness by depth
            let thick = mix(0.015, 0.05, lane_depth);
            let dv = abs(p.y - (lane_y + sin(vid * 2.7) * 0.03));
            let core = exp(-pow(dv / thick, 2.0) * 2.2);
            let halo = exp(-pow(dv / (thick * 4.0), 2.0)) * 0.35;

            // brightness falls off along the streak (long exposure fade-out)
            let fade = pow(1.0 - clamp(behind / max(streak_len, 1e-4), 0.0, 1.0), 1.6);
            var bright = (core + halo) * in_streak * fade;

            // lead car gets a hot head dot
            let head = exp(-pow(length(vec2<f32>(rel * 1.4, dv)) / (thick * 1.6), 2.0));
            bright += head * 1.8;

            var tint: vec3<f32>;
            if (is_tail) {
                tint = mix(vec3<f32>(1.0, 0.06, 0.05), vec3<f32>(1.0, 0.45, 0.25), head); // red tail -> orange head glow
            } else {
                tint = mix(vec3<f32>(1.0, 0.85, 0.55), vec3<f32>(0.9, 0.95, 1.0), head);  // amber -> white-blue heads
            }
            col += tint * bright * glowk * lane_depth;
        }
    }

    // simple bottom sheen band so trails feel reflected in wet asphalt
    let sheen = exp(-abs(p.y + 0.78) * 5.0) * (0.10 + 0.06 * sin(t * 0.8));
    col += vec3<f32>(0.35, 0.10, 0.08) * sheen;

    // rain speen: faint diagonal drizzle streaks
    let rain = hash12(vec2<f32>(floor(frag.x * 0.5 + frag.y * 0.2), floor(frag.y * 0.06 - t * 40.0)));
    col += vec3<f32>(0.03) * step(0.994, rain);

    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.75, 1.0)));
    col *= mix(0.6, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Traffic density", min: 1.0, max: 8.0, def: 4.0 },
        super::EffectParam { name: "Speed", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Trail length", min: 0.05, max: 1.0, def: 0.5 },
        super::EffectParam { name: "Glow", min: 0.2, max: 2.5, def: 1.0 },
    ],
};
