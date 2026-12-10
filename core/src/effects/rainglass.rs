//! RAIN ON GLASS v3 — night city bokeh behind a rain-speckled window.
//!
//! Coordinate convention (same as arctic_light after its sign fix):
//! `p.y = -p.y` puts us in "sky-up" space, so +y is the TOP of the screen and
//! gravity moves features toward -y (screen DOWN). Every droplet advects with
//! `- t * speed`, runnels trickle downward leaving beaded trails above them.
//!
//! Backdrop: two parallax building-silhouette layers (far hazy blue, near dark)
//! plus far/near bokeh light fields; every orb is a wide gaussian evaluated
//! over a 3x3 halo scan (never clipped by its lattice cell), with per-column
//! vertical offsets and mild y-stretch for the wet rain-smear feel. A wet-glass
//! grade desaturates slightly and lifts blacks toward gray-blue.

pub const EFFECT: super::Effect = super::Effect {
    id: "rainglass",
    name: "Rain on Glass",
    description:
        "Crisp droplets and runnels falling down rain-speckled glass over heavily defocused night-city bokeh with blurred building silhouettes.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=drop density y=bokeh glow z=runners w=fall speed
    p1: vec4<f32>, // x=blur amount y=warmth mix z=orb size w=city depth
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

// ---------------------------------------------------------------------------
// Backdrop pieces (all in sky-up world coords: +y up, gravity is -y).
// ---------------------------------------------------------------------------

// Single building-column evaluation: 1 where the pixel sits below this
// column's hashed roofline, fading over `soft`. Callers blur horizontally.
fn skyline_at(wp: vec2<f32>, freq: f32, base: f32, varh: f32, seed: f32, soft: f32) -> f32 {
    let col = floor(wp.x * freq);
    // Two-height mix per column gives simple stepped rooftops rather than
    // pure noise; a third hash occasionally drops a column to a low block.
    var hTop = base + varh * hash12(vec2<f32>(col, seed));
    if (hash12(vec2<f32>(col, seed + 31.7)) > 0.8) { hTop = base + varh * 0.18; }
    return 1.0 - smoothstep(hTop - soft, hTop + soft, wp.y);
}

// Horizontal 5-tap box blur of the skyline so column seams melt into fog —
// silhouettes stay "structured but unreadable" behind the wet glass.
fn skyline(wp: vec2<f32>, freq: f32, base: f32, varh: f32, seed: f32,
           blurR: f32, softV: f32) -> f32 {
    var s = 0.0;
    for (var k = -2; k <= 2; k++) {
        let off = vec2<f32>(f32(k) * blurR * 0.75, 0.0);
        s += skyline_at(wp + off, freq, base, varh, seed, softV);
    }
    return s / 5.0;
}

// Bokeh light-field layer. A 3x3 neighbourhood scan evaluates every cell's
// orb against all pixels inside its falloff halo, so orbs grow to any soft
// size WITHOUT being clipped at lattice-cell walls (the old single-cell +
// tap model hard-cut each gaussian at the cell border — visible as
// rectangular slabs). The vertical axis is mildly stretched for a wet,
// rain-smear feel.
fn bokeh_layer(wp: vec2<f32>, scaleF: f32, densFrac: f32, radMin: f32, radMaxIn: f32,
               warmthP: f32, seedO: f32, bright: f32, blurAmt: f32) -> vec3<f32> {
    let drift = vec2<f32>(u.time * 0.005 * (0.5 + hash11(seedO)), 0.0); // slow lateral parallax only
    // Wet-glass rain streaks: each screen column shifts the light field a
    // slightly different amount vertically (rigid per-column offset — no
    // shear, so orbs stay round; static because it's water ON the glass).
    let wetOff = (vnoise(vec2<f32>(wp.x * 3.0, 3.7)) - 0.5) * 0.10;
    let g = vec2<f32>(wp.x, wp.y + wetOff) * scaleF + drift;
    let cell0 = floor(g);
    // Cap radius so each orb's visible falloff (~1.8*rad cells) fits the scan ring.
    let radMax = min(radMaxIn, 0.46);
    let yStretch = 1.0 / (1.0 + 0.35 * blurAmt);           // gentle vertical elongation
    var acc = vec3<f32>(0.0);
    for (var ky = -1; ky <= 1; ky++) {
        for (var kx = -1; kx <= 1; kx++) {
            let m = cell0 + vec2<f32>(f32(kx), f32(ky));
            let h1 = hash12(m * 1.13 + vec2<f32>(seedO, seedO * 1.7));
            if (h1 > densFrac) { continue; }
            let h2 = hash12(m * 2.31 + vec2<f32>(seedO + 5.0, 1.3));
            let pos = (vec2<f32>(h2, hash12(m * 3.77 + vec2<f32>(7.1, seedO + 2.9))) - 0.5) * 0.64;
            let rad = mix(radMin, radMax, hash12(m + vec2<f32>(seedO, 9.7)));
            var dvec = g - m - pos;
            dvec.y *= yStretch;
            let dd = length(dvec);
            if (dd > rad * 1.8) { continue; }              // outside this orb's halo
            // Warm sodium amber vs cool window/screen blue; rare white headlight.
            let hw = hash12(m * 5.11 + seedO);
            var tint = vec3<f32>(0.38, 0.62, 1.00);
            if (hw < warmthP) {
                tint = mix(vec3<f32>(1.00, 0.56, 0.18), vec3<f32>(1.00, 0.78, 0.44),
                           hash12(m * 8.3 + seedO));
            }
            if (hw > 0.985) { tint = vec3<f32>(0.92, 0.96, 1.0); }
            let twk = 0.86 + 0.14 * sin(u.time * (0.22 + 0.35 * fract(h2 * 5.7)) + h1 * 6.2831);
            // Per-orb brightness spread so some lights sit faint behind others.
            let bvar = mix(0.35, 1.0, fract(h2 * 7.31));
            // Wide gaussian: gentle tails melt the orb into the fog around it.
            let fall = exp(-dd * dd / (rad * rad) * 1.7);
            acc += mix(tint, vec3<f32>(1.0), 0.08) * (fall * twk * bright * bvar);
        }
    }
    return acc;
}

// Soft highlight knee: compresses anything above 0.62 so no bokeh core can
// blow out — keeps the frame dark and desktop icons readable on top.
fn soft_knee(c: vec3<f32>) -> vec3<f32> {
    let knee = 0.62;
    let m = max(max(c.r, c.g), c.b);
    if (m > knee) {
        let over = m - knee;
        return c * ((knee + over / (1.0 + over * 2.4)) / m);
    }
    return c;
}

// ---------------------------------------------------------------------------
// The whole backdrop: sky haze -> far towers -> far bokeh -> near towers ->
// near bokeh -> wet-glass grade. Called once per pixel, and again (with bent
// coords) inside every droplet lens.
// ---------------------------------------------------------------------------
fn backdrop(wp: vec2<f32>, glowAmt: f32, blurAmt: f32, warmthP: f32,
            orbSz: f32, depth: f32) -> vec3<f32> {
    // Night-sky base: deep navy-black zenith melting into a barely-lighter
    // cold haze toward the city. (Bottom = -y.) NIGHT, not daytime fog.
    let hg = 1.0 - smoothstep(-0.9, 0.9, wp.y);          // 0 top ... 1 bottom
    var col = mix(vec3<f32>(0.004, 0.006, 0.015), vec3<f32>(0.013, 0.015, 0.026), hg);
    col *= 0.9 + 0.2 * vnoise(wp * vec2<f32>(1.4, 2.3) + vec2<f32>(u.time * 0.004, 0.0));
    // Tight warm band hugging the very bottom edge (city street level): a
    // thin ember strip, NOT a wash — discrete orbs carry all other brightness.
    let cityBand = exp(-pow((wp.y + 0.86) * 4.2, 2.0));

    // FAR layer: hazy blue-grey towers, mostly dissolved by fog + defocus.
    let blurR = mix(0.025, 0.10, blurAmt);
    let softV = mix(0.03, 0.12, blurAmt);
    let occF = skyline(wp + vec2<f32>(u.time * 0.004, 0.0), 2.8, -0.55, 0.78, 11.0, blurR, softV);
    col = mix(col, vec3<f32>(0.008, 0.011, 0.026), occF * min(mix(0.35, 1.0, depth), 0.95));

    // Far bokeh: smaller, dimmer, bluer than the near field (depth cue).
    let farL = bokeh_layer(wp, 7.5, 0.26, 0.10 * orbSz, 0.24 * orbSz, warmthP * 0.55, 3.1,
                           glowAmt * 0.34, blurAmt);
    col += farL;

    // NEAR layer: taller towers in front of the far lights. Occlusion is kept
    // deliberately PARTIAL (capped at ~0.72): far lights dim behind the towers
    // but are never cut into hard-edged shapes by a silhouette boundary.
    let occN = skyline(wp + vec2<f32>(u.time * 0.008, 0.0), 3.8, -0.70, 1.30, 47.0,
                       blurR * 1.2, softV * 1.1);
    var towerTint = vec3<f32>(0.006, 0.007, 0.012);
    towerTint += vec3<f32>(0.034, 0.024, 0.014) * cityBand; // street glow at their feet
    col = mix(col, towerTint, occN * min(mix(0.45, 1.0, depth), 0.78));

    // Near bokeh carries the brightness now that the base is night-dark: big
    // warm orbs dominating, cool accents — the refs' look.
    col += bokeh_layer(wp, 3.9, 0.22, 0.16 * orbSz, 0.46 * orbSz, warmthP, 9.7,
                       glowAmt * 1.25, blurAmt);

    // Low warm air-glow: a thin ember strip at the very bottom edge only.
    col += vec3<f32>(0.100, 0.052, 0.020) * cityBand * glowAmt * 0.14;

    col = soft_knee(col);
    // Wet-glass grade: slight desaturation + blacks lifted a touch toward
    // gray-blue so everything reads as seen through filmed-over wet glass.
    let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
    col = mix(col, vec3<f32>(lum), 0.10);
    col += vec3<f32>(0.0035, 0.0045, 0.009);
    return col;
}

// Droplet shading given an already-refracted backdrop sample. Deliberately
// ring-free: refs show sliding drops as soft distortions — a faint darker
// refracted core, lens MAGNIFICATION of the light behind (brighter than the
// surroundings), and one bright specular pin-prick. The caller feathers the
// effect to zero across an irregular outline so no perfect-disc edge shows.
fn drop_shade(base: vec3<f32>, dvec: vec2<f32>, dn: f32, radw: f32,
              magK: f32, specK: f32) -> vec3<f32> {
    var c = base * magK;                                    // bead concentrates light
    c *= 1.0 - 0.13 * (1.0 - smoothstep(0.0, 0.75, dn));    // faint darker core only
    let sd = length(dvec - vec2<f32>(-radw * 0.30, radw * 0.34)); // upper-left light source
    c += vec3<f32>(0.92, 0.96, 1.0)
       * pow(max(1.0 - sd / (radw * 0.30), 0.0), 2.0) * specK;
    return c;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                       // sky-up space: +y is TOP, gravity pulls toward -y
    let t = u.time;

    let density  = clamp(u.p0.x, 6.0, 48.0);   // droplet cells across the height
    let glow     = max(u.p0.y, 0.05);          // bokeh brightness
    let runners  = clamp(u.p0.z, 0.0, 8.0);    // big sliding drops
    let fall_k   = clamp(u.p0.w, 0.2, 3.0);    // global fall-speed multiplier
    let blurAmt  = clamp(u.p1.x, 0.0, 1.0);    // backdrop defocus amount
    let warmthP  = clamp(u.p1.y, 0.0, 1.0);    // amber vs cool-blue mix
    let orbSz    = clamp(u.p1.z, 0.5, 2.0);    // bokeh disc scale
    let depth    = clamp(u.p1.w, 0.0, 1.0);    // silhouette/fog contrast

    var col_bg = backdrop(p, glow, blurAmt, warmthP, orbSz, depth);

    // ================= static droplet field =================
    // Jittered lattice; each wet cell hosts one drop that seeps DOWN within
    // its cell on a slow sawtooth (fade in at top, fade out at bottom, so the
    // wrap never pops). A 3x3 neighbour scan keeps edge-straddling drops whole.
    let gp0 = p * density;
    for (var ky = -1; ky <= 1; ky++) {
        for (var kx = -1; kx <= 1; kx++) {
            let m = floor(gp0) + vec2<f32>(f32(kx), f32(ky));
            let h_on = hash12(m * 1.71 + vec2<f32>(3.7, 9.1));
            // Patchy coverage: large-scale wet/dry regions instead of uniform
            // confetti — condensation clusters where the glass stayed soaked.
            let wetMask = vnoise(p * 1.6 + vec2<f32>(4.2, 1.1));
            if (h_on > mix(0.20, 0.62, wetMask)) { continue; }
            let h_pos = hash12(m * 2.13 + 5.0);
            let h_siz = hash12(m * 1.37 + 17.0);
            let h_spd = hash12(m * 0.79 + 31.0);
            // Fourth-power size hash: mostly tiny beads, only a few hero drops.
            let sz2 = h_siz * h_siz;
            let rad = mix(0.07, 0.34, sz2 * sz2);          // cell-unit radius
            // Seep downward: cy runs 1.05 -> -0.05 over the drop's life cycle.
            let cyc = fract(t * mix(0.02, 0.09, h_spd) * fall_k + h_pos);
            let cy = mix(1.05, -0.05, cyc);
            let fade = (1.0 - smoothstep(0.92, 1.05, cy)) * smoothstep(-0.05, 0.10, cy);
            if (fade < 0.02) { continue; }
            // Position jitter spans nearly the whole cell (the 3x3 scan copes
            // with overhang) so drops never read as a stamped grid.
            let centerL = vec2<f32>(mix(0.05, 0.95, h_pos), cy);
            let dvecL = (gp0 - m) - centerL;
            // Wobbly organic outline instead of a cookie-cutter circle; the
            // shade fades to zero at the wobble edge so no disc boundary shows.
            let edgeN = vnoise(dvecL * 5.0 + vec2<f32>(h_pos * 37.0, h_spd * 19.0));
            let wobR = rad * (0.82 + 0.36 * edgeN);
            let dd = length(dvecL) / wobR;
            if (dd > 1.0) { continue; }
            // Gentle lens: world compressed toward the bead centre and softly
            // flipped; magnification/brightness lives in drop_shade, NOT in a rim.
            let cW = (m + centerL) / density;
            let offw = p - cW;
            let kLens = 0.55 + 0.45 * (1.0 - dd * dd);
            let rq = cW + vec2<f32>(offw.x, -offw.y) * kLens;
            let refr = backdrop(rq, glow * 1.30, blurAmt, warmthP, orbSz, depth);
            // Beads below ~3px vanish entirely; only a sparse hero tier keeps a
            // specular pin-prick — refs show mostly-invisible micro condensation.
            let vis = smoothstep(0.055, 0.11, rad);
            let shapeA = fade * vis * (1.0 - smoothstep(0.70, 1.0, dd));
            col_bg = mix(col_bg,
                         drop_shade(refr, dvecL, dd, wobR,
                                    1.12 + 0.14 * fract(h_pos * 5.7),
                                    select(0.0, 0.60, h_siz > 0.78)),
                         shapeA);
        }
    }

    // Fine satellite mist: tiny drops on a denser rigid-scroll lattice,
    // drifting straight down (positive flow => -y motion, arctic convention).
    let gpS = p * density * 2.3 + vec2<f32>(0.0, t * 0.055 * fall_k);
    let cellS = floor(gpS);
    let hS = hash12(cellS * 1.93 + 61.0);
    if (hS < 0.16) {
        let fS = fract(gpS) - 0.5;
        let jS = (vec2<f32>(hash12(cellS + 3.3), hash12(cellS * 1.1 + 8.8)) - 0.5) * 0.7;
        let dS = length(fS - jS) / mix(0.09, 0.17, hS);
        if (dS < 1.0) {
            // subtle dark micro-bead — mist, not confetti
            col_bg *= mix(1.0, 0.90 + 0.14 * smoothstep(0.55, 0.95, dS), 0.35);
        }
    }

    // ================= runner drops (big drops sliding DOWN) =================
    for (var i = 0; i < 8; i++) {
        if (f32(i) >= runners) { break; }
        let fi = f32(i);
        let lane_x = mix(-u.aspect * 0.85, u.aspect * 0.85, hash11(fi * 13.7 + 4.2));
        let speed = mix(0.09, 0.18, hash11(fi * 5.1)) * fall_k;   // world units/sec downward
        let seed = hash11(fi * 9.3);
        // Travel for 82% of each cycle (a slow glide with a hold), then respawn faded.
        let cyc = fract(t * speed * 0.55 + seed);
        let travel = clamp(cyc / 0.82, 0.0, 1.0);
        let head_y = 1.35 - 2.7 * travel;                         // top -> bottom (gravity)
        // Spatial wobble shared by head and trail: the runner follows one fixed
        // sinuous path, so its wake lines up perfectly behind it.
        let wob = sin(head_y * 7.0 + fi * 6.1) * 0.035
                + sin(head_y * 17.0 + fi * 2.3) * 0.014;
        let head_x = lane_x + wob;
        let head = vec2<f32>(head_x, head_y);
        let rAlpha = smoothstep(0.0, 0.05, cyc) * (1.0 - smoothstep(0.95, 1.0, cyc));

        let r_head = mix(0.065, 0.105, hash11(fi * 3.3));
        let dvec = p - head;
        // Soft irregular footprint: wobbled radius + alpha feather to zero at
        // the edge — a runner is a distortion with a specular bead, not a disc.
        let eNR = vnoise(dvec * 9.0 + vec2<f32>(fi * 3.1, fi * 7.7));
        let wobR = r_head * (0.85 + 0.30 * eNR);
        let dd = length(dvec) / wobR;
        if (dd < 1.0 && rAlpha > 0.02) {
            // Gentle compressed + flipped view of what's behind, magnified by
            // the bead itself (drop_shade), plus a bright pin-prick highlight.
            let kLens = 0.60 + 0.40 * (1.0 - dd * dd);
            let rq = head + vec2<f32>(dvec.x, -dvec.y) * kLens;
            let refr = backdrop(rq, glow * 1.35, blurAmt, warmthP, orbSz, depth);
            let shapeA = rAlpha * (1.0 - smoothstep(0.66, 1.0, dd));
            col_bg = mix(col_bg, drop_shade(refr, dvec, dd, wobR, 1.32, 0.85), shapeA);
        }

        // Trail ABOVE the head (it fell from there): dark wet streak with a
        // bright catch-light edge and sparse beaded residual droplets.
        let up = p.y - head.y;                                    // >0 means above head
        if (up > 0.0 && up < 0.42 && abs(p.x - head_x) < 0.05 && rAlpha > 0.02) {
            let fade = (1.0 - up / 0.42);
            // Trail centreline follows the same spatial wobble as the head path.
            let wobT = sin(p.y * 7.0 + fi * 6.1) * 0.035 + sin(p.y * 17.0 + fi * 2.3) * 0.014;
            let dxT = p.x - (lane_x + wobT);
            let widthK = 1.0 - smoothstep(0.008, 0.050, abs(dxT)); // streak core profile
            col_bg *= 1.0 - 0.40 * fade * widthK * rAlpha;        // refracted darkening of the wake
            let edge = smoothstep(0.010, 0.0, abs(abs(dxT) - 0.024));
            col_bg += vec3<f32>(0.30, 0.34, 0.42) * edge * fade * fade * 0.35 * rAlpha; // faint catch-light
            // Beads: quantise along the trail; some slots hold mini droplets.
            let bead_y = floor(up * 40.0);
            let bh = hash12(vec2<f32>(bead_y, fi * 17.0));
            if (bh > 0.68) {
                let beadC = vec2<f32>(lane_x + wobT, head.y + up - (bead_y + 0.5) / 80.0);
                let bd = length(p - beadC) / 0.018;
                if (bd < 1.0) {
                    col_bg += vec3<f32>(0.55, 0.60, 0.70)
                           * pow(1.0 - bd, 2.0) * fade * rAlpha * 0.9;
                }
            }
        }
    }

    // ================= glass finish =================
    // faint grime so clean areas aren't flat + slightly darker busy zones
    col_bg *= 0.93 + 0.07 * vnoise(p * 2.6);
    // cool grade + vignette (elliptical in aspect-normalized space so ultrawide
    // keeps the same framing)
    col_bg *= vec3<f32>(0.94, 0.98, 1.05);
    let va = vec2<f32>(p.x / max(u.aspect, 0.6), p.y);
    let vig = 1.0 - smoothstep(0.85, 2.35, length(va));
    col_bg *= mix(0.60, 1.0, vig);

    return vec4<f32>(col_bg, 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Droplet density", min: 6.0, max: 48.0, def: 22.0 },
        super::EffectParam { name: "Bokeh glow", min: 0.1, max: 3.0, def: 1.15 },
        super::EffectParam { name: "Runners", min: 0.0, max: 8.0, def: 4.0 },
        super::EffectParam { name: "Fall speed", min: 0.2, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Blur amount", min: 0.0, max: 1.0, def: 0.7 },
        super::EffectParam { name: "Warmth mix", min: 0.0, max: 1.0, def: 0.75 },
        super::EffectParam { name: "Orb size", min: 0.5, max: 2.0, def: 1.0 },
        super::EffectParam { name: "City depth", min: 0.0, max: 1.0, def: 0.8 },
    ],
};