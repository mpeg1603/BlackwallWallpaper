//! RAIN ON GLASS v4 — night city bokeh behind real teardrop rain on glass.
//!
//! Coordinate convention (same as arctic_light after its sign fix):
//! `p.y = -p.y` puts us in "sky-up" space, so +y is the TOP of the screen and
//! gravity moves features toward -y (screen DOWN). Every droplet advects with
//! `- t * speed`, runnels trickle downward leaving beaded trails above them.
//!
//! v4 rework (vs the v3 bug shot with balloon blobs + boxed bokeh):
//!  * DROPLET SHAPE — every drop is a teardrop: soft round head with an
//!    upward-tapering swaying neck that dissolves to zero before its tip.
//!    No cookie-cutter discs, no abrupt tail terminations. Full-height wavy
//!    runnel channels (fixed to the glass) carry sliding beads continuously —
//!    they span the whole frame so they can only end at the pane edges.
//!  * BOKEH CLIPPING FIX — orbs now use a COMPACT-SUPPORT falloff that reaches
//!    exactly zero at the halo rim, and halo + jitter is sized to stay inside
//!    the ±1 lattice scan ring (v3 warped the distance metric vertically and
//!    culled a still-nonzero gaussian, so orb tails crossed scan-ring borders;
//!    the missing contributions lined up on straight cell lines = the
//!    "invisible rectangular mask" that sliced bokeh into boxes).
//!  * PALETTE — cold blue-teal defocused cityscape base, warm sodium-amber
//!    bokeh dominant (ref 9/10), hero drops refract a brightened backdrop so
//!    golden light peeks through the beads.
//!
//! Param slots: p0 = density / glow / runners / fall speed;
//!              p1 = blur / warmth / orb size / city depth;
//!              p2.x = streak runnels (channel count, scaled by aspect);
//!              p2.y = tail elongation (teardrop neck-length multiplier).

pub const EFFECT: super::Effect = super::Effect {
    id: "rainglass",
    name: "Rain on Glass",
    description:
        "Teardrop beads and continuous runnel streaks down rain-speckled glass over dreamy blue-teal night-city bokeh with warm amber light peeking through the drops.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=drop density y=bokeh glow z=runners w=fall speed
    p1: vec4<f32>, // x=blur amount y=warmth mix z=orb size w=city depth
    p2: vec4<f32>, // x=streak runnels y=tail elongation (z,w reserved = 0)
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

// Bokeh light-field layer — real lens-blur disks with COMPACT SUPPORT falloff.
// Every orb reaches exactly zero at its halo rim, and halo radius + max positional
// jitter (±0.32 cells) is capped so the whole footprint stays inside the ±1 lattice
// scan ring: a pixel can never be missing an orb contribution that should reach it.
// v3 clipped orbs into rectangles because (a) it culled a gaussian that was still
// nonzero at 1.8*rad and (b) `dvec.y *= yStretch` stretched the vertical world reach
// past the ring — dropped contributions then ended on straight cell-boundary lines,
// the "invisible rectangular mask" in the bug shot. Orbs are perfectly round here,
// matching the circular defocused light disks of the refs.
fn bokeh_layer(wp: vec2<f32>, scaleF: f32, densFrac: f32, radMin: f32, radMaxIn: f32,
               warmthP: f32, seedO: f32, bright: f32) -> vec3<f32> {
    let drift = vec2<f32>(u.time * 0.005 * (0.5 + hash11(seedO)), 0.0); // slow lateral parallax only
    // Wet-glass rain streaks: each screen column shifts the light field a
    // slightly different amount vertically (rigid per-column offset — orbs stay
    // round; static because it's water ON the glass).
    let wetOff = (vnoise(vec2<f32>(wp.x * 3.0, 3.7)) - 0.5) * 0.10;
    let g = vec2<f32>(wp.x, wp.y + wetOff) * scaleF + drift;
    let cell0 = floor(g);
    // Scan-ring safety: halo must satisfy rad*HALO_K + jitter(0.32) <= 1 cell so no
    // contributing pixel ever sits outside this orb's own ±1 scan ring.
    let HALO_K: f32 = 1.45;
    let radMax = min(radMaxIn, 0.68 / HALO_K);
    var acc = vec3<f32>(0.0);
    for (var ky = -1; ky <= 1; ky++) {
        for (var kx = -1; kx <= 1; kx++) {
            let m = cell0 + vec2<f32>(f32(kx), f32(ky));
            let h1 = hash12(m * 1.13 + vec2<f32>(seedO, seedO * 1.7));
            if (h1 > densFrac) { continue; }
            let h2 = hash12(m * 2.31 + vec2<f32>(seedO + 5.0, 1.3));
            let pos = (vec2<f32>(h2, hash12(m * 3.77 + vec2<f32>(7.1, seedO + 2.9))) - 0.5) * 0.64;
            let rad = mix(radMin, radMax, hash12(m + vec2<f32>(seedO, 9.7)));
            // Circular metric — no distance warp anywhere in this layer.
            let dd = length(g - m - pos);
            let haloR = rad * HALO_K;
            if (dd > haloR) { continue; }              // kernel is EXACTLY zero at the rim ⇒ cull invisible
            // Warm sodium amber vs cool window/screen blue; rare white headlight.
            let hw = hash12(m * 5.11 + seedO);
            var tint = vec3<f32>(0.36, 0.64, 1.00);   // cold ice-blue (teal city base)
            if (hw < warmthP) {
                tint = mix(vec3<f32>(1.00, 0.56, 0.18), vec3<f32>(1.00, 0.78, 0.44),
                           hash12(m * 8.3 + seedO));
            }
            if (hw > 0.985) { tint = vec3<f32>(0.92, 0.96, 1.0); }
            let twk = 0.86 + 0.14 * sin(u.time * (0.22 + 0.35 * fract(h2 * 5.7)) + h1 * 6.2831);
            // Per-orb brightness spread so some lights sit faint behind others.
            let bvar = mix(0.35, 1.0, fract(h2 * 7.31));
            // Lens-disk profile: broad bright core melting smoothly to exactly zero at the
            // rim — dreamy soft halo with no discontinuity anywhere in the footprint.
            let q = dd / haloR;
            let fall = (1.0 - q * q) * (1.0 - q * q);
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
    // Night-sky base: deep teal-black zenith melting into a cold blue-teal haze
    // toward the city. (Bottom = -y.) NIGHT, not daytime fog — ref 9/10 palette.
    let hg = 1.0 - smoothstep(-0.9, 0.9, wp.y);          // 0 top ... 1 bottom
    var col = mix(vec3<f32>(0.003, 0.005, 0.014), vec3<f32>(0.008, 0.014, 0.024), hg);
    col *= 0.9 + 0.2 * vnoise(wp * vec2<f32>(1.4, 2.3) + vec2<f32>(u.time * 0.004, 0.0));
    // Tight warm band hugging the very bottom edge (city street level): a
    // thin ember strip, NOT a wash — discrete orbs carry all other brightness.
    let cityBand = exp(-pow((wp.y + 0.92) * 5.8, 2.0)); // narrower, lower sigma => tighter falloff

    // FAR layer: hazy blue-grey towers, mostly dissolved by fog + defocus.
    let blurR = mix(0.025, 0.10, blurAmt);
    let softV = mix(0.03, 0.12, blurAmt);
    let occF = skyline(wp + vec2<f32>(u.time * 0.004, 0.0), 2.8, -0.55, 0.78, 11.0, blurR, softV);
    col = mix(col, vec3<f32>(0.007, 0.012, 0.024), occF * min(mix(0.35, 1.0, depth), 0.95));

    // Far bokeh: smaller, dimmer, bluer than the near field (depth cue).
    let farL = bokeh_layer(wp, 7.5, 0.26, 0.10 * orbSz, 0.24 * orbSz, warmthP * 0.55, 3.1,
                           glowAmt * 0.34);
    col += farL;

    // NEAR layer: taller towers in front of the far lights. Occlusion is kept
    // deliberately PARTIAL (capped at ~0.78): far lights dim behind the towers
    // but are never cut into hard-edged shapes by a silhouette boundary.
    let occN = skyline(wp + vec2<f32>(u.time * 0.008, 0.0), 3.8, -0.70, 1.30, 47.0,
                       blurR * 1.2, softV * 1.1);
    var towerTint = vec3<f32>(0.005, 0.008, 0.012);
    towerTint += vec3<f32>(0.026, 0.019, 0.012) * cityBand; // street glow at their feet
    col = mix(col, towerTint, occN * min(mix(0.45, 1.0, depth), 0.78));

    // Near bokeh carries the brightness now that the base is night-dark: big
    // warm amber orbs dominating with cool accents — the refs' look.
    col += bokeh_layer(wp, 3.9, 0.22, 0.16 * orbSz, 0.46 * orbSz, warmthP, 9.7,
                       glowAmt * 1.25);

    // Low warm air-glow: a thin ember strip at the very bottom edge only.
    col += vec3<f32>(0.075, 0.040, 0.016) * cityBand * glowAmt * 0.11;

    col = soft_knee(col);
    // Wet-glass grade: slight desaturation + blacks lifted a touch toward
    // gray-TEAL so everything reads as seen through filmed-over wet glass.
    let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
    col = mix(col, vec3<f32>(lum), 0.10);
    col += vec3<f32>(0.0030, 0.0048, 0.0085);
    return col;
}

// Water-teardrop silhouette mask (0..1). `dvec` is the offset from the drop's
// HEAD center in whatever unit space the caller uses (+y up), so the neck/tail
// extends UPWARD — behind a drop that slides down. The head is a soft round blob
// (elliptically stretched by `stretch` for sliding drops); the neck tapers from
// head width to a thin swaying tip and its alpha dissolves to zero BEFORE the tip,
// so tails never end abruptly and heads never read as balloon circles.
fn teardrop_alpha(dvec: vec2<f32>, rad: f32, tailLen: f32, swayPh: f32, stretch: f32) -> f32 {
    let safeR = max(rad, 1e-4);
    // Head blob (round bottom = the pendant bead; slight vertical elongation).
    let hd = length(vec2<f32>(dvec.x, dvec.y / stretch)) / safeR;
    var a = 1.0 - smoothstep(0.70, 1.0, hd);
    // Neck above head center: half-width shrinks from the head radius toward a
    // near-zero tip while an S-curve sway (growing along the neck) keeps it organic.
    if (tailLen > 0.001 && dvec.y > 0.0) {
        let tt = clamp(dvec.y / tailLen, 0.0, 1.0);            // 0 head center -> 1 tip
        let sway = sin(tt * 4.2 + swayPh) * safeR * 0.30 * tt;
        let xn = dvec.x - sway;
        let halfW = safeR * (0.16 + 0.84 * pow(max(1.0 - tt, 0.0), 0.9));
        // Feather band kept at least a fraction of head radius so thin neck tips
        // stay smooth instead of aliasing into dotted lines at low resolutions.
        let softW = min(halfW * 0.75, safeR * 0.5);
        let neck = 1.0 - smoothstep(max(halfW - softW, 0.0), halfW + 1e-4, abs(xn));
        let tipFade = 1.0 - smoothstep(0.72, 1.0, tt);         // tip dissolves — no hard end
        a = max(a, neck * tipFade);
    }
    return clamp(a, 0.0, 1.0);
}

// Droplet shading given an already-refracted backdrop sample. Reads as raised
// WATER on three layers (all feathered inside the teardrop mask): a dark meniscus
// rim where total internal reflection outlines the bead, lens MAGNIFICATION of
// whatever is behind it, and two intrinsic highlights — a warm-ish bottom caustic
// pool (a water bead concentrates the city glow from below; this is why ref-9's
// drops contain golden cores even off-bokeh) plus one crisp specular pin-prick.
fn drop_shade(base: vec3<f32>, dvec: vec2<f32>, dn: f32, radw: f32,
              magK: f32, specK: f32) -> vec3<f32> {
    var c = base * magK;                                    // bead concentrates transmitted light
    c *= 1.0 - 0.14 * (1.0 - smoothstep(0.0, 0.75, dn));    // faint darker core on larger drops

    // Dark meniscus rim just inside the silhouette (outlines beads against lit backdrops).
    let ring = smoothstep(0.58, 0.88, dn) * (1.0 - smoothstep(0.96, 1.18, dn));
    c *= 1.0 - 0.34 * ring;

    // Bottom caustic pool: focused city glow near the lower edge — warm-white where a
    // streetlight is near, cool white otherwise (blend fixed at a plausible mid-warmth).
    let cd = length(dvec - vec2<f32>(radw * 0.10, -radw * 0.50));
    c += mix(vec3<f32>(0.62, 0.70, 0.86), vec3<f32>(1.00, 0.74, 0.40), 0.42)
       * pow(max(1.0 - cd / (radw * 0.58), 0.0), 1.7) * 0.40;

    // Crisp specular pin-prick upper-left (point reflection of sky/city lights).
    let sd = length(dvec - vec2<f32>(-radw * 0.32, radw * 0.36));
    c += vec3<f32>(0.92, 0.96, 1.0)
       * pow(max(1.0 - sd / (radw * 0.26), 0.0), 2.0) * specK;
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
    let tailP    = clamp(u.p2.y, 0.0, 1.5);    // teardrop neck-length multiplier

    var col_bg = backdrop(p, glow, blurAmt, warmthP, orbSz, depth);

    // ================= condensation droplet field (teardrops) =================
    // Jittered lattice; each wet cell hosts one drop that seeps DOWN within its
    // cell on a slow sawtooth. A 3x3 neighbour scan keeps edge-straddling drops
    // whole: head + full neck are clamped to stay inside the scanned region, and
    // the neck's alpha dissolves as a drop approaches its cell top (merging into
    // the wet film above) so no tip can ever be cut at a lattice line.
    let gp0 = p * density;
    for (var ky = -1; ky <= 1; ky++) {
        for (var kx = -1; kx <= 1; kx++) {
            let m = floor(gp0) + vec2<f32>(f32(kx), f32(ky));
            let h_on = hash12(m * 1.71 + vec2<f32>(3.7, 9.1));
            // Patchy coverage: large-scale wet/dry regions instead of uniform
            // confetti — condensation clusters where the glass stayed soaked.
            // Floor raised vs v3 so wet zones stay genuinely dense (refs are packed).
            let wetMask = vnoise(p * 1.6 + vec2<f32>(4.2, 1.1));
            if (h_on > mix(0.34, 0.78, wetMask)) { continue; }
            let h_pos = hash12(m * 2.13 + 5.0);
            let h_siz = hash12(m * 1.37 + 17.0);
            let h_spd = hash12(m * 0.79 + 31.0);
            // Size hash biased toward MIDDLE beads (v3's h^4 made nearly every drop
            // sub-visible; ref 9/10 are dense with readable mid-size beads) while a
            // rare tail still produces hero drops. Radii are tuned against the ~12px
            // lattice cell at default density so median beads read as ~8px water on
            // the glass, heroes up to ~14px — matching the refs' drop-to-frame scale.
            let rad = mix(0.20, 0.60, pow(h_siz, 1.9));     // cell-unit head radius
            let sz2 = h_siz * h_siz;                         // hero-tier driver (tails/stretch/spec)
            // Seep downward: cy runs 1.05 -> -0.05 over the drop's life cycle.
            let cyc = fract(t * mix(0.02, 0.09, h_spd) * fall_k + h_pos);
            let cy = mix(1.05, -0.05, cyc);
            let fade = (1.0 - smoothstep(0.92, 1.05, cy)) * smoothstep(-0.05, 0.10, cy);
            if (fade < 0.02) { continue; }
            // Position jitter spans nearly the whole cell (the 3x3 scan copes
            // with overhang) so drops never read as a stamped grid.
            let centerL = vec2<f32>(mix(0.05, 0.95, h_pos), cy);
            let dvecL = (gp0 - m) - centerL;
            // Bigger drops drag longer necks (they are the ones about to slide).
            // Hard clamp keeps head+neck inside the ±1 scan ring at every slider
            // setting: worst reachable tip alpha needs tailLen <~ 2 cells.
            let tlRaw = rad * mix(0.6, 3.2, sz2) * max(tailP, 0.15);
            let tailLen = min(tlRaw, 1.30);
            // The neck DISSOLVES into the wet film as the drop seeps toward its
            // cell top — geometric guarantee that tails never terminate hard.
            let neckVis = 1.0 - smoothstep(0.45, 0.95, cy);
            // Cheap bounding reject covering head + full neck before the mask eval.
            let reachX = rad * 1.6;                             // head + neck sway slack
            if (abs(dvecL.x) > reachX || dvecL.y < -reachX || dvecL.y > tailLen + rad) { continue; }
            // Sliding drops elongate along motion; tiny beads stay round.
            let heroTier = smoothstep(0.55, 1.0, sz2);
            let stretchV = mix(1.0, 1.30, heroTier);
            // Passing tailLen*neckVis compresses+fades the neck as the drop nears its
            // cell top (tipFade inside teardrop_alpha then dissolves it smoothly).
            let aTear = teardrop_alpha(dvecL, rad, tailLen * neckVis,
                                       h_pos * 37.0 + h_spd * 6.0, stretchV);
            if (aTear < 0.004) { continue; }
            // Gentle lens: world compressed toward the bead centre and softly
            // flipped; hero tier refracts a BRIGHTENED backdrop so warm streetlight
            // bokeh peeks through the drop like ref 9's golden cores.
            let cW = (m + centerL) / density;
            let offw = p - cW;
            let hd = length(vec2<f32>(dvecL.x, dvecL.y / stretchV)) / max(rad, 1e-4);
            let lk = clamp(1.0 - hd * hd, 0.0, 1.0);
            let kLens = 0.55 + 0.45 * lk;
            let rq = cW + vec2<f32>(offw.x, -offw.y) * kLens;
            let glowIn = glow * mix(1.28, 1.60, heroTier);
            let refr = backdrop(rq, glowIn, blurAmt, warmthP, orbSz, depth);
            // Visibility tiers: mid-size beads get a soft presence (refs are dense with
            // them), only the sparse hero tier keeps a full specular pin-prick.
            let vis = smoothstep(0.14, 0.26, rad);
            let shapeA = fade * vis * aTear;
            col_bg = mix(col_bg,
                         drop_shade(refr, dvecL, clamp(hd, 0.0, 1.2), rad,
                                    1.15 + 0.16 * fract(h_pos * 5.7) + 0.12 * heroTier,
                                    select(0.28, 0.65, h_siz > 0.72)),
                         shapeA);
        }
    }

    // ================= runnel channels (full-height rivulets) =================
    // Water finds paths down the glass: long sinuous vertical streaks spanning
    // the ENTIRE frame height — they can only end at the pane edges, never
    // mid-glass. Channels are fixed to the glass; beads inside slide DOWN the
    // path continuously (slow drip drift), which keeps the flow alive forever.
    let strk = u.p2.x;
    if (strk > 0.05) {
        let Nf = max(strk, 0.4) * clamp(u.aspect, 0.62, 2.4);  // wider pane => more channels
        let axW = u.aspect * 0.98;
        let uIdx = (p.x / axW * 0.5 + 0.5) * Nf - 0.5;         // fractional lane coordinate
        let i0 = floor(uIdx);
        for (var k = -1; k <= 1; k++) {
            let li = i0 + f32(k);
            if (li < -0.001 || li > Nf + 0.001) { continue; }
            // Per-lane strength: some channels are barely-there, others stand out.
            let hStr = hash11(li * 7.31 + 2.7);
            if (hStr < 0.18) { continue; }
            let laneX = mix(-axW, axW, clamp((li + 0.5) / Nf, 0.0, 1.0))
                      + (hash11(li * 3.9 + 8.1) - 0.5) * (2.0 * axW / Nf) * 0.4;
            let ph = hash11(li * 5.7 + 1.9) * 6.2831;
            // Sinuous path: sum of sines in y — C-infinity, unbounded extent (no ends).
            let xc = laneX + sin(p.y * 4.6 + ph) * 0.030
                           + sin(p.y * 10.3 + ph * 1.7) * 0.015
                           + sin(p.y * 21.7 + ph * 0.6) * 0.006;
            let dxr = p.x - xc;
            // Channel half-width pools wider / starves thinner along its length.
            let wBase = mix(0.014, 0.034, hash11(li * 9.13 + 4.4));
            let w = wBase * (0.55 + 0.9 * vnoise(vec2<f32>(li * 2.3, p.y * 1.9 + li * 7.0)));
            if (abs(dxr) >= w * 3.0) { continue; }             // gate; kernel ~e^-12 here anyway
            let wetC = vnoise(vec2<f32>(li * 1.7 + 3.3, p.y * 1.1));   // along-channel pooling
            let prof = exp(-(dxr * dxr) / (w * w) * 1.4);      // smooth core -> ~0 at the gate edge
            // Dark refractive channel: water lenses light away from the eye, so a
            // rivulet reads as a dark cool line against the glowing backdrop.
            col_bg = mix(col_bg, col_bg * vec3<f32>(0.60, 0.71, 0.84),
                         prof * (0.42 + 0.30 * wetC) * smoothstep(0.18, 0.5, hStr));
            // One-sided catch-light: thin pale edge where the channel wall catches city glow.
            let edgeD = dxr + w * 1.15;
            col_bg += vec3<f32>(0.30, 0.38, 0.50)
                    * exp(-(edgeD * edgeD) / (w * w * 0.25)) * 0.10 * smoothstep(0.18, 0.6, hStr);

            // Sliding beads: slots along the path flow DOWNWARD forever; occupied
            // slots hold a mini drop with a dark refractive core + cool catch-light.
            let vFlow = mix(0.045, 0.15, hash11(li * 6.7 + 9.2)) * fall_k; // world units/sec down
            let Bsp = 13.0;                                     // bead slots per world unit
            let qB = (p.y + vFlow * t) * Bsp;
            let k0 = floor(qB);
            for (var kb = -1; kb <= 1; kb++) {
                let kk = k0 + f32(kb);
                let hb = hash12(vec2<f32>(kk, li * 17.0 + 3.1));
                if (hb < 0.42) { continue; }                    // empty slot
                let yB = kk / Bsp - vFlow * t;                  // bead center world-y this frame
                let dyc = p.y - yB;
                if (abs(dyc) > 0.05) { continue; }              // not near this bead (cheap reject)
                let xB = laneX + sin(yB * 4.6 + ph) * 0.030 + sin(yB * 10.3 + ph * 1.7) * 0.015;
                let rB = mix(0.009, 0.020, hb * hb);
                let db = length(vec2<f32>((p.x - xB) * 1.35, dyc)) / rB; // motion-stretched footprint
                if (db > 1.6) { continue; }
                let beadA = 1.0 - smoothstep(0.40, 1.30, db);
                col_bg *= mix(1.0, 0.82, beadA * 0.55);         // refractive darkening of the bead
                let spc = pow(max(1.0 - length(vec2<f32>(p.x - xB + rB * 0.35, dyc + rB * 0.40))
                                   / (rB * 0.55), 0.0), 2.0);
                col_bg += vec3<f32>(0.72, 0.80, 0.94) * spc * beadA * mix(0.25, 0.7, hb);
            }
        }
    }

    // Fine satellite mist: tiny dark specks on a denser rigid-scroll lattice —
    // the ref-10 micro-droplet dusting (dark core + rare cool glint), drifting
    // straight down (positive flow => -y motion, arctic convention).
    let gpS = p * density * 2.3 + vec2<f32>(0.0, t * 0.055 * fall_k);
    let cellS = floor(gpS);
    let hS = hash12(cellS * 1.93 + 61.0);
    if (hS < 0.20) {
        let fS = fract(gpS) - 0.5;
        let jS = (vec2<f32>(hash12(cellS + 3.3), hash12(cellS * 1.1 + 8.8)) - 0.5) * 0.7;
        let rrS = mix(0.09, 0.17, hS);
        let offs = fS - jS;
        let dS = length(offs) / rrS;
        if (dS < 1.25) {
            // dark refracted micro-bead with a faint bright rim on its lower edge
            col_bg *= mix(1.0, 0.87 + 0.13 * smoothstep(0.5, 1.0, dS), 0.42);
            if (hS > 0.62) {
                // a fraction of specks catch the city light as a tiny cool glint
                let gl = pow(max(1.0 - length(offs - vec2<f32>(-rrS * 0.3, rrS * 0.35))
                                   / (rrS * 0.4), 0.0), 2.0);
                col_bg += vec3<f32>(0.48, 0.56, 0.68) * gl * 0.16;
            }
        }
    }

    // ================= runner drops (big drops sliding DOWN) =================
    for (var i = 0; i < 8; i++) {
        if (f32(i) >= runners) { break; }
        let fi = f32(i);
        let lane_x = mix(-u.aspect * 0.85, u.aspect * 0.85, hash11(fi * 13.7 + 4.2));
        // Occasional fast sprinters (~1 in 4): most creep slowly, a few race down
        // leaving long wakes — the "alive" motion beat of the refs.
        let fast = step(0.74, hash11(fi * 7.9 + 2.2));
        let hSpd = hash11(fi * 5.1);
        let speed = mix(mix(0.055, 0.12, hSpd), mix(0.20, 0.32, hSpd), fast) * fall_k;
        let seed = hash11(fi * 9.3);
        // Travel for 82% of each cycle (a glide with a hold), then respawn faded.
        let cyc = fract(t * speed * 0.55 + seed);
        let travel = clamp(cyc / 0.82, 0.0, 1.0);
        let head_y = 1.35 - 2.7 * travel;                         // top -> bottom (gravity)
        // Spatial wobble shared by head and trail: the runner follows one fixed
        // sinuous path so its wake lines up perfectly behind it. Fast drops wander more.
        let wobAmp = mix(1.0, 1.6, fast);
        let wob = (sin(head_y * 7.0 + fi * 6.1) * 0.035
                 + sin(head_y * 17.0 + fi * 2.3) * 0.014) * wobAmp;
        let head_x = lane_x + wob;
        let rAlpha = smoothstep(0.0, 0.05, cyc) * (1.0 - smoothstep(0.95, 1.0, cyc));

        let r_head = mix(0.065, 0.105, hash11(fi * 3.3)) * mix(1.0, 0.85, fast);
        let head = vec2<f32>(head_x, head_y);
        // Neck length is hard-capped at 0.55 world units below; bounding box covers it.
        let dvec = p - head;
        if (rAlpha > 0.02 && abs(dvec.x) < r_head * 2.4 && dvec.y > -r_head * 2.2 && dvec.y < 0.68) {
            // Head: motion-stretched TEARDROP — round pendant bottom, neck merging
            // seamlessly into the wake trail drawn above it (same path function).
            let stR = mix(1.30, 1.55, fast);
            let tlR = r_head * mix(1.8, 3.6, hash11(fi * 4.9)) * max(tailP, 0.2) * (1.0 + fast);
            let aTear = teardrop_alpha(dvec, r_head, min(tlR, 0.55), fi * 3.7 + head_y, stR);
            if (aTear > 0.004) {
                // Gentle compressed + flipped view of what's behind; hero brightness
                // so warm bokeh glows through the bead (ref 9 golden drop cores).
                let hd = length(vec2<f32>(dvec.x, dvec.y / stR)) / r_head;
                let lk = clamp(1.0 - hd * hd, 0.0, 1.0);
                let kLens = 0.60 + 0.40 * lk;
                let rq = head + vec2<f32>(dvec.x, -dvec.y) * kLens;
                let refr = backdrop(rq, glow * 1.45, blurAmt, warmthP, orbSz, depth);
                col_bg = mix(col_bg, drop_shade(refr, dvec, clamp(hd, 0.0, 1.2), r_head, 1.32, 0.85),
                             rAlpha * aTear);
            }
        }

        // Trail ABOVE the head (it fell from there): dark wet streak that fades
        // smoothly to nothing at its far end — no hard termination — plus sparse
        // beaded residual droplets and one faint catch-light edge.
        let up = p.y - head_y;                                    // >0 means above head
        let trailL = mix(0.38, 0.85, fast);                       // sprinters leave longer wakes
        if (up > 0.0 && up < trailL && abs(p.x - head_x) < 0.06 && rAlpha > 0.02) {
            let fade = pow(1.0 - up / trailL, 1.5);               // smooth decay to zero at the end
            // Trail centreline follows the same spatial wobble as the head path.
            let wobT = (sin(p.y * 7.0 + fi * 6.1) * 0.035 + sin(p.y * 17.0 + fi * 2.3) * 0.014) * wobAmp;
            let dxT = p.x - (lane_x + wobT);
            // Wake narrows with distance behind the head (thin drying streak).
            let wTrail = mix(r_head * 0.55, r_head * 0.20, up / trailL);
            let widthK = 1.0 - smoothstep(wTrail * 0.30, wTrail, abs(dxT)); // streak core profile
            col_bg *= 1.0 - 0.40 * fade * widthK * rAlpha;        // refracted darkening of the wake
            let edge = smoothstep(0.010, 0.0, abs(abs(dxT) - wTrail * 0.62));
            col_bg += vec3<f32>(0.30, 0.34, 0.42) * edge * fade * fade * 0.35 * rAlpha; // faint catch-light
            // Beads: quantise along the trail; some slots hold mini droplets that
            // taper (and therefore visibly dissolve) toward the wake's far end.
            let bead_y = floor(up * 40.0);
            let bh = hash12(vec2<f32>(bead_y, fi * 17.0));
            if (bh > 0.68 && up < trailL * fade + 0.05) {
                let beadC = vec2<f32>(lane_x + wobT, head.y + up - (bead_y + 0.5) / 80.0);
                let rBd = 0.016 * mix(0.4, 1.0, fade);            // beads shrink as the wake dries
                let bd = length(p - beadC) / max(rBd, 1e-4);
                if (bd < 1.3) {
                    col_bg += vec3<f32>(0.55, 0.60, 0.70)
                           * pow(max(1.0 - bd / 1.3, 0.0), 2.0) * fade * rAlpha * 0.9;
                }
            }
        }
    }

    // ================= glass finish =================
    // faint grime so clean areas aren't flat + slightly darker busy zones
    col_bg *= 0.93 + 0.07 * vnoise(p * 2.6);
    // cool TEAL grade + vignette (elliptical in aspect-normalized space so ultrawide
    // keeps the same framing)
    col_bg *= vec3<f32>(0.93, 1.00, 1.04);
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
        // --- v4 additions (p2.x / p2.y; slot budget has room to spare) ---
        // p2.x: number of full-height wavy runnel channels, scaled by aspect ratio.
        super::EffectParam { name: "Streak runnels", min: 0.0, max: 6.0, def: 3.0 },
        // p2.y: global multiplier on teardrop neck/tail length for all droplets & runners.
        super::EffectParam { name: "Tail elongation", min: 0.0, max: 1.5, def: 0.9 },
    ],
};