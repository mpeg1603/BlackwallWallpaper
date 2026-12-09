//! SEARCHLIGHT — volumetric beams sweeping a rain-soaked city night: cones of
//! light rotate from fixed rooftops, scattering off fog layers and rain streaks;
//! where a beam crosses wet ground it leaves a moving pool of glow. Silhouette
//! skyline anchors the scene at the bottom.

pub const EFFECT: super::Effect = super::Effect {
    id: "searchlight",
    name: "Searchlights",
    description: "Volumetric beams sweeping fog and rain over a dark city silhouette.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=beam count y=sweep speed z=fog density w=beam width
    p1: vec4<f32>, // x=rain amount y=tint (cool..warm)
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
        q = q * 2.05 + vec2<f32>(16.9, 8.2);
        amp *= 0.5;
    }
    return sum;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                              // flip: skyline sits at screen bottom, beams sweep the sky
    let t = u.time;

    let n_beams = i32(clamp(u.p0.x, 1.0, 6.0));
    let sweep   = clamp(u.p0.y, 0.0, 2.5);
    let fogk    = clamp(u.p0.z, 0.0, 1.5);
    let bw      = max(u.p0.w, 0.2) * 0.14;      // beam half-angle ~ width knob
    let raink   = clamp(u.p1.x, 0.0, 1.5);
    let warm    = clamp(u.p1.y, 0.0, 1.0);

    let beam_tint = mix(vec3<f32>(0.75, 0.85, 1.0), vec3<f32>(1.0, 0.9, 0.7), warm);
    let sky_top   = mix(vec3<f32>(0.010, 0.014, 0.030), vec3<f32>(0.030, 0.018, 0.014), warm * 0.6);
    var col = sky_top;

    // low city haze band
    col += beam_tint * 0.05 * exp(-abs(p.y + 0.55) * 2.4) * fogk;

    // ---- beams: origins along a rooftop line, each sweeps a fan around vertical ----
    for (var bi = 0; bi < 6; bi++) {
        if (bi >= n_beams) { break; }
        let fi = f32(bi);

        // origin perched on the skyline strip near y=-0.5..-0.3, spread across width
        let ox = mix(-1.4, 1.6 * max(res.x / res.y, 1.0) - 1.6, hash11(fi * 9.7)) ;
        let oy = mix(-0.52, -0.34, hash11(fi * 5.1));

        // sweep angle: oscillates around straight-up with per-beam phase/rate
        let ang = sin(t * sweep * mix(0.18, 0.34, hash11(fi * 7.3)) + fi * 2.4) ;
        // direction of the beam (unit), ang=0 => straight up (+y in screen space is down? we use y-up coords here since p.y in [-1,1] with frag.y from bottom... engine gives y-down; keep math symmetric anyway)
        let dir = normalize(vec2<f32>(sin(ang), 1.0));

        // vector from origin to fragment
        var rel = p - vec2<f32>(ox, oy);

        // project onto beam axis: d_along > 0 means in front of the light
        let along = dot(rel, dir);
        if (along < 0.0) { continue; }
        // perpendicular distance from axis
        var perp = rel - dir * along;
        let pd = length(perp);

        // cone spread grows with distance; brightness falls off along the throw
        let cone_r = bw * along + 0.015;
        var beam = smoothstep(cone_r, cone_r * 0.25, pd) ;

        // fog layers modulate the shaft (fbm drifting through it)
        let fn1 = fbm(vec2<f32>(p.x * 2.2 + t * 0.04, p.y * 3.0 - t * 0.02));
        beam *= mix(0.55, 1.35, fn1) * fogk;

        // inverse-ish distance falloff keeps the lamp end hot
        beam *= 1.0 / (1.0 + along * along * 0.9);

        // flicker of the arc lamps
        beam *= 0.92 + 0.08 * sin(t * 47.0 + fi * 13.0);

        col += beam_tint * beam;

        // bright lamp flare at the origin
        let lamp = exp(-length(rel) * 55.0);
        col += mix(beam_tint, vec3<f32>(1.0), 0.6) * lamp * 1.4;

        // ground pool where the beam axis hits the wet street (y ~ -0.85 plane approx)
        let hit_t = (-0.85 - oy) / max(dir.y, 0.2);
        if (hit_t > 0.0 && p.y < -0.55) {
            let hx = ox + dir.x * hit_t;
            let pool = exp(-pow(abs(p.x - hx) / mix(0.10, 0.30, bw * 8.0), 2.0)) ;
            col += beam_tint * pool * exp((p.y + 0.95) * 4.0) * 0.35;
        }
    }

    // ---- rain streaks: thin falling dashes modulated by fog light ----
    if (raink > 0.02) {
        let rcell = vec2<f32>(floor(frag.x / 3.0), floor((frag.y + t * 460.0) / 26.0));
        let rh = hash12(rcell);
        if (rh > 1.0 - 0.05 * raink) {
            // brighter where the upper half of screen has beam light approximation: just tint by altitude haze
            col += vec3<f32>(0.35, 0.4, 0.5) * raink * smoothstep(-1.0, 0.6, p.y) * 0.5;
        }
    }

    // ---- skyline silhouette across the bottom (blocks with a few lit windows) ----
    let sx = p.x + 3.0;
    let bcell = floor(sx * 7.0);
    let bhgt = mix(-0.62, -0.38, hash11(bcell * 3.3));
    if (p.y < bhgt) {
        col *= 0.05;                                     // near-black buildings
        let wrow = floor((bhgt - p.y) * 40.0);
        let wlit = hash12(vec2<f32>(bcell * 7.0 + floor(sx * 42.0), wrow));
        let wcol_id = floor(sx * 42.0);
        if (wlit > 0.86 && fract(wcol_id * 0.5) < 0.5) {
            col += vec3<f32>(1.0, 0.75, 0.35) * 0.5 * step(hash12(vec2<f32>(wlit * 91.0, floor(t * 0.05))), 0.7);
        }
    }

    let vig = smoothstep(2.6, 0.8, length(p * vec2<f32>(0.74, 1.0)));
    col *= mix(0.55, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Beam count", min: 1.0, max: 6.0, def: 4.0 },
        super::EffectParam { name: "Sweep speed", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Fog density", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Beam width", min: 0.2, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Rain", min: 0.0, max: 1.5, def: 0.6 },
        super::EffectParam { name: "Tint (cool-warm)", min: 0.0, max: 1.0, def: 0.25 },
    ],
};
