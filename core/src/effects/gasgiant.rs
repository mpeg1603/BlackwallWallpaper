//! GAS GIANT — a banded gas giant with a tilted, gapped ring system and small
//! shaded planets circling on inclined elliptical orbits. Deep starfield,
//! faint nebula haze, calm zonal drift. Rings occlude correctly: the far side
//! passes behind the planet, the near side sweeps in front; the planet casts a
//! shadow wedge across the rings and ring density stripes its day side.
//! Four curated palettes (slot p3.x): 0 ice-saturn, 1 crimson glow,
//! 2 dusky amber, 3 ivory giant — each tinting bands, rings, rim light and moons.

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
    p0: vec4<f32>, // x=planet radius y=band turbulence z=axial tilt deg w=star density
    p1: vec4<f32>, // x=moon count y=moon size scale z=orbit speed w=accent glow
    p2: vec4<f32>, // x=ring inner edge (x planet radii) y=ring width factor z=band detail w=brightness
    p3: vec4<f32>, // x=palette 0..3 y=band drift z=moon hue blend w=unused
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const PI: f32 = 3.14159265;
const SQ: f32 = 0.30; // ring-plane foreshortening (camera slightly above the rings)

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

struct Pal {
    space: vec3<f32>, haze: vec3<f32>,
    bandA: vec3<f32>, bandB: vec3<f32>, bandC: vec3<f32>,
    rim: vec3<f32>, ringBase: vec3<f32>, ringHot: vec3<f32>,
    moon1: vec3<f32>, moon2: vec3<f32>, glowAmt: f32,
}

// Field order for positional construction below:
// space, haze, bandA, bandB, bandC, rim, ringBase, ringHot, moon1, moon2, glow.
fn palette(i: i32) -> Pal {
    if (i == 1) { // crimson glow — ember world with incandescent gold rings + dark moons
        return Pal(
            vec3<f32>(0.011, 0.005, 0.009), vec3<f32>(0.24, 0.07, 0.10),
            vec3<f32>(0.86, 0.34, 0.30), vec3<f32>(0.55, 0.13, 0.17), vec3<f32>(0.24, 0.045, 0.08),
            vec3<f32>(1.00, 0.46, 0.36), vec3<f32>(0.72, 0.16, 0.22), vec3<f32>(1.00, 0.78, 0.32),
            vec3<f32>(0.11, 0.11, 0.14), vec3<f32>(0.45, 0.50, 0.60), 1.7);
    }
    if (i == 2) { // dusky amber — warm brown-gold giant, khaki rings, sage moons
        return Pal(
            vec3<f32>(0.014, 0.012, 0.006), vec3<f32>(0.26, 0.20, 0.08),
            vec3<f32>(0.78, 0.60, 0.28), vec3<f32>(0.40, 0.32, 0.15), vec3<f32>(0.16, 0.13, 0.06),
            vec3<f32>(1.00, 0.74, 0.40), vec3<f32>(0.58, 0.50, 0.32), vec3<f32>(0.92, 0.82, 0.56),
            vec3<f32>(0.58, 0.60, 0.48), vec3<f32>(0.76, 0.68, 0.50), 0.35);
    }
    if (i == 3) { // ivory giant — cream Jupiter with soft beige rings
        return Pal(
            vec3<f32>(0.013, 0.013, 0.017), vec3<f32>(0.20, 0.18, 0.14),
            vec3<f32>(0.91, 0.86, 0.73), vec3<f32>(0.70, 0.62, 0.46), vec3<f32>(0.45, 0.39, 0.29),
            vec3<f32>(1.00, 0.95, 0.82), vec3<f32>(0.60, 0.56, 0.47), vec3<f32>(0.93, 0.89, 0.77),
            vec3<f32>(0.52, 0.56, 0.64), vec3<f32>(0.68, 0.65, 0.60), 0.30);
    }
    // ice saturn (default) — pale blue-white bands, silver rings, slate/tan moons
    return Pal(
        vec3<f32>(0.011, 0.015, 0.023), vec3<f32>(0.14, 0.20, 0.28),
        vec3<f32>(0.80, 0.87, 0.89), vec3<f32>(0.58, 0.55, 0.49), vec3<f32>(0.30, 0.36, 0.42),
        vec3<f32>(0.84, 0.93, 1.00), vec3<f32>(0.52, 0.56, 0.60), vec3<f32>(0.93, 0.91, 0.83),
        vec3<f32>(0.60, 0.65, 0.72), vec3<f32>(0.74, 0.67, 0.55), 0.25);
}

// Radial ring profile at normalized radius tt (0..1 across the ring span).
// Returns x=opacity shape, y=bright-band factor, z=noise field. Shared by the
// real rings and the offset sample used for the planet's ring-shadow stripes.
fn ring_profile(tt: f32, det: f32) -> vec3<f32> {
    if (tt < 0.0 || tt > 1.0) { return vec3<f32>(0.0); }
    let tmask = smoothstep(0.0, 0.05, tt) * (1.0 - smoothstep(0.93, 1.0, tt));
    let st1 = vnoise(vec2<f32>(tt * det * 7.0 + 4.7, 2.0));   // coarse ring groups
    let st2 = vnoise(vec2<f32>(tt * det * 22.0 + 13.1, 9.0)); // fine striations
    let field = clamp(st1 * 0.68 + st2 * 0.32, 0.0, 1.0);
    let gaps = smoothstep(0.24, 0.42, field);                  // procedural transparency gaps
    let cass = 1.0 - 0.90 * exp(-pow((tt - 0.60) / 0.038, 2.0)); // broad Cassini-like division
    let encke = 1.0 - 0.55 * exp(-pow((tt - 0.875) / 0.011, 2.0)); // narrow Encke-like gap
    let a = tmask * mix(0.62, 1.0, st2) * gaps * cass * encke;
    return vec3<f32>(a, pow(clamp(field * 1.18 - 0.08, 0.0, 1.0), 1.35), field);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // Screen coords normalized to height; +y points down (framebuffer order).
    let q = (2.0 * frag.xy - res) / res.y;
    let px = 2.0 / res.y; // one pixel in scene units

    // --- params (clamped) ---
    let R       = clamp(u.p0.x, 0.18, 0.70);
    let tb      = clamp(u.p0.y, 0.0, 3.0);
    let tilt    = radians(clamp(u.p0.z, -45.0, 45.0));
    let stard   = clamp(u.p0.w, 0.0, 1.0);
    let nmoon   = floor(clamp(u.p1.x, 0.0, 4.0));
    let mscale  = clamp(u.p1.y, 0.2, 2.5);
    let ospd    = clamp(u.p1.z, 0.0, 3.0);
    let glow    = clamp(u.p1.w, 0.0, 2.0);
    let r_in    = clamp(u.p2.x, 1.05, 1.85);
    let r_wdt   = clamp(u.p2.y, 0.15, 2.6);
    let det     = clamp(u.p2.z, 1.0, 8.0);
    let rbright = clamp(u.p2.w, 0.15, 2.0);
    let pal_i   = i32(floor(clamp(u.p3.x, 0.0, 3.0) + 0.5));
    let drift   = clamp(u.p3.y, 0.0, 3.0);
    let hueb    = clamp(u.p3.z, 0.0, 1.0);

    let pal = palette(pal_i);

    // Axial/system tilt: rings + bands share it; light stays fixed in screen space.
    let ca = cos(tilt); let sa = sin(tilt);
    let s = vec2<f32>(ca * q.x + sa * q.y, -sa * q.x + ca * q.y); // system frame (equator horizontal)
    // Light: from upper-left with a strong lateral key (visible terminators on
    // planet and moons), slight camera-side fill. Expressed in system space.
    let Lw = normalize(vec3<f32>(-0.72, -0.48, 0.50));
    let Ls = vec3<f32>(ca * Lw.x + sa * Lw.y, -sa * Lw.x + ca * Lw.y, Lw.z);
    let Lp = normalize(vec2<f32>(Ls.x, Ls.y)); // in-plane light azimuth (shadow geometry)

    let t = u.time;
    let dr = t * 0.012 * drift;   // zonal drift phase

    let d = length(s);

    // ---- background: faint nebula grain + two star layers with slow twinkle ----
    // High-frequency low-amplitude noise: reads as fine cosmic grain, avoids
    // large-scale cell structure that quantizes visibly in near-black space.
    let nb = fbm(q * 5.0 + vec2<f32>(t * 0.010, -t * 0.008));
    var col = pal.space * (0.72 + 0.55 * nb) + pal.haze * pow(nb, 3.0) * 0.028;

    let sg1 = q * 26.0;
    let g1 = floor(sg1);
    let h1 = hash12(g1 + 3.7);
    if (h1 > 1.0 - 0.030 * stard) {
        let fp = fract(sg1) - (vec2<f32>(0.25) + 0.5 * vec2<f32>(hash12(g1 + 9.1), hash12(g1 + 5.3)));
        let tw = 0.6 + 0.4 * sin(t * (1.0 + 3.0 * hash12(g1 + 7.7)) + h1 * 80.0);
        col += mix(vec3<f32>(1.0), pal.rim, 0.35) * smoothstep(0.10, 0.0, length(fp)) * tw * (0.35 + 0.65 * hash12(g1)) * 0.8;
    }
    let sg2 = q * 9.0;
    let g2 = floor(sg2);
    let h2s = hash12(g2 + 17.3);
    if (h2s > 1.0 - 0.006 * stard) {
        let fp2 = fract(sg2) - (vec2<f32>(0.3) + 0.4 * vec2<f32>(hash12(g2 + 2.9), hash12(g2 + 8.4)));
        col += mix(vec3<f32>(1.0, 0.96, 0.9), pal.rim, 0.5) * smoothstep(0.16, 0.0, length(fp2)) * (0.5 + 0.5 * sin(t * 1.4 + h2s * 60.0)) * 0.9;
    }

    // ---- ring geometry in system frame ----
    let r0 = R * r_in;
    let r1 = R * r_in * (1.0 + r_wdt);
    let e = vec2<f32>(s.x, s.y / SQ);          // unsquash -> true ring-plane coords
    let rr = length(e) + 1e-6;
    let phi = atan2(e.y, e.x);
    let tt = (rr - r0) / (r1 - r0);

    // Ring pixel fields: opacity, band brightness, angular streak variation.
    let prof = ring_profile(tt, det);
    let rotang = phi - t * 0.025;              // slow differential-look rotation of streaks
    let amv = vnoise(vec2<f32>(cos(rotang) * 2.3 + rr * 1.5, sin(rotang) * 2.3));
    let amfac = 0.86 + 0.28 * amv;             // subtle brightness variation across bands

    // Planet shadow wedge cast across the rings (anti-light half-plane).
    let alongd = dot(e, Lp);
    let perp = abs(Lp.x * e.y - Lp.y * e.x);
    let wedge = (1.0 - smoothstep(0.75 * R, 1.15 * R, perp))
              * (1.0 - smoothstep(-0.30 * R, 0.05 * R, alongd))
              * (1.0 - 0.25 * clamp(tt, 0.0, 1.0));

    // Contact shading where rings meet the planet silhouette.
    let ao = 1.0 - 0.30 * (1.0 - smoothstep(0.0, 0.14, tt));

    var ring_a = prof.x * ao;
    // Occlusion: inside the disc only the NEAR side (lower half, y-down) shows;
    // the far side passes behind the planet. Softened over ~2px to kill aliasing.
    let in_disc_mask = clamp((R - d) / px + 0.5, 0.0, 1.0);
    ring_a *= mix(1.0, smoothstep(-1.5 * px, 1.5 * px, s.y), in_disc_mask);

    // ---- gas giant surface (computed first so near-side rings composite OVER it) ----
    var pcol = vec3<f32>(0.0);
    if (in_disc_mask > 0.0) {
        let st = s / R;                                 // disc-normalized coords
        let lat = clamp(st.y, -1.2, 1.2);

        // Domain-warped latitude -> turbulent zonal belts drifting at shear speeds.
        let w1 = fbm(vec2<f32>(st.x * 1.1 - dr * 0.7, lat * 5.8) + 3.1) - 0.5;
        let w2 = vnoise(vec2<f32>(st.x * 5.5 + dr * 1.7, lat * 11.0)) - 0.5;
        let bend = tb * (w1 * 2.2 + w2 * 0.9);
        let lw = lat + bend * 0.06;

        let b1 = sin(lw * 12.5 + 0.6);
        let b2 = sin(lw * 27.0 - dr * 4.0 + bend * 2.2);
        let bn = clamp(0.60 * b1 + 0.40 * b2, -1.0, 1.0);

        var alb = mix(pal.bandB, pal.bandA, smoothstep(-0.35, 0.50, bn));
        let polar = smoothstep(0.62, 0.98, abs(lw));
        alb = mix(alb, pal.bandC * 0.85, polar * 0.75);
        alb += pal.bandA * exp(-lw * lw * 10.0) * 0.05;             // bright equatorial zone

        // One subtle storm oval for texture (keeps the face from reading flat).
        let sp = (st - vec2<f32>(-0.34, 0.20)) / vec2<f32>(0.17, 0.10);
        alb = mix(alb, pal.bandC, exp(-dot(sp, sp) * 1.6) * 0.30);

        // Sphere shading with a soft-wrapped key light + limb darkening.
        let rr2 = min(dot(st, st), 1.0);
        let nz = sqrt(1.0 - rr2);
        let N = normalize(vec3<f32>(st.x, st.y, nz));
        let lamw = clamp((dot(N, Ls) + 0.25) / 1.25, 0.0, 1.0);
        var pshade = (0.08 + pow(lamw, 1.42)) * mix(0.50, 1.0, pow(nz, 0.5));

        // Ring shadows stripe the day side: sample ring density offset anti-light.
        let esh = e - vec2<f32>(Lp.x, Lp.y / SQ) * (R * 0.55);
        let tsh = (length(esh) - r0) / (r1 - r0);
        let prof_sh = ring_profile(tsh, det).x;
        pshade *= 1.0 - 0.38 * prof_sh * clamp(lamw * 1.6, 0.0, 1.0);

        pcol = alb * pshade;
        // Atmospheric rim on the lit limb.
        let fres = pow(1.0 - nz, 2.2);
        pcol += pal.rim * fres * (0.16 + 0.45 * clamp(dot(N, Ls), 0.0, 1.0));
    }

    // Composite: planet surface (inside disc) or space behind the rings.
    col = mix(col, pcol, in_disc_mask);

    if (ring_a > 0.003) {
        let bcol = clamp(prof.y * amfac, 0.0, 1.0);
        var rc = mix(pal.ringBase * 0.55, pal.ringHot, bcol);
        // Subtle warm/cool zone tinting across the band radius (band color variety).
        let tintn = vnoise(vec2<f32>(tt * 3.0 + 7.1, 21.7));
        rc *= mix(vec3<f32>(0.93, 0.96, 1.05), vec3<f32>(1.06, 1.00, 0.88), tintn);
        // Incandescent emission for glow-heavy palettes (crimson's gold bands).
        let emis = pal.ringHot * pal.glowAmt * pow(bcol, 3.0) * mix(1.2, 0.6, clamp(tt, 0.0, 1.0));
        rc = (rc + emis) * rbright * mix(1.0, 0.85, clamp(tt, 0.0, 1.0));
        rc *= 1.0 - 0.74 * wedge;                       // planet's shadow across the rings
        col = mix(col, rc, min(ring_a * 0.96, 1.0));
    }

    // Soft atmospheric halo bleeding just past the limb.
    col += pal.rim * exp(-max(d - R, 0.0) * (11.0 / R)) * step(R, d) * 0.13;

    // ---- orbiting moons/planets: inclined ellipses, per-moon accent colors ----
    for (var k = 0u; k < 4u; k++) {
        if (f32(k) >= nmoon) { break; }
        let fk = f32(k);
        let h1m = hash11(fk * 7.31 + 0.5);
        let h2m = hash11(fk * 3.97 + 11.7);
        let h3m = hash11(fk * 9.13 + 23.1);
        let h4m = hash11(fk * 5.71 + 31.9);
        let h5m = hash11(fk * 8.47 + 41.3);
        let h6m = hash11(fk * 6.29 + 53.7);

        let om = mix(1.55, 3.30, h1m) * R;               // orbit radius (planet radii)
        let sqk = SQ * mix(0.50, 1.30, h2m);             // own inclination feel
        let bok = (h3m - 0.5) * 0.44 * R;                // offset off the ring plane
        let wk = ospd * (0.05 + 0.11 * h4m) / pow(om / R, 0.85); // Kepler-ish: inner faster
        let ph = h5m * 6.2832 + t * wk;

        let mc = vec2<f32>(cos(ph) * om, sin(ph) * om * sqk) + vec2<f32>(0.0, bok);
        let rad = clamp(R * mscale * (0.09 + 0.17 * h6m), 0.015, R * 0.8);

        let mp = s - mc;
        let dd = length(mp) + 1e-6;
        var maa = clamp((rad - dd) / px + 0.5, 0.0, 1.0); // disc coverage with AA
        if (maa > 0.0) {
            // Far half of the orbit: hide the part crossing the planet's disc.
            let mys = sin(ph) * om * sqk;                // unoffset y: sign = near/far
            var occ = 1.0;
            if (mys < 0.0) {
                occ = smoothstep(R - 2.0 * px, R + 2.0 * px, d);
                maa *= occ;
            }
            let mn = mp / rad;
            let nzk = sqrt(max(1.0 - min(dot(mn, mn), 1.0), 0.0));
            let Nk = normalize(vec3<f32>(mn.x, mn.y, nzk));
            let lamk = clamp((dot(Nk, Ls) + 0.05) / 1.05, 0.0, 1.0);

            // Accent albedo: muted rock ramps blended toward palette accents by hueb.
            let rampA = mix(pal.moon1, pal.moon2, h6m);
            let rampB = mix(pal.ringHot * 0.85, pal.rim, fract(h6m * 7.13));
            let albk = mix(rampA, rampB, hueb);
            let mshade = (0.06 + 1.05 * pow(lamk, 1.45)) * mix(0.62, 1.0, pow(nzk, 0.5));

            col = mix(col, albk * mshade, maa);
            // Faint accent halo when the glow knob is up (never over an occluded limb).
            col += albk * exp(-max(dd - rad, 0.0) * (24.0 / rad)) * (1.0 - maa) * occ * (0.18 * glow);
        }
    }

    // Vignette + dither (house style).
    let pp = q;
    col *= clamp(1.0 - 0.34 * dot(pp * 0.42, pp * 0.42), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Planet size", min: 0.18, max: 0.70, def: 0.42 },
        super::EffectParam { name: "Band turbulence", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Axial tilt", min: -45.0, max: 45.0, def: 16.0 },
        super::EffectParam { name: "Star density", min: 0.0, max: 1.0, def: 0.45 },
        super::EffectParam { name: "Moon count", min: 0.0, max: 4.0, def: 2.0 },
        super::EffectParam { name: "Moon size", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Orbit speed", min: 0.0, max: 3.0, def: 0.9 },
        super::EffectParam { name: "Accent glow", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Ring inner edge", min: 1.05, max: 1.85, def: 1.32 },
        super::EffectParam { name: "Ring width", min: 0.15, max: 2.6, def: 0.9 },
        super::EffectParam { name: "Ring detail", min: 1.0, max: 8.0, def: 3.5 },
        super::EffectParam { name: "Ring brightness", min: 0.15, max: 2.0, def: 1.0 },
        // p3.x palette index: 0 ice-saturn | 1 crimson glow | 2 dusky amber | 3 ivory giant.
        super::EffectParam { name: "Palette (0-3)", min: 0.0, max: 3.0, def: 0.0 },
        super::EffectParam { name: "Band drift", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Moon hue blend", min: 0.0, max: 1.0, def: 0.0 },
    ],
};