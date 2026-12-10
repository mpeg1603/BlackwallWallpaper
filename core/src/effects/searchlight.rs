//! SEARCHLIGHT — volumetric beams sweeping a rain-soaked night city beneath a
//! hazy moon. Each cone is anchored to one specific tower: its origin is sampled
//! from the *same* `roof_top()` function that draws the near skyline, so lamps sit
//! exactly on their rooftop at every sweep angle and time. Three drifting layers of
//! rain streaks catch the city glow in front of the fog; the skyline itself is a
//! depth stack — hazed far towers behind the beams, crisp dark towers in front —
//! with per-tower width/height/profile variation (setbacks, spires) and gaps.

pub const EFFECT: super::Effect = super::Effect {
    id: "searchlight",
    name: "Searchlights",
    description: "Volumetric beams sweeping fog and lit rain over a layered night skyline beneath a hazy moon.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=beam count y=sweep speed z=moon brightness w=rain amount
    p1: vec4<f32>, // x=fog density y=skyline depth z=beam width w=tint (cool..warm)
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

// ---- Skyline primitives -------------------------------------------------------
// Every layer is a row of tower cells; within each cell the tower occupies a
// fraction of the width (so real sky gaps appear between towers) and its top is
// base + hashed height, optionally with a setback crown or a spire. The beam
// origins sample `roof_top()`/`tower_cover()` for the NEAR layer parameters —
// identical calls that paint the silhouettes below — which is what locks each
// lamp to its rooftop.

fn tower_frac(cell: f32) -> f32 {           // width of the tower inside its cell (0..1)
    return mix(0.58, 0.9, hash11(cell * 17.7 + 5.1));
}

fn roof_top(sx: f32, scw: f32, base: f32, hh: f32, prate: f32) -> f32 {
    let cell = floor(sx / scw);
    let fx = sx / scw - cell;
    var h = base + hh * hash11(cell * 3.7 + prate * 91.3);
    let pr = fract(prate * 57.0 + cell * 13.17);
    if (pr < 0.24 && fx > 0.26 && fx < 0.74) {        // setback: narrower crown storey
        h += hh * 0.45;
    } else if (pr > 0.8 && fx > 0.36 && fx < 0.64) {  // spire tip toward cell-center ridge
        h += hh * 1.1 * max(0.0, 1.0 - abs(fx - 0.5) / 0.14);
    }
    return h;
}

fn tower_cover(sy: f32, sx: f32, scw: f32, base: f32, hh: f32, prate: f32) -> f32 {
    let cell = floor(sx / scw);
    let fx = sx / scw - cell;
    if (fx > tower_frac(cell)) { return 0.0; }        // sky gap beside the tower
    return step(sy, roof_top(sx, scw, base, hh, prate));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                              // y-up: skyline sits at screen bottom
    let t = u.time;

    let n_beams = i32(clamp(u.p0.x, 1.0, 6.0));
    let sweep   = clamp(u.p0.y, 0.0, 2.5);
    let moonk   = clamp(u.p0.z, 0.0, 1.5);
    let raink   = clamp(u.p0.w, 0.0, 1.5);
    let fogk    = clamp(u.p1.x, 0.2, 2.0);
    let depth   = clamp(u.p1.y, 0.4, 1.6);   // skyline density/depth knob
    let bw      = max(u.p1.z, 0.3) * 0.14;   // beam cone spread knob
    let warm    = clamp(u.p1.w, 0.0, 1.0);

    let beam_tint = mix(vec3<f32>(0.75, 0.85, 1.0), vec3<f32>(1.0, 0.9, 0.7), warm) * fogk;
    // aerial perspective: the sky glows toward the horizon and around the moon
    let sky_haze = mix(vec3<f32>(0.055, 0.068, 0.105), vec3<f32>(0.10, 0.072, 0.06), warm * 0.5);
    var col = mix(vec3<f32>(0.012, 0.016, 0.034), vec3<f32>(0.030, 0.020, 0.018), warm * 0.5);

    // ---- moon: soft glowing disc with halo in the upper-left sky ----
    let mp = vec2<f32>(-0.74, 0.60);
    let mdv = p - mp;
    let md = length(mdv);
    // moonlight motivates the scene lighting: gentle lift over its hemisphere
    col += vec3<f32>(0.045, 0.055, 0.075) * exp(-md * 0.65) * moonk;
    if (moonk > 0.01 && md < 0.85) {
        // cloud wisps drifting across the disc carve faint shadow lanes
        let wisp = fbm(vec2<f32>(p.x * 2.4 + t * 0.05, p.y * 6.0));
        let occl = mix(1.0, smoothstep(0.35, 0.62, wisp), smoothstep(0.11, 0.04, md) * 0.7);
        // crater mottling so the disc is not a plain circle
        let mare = 0.88 + 0.12 * vnoise(mdv * 36.0);
        col += vec3<f32>(0.85, 0.88, 0.96) * smoothstep(0.058, 0.045, md) * occl * mare * (1.2 * moonk + 0.25);
        col += vec3<f32>(0.28, 0.34, 0.46) * exp(-md * 7.0) * occl * moonk;      // inner halo
    }

    // low city haze band hugging the rooftops
    col += beam_tint * 0.10 * exp(-abs(p.y + 0.52) * 3.0);

    let mw = max(res.x / res.y, 1.0);        // half-width in normalized coords
    let span = mw - 0.04;                    // anchor range: [-span, span]

    // near-layer building metrics (shared by beam anchoring and painting below)
    let scw  = mix(0.50, 0.26, clamp((depth - 0.4) / 1.2, 0.0, 1.0));
    let base = -0.80;
    let hh   = 0.48 * depth;

    // Background layers first: far and mid skylines. Beams and their lamp flares are
    // drawn AFTER these, so a beam base can never be undermined (painted over) by a
    // taller background silhouette — it always reads as seated on its near rooftop.
    // The near layer is painted last of all and clips the beam bases like real geometry.

    // ---- far skyline: hazed toward the sky color ----
    let fscw = scw * 1.7;
    if (tower_cover(p.y, p.x + 23.1, fscw, -0.88, hh * 0.55, 9.13) > 0.5) {
        let cellf = floor((p.x + 23.1) / fscw);
        var mcol = sky_haze * 0.6;                              // facade fades into haze
        let wcol = floor(((p.x + 23.1) / fscw - cellf) * 24.0);
        let wlit = hash12(vec2<f32>(cellf * 5.1 + wcol, floor((-0.88 - p.y) * 26.0)));
        let parity = (wcol + cellf) - 2.0 * floor((wcol + cellf) * 0.5);
        if (wlit > 0.9 && parity < 1.0) {                             // a few dim windows
            mcol = mix(mcol, vec3<f32>(0.75, 0.68, 0.5), 0.14);
        }
        col = mix(col, mcol, 0.82);                             // aerial perspective blend
    }

    // ---- mid skyline: partially hazed, own window rhythm per building ----
    let mscw = scw * 1.3;
    if (tower_cover(p.y, p.x + 7.9, mscw, -0.86, hh * 0.85, 6.71) > 0.5) {
        let cellm = floor((p.x + 7.9) / mscw);
        var mcol = sky_haze * mix(0.5, 0.72, hash11(cellm * 4.3));   // per-building haze tint
        let wcol = floor(((p.x + 7.9) / mscw - cellm) * mscw * 44.0);
        let wrow = floor((-0.86 - p.y) * 38.0);
        let wdens = hash11(cellm * 2.3);
        let wlit = hash12(vec2<f32>(cellm * 7.3 + wcol, wrow));
        if (wlit > mix(0.95, 0.9, wdens)) {
            // cool offices vs warm homes, decided per building
            let wc = mix(vec3<f32>(1.0, 0.74, 0.4), vec3<f32>(0.6, 0.78, 1.0), step(0.5, hash11(cellm * 9.7)));
            mcol = mix(mcol, wc * sky_haze * 3.4, 0.3);          // hazed window glow
        }
        col = mix(col, mcol, 0.62);
    }

    // ---- beams: each anchored to one near-layer rooftop ----
    for (var bi = 0; bi < 6; bi++) {
        if (bi >= n_beams) { break; }
        let fi = f32(bi);

        // golden-ratio spread across the width, snapped inside a tower cell so the
        // anchor always lands on a building face, never in a sky gap
        let tx = -span + 2.0 * span * fract(0.15 + fi * 0.6180339);
        let bcell = floor(tx / scw);
        let ox = (bcell + tower_frac(bcell) * 0.45) * scw;

        // ORIGIN LOCK: the roof height comes from the very function that paints
        // this layer's silhouette further down — no independent drift possible.
        let oy = roof_top(ox, scw, base, hh, 3.7);

        let ang = sin(t * sweep * mix(0.18, 0.34, hash11(fi * 7.3)) + fi * 2.4) * 0.9;
        let dir = normalize(vec2<f32>(sin(ang), cos(ang)));   // straight up at ang=0

        var rel = p - vec2<f32>(ox, oy);
        let along = dot(rel, dir);
        if (along < 0.0) { continue; }
        var perp = rel - dir * along;
        let pd = length(perp);

        // cone spread grows with distance; brightness falls off along the throw
        let cone_r = bw * along + 0.015;
        var beam = smoothstep(cone_r, cone_r * 0.25, pd);

        // fog layers modulate the shaft (fbm drifting through it)
        let fn1 = fbm(vec2<f32>(p.x * 2.2 + t * 0.04, p.y * 3.0 - t * 0.02));
        beam *= mix(0.55, 1.35, fn1);

        // inverse-ish distance falloff keeps the lamp end hot
        beam *= 1.0 / (1.0 + along * along * 0.7);

        // flicker of the arc lamps
        beam *= 0.92 + 0.08 * sin(t * 47.0 + fi * 13.0);

        col += beam_tint * beam;

        // bright lamp flare exactly at the rooftop origin (drawn after far/mid so a
        // taller background tower can never undermine it — see layer order above)
        let lamp = exp(-length(rel) * 55.0);
        col += mix(beam_tint, vec3<f32>(1.0), 0.6) * lamp * 1.4;
    }

    // ---- rain: three drifting layers of lit streaks catching city glow ----
    if (raink > 0.02) {
        for (var li = 0; li < 3; li++) {
            let fl = f32(li);
            let fall  = mix(470.0, 780.0, hash11(fl * 5.3));       // px/s in frag space
            let cellh = mix(20.0, 32.0, hash11(fl * 9.1));         // streak length
            let windx = mix(-40.0, -12.0, hash11(fl * 2.9));       // slant px/s
            let cx = frag.x + windx * t;
            let cy = frag.y + fall * t;
            let rcell = vec2<f32>(floor(cx / 4.0), floor(cy / cellh)) + fl * 71.3;
            let rh = hash12(rcell);
            if (rh < raink * mix(0.034, 0.06, hash11(fl * 3.7))) {
                var lq = vec2<f32>(fract(cx / 4.0), fract(cy / cellh));
                // streak: thin near-vertical dash with a slight wind lean
                let sxo = (lq.x - 0.5) * 0.7 + (lq.y - 0.5) * 0.18;
                var streak = smoothstep(0.14, 0.02, abs(sxo))
                           * smoothstep(0.02, 0.3, lq.y) * smoothstep(1.0, 0.65, lq.y);
                // brighter near the city glow (lower sky), dimmer up in the dark
                let lit = mix(0.45, 1.0, hash11(rh * 971.3 + fl))
                        * (0.45 + 0.55 * exp((p.y + 0.9) * 1.3));
                col += vec3<f32>(0.6, 0.68, 0.85) * streak * lit * raink * mix(0.26, 0.6, fl / 2.0);
            }
        }
    }

    // ---- near skyline: dark crisp towers painted last (occlude beam bases) ----
    if (tower_cover(p.y, p.x, scw, base, hh, 3.7) > 0.5) {
        let celln = floor(p.x / scw);
        let fx = p.x / scw - celln;
        // facade value varies per building so neighbours never merge into one mass
        col = vec3<f32>(0.016, 0.019, 0.03) * mix(0.75, 1.6, hash11(celln * 5.9));

        // window grid: per-building density and light color via cell hashes
        let wcol = floor(fx / tower_frac(celln) * 40.0);          // columns inside the tower
        let wrow = floor((-base - p.y) * mix(32.0, 50.0, hash11(celln * 8.2)));
        let wdens = hash11(celln * 1.9);
        let wlit = hash12(vec2<f32>(celln * 7.3 + wcol, wrow));
        if (wlit > mix(0.95, 0.86, wdens) && fx < tower_frac(celln) - 0.08) {
            let flick = step(hash12(vec2<f32>(celln + wcol * 3.0, floor(t * 0.07))), 0.8);
            let wc = mix(vec3<f32>(1.0, 0.74, 0.36),              // warm homes
                         vec3<f32>(0.62, 0.8, 1.0),               // cool offices
                         step(0.55 + wdens * 0.3, hash11(celln * 2.7)));
            col += wc * mix(0.4, 0.85, hash11(wcol * 3.1)) * flick;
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
        super::EffectParam { name: "Moon brightness", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Rain", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Fog density", min: 0.2, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Skyline depth", min: 0.4, max: 1.6, def: 1.0 },
        super::EffectParam { name: "Beam width", min: 0.3, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Tint (cool-warm)", min: 0.0, max: 1.0, def: 0.25 },
    ],
};