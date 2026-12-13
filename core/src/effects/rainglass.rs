//! RAIN ON GLASS v5 — night city bokeh behind real refracting water beads.
//!
//! Coordinate convention (same as arctic_light after its sign fix):
//! `p.y = -p.y` puts us in "sky-up" space, so +y is the TOP of the screen and
//! gravity moves features toward -y (screen DOWN). Runnel water pools flow
//! downward; runner drops slide down trailing only satellite residue beads —
//! v6 removed the wet-wake streaks per user feedback and added pop-free
//! pairwise merging when two runner circles overlap (plus a ×0.9 speed rule
//! for runners riding a runnel's static water mass).
//!
//! v5 rework (vs v4's flat-dot complaint): droplets are no longer shaded blobs
//! with a pin highlight — every bead is treated as a small optical system:
//!  * LENS REFRACTION — the backdrop is re-sampled INSIDE each medium/hero bead
//!    with a 180° point inversion (the upside-down mini-image real beads cast)
//!    and wide-angle compression that strengthens toward the rim, so bokeh
//!    discs visibly appear flipped & squeezed inside the drop boundary. The
//!    backdrop below stays fully intact; drops distort it, never replace it.
//!  * MENISCUS + SPECULAR — a dark total-internal-reflection annulus just inside
//!    each silhouette (the cue that separates water from flat dots), a smooth
//!    radial caustic crescent where the lens focuses city glow at the bead's
//!    lower wall, and a crisp specular pin-prick with soft radial falloff in the
//!    top-left quadrant of every major drop (heroes also get a broad sheen).
//!  * RUNNELS — fixed sinuous channels whose width pools/widens/pinches as the
//!    noise structure drifts DOWN the glass; edges are jittered perpendicular to
//!    flow so they wobble instead of reading as smooth curves. Beaded wall
//!    satellites (power-law sizes) cling along both edges, and faster sliding
//!    beads ride inside — that's merged water visibly flowing downward.
//!  * SIZE DISTRIBUTION — power-law: ~4% hero lenses per wet cell, ~12% medium
//!    beads, the rest tiny specks skewed small; on-probability is gated by a
//!    low-frequency wetness field so condensation CLUSTERS in soaked patches and
//!    leaves dry glass alone (refs are packed-then-bare, never uniform).
//!  * Backdrop pieces (skyline / bokeh / grade) are untouched from v4 — they are
//!    the layers that now show through the lens-distorted beads.
//!
//! Param slots: p0 = density / glow / runners / fall speed;
//!              p1 = blur / warmth / orb size / city depth;
//!              p2.x = streak runnels (channel count, scaled by aspect);
//!              p2.y = tail elongation (teardrop neck-length multiplier).
//!              p2.z / p2.w stay reserved and unused — v5 added NO new params;
//!              all water-optics constants are documented inline below.

pub const EFFECT: super::Effect = super::Effect {
    id: "rainglass",
    name: "Rain on Glass",
    description:
        "Refracting water beads with meniscus rims and specular glints, runnel streaks flowing down rain-speckled glass over dreamy blue-teal night-city bokeh.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=drop density y=bokeh glow z=runners w=fall speed
    p1: vec4<f32>, // x=blur amount y=warmth mix z=orb size w=city depth
    p2: vec4<f32>, // x=streak runnels y=tail elongation (z,w reserved, unused)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// Precision-safe integer-free hashes (Hoskins "hash without sine"). The old
// fract(sin(dot)·43758) form lost precision once its argument grew past a few
// thousand radians — which happened exactly on the runnel lanes whose noise is
// sampled along a constant-x vertical line. Degraded hash values turned value
// noise into piecewise-constant plateaus, so channel banks jittered sideways in
// ~140px-tall staircase bands with axis-aligned edges (the "misaligned static
// trails" reviewers flagged). These hashes stay well-conditioned at any input
// magnitude, on every driver. Layouts re-roll once vs v5; statistical character
// is unchanged (every call site just thresholds/mixes a [0,1) value).
fn hash11(p: f32) -> f32 {
    var q = fract(vec3<f32>(p) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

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
// Kept byte-identical to v4: this is the layer structure drops must NOT break.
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
fn bokeh_layer(wp: vec2<f32>, wetOff: f32, scaleF: f32, densFrac: f32, radMin: f32, radMaxIn: f32,
               warmthP: f32, seedO: f32, bright: f32) -> vec3<f32> {
    let drift = vec2<f32>(u.time * 0.005 * (0.5 + hash11(seedO)), 0.0);
    let g = vec2<f32>(wp.x, wp.y + wetOff) * scaleF + drift;
    let cell0 = floor(g);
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
            let dd = length(g - m - pos);
            let haloR = rad * HALO_K;
            if (dd > haloR) { continue; }
            let hw = hash12(m * 5.11 + seedO);
            var tint = vec3<f32>(0.36, 0.64, 1.00);
            if (hw < warmthP) {
                tint = mix(vec3<f32>(1.00, 0.56, 0.18), vec3<f32>(1.00, 0.78, 0.44),
                           hash12(m * 8.3 + seedO));
            }
            if (hw > 0.985) { tint = vec3<f32>(0.92, 0.96, 1.0); }
            let twk = 0.86 + 0.14 * sin(u.time * (0.22 + 0.35 * fract(h2 * 5.7)) + h1 * 6.2831);
            let bvar = mix(0.35, 1.0, fract(h2 * 7.31));
            let q = dd / haloR;
            let fall = (1.0 - q * q) * (1.0 - q * q);
            acc += mix(tint, vec3<f32>(1.0), 0.08) * (fall * twk * bright * bvar);
        }
    }
    return acc;
}

fn soft_knee(c: vec3<f32>) -> vec3<f32> {
    let knee = 0.62;
    let m = max(max(c.r, c.g), c.b);
    if (m > knee) {
        let over = m - knee;
        return c * ((knee + over / (1.0 + over * 2.4)) / m);
    }
    return c;
}

fn backdrop(wp: vec2<f32>, glowAmt: f32, blurAmt: f32, warmthP: f32,
            orbSz: f32, depth: f32) -> vec3<f32> {
    let hg = 1.0 - smoothstep(-0.9, 0.9, wp.y);
    var col = mix(vec3<f32>(0.003, 0.005, 0.014), vec3<f32>(0.008, 0.014, 0.024), hg);
    col *= 0.9 + 0.2 * vnoise(wp * vec2<f32>(1.4, 2.3) + vec2<f32>(u.time * 0.004, 0.0));
    let cityBand = exp(-pow((wp.y + 0.92) * 5.8, 2.0));

    let blurR = mix(0.025, 0.10, blurAmt);
    let softV = mix(0.03, 0.12, blurAmt);
    // Skyline ceiling guards (bit-exact): skyline_at returns EXACTLY +0 once the sample
    // y reaches hTop+soft (smoothstep saturates: hermite t=1 -> 1.0-1.0 = +0), and every
    // tap's hTop < base+varh strictly (hash < 1). Far layer bound: -0.55+0.78+0.12 = 0.35
    // (softV <= 0.12 since blurAmt is clamped [0,1]); near layer: -0.70+1.30+0.132 = 0.752.
    // Above those ceilings all five blur taps are +0, the skyline sum is +0 and its mix
    // factor exactly +0 — skipping cannot alter col by one ulp (col components > 0 here).
    if (wp.y < 0.40) {
        let occF = skyline(wp + vec2<f32>(u.time * 0.004, 0.0), 2.8, -0.55, 0.78, 11.0, blurR, softV);
        col = mix(col, vec3<f32>(0.007, 0.012, 0.024), occF * min(mix(0.35, 1.0, depth), 0.95));
    }

    // Shared between both bokeh layers: each call used to evaluate the identical
    // vnoise(wp.x*3, 3.7) wetness offset — same bits once vs twice, so hoist (CSE).
    let wetOff = (vnoise(vec2<f32>(wp.x * 3.0, 3.7)) - 0.5) * 0.10;

    let farL = bokeh_layer(wp, wetOff, 7.5, 0.26, 0.10 * orbSz, 0.24 * orbSz, warmthP * 0.55, 3.1,
                           glowAmt * 0.34);
    col += farL;

    if (wp.y < 0.80) {
        let occN = skyline(wp + vec2<f32>(u.time * 0.008, 0.0), 3.8, -0.70, 1.30, 47.0,
                           blurR * 1.2, softV * 1.1);
        var towerTint = vec3<f32>(0.005, 0.008, 0.012);
        towerTint += vec3<f32>(0.026, 0.019, 0.012) * cityBand;
        col = mix(col, towerTint, occN * min(mix(0.45, 1.0, depth), 0.78));
    }

    col += bokeh_layer(wp, wetOff, 3.9, 0.22, 0.16 * orbSz, 0.46 * orbSz, warmthP, 9.7,
                       glowAmt * 1.25);

    col += vec3<f32>(0.075, 0.040, 0.016) * cityBand * glowAmt * 0.11;

    col = soft_knee(col);
    let lum = dot(col, vec3<f32>(0.299, 0.587, 0.114));
    col = mix(col, vec3<f32>(lum), 0.10);
    col += vec3<f32>(0.0030, 0.0048, 0.0085);
    return col;
}

// ---------------------------------------------------------------------------
// v5 water optics
// ---------------------------------------------------------------------------

fn lens_sample(pW: vec2<f32>, cW: vec2<f32>, dn: f32, glowIn: f32, blurAmt: f32,
               warmthP: f32, orbSz: f32, depth: f32) -> vec3<f32> {
    let dv = pW - cW;
    // Rim rays compress harder than central ones — meniscus ring reads as a tight
    // squeezed glimmer of the city wrapped around a calmer core.
    let kEff = mix(1.35, 2.90, smoothstep(0.40, 1.10, dn));
    let rq = cW + vec2<f32>(-dv.x, -dv.y) * kEff;   // point inversion about bead centre
    return backdrop(rq, glowIn, blurAmt, warmthP, orbSz, depth);
}

fn teardrop_alpha(dvec: vec2<f32>, rad: f32, tailLen: f32, swayPh: f32, stretch: f32) -> f32 {
    let safeR = max(rad, 1e-4);
    let hd = length(vec2<f32>(dvec.x, dvec.y / stretch)) / safeR;
    var a = 1.0 - smoothstep(0.78, 1.06, hd);
    if (tailLen > 0.001 && dvec.y > 0.0) {
        let tt = clamp(dvec.y / tailLen, 0.0, 1.0);
        let sway = sin(tt * 4.2 + swayPh) * safeR * 0.22 * tt;
        let xn = dvec.x - sway;
        let halfW = safeR * (0.20 + 0.80 * pow(max(1.0 - tt, 0.0), 0.9));
        let softW = min(halfW * 0.75, safeR * 0.5);
        let neck = 1.0 - smoothstep(max(halfW - softW, 0.0), halfW + 1e-4, abs(xn));
        let tipFade = 1.0 - smoothstep(0.72, 1.0, tt);
        a = max(a, neck * tipFade);
    }
    return clamp(a, 0.0, 1.0);
}

fn drop_shade(base: vec3<f32>, dvec: vec2<f32>, dn: f32, radw: f32,
              magK: f32, heroTier: f32) -> vec3<f32> {
    var c = base * magK;

    // Rim attenuation of high-compression lens content: near the rim, the
    // wide-angle point inversion squeezes backdrop features into thin hard-edged
    // slivers (the "rectangular smudge" look). Desaturating toward local luminance
    // in the outer band melts those shards back into a soft radial glow — no extra
    // backdrop fetch needed.
    let lumR = dot(base, vec3<f32>(0.299, 0.587, 0.114));
    c = mix(c, vec3<f32>(lumR) * magK * 1.04, 0.52 * smoothstep(0.58, 1.06, dn));

    // Filled dome interior (defect-3 guarantee): a faint cool lift across the whole
    // disc with an upper-left gradient, so medium/hero beads never read hollow over
    // near-black backdrop even when the lensed content itself is dark.
    let dirK = clamp((-dvec.x * 0.55 + dvec.y * 0.75) / max(radw, 1e-4) * 0.6 + 0.55,
                     0.25, 1.0);
    c += vec3<f32>(0.040, 0.054, 0.082)
       * (1.0 - smoothstep(0.70, 1.08, dn)) * dirK;

    // Dark meniscus annulus just inside the silhouette edge.
    let ring = smoothstep(0.60, 0.86, dn) * (1.0 - smoothstep(0.94, 1.14, dn));
    c *= 1.0 - 0.42 * ring;

    // Caustic crescent low inside the bead: focused streetlight glow.
    let cd = length(dvec - vec2<f32>(radw * 0.12, -radw * 0.46));
    c += mix(vec3<f32>(0.58, 0.68, 0.86), vec3<f32>(1.00, 0.76, 0.42), 0.45)
       * pow(max(1.0 - cd / (radw * 0.62), 0.0), 1.8) * (0.16 + 0.20 * heroTier);

    // Specular pin-prick, upper-left quadrant with soft radial falloff.
    let sp = vec2<f32>(-radw * 0.34, radw * 0.40);
    let sd = length(dvec - sp) / max(radw, 1e-4);
    c += vec3<f32>(0.95, 0.97, 1.00)
       * pow(max(1.0 - sd / mix(0.30, 0.22, heroTier), 0.0), mix(1.6, 2.4, heroTier))
       * (0.40 + 1.15 * heroTier);

    // Broad soft sheen for heroes only — curved-surface window reflection.
    let sd2 = length(dvec - sp) / max(radw, 1e-4);
    c += vec3<f32>(0.85, 0.90, 1.00)
       * pow(max(1.0 - sd2 / 0.95, 0.0), 2.6) * 0.13 * heroTier;

    return c;
}

fn bead_paint(colBG: vec3<f32>, dvv: vec2<f32>, rn: f32, radw: f32,
              glintK: f32, amt: f32) -> vec3<f32> {
    let safeR = max(radw, 1e-4);
    // FILLED dome interior — never a hollow ring. body covers the full disc;
    // rr is only a thin dark outer annulus hugging the silhouette edge.
    let body = (1.0 - smoothstep(0.35, 1.25, rn)) * amt;
    var c = colBG * (1.0 - 0.16 * body);
    // Lower caustic crescent: lens concentrates glow on the bead's bottom wall —
    // makes even a 6px speck read as three-dimensional water, not a flat dot.
    let cb = length(dvv - vec2<f32>(safeR * 0.10, -safeR * 0.42)) / safeR;
    c += mix(vec3<f32>(0.55, 0.64, 0.82), vec3<f32>(0.95, 0.74, 0.45), 0.4)
       * pow(max(1.0 - cb / 0.75, 0.0), 1.7) * body * 0.28;
    // Thin dark outer annulus only — never a bright hollow ring.
    let rr = smoothstep(0.72, 0.96, rn) * (1.0 - smoothstep(1.02, 1.30, rn)) * amt
           * clamp(radw / 0.008, 0.0, 1.0);
    c *= 1.0 - 0.22 * rr;   // darken instead of brighten at the rim
    // Specular pin-prick upper-left with smooth radial falloff.
    let sd = length(dvv - vec2<f32>(-safeR * 0.28, safeR * 0.34)) / safeR;
    c += vec3<f32>(0.82, 0.87, 0.97)
       * pow(max(1.0 - sd / 0.35, 0.0), 2.0) * glintK * amt;
    return c;
}

// Runnel channel half-width at flow coordinate qy for lane li.
// Shared by the channel paint AND its satellite placement so beads stay glued to
// the actual banks. The pool noise DRIFTS DIAGONALLY (x offset tied to qy) and is
// a 2-octave mix: pure vertical slices of axis-aligned value noise have level sets
// that are rounded rectangles, which read as hard slab cuts across the channel —
// the diagonal drift + second octave breaks every boundary off the screen axes.
fn runnel_w(li: f32, qy: f32) -> f32 {
    let wBase = mix(0.022, 0.052, hash11(li * 9.13 + 4.4));
    let n1 = vnoise(vec2<f32>(li * 2.3 + 7.7 + qy * 0.55, qy * 1.9));
    let n2 = vnoise(vec2<f32>(li * 4.1 - 3.3 - qy * 0.40, qy * 3.6 + 1.7));
    var w = wBase * (0.58 + 1.10 * (n1 * 0.68 + n2 * 0.32));
    // Occasional near-dry pinch breaks — diagonal too, and shallower than before.
    let nP = vnoise(vec2<f32>(li * 5.3 + 2.1 + qy * 0.70, qy * 1.15));
    w *= 1.0 - 0.45 * smoothstep(0.70, 0.96, nP);
    return w;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;
    let t = u.time;

    let density  = clamp(u.p0.x, 6.0, 48.0);
    let glow     = max(u.p0.y, 0.05);
    let runners  = clamp(u.p0.z, 0.0, 8.0);
    let fall_k   = clamp(u.p0.w, 0.2, 3.0);
    let blurAmt  = clamp(u.p1.x, 0.0, 1.0);
    let warmthP  = clamp(u.p1.y, 0.0, 1.0);
    let orbSz    = clamp(u.p1.z, 0.5, 2.0);
    let depth    = clamp(u.p1.w, 0.0, 1.0);
    let tailP    = clamp(u.p2.y, 0.0, 1.5);

    var col_bg = backdrop(p, glow, blurAmt, warmthP, orbSz, depth);

    // ================= condensation droplet field (v5 lenses) =================
    // Scan ±4 cells in both axes: worst-case hero footprint is ~2.6 cell radii
    // (1.7 rad × 1.32 stretch + margin), and centres jitter up to a full cell, so
    // floor-cell indices can differ by up to 4 — any smaller ring slices drops at
    // hard straight lattice-boundary edges. Per-cell POWER-LAW sizing: sparse hero
    // lenses among medium beads and a swarm of tiny specks — refs are packed-then-
    // bare, never uniform.
    //
    // CRITICAL (rectangular-smudge root cause): the wetness gate MUST be constant
    // across each candidate's whole footprint. Sampling it at pixel position makes
    // the on/off threshold vary WITHIN a bead, clipping every drop by value-noise
    // iso-levels — which are axis-aligned rounded boxes — producing exactly the
    // rectangular hard-edged smudges reviewers flagged. Evaluate it once per cell
    // (at the cell centre) instead: same soaking-cluster structure, no slicing.
    let gp0 = p * density;
    let cell0 = floor(gp0);   // hoisted out of the 81-iteration scan (same value every pass)
    let frac0 = gp0 - cell0;  // pixel position inside its own cell, per axis in [0,1)
    for (var ky = -4; ky <= 4; ky++) {
        for (var kx = -4; kx <= 4; kx++) {
            let fkx = f32(kx);
            let fky = f32(ky);
            // Worst-case footprint pre-cull (bit-exact): the reject box further down bounds
            // every bead by radC <= 1.62 (hero max), stretchV <= 1.38, tailLen+0.1 <= 0.72,
            // centerL = (x in [0.05,0.95], cy in (-0.06,1.08]). With dvecL = frac0 - k -
            // centerL, a cell can only survive that box when fkx is within ~3.13/2.18 and
            // fky within ~3.54/2.52 of frac0 (box half-extent 2.178 / yReach 2.455 plus the
            // center spread); the constants below add >= 0.06 margin on every side, so a
            // skipped cell is one the late box test would definitely have rejected — before
            // ANY hash is spent on it.
            if (fkx < frac0.x - 3.20 || fkx > frac0.x + 2.25
                || fky < frac0.y - 3.60 || fky > frac0.y + 2.60) { continue; }
            let m = cell0 + vec2<f32>(fkx, fky);
            // On-gate hash FIRST: the wetness-mixed threshold never exceeds mix(*,0.88,*),
            // whose largest floating-point rounding stays below 0.89 — so h_on > 0.89 means
            // the cell is off for ANY wetness value and the wetness vnoise is wasted work.
            let h_on = hash12(m * 1.71 + vec2<f32>(3.7, 9.1));
            if (h_on > 0.89) { continue; }
            // Wetness sampled at the CELL CENTRE — constant over the whole drop
            // footprint (see header comment: pixel-sampling caused box slicing).
            let wetC_cell = vnoise(((m + 0.5) / density) * 1.35 + vec2<f32>(4.2, 1.1));
            if (h_on > mix(0.20, 0.88, smoothstep(0.25, 0.72, wetC_cell))) { continue; }

            let h_pos = hash12(m * 2.13 + 5.0);
            let sH    = hash12(m * 1.37 + 17.0);
            let h_spd = hash12(m * 0.79 + 31.0);

            // --- power-law size distribution, in cell units -------------------
            var radC: f32;    // bead radius
            var tier: f32;    // 0 tiny .. 0.45 medium .. 1 hero (drives optics)
            if (sH > 0.958) {
                radC = mix(1.02, 1.62, fract(sH * 37.3));
                tier = 1.0;
            } else if (sH > 0.84) {
                radC = mix(0.52, 0.92, fract(sH * 51.7));
                tier = 0.45;
            } else {
                let uu = sH / 0.84;
                radC = mix(0.36, 0.055, pow(uu, 0.42)) * mix(0.75, 1.25, h_pos);
                tier = uu * 0.18;
            }

            // --- lifecycle: slow seep DOWN the pane ----------------------------
            let cyc = fract(t * mix(0.010, 0.045, h_spd) * fall_k + h_pos);
            let cy = mix(1.08, -0.06, cyc);
            let fade = (1.0 - smoothstep(0.92, 1.08, cy)) * smoothstep(-0.06, 0.10, cy);
            if (fade < 0.03) { continue; }

            // The neck DISSOLVES into the wet film as the bead seeps toward its
            // cell top — geometric guarantee that tails never terminate hard.
            let neckVis = 1.0 - smoothstep(0.45, 0.95, cy);

            let centerL = vec2<f32>(mix(0.05, 0.95, h_pos), cy);
            let dvecL = (gp0 - m) - centerL;        // offset from bead centre, cell units

            // --- tail geometry + stretch (needed by reject box below) ----------
            let tlRaw = radC * mix(0.35, 1.6, tier) * max(tailP, 0.1);
            let tailLen = min(tlRaw, 0.2 + 0.28 * tailP);
            // Stretch is INDEPENDENT of neckVis so the reject box stays a valid
            // superset at every lifecycle phase (neckVis varies per-pixel-group).
            let stretchV = mix(1.04, 1.38, tier);

            // Bounding reject — must be a strict SUPERSET of the visible footprint:
            //   head ellipse reaches radC·stretchV in ±y and radC in x;
            //   neck adds tailLen above centre (+sway ≤0.22·radC, covered by pad).
            let yReach = max(radC * stretchV, tailLen + 0.1) * 1.08 + 0.04;
            if (abs(dvecL.x) > radC * 1.32 + 0.04 || dvecL.y < -yReach || dvecL.y > yReach) { continue; }

            // --- TINY SPECKS: analytic bead paint, no extra backdrop fetch ------
            if (tier < 0.40) {
                let rn = length(dvecL) / max(radC, 1e-3);
                if (rn > 1.55) { continue; }   // margin past bead_paint mask edge (~1.35)
                let gk = mix(0.0, mix(0.25, 0.7, fract(h_spd * 9.1)), step(0.45, h_spd));
                col_bg = bead_paint(col_bg, dvecL / density, rn, radC / density, gk, fade);
                continue;
            }

            // --- MEDIUM / HERO: full lens pipeline ------------------------------
            let aTear = teardrop_alpha(dvecL, radC, tailLen * neckVis,
                                       h_pos * 37.0 + h_spd * 6.0, stretchV);
            if (aTear < 0.01) { continue; }

            let hd = length(vec2<f32>(dvecL.x, dvecL.y / stretchV)) / max(radC, 1e-4);
            let cW = (m + centerL) / density;

            // REFRACTED backdrop: 180° point-inverted wide-angle view through the bead.
            let glowIn = glow * mix(1.35, 1.75, tier);
            let refr = lens_sample(p, cW, clamp(hd, 0.0, 1.2), glowIn,
                                   blurAmt, warmthP, orbSz, depth);

            // Transmission gain: the bead concentrates what's behind it.
            let magK = 1.38 + 0.30 * fract(h_pos * 5.7) + 0.22 * tier;
            col_bg = mix(col_bg,
                         drop_shade(refr, dvecL / density, clamp(hd, 0.0, 1.2),
                                    radC / density, magK, tier),
                         fade * aTear);
        }
    }

    // ================= runnel channels (flowing rivulets) ======================
    // Fixed sinuous paths down the glass; width pools/swells/pinches as noise
    // drifts downward. Bright meniscus edge-walls on BOTH banks (raised water
    // ridge catching city glow), darker refracted interior between them, and
    // power-law satellite chains along both edges that advect with the flow.
    let strk = u.p2.x;
    if (strk > 0.05) {
        let Nf = max(strk, 0.4) * clamp(u.aspect, 0.62, 2.4);
        let axW = u.aspect * 0.98;
        let uIdx = (p.x / axW * 0.5 + 0.5) * Nf - 0.5;
        let i0 = floor(uIdx);
        for (var k = -1; k <= 1; k++) {
            let li = i0 + f32(k);
            if (li < -0.001 || li > Nf + 0.001) { continue; }
            let hStr = hash11(li * 7.31 + 2.7);
            if (hStr < 0.16) { continue; }
            let laneX = mix(-axW, axW, clamp((li + 0.5) / Nf, 0.0, 1.0))
                      + (hash11(li * 3.9 + 8.1) - 0.5) * (2.0 * axW / Nf) * 0.4;
            let ph = hash11(li * 5.7 + 1.9) * 6.2831;

            // Pooling coordinate: features drift toward -y as time runs — water flows down.
            let vR = mix(0.030, 0.090, hash11(li * 4.7 + 6.3)) * fall_k;
            let qy = p.y + vR * t;

            // Sinuous path: sines + noise term so banks wander organically.
            let xc = laneX + sin(p.y * 4.6 + ph) * 0.030
                           + sin(p.y * 10.3 + ph * 1.7) * 0.015
                           + (vnoise(vec2<f32>(li * 2.9, p.y * 2.2)) - 0.5) * 0.020;

            // Channel half-width: pools/pinches via the shared diagonal-drift helper
            // (see runnel_w) so width features never align to screen axes.
            let w = runnel_w(li, qy);

            let dxr = p.x - xc;
            if (abs(dxr) < w * 5.0) {
                // Wobbly banks: jitter the distance field laterally with high-freq noise.
                let wob = (vnoise(vec2<f32>(li * 9.1, p.y * 7.5)) - 0.5) * w * 0.9;
                let dxw = dxr + wob;
                let wetC = vnoise(vec2<f32>(li * 1.7 + 3.3, qy * 1.1));
                let prof = exp(-(dxw * dxw) / (w * w) * 1.4);

                // Dark refracted interior: water lenses light away from the eye.
                col_bg = mix(col_bg, col_bg * vec3<f32>(0.56, 0.68, 0.82),
                             prof * (0.50 + 0.38 * wetC) * smoothstep(0.16, 0.5, hStr));

                // BRIGHT MENISCUS EDGE-WALLS on both banks — the raised water ridge
                // catching city glow as a thin glassy line (~2-4px at 1080p).
                let edgeL = dxw + w * 1.05;   // left wall centreline
                let edgeR = dxw - w * 1.05;   // right wall centreline
                let sigW = max(w * 0.22, 0.004);  // ≥~2px at any resolution
                col_bg += vec3<f32>(0.62, 0.72, 0.92)
                       * (exp(-(edgeL * edgeL) / (sigW * sigW))
                        + exp(-(edgeR * edgeR) / (sigW * sigW)))
                       * 0.18 * smoothstep(0.16, 0.5, hStr);

                // Centreline glint where water pools thickest.
                col_bg += vec3<f32>(0.55, 0.64, 0.80)
                       * exp(-(dxw * dxw) / (w * w * 0.12))
                       * pow(max(wetC - 0.55, 0.0) * 2.2, 2.0) * 0.30 * smoothstep(0.2, 0.6, hStr);
            }

            // --- wall satellites: beads clinging to both banks -------------------
            let Ws = 24.0;
            let qS = qy * Ws;
            let kS = floor(qS);
            for (var ks = -1; ks <= 1; ks++) {
                let kk = kS + f32(ks);
                let hb = hash12(vec2<f32>(kk, li * 21.0 + 7.7));
                if (hb < 0.58) { continue; }
                let yB = kk / Ws - vR * t;
                let dyc = p.y - yB;
                if (abs(dyc) > 0.035) { continue; }
                let xC2 = laneX + sin(yB * 4.6 + ph) * 0.030 + sin(yB * 10.3 + ph * 1.7) * 0.015;
                // Conservative lateral reach pre-cull (bit-exact): runnel_w is bounded by
                // wBase·(0.58+1.10) < 0.052·1.68 = 0.0874 for any (li, y) — wBase <= the
                // 0.052 mix cap, n1·0.68+n2·0.32 < 1, and the pinch term only narrows —
                // while xB = xC2 + side·wS·mix(1.05,1.85,·) keeps the bead centre within
                // 0.162 of xC2. With the |dxs| <= 0.035 reject below, pixels farther than
                // 0.197 from the centerline cannot host a satellite: skip runnel_w (its
                // 3 vnoises) for them — the late rejects would have discarded the pixel.
                if (abs(p.x - xC2) > 0.197) { continue; }
                // Bank width at this bead's own flow coordinate — same helper as the
                // channel paint, so satellites hug the real (diagonal-drift) banks.
                let wS = runnel_w(li, yB + vR * t);
                let side = mix(-1.0, 1.0, step(0.5, fract(hb * 7.3)));
                let xB = xC2 + side * wS * mix(1.05, 1.85, fract(hb * 13.1));
                let dxs = p.x - xB;
                if (abs(dxs) > 0.035) { continue; }
                let rS = mix(0.0145, 0.0038, fract(hb * 29.7));
                let rnS = length(vec2<f32>(dxs, dyc)) / rS;
                if (rnS > 1.55) { continue; }
                col_bg = bead_paint(col_bg, vec2<f32>(dxs, dyc), rnS, rS,
                                    mix(0.3, 0.85, fract(hb * 17.9)), 1.0);
            }

            // --- sliding beads inside the channel --------------------------------
            let vFlow = mix(0.045, 0.15, hash11(li * 6.7 + 9.2)) * fall_k;
            let Bsp = 13.0;
            let qB = (p.y + vFlow * t) * Bsp;
            let k0 = floor(qB);
            for (var kb = -1; kb <= 1; kb++) {
                let kk = k0 + f32(kb);
                let hb = hash12(vec2<f32>(kk, li * 17.0 + 3.1));
                if (hb < 0.45) { continue; }
                let yB = kk / Bsp - vFlow * t;
                let dyc = p.y - yB;
                if (abs(dyc) > 0.05) { continue; }
                let xB = laneX + sin(yB * 4.6 + ph) * 0.030 + sin(yB * 10.3 + ph * 1.7) * 0.015;
                let rB = mix(0.020, 0.008, fract(hb * 23.3));
                let dxs = p.x - xB;
                if (abs(dxs) > 0.05 || abs(dyc) > 0.05) { continue; }
                let rnB = length(vec2<f32>(dxs * 1.2, dyc / 1.3)) / rB;
                if (rnB > 1.55) { continue; }
                col_bg = bead_paint(col_bg, vec2<f32>(dxs, dyc), rnB, rB,
                                    mix(0.35, 0.9, fract(hb * 11.7)), 1.0);
            }

            // Satellite micro-drops trailing the sliding beads.
            let qT = (p.y + vFlow * t * 0.85) * 34.0;
            let kT = floor(qT);
            for (var kt = -1; kt <= 1; kt++) {
                let kk = kT + f32(kt);
                let ht = hash12(vec2<f32>(kk, li * 31.0 + 5.9));
                if (ht < 0.76) { continue; }
                let yB = kk / 34.0 - vFlow * t * 0.85;
                let dyc = p.y - yB;
                if (abs(dyc) > 0.025) { continue; }
                let xC2 = laneX + sin(yB * 4.6 + ph) * 0.030 + sin(yB * 10.3 + ph * 1.7) * 0.015;
                let offS = (fract(ht * 19.3) - 0.5) * 0.045;
                let rT = mix(0.008, 0.003, fract(ht * 41.7));
                let dxs = p.x - (xC2 + offS);
                if (abs(dxs) > 0.022) { continue; }
                let rnT = length(vec2<f32>(dxs, dyc)) / rT;
                if (rnT > 1.55) { continue; }
                col_bg = bead_paint(col_bg, vec2<f32>(dxs, dyc), rnT, rT,
                                    mix(0.2, 0.6, fract(ht * 7.9)), 1.0);
            }
        }
    }

    // Fine satellite mist: micro-droplet dusting clustered in the SAME soaked patches.
    // Gate sampled at the fine-grid CELL CENTRE (constant per cell) so a bead can
    // never be half-clipped by pixel-varying wetness — same lesson as above.
    let gpS = p * density * 2.6 + vec2<f32>(0.0, t * 0.012 * fall_k);
    let cellS = floor(gpS);
    let wetMist = vnoise(((cellS + 0.5) / (density * 2.6)) * 1.35 + vec2<f32>(4.2, 1.1));
    if (wetMist > 0.46) {
        let hS = hash12(cellS * 1.93 + 61.0);
        if (hS < 0.18) {
            let fS = fract(gpS) - 0.5;
            let jS = (vec2<f32>(hash12(cellS + 3.3), hash12(cellS * 1.1 + 8.8)) - 0.5) * 0.7;
            let rrS = mix(0.20, 0.06, fract(hS * 33.7));
            let offs = fS - jS;
            let dS = length(offs) / rrS;
            if (dS < 1.55) {
                col_bg = bead_paint(col_bg, offs / (density * 2.6), dS, rrS / (density * 2.6),
                                    mix(0.0, mix(0.2, 0.6, fract(hS * 71.3)), step(0.55, hS)),
                                    smoothstep(0.42, 0.75, wetMist));
            }
        }
    }

    // ================= runner drops (big drops sliding DOWN) ===================
    // v6 rework per user feedback + Image 3.png reference:
    //  * The wet-wake streak (dark band + bright edge walls above the head) is
    //    REMOVED. Only the irregular satellite residue beads remain trailing a
    //    sliding drop — they are independent micro-beads, not part of a wake.
    //  * Pairwise merging: when two runner circles overlap (centre distance <
    //    sum of radii) the larger absorbs the smaller; merged radius =
    //    R_big + 0.5·R_small. The merge weight ramps smoothly from first touch
    //    (w=0 at dj == rsum) to full absorption 25% deeper, so growth/fade is
    //    C¹ — no popping or flicker between frames, and separation elastically
    //    reverses it with the same smoothness. Roles are deterministic (bigger
    //    radius wins; ties go to the lower index), evaluated identically from
    //    both sides of every pair, so merged state is consistent per pixel.
    //  * Velocity spec: merging never modifies trajectories here — positions are
    //    closed-form functions of t — so a running+running merge keeps max
    //    velocity with no penalty, by construction. Running+STATIC merges use
    //    the ×0.9 rule: a runner whose FIXED lane corridor overlaps an active
    //    runnel bank band slides at 90% speed for its whole traversal. The lane
    //    overlap is time-invariant (both lanes are constants), so the slower
    //    rate changes the cycle frequency only — positions stay continuous and
    //    no mid-cycle speed jump can pop.
    let strkR = u.p2.x;
    let Nfr = max(strkR, 0.4) * clamp(u.aspect, 0.62, 2.4);
    var rposA: array<vec4<f32>, 8>; // head x,y / base radius / life alpha (r=0 ⇒ inactive slot)
    var rposB: array<vec4<f32>, 8>; // lane_x / wobAmp / fast flag / —
    for (var i = 0; i < 8; i++) {
        let fi = f32(i);
        // Dead-slot skip (bit-exact): slots with fi >= runners had liveK = +0, so their
        // rposA[i].z/.w were exactly +0 — the merge loop's `rj.z <= 1e-5` test already
        // ignores them, and the draw loop breaks at i == runners before reading anything.
        // Writing the zeros explicitly and skipping the lane/lifecycle math (including the
        // slowK runnel-overlap inner loop) changes no downstream value.
        if (fi >= runners) {
            rposA[i] = vec4<f32>(0.0);
            rposB[i] = vec4<f32>(0.0);
            continue;
        }
        let liveK = select(0.0, 1.0, fi < runners);
        let lane_x = mix(-u.aspect * 0.85, u.aspect * 0.85, hash11(fi * 13.7 + 4.2));
        let fast = step(0.74, hash11(fi * 7.9 + 2.2));
        let hSpd = hash11(fi * 5.1);

        // Running+static test — does this fixed lane corridor ride a runnel?
        var slowK = 1.0;
        if (strkR > 0.05) {
            let axWr = u.aspect * 0.98;
            let uIdx = (lane_x / axWr * 0.5 + 0.5) * Nfr - 0.5;
            for (var k = -1; k <= 1; k++) {
                let lj = floor(uIdx) + f32(k);
                if (lj < -0.001 || lj > Nfr + 0.001) { continue; }
                if (hash11(lj * 7.31 + 2.7) < 0.16) { continue; } // same dry-lane gate as channel paint
                let lx = mix(-axWr, axWr, clamp((lj + 0.5) / Nfr, 0.0, 1.0))
                       + (hash11(lj * 3.9 + 8.1) - 0.5) * (2.0 * axWr / Nfr) * 0.4;
                // Worst-case pooled half-width ≈ 0.052·1.6 ≈ 0.083 plus the inner
                // satellite fringe → a 0.13 corridor counts as "rides the runnel".
                if (abs(lane_x - lx) < 0.13) { slowK = 0.9; }
            }
        }

        let speed = mix(mix(0.055, 0.12, hSpd), mix(0.20, 0.32, hSpd), fast) * fall_k * slowK;
        let seed = hash11(fi * 9.3);
        let cyc = fract(t * speed * 0.55 + seed);
        let travel = clamp(cyc / 0.82, 0.0, 1.0);
        let head_y = 1.35 - 2.7 * travel;
        let wobAmp = mix(1.0, 1.6, fast);
        let wob = (sin(head_y * 7.0 + fi * 6.1) * 0.035
                 + sin(head_y * 17.0 + fi * 2.3) * 0.014) * wobAmp;
        let rAlpha = smoothstep(0.0, 0.05, cyc) * (1.0 - smoothstep(0.95, 1.0, cyc));
        let r_head = mix(0.065, 0.105, hash11(fi * 3.3)) * mix(1.0, 0.85, fast);
        rposA[i] = vec4<f32>(lane_x + wob, head_y, r_head * liveK, rAlpha * liveK);
        rposB[i] = vec4<f32>(lane_x, wobAmp, fast, 0.0);
    }

    for (var i = 0; i < 8; i++) {
        if (f32(i) >= runners) { break; }
        let fi = f32(i);
        let rs = rposA[i];
        let rb = rposB[i];
        let lane_x = rb.x;
        let wobAmp = rb.y;

        // --- pairwise merge resolution (see header comment for the rules) ----
        var growR = 0.0;    // radius gained from absorbed smaller drops
        var survive = 1.0;  // visibility factor when a larger drop absorbs this one
        for (var j = 0; j < 8; j++) {
            if (j == i) { continue; }
            let rj = rposA[j];
            if (rj.z <= 1e-5 || rj.w <= 1e-3) { continue; }   // inactive or fully faded slot
            let dj = distance(rs.xy, rj.xy);
            let rsum = rs.z + rj.z;
            // Weight: 0 exactly at first contact (dj == rsum), 1 once circles
            // overlap by a quarter of their combined radius. smoothstep's flat
            // ends make the whole ramp C¹ — merging can never pop.
            let wgt = 1.0 - smoothstep(rsum * 0.75, rsum, dj);
            let iWins = rs.z > rj.z || (rs.z == rj.z && fi < f32(j));
            if (iWins) { growR += 0.5 * rj.z * wgt; }   // R_merged = R_big + ½·R_small
            else       { survive *= 1.0 - wgt; }
        }
        let rE = rs.z + growR;              // merged lens radius
        let aE = rs.w * survive;            // merged lifecycle alpha

        let head = vec2<f32>(rs.x, rs.y);
        let dvec = p - head;
        if (aE > 0.02 && abs(dvec.x) < rE * 2.4 && dvec.y > -rE * 2.2 && dvec.y < 0.68) {
            let stR = mix(1.30, 1.55, rb.z);
            let tlR = rs.z * mix(1.8, 3.6, hash11(fi * 4.9)) * max(tailP, 0.2) * (1.0 + rb.z);
            let aTear = teardrop_alpha(dvec, rE, min(tlR * (rE / max(rs.z, 1e-4)), 0.55),
                                       fi * 3.7 + head.y, stR);
            if (aTear > 0.004) {
                let hd = length(vec2<f32>(dvec.x, dvec.y / stR)) / rE;
                let refr = lens_sample(p, head, clamp(hd, 0.0, 1.2), glow * 1.5,
                                       blurAmt, warmthP, orbSz, depth);
                col_bg = mix(col_bg,
                             drop_shade(refr, dvec, clamp(hd, 0.0, 1.2), rE, 1.45, 1.0),
                             aE * aTear);
            }
        }

        // Satellite residue beads ABOVE the head — kept from v5, but now they are
        // the ONLY thing trailing the runner (the dark wet streak + its bright edge
        // walls were deleted per feedback). Bead slabs quantise `up` so each 1/34
        // band gets one laterally-scattered micro-bead; fadeT → 0 at the trail end
        // keeps their disappearance C¹-smooth.
        let head_y = rs.y;
        let head_x = rs.x;
        let up = p.y - head_y;
        let trailL = mix(0.38, 0.85, rb.z);
        if (up > 0.0 && up < trailL && abs(p.x - head_x) < 0.26 && aE > 0.02) {
            let fadeT = pow(1.0 - up / trailL, 1.5);
            let wobT = (sin(p.y * 7.0 + fi * 6.1) * 0.035 + sin(p.y * 17.0 + fi * 2.3) * 0.014) * wobAmp;
            let wTrail = mix(rs.z * 0.55, rs.z * 0.20, up / trailL);

            // Satellite residue beads with irregular lateral scatter.
            let bead_y = floor(up * 34.0);
            let bh = hash12(vec2<f32>(bead_y, fi * 17.0));
            if (bh > 0.62) {
                let latJ = (fract(bh * 23.9) - 0.5) * wTrail * 1.8;
                let rBd = mix(0.017, 0.005, fract(bh * 47.1)) * mix(0.45, 1.1, fadeT);
                let beadC = vec2<f32>(lane_x + wobT + latJ, head_y + up - (bead_y + 0.5) / 68.0);
                let dvb = p - beadC;
                if (abs(dvb.y) < rBd * 1.7 && abs(dvb.x) < rBd * 1.7) {
                    let rnB2 = length(dvb) / max(rBd, 1e-4);
                    if (rnB2 < 1.55) {
                        col_bg = bead_paint(col_bg, dvb, rnB2, rBd,
                                            mix(0.3, 0.8, fract(bh * 13.3)) * fadeT, fadeT * aE);
                    }
                }
            }
        }
    }

    // ================= glass finish =================
    col_bg *= 0.93 + 0.07 * vnoise(p * 2.6);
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
        // p2.x: number of full-height wavy runnel channels, scaled by aspect ratio.
        super::EffectParam { name: "Streak runnels", min: 0.0, max: 6.0, def: 3.0 },
        // p2.y: global multiplier on teardrop neck/tail length for all droplets & runners.
        // (p2.z / p2.w remain reserved — v5 introduced no new parameters.)
        super::EffectParam { name: "Tail elongation", min: 0.0, max: 1.5, def: 0.9 },
    ],
};