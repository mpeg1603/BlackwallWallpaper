//! SEARCHLIGHT — volumetric beams sweeping a rain-soaked night city beneath a
//! hazy moon. Each cone is anchored to one specific tower: its origin is sampled
//! from the *same* `roof_top()` function that draws the near skyline, so lamps sit
//! exactly on their rooftop at every sweep angle and time. Rain falls DOWN in
//! static screen-space lanes — each lane with its own fall speed, drift lean and
//! drop size — gated by a slow fbm "storm cell" field so the sky alternates
//! between downpour patches and light drizzle instead of a uniform stream. The
//! skyline is a depth stack (hazed far towers behind the beams, crisp dark towers
//! in front) with per-tower profile variation — flat / setback / stepped / spired /
//! penthouse roofs plus rooftop clutter (antenna masts with blinking tips, water
//! tanks on legs, AC banks) — and every searchlight sits in a stylized mechanical
//! fixture: plinth, yoke struts, pivot drum, barrel that tracks the sweep angle,
//! and a counterweight stub.

pub const EFFECT: super::Effect = super::Effect {
    id: "searchlight",
    name: "Searchlights",
    description: "Volumetric beams sweeping fog and falling rain over a layered night skyline beneath a hazy moon.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    // Parameter slot map (engine buffer holds 16 f32 slots, p0..p3; params are
    // assigned in declaration order, so any future knob APPENDS into p2/p3 and
    // never shifts the mappings below):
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
// base + hashed height with a per-cell roof profile: flat, setback crown, stepped
// ziggurat, spire or side penthouse. The beam origins sample `roof_top()` /
// `tower_cover()` for the NEAR layer parameters — identical calls that paint the
// silhouettes below — which is what locks each lamp to its rooftop.

fn tower_frac(cell: f32) -> f32 {           // width of the tower inside its cell (0..1)
    return mix(0.58, 0.9, hash11(cell * 17.7 + 5.1));
}

fn roof_top(sx: f32, scw: f32, base: f32, hh: f32, prate: f32) -> f32 {
    let cell = floor(sx / scw);
    let fx = sx / scw - cell;
    var h = base + hh * hash11(cell * 3.7 + prate * 91.3);

    // per-cell profile pick (keyed by layer prate so stacked layers never align)
    let pr = fract(hash11(cell * 8.91 + prate * 57.3));
    if (pr < 0.34) {
        // FLAT roof — left as-is, the clutter pass adds parapets/tanks on top
    } else if (pr < 0.56) {
        // SETBACK: narrower crown storey, width varies per cell
        let cw = mix(0.17, 0.25, hash11(cell * 6.1 + 2.2));
        if (fx > 0.5 - cw && fx < 0.5 + cw) { h += hh * mix(0.32, 0.5, hash11(cell * 4.7)); }
    } else if (pr < 0.70) {
        // STEPPED ziggurat: two narrowing crowns
        if (fx > 0.30 && fx < 0.70) { h += hh * 0.26; }
        if (fx > 0.41 && fx < 0.59) { h += hh * 0.26; }
    } else if (pr < 0.86) {
        // SPIRE: slim mast-like tip toward the cell-center ridge
        let sh = mix(0.8, 1.3, hash11(cell * 9.3));
        h += hh * sh * max(0.0, 1.0 - abs(fx - 0.5) / 0.10);
    } else {
        // PENTHOUSE: mechanical block against the right side of the roof
        if (fx > mix(0.58, 0.66, hash11(cell * 3.9))) { h += hh * 0.24; }
    }
    return h;
}

fn tower_cover(sy: f32, sx: f32, scw: f32, base: f32, hh: f32, prate: f32) -> f32 {
    let cell = floor(sx / scw);
    let fx = sx / scw - cell;
    if (fx > tower_frac(cell)) { return 0.0; }        // sky gap beside the tower
    return step(sy, roof_top(sx, scw, base, hh, prate));
}

// Coverage of an axis-aligned box centred at the origin of q (soft edges).
fn box_cov(q: vec2<f32>, hw: f32, hh: f32) -> f32 {
    return smoothstep(hw + 0.004, hw - 0.002, abs(q.x))
         * smoothstep(hh + 0.004, hh - 0.002, abs(q.y));
}

// Coverage of a capsule (thick segment) a->b around point pp.
fn seg_cov(pp: vec2<f32>, a: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let pa = pp - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return smoothstep(r + 0.0035, r - 0.002, length(pa - ba * h));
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
        // whole floors go dark together (bands of unlit storeys), not per-window noise
        let fband_m = floor(wrow / mix(4.0, 9.0, hash11(cellm * 5.9)));
        let fdark_m = step(mix(0.55, 0.85, hash11(cellm * 8.7)), hash12(vec2<f32>(cellm * 3.1 + 9.4, fband_m)));
        let wlit = hash12(vec2<f32>(cellm * 7.3 + wcol, wrow));
        if (wlit > mix(0.95, 0.9, wdens) && fdark_m < 0.5) {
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

        let rel = p - vec2<f32>(ox, oy);

        // ---- stylized mechanical fixture, drawn before the cone so the shaft glow
        // rims its silhouette. Local frame: fx across the beam axis, fy along it.
        let side = vec2<f32>(-dir.y, dir.x);
        let fx_a = dot(rel, side);
        let fy_a = dot(rel, dir);
        var fixc = 0.0;   // fixture coverage 0..1 (dark ironwork)

        if (abs(fx_a) < 0.09 && fy_a > -0.06 && fy_a < 0.14) {
            // plinth: platform box straddling the roofline (world-aligned, does not tilt)
            fixc = max(fixc, box_cov(rel - vec2<f32>(0.0, 0.010), 0.034, 0.015));
            // pivot drum at the top of the yoke — the beam emerges from here
            let piv = vec2<f32>(0.0, 0.056);
            fixc = max(fixc, smoothstep(0.019, 0.0145, length(rel - piv)));
            // yoke struts converging from the plinth onto the drum
            fixc = max(fixc, seg_cov(rel, vec2<f32>(-0.026, 0.018), piv + vec2<f32>(-0.005, -0.004), 0.0048));
            fixc = max(fixc, seg_cov(rel, vec2<f32>( 0.026, 0.018), piv + vec2<f32>( 0.005, -0.004), 0.0048));
            // lamp barrel: short fat capsule along the sweep direction — tracks the beam
            fixc = max(fixc, seg_cov(rel, piv, piv + dir * 0.040, 0.0105));
            // counterweight stub jutting out behind the head (opposite the throw)
            fixc = max(fixc, seg_cov(rel, piv, piv - dir * 0.026, 0.0130));
        }

        let along = dot(rel, dir);
        if (along > 0.0) {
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
        }

        // bright lamp flare exactly at the rooftop origin (drawn after far/mid so a
        // taller background tower can never undermine it — see layer order above)
        let lamp = exp(-length(rel) * 55.0);
        col += mix(beam_tint, vec3<f32>(1.0), 0.6) * lamp * 1.4;

        // paint the fixture over glow: dark iron with a faint rim where it meets light
        if (fixc > 0.001) {
            col = mix(col, vec3<f32>(0.010, 0.012, 0.020), fixc);
            col += beam_tint * 0.20 * (fixc * (1.0 - fixc) * 4.0);   // glowing outline
        }
    }

    // ---- rain: three depth layers of FALLING streaks over static screen lanes ----
    // Lanes are fixed columns of screen space; each lane gets its own fall speed,
    // lean and drop size from hashes, and a slow fbm "storm cell" field drifts across
    // the sky gating density into downpour bursts vs light drizzle zones. Sampling
    // scrolls as `frag.y - fall*t`, so droplets travel DOWN the screen (frag y grows
    // downward) at varied velocities instead of an upward uniform stream.
    if (raink > 0.02) {
        for (var li = 0; li < 3; li++) {
            let fl = f32(li);
            let depthf = fl / 2.0;                       // 0 far .. 1 near layer

            // gust: cheap noise slowly bending each layer's lean and burst strength
            let gust = vnoise(vec2<f32>(p.x * 1.6 + t * 0.13, fl * 19.7));

            // shear px-per-px so lanes read as tilted; positive lean falls toward lower-left
            let lean = mix(0.05, 0.13, hash11(fl * 2.9)) * mix(0.7, 1.35, gust);
            let sx = frag.x + lean * (frag.y - res.y * 0.45);

            let colw = mix(7.0, 11.0, hash11(fl * 8.7)) * mix(1.0, 1.55, depthf);   // lane width px
            let lane = floor(sx / colw);
            let lseed = hash11(lane * 3.71 + fl * 51.7);

            // per-lane terminal velocity (screen-heights/s scaled to px) — the key
            // variety source: neighbouring columns of rain move at different speeds
            let fall = res.y * mix(0.5, 1.0, lseed) * mix(0.85, 1.2, hash11(fl * 5.3)) * mix(0.75, 1.3, depthf);

            // storm-cell field: drifting fbm patches of heavy rain vs drizzle
            let storm = fbm(vec2<f32>(frag.x * 0.0033 + t * 0.09, frag.y * 0.0026 - t * 0.05) + fl * 13.7);
            let burst = smoothstep(0.40, 0.80, storm);            // 0 drizzle .. 1 downpour

            let cellh = mix(20.0, 34.0, hash11(fl * 9.1)) * mix(0.85, 1.35, depthf);
            let cy = frag.y - fall * t;                            // MINUS => moves DOWN screen
            let rcell = vec2<f32>(lane, floor(cy / cellh)) + fl * 71.3;
            let rh = hash12(rcell);

            // density: raink knob × static per-lane sparsity × moving burst patches
            let dens = raink * mix(0.055, 0.105, hash11(fl * 3.7))
                     * mix(0.45, 1.20, hash11(lane * 9.13 + fl * 4.1))
                     * mix(0.30, 1.70, burst);

            if (rh < dens) {
                let ly = fract(cy / cellh);            // 0 top of cell .. 1 bottom (screen-down)
                let jpos = hash12(rcell + vec2<f32>(5.7, 91.3));    // dash start inside cell
                let lenf = mix(0.35, 0.72, hash12(rcell + vec2<f32>(17.3, 8.9)));   // dash length
                let yy = clamp((ly - jpos * (1.0 - lenf)) / max(lenf, 1e-3), 0.0, 1.0);

                // vertical profile: soft tail above, brighter leading head below —
                // reads as motion blur of a falling drop
                let vprof = smoothstep(0.0, 0.20, yy) * (0.30 + 0.70 * yy) * smoothstep(1.0, 0.80, yy);

                // horizontal profile: thickness varies per drop (drop size)
                let ax = abs(sx / colw - lane - 0.5);
                let wdrop = mix(0.06, 0.17, hash12(rcell + vec2<f32>(31.7, 3.9)))
                          * mix(0.85, 1.25, depthf) * mix(0.8, 1.2, burst);
                let hprof = smoothstep(wdrop, wdrop * 0.30, ax);

                let streak = vprof * hprof;
                if (streak > 0.003) {
                    // per-drop brightness × city-glow gradient (brighter low in the sky)
                    let ah = mix(0.45, 1.0, hash12(rcell + vec2<f32>(41.7, 63.1)));
                    let g = 0.40 + 0.60 * exp((p.y + 0.9) * 1.2);
                    let da = mix(0.30, 0.70, depthf);            // nearer layer brighter
                    let bb = mix(0.75, 1.15, burst);             // downpour sheets read denser
                    col += vec3<f32>(0.6, 0.68, 0.85) * streak * ah * g * da * bb * mix(0.7, 1.0, raink);
                }
            }
        }
    }

    // ---- near skyline: dark crisp towers painted last (occlude beam bases) ----
    if (tower_cover(p.y, p.x, scw, base, hh, 3.7) > 0.5) {
        let celln = floor(p.x / scw);
        let tf = tower_frac(celln);
        let fx = p.x / scw - celln;
        // facade value varies per building so neighbours never merge into one mass
        col = vec3<f32>(0.016, 0.019, 0.03) * mix(0.75, 1.6, hash11(celln * 5.9));

        // window grid: per-building density; whole storeys go dark in bands and a
        // few buildings sit completely black, so lit patterns vary building to
        // building instead of one uniform speckle everywhere
        let wcol = floor(fx / tf * 40.0);                        // columns inside the tower
        let wrow = floor((-base - p.y) * mix(32.0, 50.0, hash11(celln * 8.2)));
        let wdens = hash11(celln * 1.9);
        let fband = floor(wrow / mix(2.0, 6.0, hash11(celln * 9.4)));   // windows per dark-floor band
        let fdark = step(mix(0.45, 0.80, hash11(celln * 5.3)),
                         hash12(vec2<f32>(celln * 5.7 + 2.3, fband)));  // dark-floor bands vary per building
        let tower_dark = step(0.86, hash11(celln * 12.9));       // occasional unlit building
        let wlit = hash12(vec2<f32>(celln * 7.3 + wcol, wrow));
        if (wlit > mix(0.95, 0.86, wdens) && fx < tf - 0.08 && fdark < 0.5 && tower_dark < 0.5) {
            let flick = step(hash12(vec2<f32>(celln + wcol * 3.0, floor(t * 0.07))), 0.8);
            let wc = mix(vec3<f32>(1.0, 0.74, 0.36),              // warm homes
                         vec3<f32>(0.62, 0.8, 1.0),               // cool offices
                         step(0.55 + wdens * 0.3, hash11(celln * 2.7)));
            col += wc * mix(0.4, 0.85, hash11(wcol * 3.1)) * flick;
        }

        // roofline rim light: the top few pixels of every crown catch sky glow,
        // separating stacked silhouettes from the haze behind them
        let rtop = roof_top(p.x, scw, base, hh, 3.7);
        if (rtop - p.y < 0.006) { col += sky_haze * 0.45; }
    }

    // ---- rooftop clutter on the near skyline: masts, water tanks, AC banks ----
    // Painted after the facade so these read as silhouettes ABOVE the roofline
    // (they live outside tower_cover's body test) and in front of rain/beams.
    {
        let dcell = floor(p.x / scw);
        let dfx = p.x / scw - dcell;
        if (dfx < tower_frac(dcell)) {
            let above = p.y - roof_top(p.x, scw, base, hh, 3.7);   // >0: above the roof
            if (above > -0.002 && above < hh * 0.6) {
                let dh1 = hash11(dcell * 31.7 + 4.9);              // one structure type per cell
                var hit = 0.0;
                var hcol = vec3<f32>(0.010, 0.012, 0.018);

                if (dh1 < 0.30) {
                    // ANTENNA MAST with crossbars + blinking aviation tip light
                    let axf = 0.26 + 0.48 * hash11(dcell * 7.97);   // mast position in cell
                    let ah = hh * mix(0.24, 0.46, hash11(dcell * 3.31));
                    let xm = (dfx - axf) * scw;                     // normalized offset from mast
                    if (abs(xm) < 0.0055 && above < ah) { hit = 1.0; }
                    // crossbars
                    if (abs(above - ah * 0.62) < 0.004 && abs(xm) < 0.020) { hit = 1.0; }
                    if (abs(above - ah * 0.80) < 0.0035 && abs(xm) < 0.012) { hit = 1.0; }
                    col = mix(col, hcol, hit);
                    // red beacon blinking at the tip
                    let dtip = length(vec2<f32>(xm, above - ah));
                    if (dtip < 0.02 && above > ah * 0.85) {
                        let blink = 0.30 + 0.70 * max(0.0, sin(t * 2.1 + dcell * 2.7));
                        col += vec3<f32>(1.0, 0.10, 0.07) * smoothstep(0.011, 0.003, dtip) * blink;
                    }
                } else if (dh1 < 0.56) {
                    // WATER TANK on stilts: boxy body + two leg columns below
                    let tcf = 0.28 + 0.46 * hash11(dcell * 5.13);   // tank centre in cell
                    let tcx = (dcell + tcf) * scw;                  // normalised centre x
                    let thw = mix(0.026, 0.042, hash11(dcell * 8.7)); // half width (norm units)
                    let legh = hh * mix(0.05, 0.09, hash11(dcell * 6.3));
                    let tht = hh * mix(0.10, 0.17, hash11(dcell * 2.9)); // body height
                    let xm = p.x - tcx;
                    hcol = vec3<f32>(0.030, 0.024, 0.020);          // wood-iron tint
                    if (abs(xm) < thw && above > legh && above < legh + tht) { hit = 1.0; }
                    // domed cap: slight taper on the top row
                    if (abs(xm) < thw * 0.72 && above >= legh + tht && above < legh + tht + thw * 0.5) { hit = 1.0; }
                    // legs
                    let lo = thw * 0.68;
                    if (above <= legh && above > 0.0
                        && (abs(xm - lo) < 0.005 || abs(xm + lo) < 0.005)) { hit = 1.0; }
                    col = mix(col, hcol, hit);
                } else if (dh1 < 0.82) {
                    // AC BANK: row of little rooftop boxes of varying height
                    let bi = floor(dfx / 0.11);
                    let bx = dfx - bi * 0.11;
                    let bh = hh * mix(0.035, 0.075, hash12(vec2<f32>(dcell * 4.7, bi)));
                    if (bx > 0.02 && bx < 0.085 && above < bh) {
                        hcol = vec3<f32>(0.020, 0.023, 0.030);
                        col = mix(col, hcol, 1.0);
                    }
                } else {
                    // PARAPET: thin low wall along the roofline reads as a crown lip
                    if (above < hh * 0.035 && above > 0.0) {
                        hcol = vec3<f32>(0.028, 0.031, 0.042);
                        col = mix(col, hcol, 1.0);
                    }
                }
            }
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