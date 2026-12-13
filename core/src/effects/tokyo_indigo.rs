//! Y2K CHROME — quicksilver splash web with lens-dispersion fringes (refs 21.jpg / 22.jpg).
//! From-scratch rebuild #2: the previous metaball-orbit version read as round chrome
//! droplets; this one targets the reference morphology directly — isolated splash
//! nodes throwing long tapered filaments across black negative space, branching
//! forklets, shed satellite beads, and a pitted membrane mass with puncture holes.
//!
//! **Morphology** (what makes it read as "quicksilver splash", not ribbons):
//! - Hero node: hub + 5 radial tendrils. Each tendril is a *geometric* metaball
//!   chain (radius decays ~0.72x per ball, spacing scales with the local radius),
//!   so kernels always overlap enough to bridge into a continuous strand while
//!   tapering to hairline sharp tips; the last ball carries an occasional tip
//!   droplet about to detach. Two tendrils may fork: a mini-chain peels off at
//!   mid-length with an angular offset — the branching look of ref 21.
//! - Membrane node (ref 22): hub + four slow-wobbling lobes fused into one
//!   irregular sheet, carved by two smoothly pulsing *negative* kernels that open
//!   puncture holes with CA-fringed rims. Interior gets visible worley pitting +
//!   hairline crack seams in patches.
//! - 4 free satellite beads (two as fused peanut pairs) drifting on Lissajous
//!   paths — the isolated droplets of the refs.
//! - Black voids dominate: strands are thin, nodes are modest, nothing tiles the
//!   frame edge-to-edge.
//!
//! **Chromatic aberration** — post-process dispersion (the reference signature):
//! shade a monochrome luminance L(q) at three sample positions offset radially
//! from the screen center by ±δ, δ ramping up toward frame corners like real lens
//! dispersion (~1-3px at 1080p). Interior pixels get identical samples → pure
//! neutral chrome; every high-contrast boundary separates into a warm fringe on
//! one side and a cool cyan/blue fringe on the other, exactly like optical
//! dispersion through curved glass. No explicit edge mask needed — the fringes
//! emerge from the sampling geometry itself, with natural falloff into interiors.
//!
//! **Motion**: every angle/length is a smooth function of time with periods in
//! the 40-160 s band (slow tendril rotation, breathing stretch, anchor wander);
//! merge/split happens continuously through metaball superposition — never jumps.
//!
//! **Param slots** (engine seeds params[] sequentially; p2/p3 unused → zero):
//!   p0.x Flow speed         time multiplier for all motion            [0..2]  def 1.0
//!   p0.y Splash scale       node/tendril/bead size factor             [0.5..2] def 1.0
//!   p0.z Tendril reach      filament length + orbital stretch swing   [0.4..2.2] def 1.15
//!   p0.w Drift range        anchor wander amplitude per cluster       [0..2]  def 1.0
//!   p1.x Aberration         dispersion strength (px displacement)     [0..3]  def 1.2
//!   p1.y Surface detail     worley pitting + crack seams on masses    [0..1]  def 0.7
//!   p1.z Reflection contrast crushes env midtones toward stark dark   [0..1]  def 0.72
//!   p1.w Highlight gain     overall brightness of bands/glints        [0..2.5] def 1.3

pub const EFFECT: super::Effect = super::Effect {
    id: "tokyo_indigo",
    name: "Quicksilver Splash",
    description: "Stretched quicksilver splash filaments with chromatic-aberration fringes on black.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=speed y=size z=reach w=drift
    p1: vec4<f32>, // x=aberration y=detail z=contrast w=gain
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const TAU: f32 = 6.2831853;

// Integer bit-mix hash (proven on this stack): decorrelated per cell/ID.
fn ihash(x: i32, y: i32) -> f32 {
    let q = vec2<u32>(vec2<i32>(x, y));
    var n = q.x * 747796405u + q.y * 2891336453u + 2778022139u;
    n = (n ^ (n >> 15)) * 2246822519u;
    n ^= n >> 13;
    n = (n ^ (n >> 16)) * 3266489917u;
    return f32(n) * (1.0 / 4294967295.0);
}

fn hs(i: i32, s: i32) -> f32 { return ihash(i, s); }

fn hash12(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(i32(p.x * 512.0), i32(p.y * 512.0)));
    var n = q.x * 747796405u + q.y * 2891336453u;
    return f32((n ^ (n >> 15)) * 2246822519u) / 4294967295.0;
}

// Smooth value noise, quintic interpolation.
fn vnoise(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// Worley F1 on jittered cells — the pitted/cellular interior texture of ref 22.
fn worleyF1(x: vec2<f32>) -> f32 {
    let i = floor(x);
    var md = 9.9;
    for (var dy: i32 = -1; dy <= 1; dy += 1) {
        for (var dx: i32 = -1; dx <= 1; dx += 1) {
            let c = vec2<f32>(i.x + f32(dx), i.y + f32(dy));
            let h0 = hash12(c);
            let h1 = fract(h0 * 61.7319);
            let ctr = c + vec2<f32>(fract(h0 * 43758.54), fract(h1 * 24631.77));
            md = min(md, length(x - ctr));
        }
    }
    return md;
}

// ---------------------------------------------------------------------------
// Geometry: every metaball term of the scene in closed form (no tables).
// Accumulators are passed in via a packed vec4 result to stay naga-safe.
// One "term" contributes k/(d2+c) and its analytic gradient; sign can be negative
// (puncture holes carved out of the membrane node).
// ---------------------------------------------------------------------------

fn addBall(acc: ptr<function, f32>, gacc: ptr<function, vec2<f32>>,
           p: vec2<f32>, ctr: vec2<f32>, r2w: f32, soft: f32) {
    let q = p - ctr;
    let d2 = dot(q, q);
    let den = d2 + soft;
    let g = r2w / den;
    *acc += g * g;                                  // squared potential: bounded core, steep skirt
    *gacc -= (4.0 * r2w * g / (den * den)) * q;     // analytic grad of g^2
}

// Hero splash node position at time t (slow Lissajous anchor wander, 90-160 s).
fn heroAnchor(t: f32) -> vec2<f32> {
    let span = clamp(u.aspect * 0.78, 0.9, 3.2);
    let dr = clamp(u.p0.w, 0.0, 2.0);
    return vec2<f32>(-0.34 * span + dr * 0.16 * sin(t * 0.045 + 1.2),
                     -0.06 + dr * 0.13 * cos(t * 0.037));
}

// Field at p: returns vec4(field, grad.x, grad.y, membraneInteriorMetric).
fn fieldG(p: vec2<f32>, t: f32) -> vec4<f32> {
    var F = 0.0;
    var G = vec2<f32>(0.0);

    let sizeP  = clamp(u.p0.y, 0.5, 2.0);
    let reachP = clamp(u.p0.z, 0.4, 2.2);
    let span   = clamp(u.aspect * 0.78, 0.9, 3.2);

    // ---- hero node: hub + radial filament chains ----------------------------
    // Chains are RADIUS-PROPORTIONAL WALKS in two phases: a fat dense base that
    // tapers fast into the hub, then a long thin tail (near-constant plateau
    // radius, wider step ratios) — the pulled-taffy profile of ref 21. Overlap is
    // preserved by construction (tight 0.45r kernels), and `reach` stretches the
    // spacing so strands neck and thin like quicksilver pulled mid-stretch.
    let ha = heroAnchor(t);
    const GAP_BASE: f32 = 1.35;                     // step / local radius, fat section
    const GAP_TAIL: f32 = 1.60;                     // tighter once hairline-thin (smoother necks)
    let stretch = mix(0.70, 1.18, (reachP - 0.4) / 1.8);   // spacing multiplier from reach
    let rhub = 0.140 * sizeP;
    addBall(&F, &G, p, ha, rhub * rhub, pow(rhub * 0.65, 2.0));

    let tendRot = t * 0.014;                        // whole starburst rotates slowly
    for (var mi: i32 = 0; mi < 5; mi += 1) {
        let h0 = hs(mi, 713);
        let thb = f32(mi) * (TAU / 5.0) + h0 * 0.9 + tendRot
                + 0.14 * sin(t * (0.05 + 0.03 * hs(mi, 37)) + f32(mi) * 2.1); // sway
        let bend = (hs(mi, 91) - 0.5) * 1.3;        // arc curl along the whole strand
        let breathe = 1.0 + 0.10 * sin(t * (0.045 + 0.02 * hs(mi, 199)) + f32(mi) * 1.7);
        let lenVar = 0.85 + 1.05 * hs(mi, 61);      // per-tendril heft: fat-long vs thin-short (up from 0.75+0.85h)

        var ang = thb;
        var rj = rhub * 0.52 * lenVar * breathe;    // fat ball fused into the hub rim
        let plateau = rhub * (0.042 + 0.022 * hs(mi, 301));   // hairline tail radius floor (thicker → fewer dots)
        var pos = ha + vec2<f32>(cos(ang), sin(ang)) * (rhub * 0.72);
        for (var j: i32 = 0; j < 9; j += 1) {
            addBall(&F, &G, p, pos, rj * rj, pow(rj * 0.55, 2.0));   // soft kernel widens overlap → continuous strand shading
            // Tip droplet strung just past the last ball — caught mid-detachment.
            if (j == 8 && hs(mi, 511) > 0.40) {
                let drop = pos + vec2<f32>(cos(ang), sin(ang)) * (rj * 2.8);
                addBall(&F, &G, p, drop, pow(rj * 0.8, 2.0), pow(rj * 0.5, 2.0));
            }
            // Curl the heading; a slow traveling wave keeps strands alive.
            ang += bend / 9.0 + 0.04 * sin(t * 0.06 + f32(j) * 0.9 + f32(mi) * 2.3);
            let gap = select(GAP_BASE, GAP_TAIL, f32(j) > 3.5) * rj * stretch * breathe;
            pos += vec2<f32>(cos(ang), sin(ang)) * gap;
            // Decay fast over the first few balls, then hold near-constant for the
            // long thin tail section (floored at the plateau radius).
            let tp = mix(0.78, 1.0, smoothstep(2.5, 5.5, f32(j)));
            rj = max(rj * tp, plateau);
        }

        // Fork: two designated tendrils sprout a diverging mini-chain mid-strand —
        // the branching look of ref 21's stretched web.
        if (mi < 2 && h0 > 0.35) {
            let lenEst = stretch * breathe * rhub * 0.52 * lenVar * 6.2;   // rough chain length
            let forkA = thb + bend * 0.45 + (hs(mi, 77) - 0.5) * 1.2;
            var baseF = ha + vec2<f32>(cos(forkA), sin(forkA)) * (lenEst * 0.45);
            var rf = rhub * 0.52 * lenVar * pow(0.78, 4.0) * 1.05;
            var fAng = forkA + select(-0.42, 0.38, hs(mi, 77) > 0.5);   // diverge left or right
            let fBend = (hs(mi, 129) - 0.5) * 1.6;
            for (var j: i32 = 0; j < 4; j += 1) {
                addBall(&F, &G, p, baseF, rf * rf, pow(rf * 0.45, 2.0));
                fAng += fBend / 4.0;
                baseF = baseF + vec2<f32>(cos(fAng), sin(fAng)) * (1.6 * rf * stretch);
                rf *= 0.80;
            }
        }
    }

    // ---- membrane node (ref 22): fused lobes + pulsing puncture holes ------
    let memC = vec2<f32>(0.52 * span + clamp(u.p0.w, 0.0, 2.0) * 0.14 * sin(t * 0.05 + 4.0),
                         0.26 + clamp(u.p0.w, 0.0, 2.0) * 0.11 * cos(t * 0.043 + 2.2));
    let mhub = 0.105 * sizeP;
    addBall(&F, &G, p, memC, mhub * mhub, pow(mhub * 0.72, 2.0));
    for (var li: i32 = 0; li < 4; li += 1) {
        // Lobes overlap the hub and each other → one irregular sheet, not paws.
        let la = f32(li) * (TAU / 4.0) + t * 0.030 + hs(li, 419) * 1.5;
        let ld = mhub * (0.62 + 0.28 * sin(t * (0.05 + 0.02 * hs(li, 87)) + f32(li)));
        let lr = mhub * (1.00 + 0.25 * hs(li, 55));
        addBall(&F, &G, p, memC + vec2<f32>(cos(la), sin(la) * 0.85) * ld,
                lr * lr, pow(lr * 0.64, 2.0));
    }
    // Two holes carved with negative kernels; each fades in/out over a ~45 s cycle
    // (smooth pulse — never pops), opening ref-22-style punctures in the sheet.
    for (var hi: i32 = 0; hi < 2; hi += 1) {
        let pulse = smoothstep(0.18, 0.62, 0.5 + 0.5 * sin(t * (0.045 + 0.02 * hs(hi, 33)) + f32(hi) * 2.9));
        let ha2 = t * 0.05 + f32(hi) * 3.6;
        let hc = memC + vec2<f32>(cos(ha2), sin(ha2) * 0.8) * mhub * (0.40 + 0.45 * pulse);
        let hr = mhub * (0.40 + 0.16 * hs(hi, 71));
        let q = p - hc;
        let den = dot(q, q) + pow(hr * 0.85, 2.0);
        let kw = -(hr * hr) / den;
        F += kw * (-kw);                            // same squared form, subtractive
        G -= (4.0 * (-(hr * hr)) * kw / (den * den)) * q;
    }

    // ---- free satellite beads: two fused peanut pairs + singles ------------
    for (var bi: i32 = 0; bi < 6; bi += 1) {
        let slot = f32(bi);
        let bx = ((slot / 6.0) * 2.0 - 1.0) * span * 0.86 + (hs(bi, 901) - 0.5) * 0.5;
        let by = (hs(bi, 419) * 2.0 - 1.0) * 0.62;
        let drw = clamp(u.p0.w, 0.0, 2.0);
        let bc = vec2<f32>(bx + drw * 0.15 * sin(t * (0.040 + 0.02 * hs(bi, 27)) + slot),
                           by + drw * 0.12 * cos(t * (0.033 + 0.02 * hs(bi, 63)) + slot * 1.9));
        let br = (0.028 + 0.024 * hs(bi, 163)) * sizeP;
        addBall(&F, &G, p, bc, br * br, pow(br * 0.58, 2.0));
        if (bi < 2) {                               // peanut companion → teardrop reads
            let oa = t * 0.05 + slot * 2.4;
            let cc = bc + vec2<f32>(cos(oa), sin(oa)) * br * 1.7;
            addBall(&F, &G, p, cc, pow(br * 0.70, 2.0), pow(br * 0.5, 2.0));
        }
    }

    // Interior metric: how deep inside the liquid we are (pits/cracks live here).
    let interior = smoothstep(1.35, 2.6, F);
    return vec4<f32>(F, G.x, G.y, interior);
}

// ---------------------------------------------------------------------------
// Monochrome luminance shading L(q): coverage-AA silhouette wall + studio-band
// reflections off slope normals, blown highlights into deep pools (neutral chrome).
// This scalar is what the three CA samples read at offset positions.
// ---------------------------------------------------------------------------
fn shadeL(q: vec2<f32>, t: f32) -> f32 {
    return shade_fg(fieldG(q, t), q, t);
}

// Shading core given a precomputed field evaluation. Split out so fs_main can
// feed the center CA tap's fieldG result straight into the surface-detail pass,
// which needs the same vec4 (its .w interior metric) — one field evaluation per
// pixel instead of two, bit-identical (fieldG is pure).
fn shade_fg(fg: vec4<f32>, q: vec2<f32>, t: f32) -> f32 {
    let F = fg.x;
    var g = vec2<f32>(fg.y, fg.z);

    // Signed distance to the iso-contour F=1 (world units), AA-clamped.
    let gl = max(length(g), 0.02);
    let sd = clamp((F - 1.0) / gl, -4.0, 4.0);
    let aa = 1.9 / u.resolution.y;
    let cov = smoothstep(-aa, aa, sd);
    if (cov <= 0.002) { return 0.0; }

    // Normals come from TWO separated sources so strands shade as smooth glossy
    // tubes: (1) a thin silhouette wall — the field gradient, but only within a few
    // pixels of the iso-contour where its direction is stable and points cleanly
    // out of the mass; (2) analytic swells everywhere else. Interior saddle flips
    // between overlapping chain kernels never touch shading (that beading trap).
    let wallW = aa * 3.2;                           // shell half-width ≈ 3px, res-consistent
    let rimWall = exp(-pow(sd / wallW, 2.0));       // 1 on the contour → 0 inside/outside
    var tv = (g / gl) * (rimWall * 1.9);            // moderate flare: internal saddle crossings stay soft wrinkles

    // Analytic swell gradient — long wavelengths drag slow reflection sweeps across
    // bodies; kept gentle so interiors never flip into env darkness (blotches).
    let s1 = dot(q, vec2<f32>(3.7, 1.6)) - t * 0.050;
    let s2 = dot(q, vec2<f32>(-2.3, 4.2)) + t * 0.041 + 1.7;
    let s3 = dot(q, vec2<f32>(2.0, 2.0)) - t * 0.033;
    tv += vec2<f32>(cos(s1) * 3.7 + cos(s2) * (-2.3) * 0.8 + cos(s3) * 2.0 * 0.6,
                    cos(s1) * 1.6 + cos(s2) * (4.2) * 0.8 + cos(s3) * 2.0 * 0.6) * 0.015;

    let na = normalize(vec3<f32>(-tv.x, -tv.y, 1.0));
    let rd = reflect(vec3<f32>(0.0, 0.0, -1.0), na);
    let he = -rd.y;                                 // elevation: up-facing = bright

    // Azimuthal key bias from upper-left (refs' highlight side).
    let rl = max(length(rd.xy), 1e-4);
    let azd = dot(rd.xy / rl, vec2<f32>(-0.55, -0.83));
    let azm = 0.62 + 0.52 * smoothstep(-0.9, 0.9, azd);

    let cont = clamp(u.p1.z, 0.0, 1.0);
    let tw = mix(1.0, 0.34, cont);                  // contrast tightens every band edge

    // Broad-lit studio room: an ambient floor keeps bodies silver (never blotch
    // black), a wide canopy gradient gives the flowing chrome sweeps, and the razor
    // horizon filament draws the crisp contour streaks of the refs. True darkness
    // now comes from geometry — rim walls facing away from the key.
    var v = 0.21;                                                        // ambient room wash
    v += 0.40 * smoothstep(-0.35, 0.80, he) * azm;                       // broad canopy gradient
    v += 0.92 * exp(-pow((he - 0.10) / (tw * 0.13), 2.0));               // razor horizon filament
    v += 0.24 * exp(-pow((he + 0.78) / 0.50, 2.0)) * azm;                // low floor fill

    // Blown specular glints where the rim wall sweeps through the key — ref 21's hot nodes.
    let hv = normalize(vec3<f32>(-0.42, -0.72, 0.95));
    v += 1.4 * pow(max(dot(rd, hv), 0.0), 160.0) * azm;

    // Smoky anisotropic streaks inside the bright bands (ref 21's brushed interior).
    let sm = 0.78 + 0.32 * vnoise(q * vec2<f32>(2.3, 6.8) + vec2<f32>(t * 0.03, -t * 0.02));
    v *= sm;

    // Moderate crush toward stark studio separation (contrast comes mostly from the
    // razor band against black void — heavy crushing here only made blotches).
    v = pow(clamp(v, 0.0, 1.0), mix(1.00, 1.45, cont));
    return cov * (v * clamp(u.p1.w, 0.0, 2.5) + 0.012);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;          // y-normalized, +y down

    let t = u.time * clamp(u.p0.x, 0.0, 2.0);

    // ---- post-process dispersion: radial per-channel resampling of L(q) ----
    // δ ramps toward frame corners like real lateral CA; interior pixels get three
    // identical samples (neutral chrome), boundaries separate warm/cool by geometry.
    let abP = clamp(u.p1.x, 0.0, 3.0);
    let rn = clamp(length(p) / (u.aspect * 0.85 + 0.2), 0.0, 1.0);
    let dpx = (1.1 + 3.4 * rn * rn) * abP;          // px displacement at this radius (up from 0.9+2.3rn² for stronger corners)
    let delta = dpx * 2.0 / res.y;                  // world units (y-normalized coords)
    let lp = p - vec2<f32>(0.063, -0.047);          // singular point parked off-screen
    let rl = max(length(lp), 1e-3);
    let off = (lp / rl) * delta;

    // Center-tap field shared by the middle CA sample and the detail pass below.
    let fgC = fieldG(p, t);
    let colR = shadeL(p + off, t);
    let colG = shade_fg(fgC, p, t);
    let colB = shadeL(p - off, t);
    var col = vec3<f32>(colR, colG, colB);

    // ---- surface detail on mass interiors (ref 22): worley pitting + cracks --
    // Added identically to all channels → visible texture without disturbing CA.
    // Weighted toward the membrane node so filaments stay polished while the
    // sheet gets its hammered/cracked character — real surface VARIATION, not a
    // uniform filter over everything.
    // fgC.w is smoothstep(1.35, 2.6, F): exactly +0 whenever F <= 1.35 (the vast
    // majority of pixels — black voids dominate). There the whole detail term is
    // (pitD + crackD) * 0 = ±0 added to strictly non-negative channel values, so
    // skipping its noise/worley evaluations is bit-identical; inside masses it
    // runs exactly as before.
    let detP = clamp(u.p1.y, 0.0, 1.0);
    if (detP > 0.01 && fgC.w > 0.0) {
        let interior = fgC.w;
        // Membrane node anchor (same closed form as in fieldG).
        let mSpan = clamp(u.aspect * 0.78, 0.9, 3.2);
        let memC = vec2<f32>(0.52 * mSpan + clamp(u.p0.w, 0.0, 2.0) * 0.14 * sin(t * 0.05 + 4.0),
                             0.26 + clamp(u.p0.w, 0.0, 2.0) * 0.11 * cos(t * 0.043 + 2.2));
        let nearMem = smoothstep(1.15, 0.45, length(p - memC) / max(u.p0.y, 0.5));
        let detW = detP * (0.30 + 0.70 * nearMem);
        let pitPatch = smoothstep(0.42, 0.72, vnoise(p * 1.35 + vec2<f32>(t * 0.02, -t * 0.017)));
        // Worley cell shading: bright centers, dark seams → hammered cellular look.
        let w = worleyF1((p + vec2<f32>(t * 0.008, 0.0)) * 9.5);
        let pitD = (smoothstep(0.04, 0.42, w) - 0.55) * 0.24 * detW * pitPatch;   // up from ±0.17 → stronger cellular texture in sheet
        // Hairline crack seams in their own patches (ref 22's cracked sheet).
        let crLine = 1.0 - smoothstep(0.0, 0.05, abs(vnoise(p * 3.4 + vec2<f32>(7.7, 2.9)) - 0.5));
        let crackPatch = smoothstep(0.52, 0.8, vnoise(p * 0.9 + vec2<f32>(t * 0.013, 4.4)));
        let crackD = -crLine * crackPatch * 0.22 * detW;
        col += vec3<f32>((pitD + crackD) * interior);
    }

    // Gentle grade: whisper-cool shadows / near-neutral highs — chrome, not tinted metal.
    let lum = dot(col, vec3<f32>(0.34));
    col *= mix(vec3<f32>(1.015, 1.005, 0.985), vec3<f32>(0.985, 0.998, 1.02), smoothstep(0.3, 0.0, lum));

    // Linearize (swapchain sRGB-encodes on write) + dither against banding.
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    col += vec3<f32>((ihash(i32(frag.x), i32(frag.y)) - 0.5) * (1.1 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Splash scale", min: 0.5, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Tendril reach", min: 0.4, max: 2.2, def: 1.15 },
        super::EffectParam { name: "Drift range", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Aberration", min: 0.0, max: 3.0, def: 1.5 },         // default up from 1.2 → stronger rainbow fringes
        super::EffectParam { name: "Surface detail", min: 0.0, max: 1.0, def: 0.7 },
        super::EffectParam { name: "Reflection contrast", min: 0.0, max: 1.0, def: 0.72 },
        super::EffectParam { name: "Highlight gain", min: 0.0, max: 2.5, def: 1.3 },
    ],
};
