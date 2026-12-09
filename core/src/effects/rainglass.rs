//! RAIN ON GLASS v2 — night city bokeh seen through a rain-speckled window.
//! Static droplets creep and slide DOWN under gravity (the old build drifted up),
//! runner drops accelerate down leaving beaded trails, every drop lens-refracts
//! the blurred city lights behind it with a specular pin-prick highlight.

pub const EFFECT: super::Effect = super::Effect {
    id: "rainglass",
    name: "Rain on Glass",
    description:
        "Droplets sliding down rain-speckled glass over night-city bokeh, each refracting the lights.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=drop density y=bokeh glow z=runners w=fall speed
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

// ---- night-city bokeh backdrop (screen-space, drifts very slowly) ----
fn city_bg(q: vec2<f32>, glow: f32) -> vec3<f32> {
    var col = vec3<f32>(0.008, 0.011, 0.022); // night sky base
    // Three parallax layers of defocused light blobs on jittered grids.
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let scale = mix(9.0, 22.0, hash11(fi * 7.7));
        let drift = vec2<f32>(t_drift(fi), t_drift(fi * 2.3) * 0.4);
        let g = q * scale + drift;
        let cell = floor(g);
        let f = fract(g) - 0.5;
        // up to 2 blobs per cell via two hashed sub-positions
        for (var k = 0; k < 2; k++) {
            let fk = f32(k);
            let h1 = hash12(cell + vec2<f32>(fi * 13.1, fk * 7.7));
            let h2 = hash12(cell * 1.7 + vec2<f32>(fk * 3.3, fi * 5.1));
            if (h1 > 0.68) {
                let pos = (vec2<f32>(h1, h2) - 0.5) * 0.8;
                let d = length(f - pos);
                let rad = mix(0.10, 0.26, hash12(cell + fk));
                // warm/cool city light selection
                let warmth = hash12(cell * 3.7 + fi);
                var tint = vec3<f32>(1.00, 0.62, 0.25);                    // sodium amber
                tint = mix(tint, vec3<f32>(0.35, 0.65, 1.00), step(0.62, warmth));   // cool window blue
                tint = mix(tint, vec3<f32>(1.00, 0.25, 0.30), step(0.86, warmth));   // tail-light red
                let twk = 0.75 + 0.25 * sin(u.time * (0.4 + h2) + h1 * 6.28); // slow twinkle
                // soft gaussian falloff: blobs merge into a glow field instead of hard discs
                let fall = exp(-(d * d) / (rad * rad) * 2.6);
                col += mix(tint, vec3<f32>(1.0), 0.22) * fall * twk * glow * mix(0.14, 0.5, h1);
            }
        }
    }
    // faint vertical building shading for depth
    col *= 0.82 + 0.18 * vnoise(vec2<f32>(q.x * 6.0, 0.5));
    return col;
}

fn t_drift(seed: f32) -> f32 { return u.time * mix(0.05, 0.14, hash11(seed * 3.1)) ; }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // Normalized coords: y up in [-1,1], x aspect-scaled. World "down" is -y.
    let p = (2.0 * frag.xy - res) / res.y;
    let t = u.time;

    let density  = clamp(u.p0.x, 4.0, 60.0);   // droplets across the height
    let glow     = max(u.p0.y, 0.05);          // bokeh brightness
    let runners  = clamp(u.p0.z, 0.0, 8.0);    // sliding drops count
    let fall_k   = clamp(u.p0.w, 0.2, 3.0);    // global fall-speed multiplier

    // Glass surface uv (slow parallax drift so the scene feels alive).
    var q = p * 0.5 + 0.5;                     // [0..1] space for bg lookup
    q += vec2<f32>(sin(t * 0.03) * 0.01, t * 0.004);

    // ================= static droplet field =================
    let grid = density;                        // cells across y
    var col_bg = city_bg(q, glow);

    let cg = p * vec2<f32>(grid / max(u.aspect, 0.5) * 0.5 + grid * 0.5, grid * 0.5);
    let cell = floor(cg);
    let local = fract(cg) - 0.5;               // [-0.5,0.5] within the cell

    let h_on   = hash12(cell + vec2<f32>(3.7, 9.1));
    let h_size = hash12(cell * 1.3 + 17.0);
    let h_pos  = hash12(cell * 2.1 + 5.0);
    let h_ph   = hash12(cell * 0.7 + 31.0);

    // Creep: every droplet slowly slides DOWN (negative y), stop-and-go via noise.
    let creep_phase = fract(t * mix(0.008, 0.05, h_ph) * fall_k + h_pos);
    let creep = select(0.7, creep_phase, creep_phase < 0.7);       // slide then rest
    var l = local;
    l.y += creep * 0.42 * step(0.5, h_on);      // shift sample point up => drop moves down

    let rad = mix(0.17, 0.42, h_size) * step(0.55, h_on);       // sparse wet cells
    let dn = length(l) / max(rad, 1e-4);

    if (dn < 1.0 && rad > 0.001) {
        // Lens refraction: sample the backdrop squeezed toward the drop center
        // and slightly inverted — reads as a real water sphere on glass.
        let dir = l / max(dn * rad, 1e-4);      // unit-ish radial direction
        let bend = dir * (1.0 - sqrt(max(1.0 - dn * dn, 0.0))) * 0.30;
        var rq = q + bend * vec2<f32>(-1.0, 1.0) * mix(0.05, 0.11, h_size);
        // gentle vertical flip inside the sphere for realism
        rq.y = q.y * 2.0 - (q.y + bend.y * 0.12);
        col_bg = city_bg(rq, glow * 1.12);

        // darker meniscus rim + bright specular pin-prick (upper-left light)
        col_bg *= 1.0 - 0.34 * smoothstep(0.70, 1.0, dn);
        // specular pin-prick only on the larger droplets (avoids confetti sparkle)
        if (h_size > 0.35) {
            col_bg += vec3<f32>(0.85, 0.92, 1.0) * pow(max(1.0 - length(l - vec2<f32>(-rad*0.3, rad*0.3)) / (rad*0.26), 0.0), 2.0) * 0.65;
        }
    }

    // ================= runner drops (big drops sliding down) =================
    for (var i = 0; i < 8; i++) {
        if (f32(i) >= runners) { break; }
        let fi = f32(i);
        let lane_x = mix(-u.aspect * 0.9, u.aspect * 0.9, hash11(fi * 13.7 + 4.2));
        let speed = mix(0.16, 0.34, hash11(fi * 5.1)) * fall_k;      // units/sec downward
        let seed = hash11(fi * 9.3);
        // Head position: falls from top (+1.2) to bottom (-1.2), looping with rest pauses.
        let cycle = fract(t * speed + seed);
        let head_y = 1.25 - cycle * 2.5;
        let wobble = sin(head_y * 9.0 + t * (1.5 + hash11(fi) * 2.0)) * 0.03 * (1.0 + hash11(fi*2.0));
        let head = vec2<f32>(lane_x + wobble, head_y);

        let r_head = mix(0.045, 0.075, hash11(fi * 3.3));
        var dvec = p - head;
        let dh = length(dvec) / r_head;
        if (dh < 1.0) {
            // big lensed drop with its own refraction + strong highlight
            let bend = (dvec / max(dh * r_head, 1e-4)) * (1.0 - sqrt(max(1.0 - dh*dh, 0.0))) * 0.5;
            col_bg = city_bg(q + bend * vec2<f32>(-1.0, 1.0) * 0.09, glow * 1.2);
            col_bg *= 1.0 - 0.3 * smoothstep(0.7, 1.0, dh);
            col_bg += vec3<f32>(0.95, 0.97, 1.0) * pow(max(1.0 - length(dvec - vec2<f32>(-r_head*0.3, r_head*0.3)) / (r_head*0.3), 0.0), 2.0);
        }

        // Trail ABOVE the head (it came from there): thin refracted streak with
        // beaded residual droplets — the classic "where the drop slid through".
        if (p.x > head.x - 0.05 && p.x < head.x + 0.05 && p.y > head.y) {
            let up = p.y - head.y;                       // distance above head
            let trail_len = 0.28 + 0.3 * hash11(fi * 7.9);
            if (up < trail_len) {
                let fade = 1.0 - up / trail_len;
                let wob2 = sin(p.y * 14.0 + fi * 6.0) * 0.012;
                // beads: quantize along the trail, keep hashed ones as mini drops
                let bead_y = floor(up * 46.0);
                let bh = hash12(vec2<f32>(bead_y, fi * 17.0));
                if (bh > 0.72) {
                    let bead = vec2<f32>(head.x + wob2, head.y + up - (bead_y + 0.5) / 90.0);
                    let bd = length(p - bead) / 0.024;
                    if (bd < 1.0) {
                        col_bg *= 1.25;                                       // bright bead core
                        col_bg += vec3<f32>(0.5, 0.55, 0.6) * pow(1.0 - bd, 2.0) * fade * 0.8;
                    }
                } else {
                    // wet sheen along the streak
                    col_bg += vec3<f32>(0.16, 0.18, 0.24) * fade * smoothstep(0.055, 0.0, abs(p.x - head.x - wob2));
                }
            }
        }
    }

    // ================= glass finish =================
    // faint grime so the "clean" areas aren't flat
    col_bg *= 0.94 + 0.06 * vnoise(p * 3.0);
    // cool grade + vignette
    col_bg *= vec3<f32>(0.92, 0.97, 1.06);
    let vig = smoothstep(2.6, 0.9, length(p * vec2<f32>(0.75, 1.0)));
    col_bg *= mix(0.55, 1.0, vig);

    return vec4<f32>(col_bg, 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Droplet density", min: 8.0, max: 60.0, def: 20.0 },
        super::EffectParam { name: "Bokeh glow", min: 0.1, max: 3.0, def: 1.1 },
        super::EffectParam { name: "Runners", min: 0.0, max: 8.0, def: 4.0 },
        super::EffectParam { name: "Fall speed", min: 0.2, max: 3.0, def: 1.0 },
    ],
};
