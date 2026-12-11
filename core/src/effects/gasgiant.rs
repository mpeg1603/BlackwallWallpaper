//! GAS GIANT — a banded gas giant with a tilted, gapped ring system and small
//! shaded moons circling on inclined elliptical orbits. Deep starfield, faint
//! nebula haze, slow differential zonal drift with living band turbulence.
//!
//! Ring/planet interaction (v2 fix): the far ring arc passes strictly BEHIND
//! the planet disc; only the near arc composites in front, its cut across the
//! lower face following the foreshortened equator line. The ring shadow cast
//! onto the cloud bands is SOFT and CURVED: an analytic ray from each surface
//! point toward the light, intersected with the ring plane — the hit locus is
//! the ring plane's intersection conic on the sphere — sampled through a
//! low-frequency density profile widened by a grazing-angle penumbra. Never a
//! straight hard stripe.
//!
//! Color model (v2): no fixed palettes. Each visual layer carries its own RGB
//! accent packed as three f32 slots; each vec4's fourth lane is one control
//! knob. Space and the key light are hardcoded tasteful constants — the lowest
//! priority under the 16-slot budget (see params table at file bottom).

pub const EFFECT: super::Effect = super::Effect {
    id: "gas_giant",
    name: "Gas Giant",
    description: "Banded gas giant with tilted gapped rings and orbiting moons.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    // Per-layer accents (rgb) + one control knob (.w). Slot map in the Rust
    // params table below; kept 1:1 with p0..p3.
    p0: vec4<f32>, // xyz = band-light accent rgb   w = zonal drift speed
    p1: vec4<f32>, // xyz = band-dark accent rgb    w = axial tilt (deg)
    p2: vec4<f32>, // xyz = ring accent rgb         w = ring outer width factor
    p3: vec4<f32>, // xyz = moon accent rgb         w = star density
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const TAU: f32 = 6.28318531;
const SQ: f32 = 0.30; // ring-plane foreshortening (camera slightly above the rings)

// Hardcoded scene constants (kept out of the param budget on purpose):
// deep-space base + nebula tint, and the screen-fixed key light direction/color.
const SPACE_BASE: vec3<f32> = vec3<f32>(0.010, 0.014, 0.024);
const SPACE_HAZE: vec3<f32> = vec3<f32>(0.12, 0.17, 0.26);
const LIGHT_DIR: vec3<f32> = vec3<f32>(-0.76, -0.46, 0.38); // from upper-left, slightly camera side
const LIGHT_COL: vec3<f32> = vec3<f32>(1.00, 0.96, 0.88);   // warm white key light

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
// Sin-free 2D hash (Hoskins-style): the sin-dot variant develops correlated
// plateaus on some software GL backends, which quantizes into visible blocks
// in near-black backgrounds. This one stays well-conditioned everywhere.
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x).yxz * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1,0)), f2.x),
               mix(hash12(i + vec2<f32>(0,1)), hash12(i + vec2<f32>(1,1)), f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var s = 0.0; var a = 0.5; var q = p;
    for (var i = 0; i < 4; i++) { s += a * vnoise(q); q = q * 2.07 + vec2<f32>(13.1, 7.7); a *= 0.5; }
    return s;
}

// Radial ring profile at normalized radius tt (0..1 across the ring span).
// Returns x=opacity shape, y=bright-band factor. Fine striations live here —
// this is for the RINGS themselves only.
fn ring_profile(tt: f32) -> vec2<f32> {
    if (tt < 0.0 || tt > 1.0) { return vec2<f32>(0.0); }
    let tmask = smoothstep(0.0, 0.06, tt) * (1.0 - smoothstep(0.92, 1.0, tt));
    let st1 = vnoise(vec2<f32>(tt * 7.0 + 4.7, 2.0));   // coarse ring groups
    let st2 = vnoise(vec2<f32>(tt * 22.0 + 13.1, 9.0)); // fine striations
    let field = clamp(st1 * 0.68 + st2 * 0.32, 0.0, 1.0);
    let gaps = smoothstep(0.24, 0.42, field);                  // procedural transparency gaps
    let cass = 1.0 - 0.90 * exp(-pow((tt - 0.60) / 0.038, 2.0)); // broad Cassini-like division
    let encke = 1.0 - 0.55 * exp(-pow((tt - 0.875) / 0.011, 2.0)); // narrow Encke-like gap
    let a = tmask * mix(0.62, 1.0, st2) * gaps * cass * encke;
    return vec2<f32>(a, pow(clamp(field * 1.18 - 0.08, 0.0, 1.0), 1.35));
}

// LOW-FREQUENCY sibling of ring_profile used only for the planet's cast ring
// shadow: broad density masses, wide soft transitions — no fine striations —
// so the shadow lands on the clouds as a soft curved belt, never hard stripes.
fn ring_shadow_density(tt: f32) -> f32 {
    if (tt < -0.15 || tt > 1.15) { return 0.0; }
    let t = clamp(tt, 0.0, 1.0);
    let tmask = smoothstep(0.0, 0.22, t) * (1.0 - smoothstep(0.82, 1.05, t));
    let broad = vnoise(vec2<f32>(t * 4.0 + 4.7, 2.0));        // wide density masses only
    let cass = 1.0 - 0.62 * exp(-pow((t - 0.60) / 0.085, 2.0)); // softened division
    return tmask * mix(0.40, 1.0, broad) * cass;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // Screen coords normalized to height; +y points down (framebuffer order).
    let q = (2.0 * frag.xy - res) / res.y;
    let px = 2.0 / res.y; // one pixel in scene units

    // --- params: accent rgb triples; .w lanes are the control knobs ---
    let bandA    = clamp(u.p0.xyz, vec3<f32>(0.0), vec3<f32>(1.5));
    let driftSpd = clamp(u.p0.w, 0.0, 3.0);
    let bandB    = clamp(u.p1.xyz, vec3<f32>(0.0), vec3<f32>(1.5));
    let tiltDeg  = u.p1.w; // consumed only through sin/cos — any value is safe
    let ringCol  = clamp(u.p2.xyz, vec3<f32>(0.0), vec3<f32>(1.5));
    let rWdt     = clamp(u.p2.w, 0.15, 2.6);
    let moonCol  = clamp(u.p3.xyz, vec3<f32>(0.0), vec3<f32>(1.5));
    let stard    = clamp(u.p3.w, 0.0, 1.0);

    // Fixed composition constants (former sliders baked at tasteful defaults).
    let R   = 0.42;   // planet radius (fraction of screen height)
    let rIn = 1.32;   // ring inner edge, in planet radii

    let tilt = radians(tiltDeg);
    let ca = cos(tilt); let sa = sin(tilt);
    let s = vec2<f32>(ca * q.x + sa * q.y, -sa * q.x + ca * q.y); // system frame (equator horizontal)

    // Light fixed in screen space; expressed in the tilted system frame.
    let Ls = normalize(vec3<f32>(ca * LIGHT_DIR.x + sa * LIGHT_DIR.y,
                                 -sa * LIGHT_DIR.x + ca * LIGHT_DIR.y,
                                 LIGHT_DIR.z));
    let Lp = normalize(vec2<f32>(Ls.x, Ls.y)); // in-plane light azimuth (ring wedge shadow)

    let t = u.time;
    // Differential zonal drift phase: one full noise cell per ~80 s at the
    // equator at speed 1 — slow, wallpaper-calm. Bands shear because the
    // advection rate below is latitude-dependent (see surface section).
    let drift = t * (TAU / 80.0) * driftSpd;

    let d = length(s);

    // ---- background: faint nebula grain + two star layers with slow twinkle ----
    let nb = fbm(q * 5.0 + vec2<f32>(t * 0.010, -t * 0.008));
    var col = SPACE_BASE * (0.72 + 0.55 * nb) + SPACE_HAZE * pow(nb, 3.0) * 0.028;

    let sg1 = q * 26.0;
    let g1 = floor(sg1);
    let h1 = hash12(g1 + 3.7);
    if (h1 > 1.0 - 0.030 * stard) {
        let fp = fract(sg1) - (vec2<f32>(0.25) + 0.5 * vec2<f32>(hash12(g1 + 9.1), hash12(g1 + 5.3)));
        let tw = 0.6 + 0.4 * sin(t * (1.0 + 3.0 * hash12(g1 + 7.7)) + h1 * 80.0);
        col += mix(vec3<f32>(1.0), LIGHT_COL, 0.5) * smoothstep(0.10, 0.0, length(fp)) * tw * (0.35 + 0.65 * hash12(g1)) * 0.8;
    }
    let sg2 = q * 9.0;
    let g2 = floor(sg2);
    let h2s = hash12(g2 + 17.3);
    if (h2s > 1.0 - 0.006 * stard) {
        let fp2 = fract(sg2) - (vec2<f32>(0.3) + 0.4 * vec2<f32>(hash12(g2 + 2.9), hash12(g2 + 8.4)));
        col += mix(vec3<f32>(1.0, 0.96, 0.9), LIGHT_COL, 0.5) * smoothstep(0.16, 0.0, length(fp2)) * (0.5 + 0.5 * sin(t * 1.4 + h2s * 60.0)) * 0.9;
    }

    // ---- ring geometry in system frame ----
    let r0 = R * rIn;
    let rr1 = r0 * (1.0 + rWdt);
    let e = vec2<f32>(s.x, s.y / SQ);          // unsquash -> true ring-plane coords
    let rad = length(e) + 1e-6;
    let phi = atan2(e.y, e.x);
    let tt = (rad - r0) / (rr1 - r0);

    // Ring pixel fields: opacity and band brightness with slow streak rotation.
    let prof = ring_profile(tt);
    let rotang = phi - t * 0.02;               // slow differential-look rotation of streaks
    let amv = vnoise(vec2<f32>(cos(rotang) * 2.3 + rad * 1.5, sin(rotang) * 2.3));
    let amfac = 0.86 + 0.28 * amv;             // subtle brightness variation across bands

    // Contact shading where the rings meet the planet silhouette.
    let ao = 1.0 - 0.30 * (1.0 - smoothstep(0.0, 0.14, tt));
    var ring_a = prof.x * ao;

    // ---- depth sort against the sphere -------------------------------------
    // Inside the disc only the NEAR half of the ring plane (camera side) may
    // draw over the planet; the far arc passes strictly behind it. The cut is
    // the foreshortened equator line, feathered ~1px to kill aliasing.
    let in_disc_mask = clamp((R - d) / px + 0.5, 0.0, 1.0);
    let edgeW = 3.0 * px * SQ; // ~1 screen pixel at the squash factor
    ring_a *= mix(1.0, smoothstep(-edgeW, edgeW, s.y), in_disc_mask);

    // ---- gas giant surface --------------------------------------------------
    var pcol = vec3<f32>(0.0);
    if (in_disc_mask > 0.0) {
        let st = s / R;                                 // disc-normalized coords
        let lat = clamp(st.y, -1.0, 1.0);

        // Differential rotation envelope: 1 at the equator -> 0 at the poles,
        // so every advected field shears like Jupiter/Saturn zonal flow.
        let shear = max(cos(lat * 1.5708), 0.0);

        // Advected turbulence: noise sampled at longitude offsets that creep at
        // latitude-dependent rates (the drift) plus a whisper of independent
        // time morphing, so bands shimmer even when the drift knob is zero.
        let ax = st.x * 1.6 - drift * (0.35 + 0.65 * shear);
        let bx = st.x * 4.8 - drift * (0.55 + 0.75 * shear) + t * 0.004;
        let w1 = fbm(vec2<f32>(ax, lat * 5.2 + t * 0.006)) - 0.5;   // big eddies warp the belts
        let w2 = vnoise(vec2<f32>(bx, lat * 11.0)) - 0.5;           // finer shear detail
        let bend = 0.85 * (w1 * 2.1 + w2 * 0.9);
        let lw = lat + bend * 0.055;                                 // warped latitude

        // Zonal belts: coarse primaries + turbulence erosion within the bands.
        let b1 = sin(lw * 13.0 + 0.6);
        let turb = fbm(vec2<f32>(bx * 1.4, lat * 17.0 - t * 0.008)) - 0.5; // in-band shimmer
        let bn = clamp(b1 * 0.74 + turb * (0.55 + 0.45 * b1 * b1), -1.0, 1.0);

        var alb = mix(bandB, bandA, smoothstep(-0.45, 0.55, bn));
        // Polar tint: dark accent pulled toward the shadow base (cooler/darker
        // poles — derived, no dedicated slot in the 16-slot budget).
        let polar = smoothstep(0.62, 1.00, abs(lw));
        alb = mix(alb, bandB * 0.42 + SPACE_BASE * 2.4, polar * 0.7);
        // Bright equatorial zone from the light accent.
        alb += bandA * exp(-lw * lw * 14.0) * 0.06;

        // One subtle storm oval for texture (keeps the face from reading flat).
        let sp = (st - vec2<f32>(-0.34, 0.20)) / vec2<f32>(0.17, 0.10);
        alb = mix(alb, bandB * 1.25, exp(-dot(sp, sp) * 1.6) * 0.38);

        // Sphere shading: wrapped key light + limb darkening.
        let rr2 = min(dot(st, st), 1.0);
        let nz = sqrt(1.0 - rr2);
        let N = normalize(vec3<f32>(st.x, st.y, nz));
        let lamw = clamp((dot(N, Ls) + 0.20) / 1.20, 0.0, 1.0);
        var pshade = (0.07 + pow(lamw, 1.35)) * mix(0.45, 1.0, pow(nz, 0.5));

        // ---- soft CURVED ring shadow ----------------------------------------
        // Analytic occlusion: march from the surface point P=(st, nz) toward
        // the light and intersect the z=0 ring plane (Q below). The locus of Q
        // over the sphere is the ring plane's intersection conic — a curve that
        // hugs the planet like real cast ring shadows. Density comes from the
        // low-frequency profile; the radial edges are widened by a penumbra
        // that grows toward grazing incidence (two offset taps averaged).
        let lamN = clamp(dot(N, Ls), 0.0, 1.0);
        var shadow = 0.0;
        if (lamN > 0.02) {
            let backQ = vec2<f32>(st.x, st.y) - Ls.xy * (nz / max(Ls.z, 0.15));
            let radQ = length(vec2<f32>(backQ.x, backQ.y / SQ)) * R; // ring-plane metric, s-units
            let tsh = (radQ - r0) / (rr1 - r0);
            let graze = 1.0 - lamN;
            let wPen = 0.045 + 0.16 * graze;              // penumbra width in tt units
            // Average of three radial taps ≈ soft-edged density (no hard cuts).
            let dens = (ring_shadow_density(tsh - wPen)
                      + ring_shadow_density(tsh)
                      + ring_shadow_density(tsh + wPen)) / 3.0;
            shadow = dens * smoothstep(0.02, 0.45, lamN); // night side gets no cast shadow
        }

        // Key light carries LIGHT_COL; the night side falls toward the space base.
        let litc = mix(vec3<f32>(0.60), LIGHT_COL, pow(lamw, 1.2));
        pcol = alb * pshade * litc * (1.0 - 0.62 * shadow);

        // Atmospheric rim on the lit limb: light accent × band-light tint.
        let fres = pow(1.0 - nz, 2.4);
        pcol += LIGHT_COL * bandA * fres * (0.10 + 0.38 * lamN);
    }

    // Composite: planet surface (inside disc) or space behind the rings.
    col = mix(col, pcol, in_disc_mask);

    if (ring_a > 0.003) {
        let bcol = clamp(prof.y * amfac, 0.0, 1.0);
        var rc = ringCol * (0.45 + 0.75 * bcol);
        // Subtle warm/cool zone tinting across the band radius.
        let tintn = vnoise(vec2<f32>(tt * 3.0 + 7.1, 21.7));
        rc *= mix(vec3<f32>(0.95, 0.97, 1.04), vec3<f32>(1.05, 1.00, 0.90), tintn);
        // Planet's shadow wedge across the rings (anti-light half-plane).
        let alongd = dot(e, Lp);
        let perp = abs(Lp.x * e.y - Lp.y * e.x);
        let wedge = (1.0 - smoothstep(0.75 * R, 1.15 * R, perp))
                  * (1.0 - smoothstep(-0.30 * R, 0.05 * R, alongd));
        rc *= 1.0 - 0.82 * wedge;
        // Partial transparency: thin/dim ring regions blend with what is behind.
        col = mix(col, rc, min(ring_a * (0.55 + 0.45 * bcol) * 0.97, 1.0));
    }

    // Soft atmospheric halo bleeding just past the limb.
    col += LIGHT_COL * bandA * exp(-max(d - R, 0.0) * (13.0 / R)) * step(R, d) * 0.10;

    // ---- orbiting moons: inclined ellipses sharing the moon accent ----------
    for (var k = 0u; k < 2u; k++) {
        let fk = f32(k);
        let h1m = hash11(fk * 7.31 + 0.5);
        let h2m = hash11(fk * 3.97 + 11.7);
        let h3m = hash11(fk * 9.13 + 23.1);
        let h4m = hash11(fk * 5.71 + 31.9);
        let h5m = hash11(fk * 8.47 + 41.3);
        let h6m = hash11(fk * 6.29 + 53.7);

        let om = mix(1.60, 2.85, h1m) * R;               // orbit radius (planet radii)
        let sqk = SQ * mix(0.55, 1.25, h2m);             // own inclination feel
        let bok = (h3m - 0.5) * 0.40 * R;                // offset off the ring plane
        let wk = (0.06 + 0.12 * h4m) / pow(om / R, 0.85); // Kepler-ish: inner faster
        let ph = h5m * TAU + t * wk * 2.2;

        let mc = vec2<f32>(cos(ph) * om, sin(ph) * om * sqk) + vec2<f32>(0.0, bok);
        let radm = clamp(R * (0.10 + 0.15 * h6m), 0.015, R * 0.8);

        let mp = s - mc;
        let dd = length(mp) + 1e-6;
        var maa = clamp((radm - dd) / px + 0.5, 0.0, 1.0); // disc coverage with AA
        if (maa > 0.0) {
            // Far half of the orbit: hide the part crossing the planet's disc.
            let mys = sin(ph) * om * sqk;                // unoffset y: sign = near/far
            var occ = 1.0;
            if (mys < 0.0) {
                occ = smoothstep(R - 2.0 * px, R + 2.0 * px, d);
                maa *= occ;
            }
            let mn = mp / radm;
            let nzk = sqrt(max(1.0 - min(dot(mn, mn), 1.0), 0.0));
            let Nk = normalize(vec3<f32>(mn.x, mn.y, nzk));
            let lamk = clamp((dot(Nk, Ls) + 0.05) / 1.05, 0.0, 1.0);

            // Moon accent with gentle per-moon luminance jitter so the pair
            // doesn't read as exact clones; lit side tinted by the key light.
            let albM = moonCol * (0.82 + 0.36 * fract(h4m * 7.13));
            let mshade = (0.06 + 1.05 * pow(lamk, 1.45)) * mix(0.62, 1.0, pow(nzk, 0.5));
            col = mix(col, albM * mshade * LIGHT_COL, maa);
        }
    }

    // Vignette + dither (house style).
    let pp = q;
    col *= clamp(1.0 - 0.34 * dot(pp * 0.42, pp * 0.42), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    // Slot map — 16 f32 slots (p0.x..p3.w). Each accent triple owns the xyz
    // lanes of one vec4; that vec4's w lane is a control knob. This is the v2
    // layout and DIFFERS from v1 (which had 15 scalar sliders incl. a palette
    // index) — migration notes live in the task report.
    params: &[
        super::EffectParam { name: "Band light R", min: 0.0, max: 1.0, def: 0.87 },   // p0.x giant accent A (light bands) r
        super::EffectParam { name: "Band light G", min: 0.0, max: 1.0, def: 0.78 },   // p0.y ... g
        super::EffectParam { name: "Band light B", min: 0.0, max: 1.0, def: 0.62 },   // p0.z ... b — warm ivory
        super::EffectParam { name: "Drift speed",  min: 0.0, max: 3.0, def: 1.0 },    // p0.w zonal drift multiplier
        super::EffectParam { name: "Band dark R",  min: 0.0, max: 1.0, def: 0.62 },   // p1.x giant accent B (dark bands) r
        super::EffectParam { name: "Band dark G",  min: 0.0, max: 1.0, def: 0.35 },   // p1.y ... g
        super::EffectParam { name: "Band dark B",  min: 0.0, max: 1.0, def: 0.24 },   // p1.z ... b — burnt sienna
        super::EffectParam { name: "Axial tilt",   min: -45.0, max: 45.0, def: 16.0 }, // p1.w degrees (safe for any input via sin/cos)
        super::EffectParam { name: "Ring R",       min: 0.0, max: 1.0, def: 0.82 },   // p2.x ring accent r
        super::EffectParam { name: "Ring G",       min: 0.0, max: 1.0, def: 0.74 },   // p2.y ring accent g
        super::EffectParam { name: "Ring B",       min: 0.0, max: 1.0, def: 0.58 },   // p2.z ... b — pale gold
        super::EffectParam { name: "Ring width",   min: 0.15, max: 2.6, def: 0.9 },   // p2.w outer width factor (x inner radius)
        super::EffectParam { name: "Moon R",       min: 0.0, max: 1.0, def: 0.48 },   // p3.x moon/planet accent r
        super::EffectParam { name: "Moon G",       min: 0.0, max: 1.0, def: 0.55 },   // p3.y ... g
        super::EffectParam { name: "Moon B",       min: 0.0, max: 1.0, def: 0.72 },   // p3.z ... b — slate blue
        super::EffectParam { name: "Star density", min: 0.0, max: 1.0, def: 0.45 },   // p3.w background star amount
    ],
};