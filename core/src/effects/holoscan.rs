//! HOLOGLOBE — a rotating wireframe hologram globe projected above its emitter
//! pad. See-through sphere (both hemispheres, back side dimmer), meridian /
//! parallel grid with resolution-stable hairlines, hot equator, data pulses
//! sliding along latitude tracks, a scanner meridian sweeping with a fading
//! trail, two precessing orbit rings carrying amber satellites that dim as
//! they pass behind the globe, a volumetric projection cone with rising dust,
//! and sparse HUD furniture (corner brackets, drifting edge tick-rulers,
//! leader-line callouts with re-rolling text bars). A scan band eases up and
//! down the globe; faint CRT scanlines cover everything. Colors are authored
//! display-referred and linearized on write because the swapchain target is
//! sRGB-encoded. Hashes are fract-only (Hoskins-style) — sin-dot degenerates.
//!
//! Param slots (p0..p1 used, 16 f32 available):
//!   p0.x Scanline density   (8..160, def 72)     CRT lines across height
//!   p0.y Spin rate          (0..3, def 0.55)     globe rotation speed
//!   p0.z Scan sweep         (0..2.5, def 1.0)    scan-band vertical sweep
//!   p0.w Holo glow          (0.15..2.5, def 1.0) hologram + cone brightness
//!   p1.x Orbit rings        (0..1, def 0.75)     ring/satellite presence
//!   p1.y HUD detail         (0..1, def 0.8)      brackets/rulers/callouts/dots
//!   p1.z Accent hue         (0..1, def 0.15)     cyan -> magenta palette mix
//!   p1.w Interference       (0..1, def 0.35)     jitter / flicker instability

pub const EFFECT: super::Effect = super::Effect {
    id: "holoscan",
    name: "Holo Globe",
    description:
        "Rotating wireframe hologlobe over its emitter pad — orbiting satellites, scan sweeps and HUD telemetry.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=scanline density y=spin rate z=scan sweep w=holo glow
    p1: vec4<f32>, // x=orbit rings y=HUD detail z=accent hue w=interference
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// ---------- hash (fract-only Hoskins style — stable at any coordinate scale;
// the sin-dot variant bands into visible blocks on this GPU) ----------
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x).yxz * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

// ---------- tiny AA helpers (resolution-independent via fwidth) ----------
// hairline where v == c, roughly npx wide
fn band(v: f32, c: f32, npx: f32) -> f32 {
    let w = fwidth(v) * npx + 1e-6;
    return clamp(1.0 - abs(v - c) / w, 0.0, 1.0);
}
// smooth window on [lo, hi] with ~1.5 px edges
fn span(v: f32, lo: f32, hi: f32) -> f32 {
    let w = fwidth(v) * 1.5 + 1e-6;
    return smoothstep(lo - w, lo + w, v) * smoothstep(hi + w, hi - w, v);
}
// distance from p to segment a-b (HUD leader lines)
fn sd_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let h = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
    return length(p - a - ab * h);
}

// ---------- layout constants (normalized: y in [-1,1], +y is screen-down) ----------
const GLOBE_R: f32 = 0.44;          // hologlobe radius
const TILT: f32 = 0.42;             // polar-axis lean, radians (~24 deg)
const NMER: f32 = 12.0;             // meridian count
const FRQ_P: f32 = 16.0;            // parallel pattern frequency (circles every pi/8)

// Wireframe sharpness scales with res.y^2 so hairlines keep a constant pixel
// width on any display (~1.6 px half-width at the equator by construction).
fn k_mer(res_y: f32) -> f32 { return clamp(0.0524 * res_y * res_y / (NMER * NMER), 30.0, 4000.0); }
fn k_par(res_y: f32) -> f32 { return clamp(0.0524 * res_y * res_y / (FRQ_P * FRQ_P), 20.0, 4000.0); }
fn k_scan(res_y: f32) -> f32 { return clamp(0.0524 * res_y * res_y, 30.0, 40000.0); }

// Grid weights for one sphere direction given view-space longitude/latitude.
// Returns vec3(meridians, parallels, equator heat). cos-window patterns are
// seam-free by construction (integer frequencies over the full turn).
fn globe_grid(lon: f32, lat: f32, km: f32, kp: f32) -> vec3<f32> {
    let mer = pow(0.5 + 0.5 * cos(NMER * lon), km);
    let para = pow(0.5 + 0.5 * cos(FRQ_P * lat), kp);
    // equator: fwidth-AA hairline boost (lat is continuous — no branch cut);
    // FRQ_P already draws a parallel at lat=0, so keep the extra emphasis tight
    let ew = fwidth(lat) * 1.6 + 1e-4;
    let eqh = clamp(1.0 - abs(lat) / ew, 0.0, 1.0);
    let eqg = exp(-pow(lat / 0.028, 2.0)) * 0.10;
    return vec3<f32>(mer, para, eqh + eqg);
}

// Data packets: bright dashes sliding along three latitude tracks (cos windows
// are wrap-safe, so pulses ride seamlessly around the globe).
fn data_pulses(lon: f32, lat: f32, t: f32) -> f32 {
    var acc = 0.0;
    acc += exp(-pow(lat / 0.045, 2.0))          * pow(0.5 + 0.5 * cos(lon - t * 1.15), 70.0);
    acc += exp(-pow((lat - 0.62) / 0.045, 2.0)) * pow(0.5 + 0.5 * cos(lon + t * 0.80 + 2.1), 70.0);
    acc += exp(-pow((lat + 0.94) / 0.050, 2.0)) * pow(0.5 + 0.5 * cos(lon - t * 0.55 + 4.4), 70.0);
    return acc;
}

// One orbit ring + its satellite. Ellipse: semi-major Ro, semi-minor Ro*|sini|,
// screen-plane precession phi(t). depth ~ sin(alpha): the positive half passes
// IN FRONT of the globe, the negative half behind (dimmed — x-ray hologram
// see-through rather than hard occlusion).
fn orbit_ring(p: vec2<f32>, ctr: vec2<f32>, t: f32, Ro: f32, sini: f32,
              phi: f32, alpha0: f32, omega: f32, ring_col: vec3<f32>,
              sat_col: vec3<f32>, amt: f32) -> vec3<f32> {
    if (amt <= 0.001) { return vec3<f32>(0.0); }
    let d0 = p - ctr;
    let cp = cos(phi); let sp = sin(phi);
    // e0 = rot(-phi)*d0 ; ellipse param E(a) = (Ro*cos a, -B*sin a)
    let e0 = vec2<f32>(d0.x * cp + d0.y * sp, -d0.x * sp + d0.y * cp);
    let B = max(Ro * abs(sini), 1e-4);   // sign of sini only picks the tilt handedness
    let ca = e0.x / Ro;
    let sa = -e0.y / B;
    let rho = length(vec2<f32>(ca, sa));

    // ring hairline (fwidth AA in rho space), far side dimmed
    let g = abs(rho - 1.0);
    let rw = fwidth(rho) * 1.35 + 1e-5;
    let line = clamp(1.0 - g / rw, 0.0, 1.0);
    let dfac = 0.26 + 0.74 * smoothstep(-0.30, 0.30, sa);
    var col = ring_col * line * 0.34 * dfac;

    // satellite + comet trail at alpha_s(t)
    let a_s = alpha0 + t * omega;
    for (var k = 0; k < 5; k++) {
        let ak = a_s - f32(k) * 0.105 * sign(omega);
        let Es = vec2<f32>(Ro * cos(ak), -B * sin(ak));
        let Spos = ctr + vec2<f32>(Es.x * cp - Es.y * sp, Es.x * sp + Es.y * cp);
        let dd = length(p - Spos);
        let dk = 0.22 + 0.78 * smoothstep(-0.30, 0.30, sin(ak));
        let fall = pow(0.45, f32(k));
        let coreAmp = select(0.7, 1.6, k == 0);
        col += sat_col * (exp(-pow(dd / 0.0125, 2.0)) * coreAmp + exp(-dd / 0.055) * 0.30) * dk * fall;
    }
    return col * amt;
}

// HUD callout, built in a mirrored frame so one body serves both sides:
// caller mirrors x for the left variant. Rim node -> radial leader ->
// horizontal run -> stack of four re-rolling "text" bars.
fn callout(q: vec2<f32>, ctr: vec2<f32>, R: f32, t: f32, seed: f32, dirBase: vec2<f32>,
           c1: vec3<f32>, c2: vec3<f32>, amt: f32) -> vec3<f32> {
    if (amt <= 0.001) { return vec3<f32>(0.0); }
    let dir = normalize(dirBase + vec2<f32>(0.05, 0.05) * sin(t * 0.13 + seed * 9.0));
    let anchor = ctr + dir * R * 0.99;
    let P1 = ctr + dir * R * 1.045;
    let P2 = ctr + dir * (R + 0.115);
    let P3 = P2 + vec2<f32>(0.20, 0.0);

    var col = vec3<f32>(0.0);
    // leader lines: hairlines via distance-field AA
    let lw = fwidth(q.x) * 1.4 + 1e-6;
    col += c1 * clamp(1.0 - sd_seg(q, P1, P2) / (lw * 1.3), 0.0, 1.0) * 0.55;
    col += c1 * clamp(1.0 - sd_seg(q, P2, P3) / (lw * 1.3), 0.0, 1.0) * 0.55;

    // rim node: hairline ring + pulsing core dot
    let v = length(q - anchor);
    col += c1 * band(v, 0.021, 1.3) * 0.8;
    col += mix(c1, vec3<f32>(1.0), 0.5) * exp(-pow(v / 0.006, 2.0)) * (0.55 + 0.45 * sin(t * 2.4 + seed * 5.0));

    // text bars: widths re-roll every ~1.8 s; some rows take the accent hue
    let rid = floor(t / 1.8 + seed * 3.7);
    for (var i = 0; i < 4; i++) {
        let fi = f32(i);
        let yc = P3.y + (fi - 1.5) * 0.033;
        let hw1 = hash12(vec2<f32>(fi + seed * 17.3, rid));
        let hw2 = hash12(vec2<f32>(fi * 3.1 + seed * 5.9, rid + 7.7));
        let Li = 0.06 + 0.19 * hw1;
        var bc = mix(c1, vec3<f32>(1.0), 0.25);
        if (hw2 > 0.72) { bc = c2; }
        let flick = 0.8 + 0.2 * sin(t * 2.9 + fi * 1.7 + seed * 11.0);
        col += bc * band(q.y, yc, 1.25) * span(q.x, P3.x + 0.026, P3.x + 0.026 + Li) * 0.5 * flick;
    }
    return col * amt;
}

// Edge tick-ruler: scrolling horizontal ticks hanging off a faint vertical
// rail. The v-coordinate is constant along a tick line, so per-tick hashes
// stay stable while the whole tape drifts.
fn ruler(q: vec2<f32>, t: f32, sx: f32, aspect: f32, col: vec3<f32>, amt: f32) -> vec3<f32> {
    if (amt <= 0.001) { return vec3<f32>(0.0); }
    let xr = sx * (aspect - 0.055);
    var outc = col * band(q.x, xr, 1.2) * span(q.y, -0.56, 0.56) * 0.30;

    let DELTA = 0.085;
    let drift = t * 0.035;
    let v = (q.y + drift) / DELTA;
    let ddi = abs(v - floor(v + 0.5));       // distance to nearest tick, cell units
    let wv = fwidth(v) * 1.35 + 1e-6;
    let tickm = clamp(1.0 - ddi / wv, 0.0, 1.0);
    let rid = floor(v + 0.5);
    let hmaj = hash12(vec2<f32>(rid * 3.71 + sx * 9.13, 4.7));
    let hbrt = hash12(vec2<f32>(rid * 1.93 - sx * 5.70, 8.2));
    let major = step(0.70, hmaj);
    let len = mix(0.030, 0.054, major);
    // inward extent gate: u grows from the rail toward screen center
    let u = sx * (xr - q.x);
    outc += col * tickm * span(u, -0.004, len) * mix(0.35, 1.0, hbrt) * mix(0.55, 1.0, major)
          * span(q.y, -0.56, 0.56) * 0.34;
    return outc * amt;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;      // +y is screen-down
    let t = u.time;

    // ---- params (clamped so any uniform junk stays sane) ----
    let sline  = clamp(u.p0.x, 8.0, 160.0);
    let spin   = clamp(u.p0.y, 0.0, 3.0);
    let sweep  = clamp(u.p0.z, 0.0, 2.5);
    let glow   = clamp(u.p0.w, 0.15, 2.5);
    let orbits = clamp(u.p1.x, 0.0, 1.0);
    let hud    = clamp(u.p1.y, 0.0, 1.0);
    let hue    = clamp(u.p1.z, 0.0, 1.0);
    let inter  = clamp(u.p1.w, 0.0, 1.0);

    // ---- palette (authored display-referred; linearized at the end) ----
    let C1 = mix(vec3<f32>(0.32, 0.93, 1.00), vec3<f32>(1.00, 0.30, 0.86), hue); // primary holo
    let C2 = vec3<f32>(1.00, 0.74, 0.34);   // amber accent: satellites + some text bars
    let WH = vec3<f32>(0.92, 0.98, 1.00);   // white-hot cores

    // ---- globe placement: gentle projection wobble, never fully still ----
    let wob = 0.6 + 0.8 * inter;
    let G = vec2<f32>(0.0, -0.14)
          + vec2<f32>(0.0045 * sin(t * 0.63) + 0.0020 * sin(t * 1.71),
                      0.0035 * sin(t * 0.81 + 2.0)) * wob;
    let R = GLOBE_R * (1.0 + 0.004 * sin(t * 0.9) * wob);

    // ---- scan band: sinusoidal ease up/down the globe; parks at equator when sweep=0
    let yb = G.y + sin(t * 0.55 * sweep) * R * 1.08;
    let bi = exp(-abs(p.y - yb) / (R * 0.16));              // band influence 0..1

    // interference: sparse thin rows jitter sideways, only inside the scan band
    let jr = hash12(vec2<f32>(floor(frag.y / 3.0) * 1.7, floor(t * 9.0)));
    let jgate = step(0.55, jr) * bi;

    // =====================================================================
    // BACKGROUND: near-black glass, faint blueprint dot grid, soft ambience
    // =====================================================================
    var col = mix(vec3<f32>(0.011, 0.014, 0.023), vec3<f32>(0.016, 0.021, 0.034),
                  clamp(0.5 - 0.5 * p.y, 0.0, 1.0));

    // dot grid (HUD furniture — fades with the HUD knob)
    let S = 0.115;
    let dc = (fract(p / S) - vec2<f32>(0.5)) * S;
    col += C1 * exp(-pow(length(dc) / 0.0042, 2.0)) * 0.065 * hud;

    // ambience behind the globe
    let rG = length(p - G);
    col += C1 * (0.040 * exp(-rG * 1.3) + 0.035 * exp(-rG * 3.2));

    // =====================================================================
    // HOLOGRAM STACK (additive; glow- and flicker-scaled at the end)
    // =====================================================================
    var holo = vec3<f32>(0.0);

    // ---- projection cone: pad -> globe, striated with rising dust motes ----
    let padY = G.y + R + 0.175;
    {
        let s = clamp((padY - p.y) / max(padY - G.y, 1e-4), 0.0, 1.0); // 0 at pad, 1 at globe-center height
        let zone = step(G.y - R * 0.2, p.y) * step(p.y, padY + 0.01);
        let hw = mix(0.075, R * 0.94, pow(s, 0.85));
        let qx = abs(p.x - G.x);
        let em = exp(-pow(qx / max(hw, 1e-4), 5.0)) * zone;
        let vp = mix(1.0, 0.30, s) * smoothstep(0.0, 0.10, s);
        // slow striations + interference flicker
        let strk = 0.78 + 0.22 * sin((p.x - G.x) * 150.0 + 2.0 * sin(t * 0.7));
        let cflick = 1.0 + inter * 0.30 * (0.5 + 0.5 * sin(t * 23.7)) * (0.5 + 0.5 * sin(t * 9.13 + 1.0));
        holo += C1 * em * vp * strk * cflick * 0.115;

        // dust motes rising inside the beam (cells scroll downward => motes rise)
        let dcell = vec2<f32>((p.x - G.x) * 26.0, p.y * 26.0 + t * 0.9);
        let cid = floor(dcell);
        let hD = hash12(cid + vec2<f32>(3.1, 7.7));
        if (hD > 0.955) {
            let jx = hash12(cid + vec2<f32>(11.7, 2.3)) - 0.5;
            let jy = hash12(cid + vec2<f32>(5.3, 13.9)) - 0.5;
            // mote screen position: back out of the scrolled cell coordinate
            let mp = vec2<f32>((cid.x + 0.5 + jx * 0.7) / 26.0 + G.x,
                               (cid.y + 0.5 + jy * 0.7 - t * 0.9) / 26.0);
            let twk = 0.5 + 0.5 * sin(t * (1.5 + hD * 4.0) + hD * 40.0);
            holo += mix(C1, WH, 0.4) * exp(-pow(length(p - mp) / 0.006, 2.0)) * twk * em * vp * 1.1;
        }
    }

    // ---- emitter pad: concentric rings + lens-flare core + glow pool ----
    {
        let pq = p - vec2<f32>(G.x, padY);
        let rho = length(vec2<f32>(pq.x / 0.30, pq.y / 0.055));
        holo += C1 * band(rho, 1.0, 1.4) * 0.65;
        holo += C1 * band(rho, 0.62, 1.2) * 0.35;
        // horizontal lens streak through the pad core
        holo += mix(C1, WH, 0.55) * exp(-abs(pq.x) * 8.5) * exp(-abs(pq.y) * 95.0)
              * (1.1 + 0.25 * sin(t * 3.7));
        // soft pool of light around the pad
        holo += C1 * exp(-pow(rho / 1.9, 2.0)) * 0.10;
    }

    // ---- orbit rings + satellites (depth via sin(alpha): front bright, back dim) ----
    let phiA = 0.55 + t * 0.045;
    let phiB = 2.65 - t * 0.032;
    holo += orbit_ring(p, G, t, R * 1.48, 0.30, phiA, 1.0, 0.62,
                       mix(C1, WH, 0.2), C2, orbits);
    holo += orbit_ring(p, G, t, R * 1.74, -0.24, phiB, 4.2, -0.40,
                       mix(C1, WH, 0.1), C2, orbits * 0.85);

    // ---- the globe: two hemispheres of wireframe ----
    {
        let qg = p - G;
        // undo polar-axis tilt in the screen plane (silhouette circle is invariant)
        let ct = cos(TILT); let st = sin(TILT);
        let qs = vec2<f32>(qg.x * ct + qg.y * st, -qg.x * st + qg.y * ct) / R;
        // scan-band interference jitter (sparse rows only, tiny amplitude)
        let qsx = qs.x + (jr - 0.5) * jgate * (0.012 + 0.030 * inter);

        let rr2 = qsx * qsx + qs.y * qs.y;
        let rr = sqrt(rr2);
        let km = k_mer(res.y);
        let kp = k_par(res.y);
        let theta = t * spin * 0.16;                        // ~39 s/rev at default

        if (rr < 1.62) {                                    // disc + halo margin
            let zq = sqrt(max(1.0 - rr2, 0.0));             // front-hemisphere depth
            if (rr2 <= 1.0) {
                // unit sphere direction at this pixel is (qsx, qs.y, +-zq), |d| = 1 exactly
                let yc = clamp(qs.y, -1.0, 1.0);
                let latF = asin(yc);
                // FRONT hemisphere
                let lonV = atan2(qsx, zq);                  // view longitude (front: +-90 deg)
                let lonF = lonV - theta;                    // spin-folded object longitude
                let gf = globe_grid(lonF, latF, km, kp);
                // thin the grid where lines crowd: limb (zq->0) and pole caps
                let fdF = (0.22 + 0.78 * pow(zq, 0.45)) * (1.0 - 0.65 * pow(abs(yc), 5.0));
                holo += C1 * (gf.x + gf.y * 0.92) * fdF * 0.8;
                // equator boost kept sub-unity: parallels already peak here, and
                // stacking past 1.0 clips into a flat lightsaber slash
                holo += mix(C1, WH, 0.4) * gf.z * fdF * 0.5;
                holo += mix(C1, WH, 0.45) * data_pulses(lonF, latF, t) * fdF * 0.8;

                // scanner meridian: crisp sweep line in view space + soft bloom +
                // trailing fade (the arm only shows on the front half of its orbit)
                let lamS = t * (0.45 + 0.35 * spin);
                let ff = smoothstep(-0.15, 0.25, zq);       // front-facing only
                let sw = 0.5 + 0.5 * cos(lonV - lamS);
                holo += mix(C1, WH, 0.7) * pow(sw, k_scan(res.y)) * ff * 1.3;
                holo += C1 * pow(sw, max(k_scan(res.y) / 60.0, 2.0)) * ff * 0.22;   // bloom
                let uTrail = fract((lamS - lonV) / 6.2831853); // 0 at the head, grows behind it
                holo += C1 * exp(-uTrail * 7.0) * 0.22 * ff;

                // BACK hemisphere: x-ray see-through, dimmer + softer (blurrier)
                let lonB = atan2(qsx, -zq) - theta;
                let gb = globe_grid(lonB, latF, km * 0.35, kp * 0.35);
                let fdB = (0.22 + 0.78 * pow(zq, 0.45)) * 0.24;
                holo += C1 * (gb.x + gb.y) * fdB * 0.85;
            }

            // limb: crisp bright ring straddling the silhouette (smooth — no stepped edges)
            let de = (rr - 1.0) * R;                        // signed distance from limb, world units
            holo += mix(C1, WH, 0.45) * exp(-pow(de / 0.0065, 2.0)) * 0.90;
            if (rr2 <= 1.0) {
                holo += C1 * pow(1.0 - zq, 5.0) * 0.32;    // inner fresnel wash
            } else {
                holo += C1 * exp(-de / 0.045) * 0.22;      // outer atmosphere
            }
        }

        // scan laser line across the globe chord at the band height
        let dyb = yb - G.y;
        let chord = sqrt(max(R * R - dyb * dyb, 0.0));
        if (chord > 0.01) {
            let lw = fwidth(p.y) * 1.5 + 1e-6;
            let laser = clamp(1.0 - abs(p.y - yb) / lw, 0.0, 1.0);
            holo += mix(C1, WH, 0.5) * laser * span(abs(p.x - G.x), 0.0, chord * 0.985) * 0.75;
        }
    }

    // hologram flicker + glow scaling, then composite
    let flick = 1.0 + 0.02 * sin(t * 3.1) + inter * 0.05 * sin(t * 47.0) * sin(t * 13.7);
    col += holo * glow * max(flick, 0.0);

    // =====================================================================
    // HUD OVERLAY (independent of the glow knob; scaled by the HUD param)
    // =====================================================================
    if (hud > 0.001) {
        // corner brackets
        let bx = u.aspect - 0.13;
        let by = 1.0 - 0.125;
        let Lb = 0.17;
        var sgn = array<vec2<f32>, 4>(vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0),
                                      vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0));
        for (var i = 0; i < 4; i++) {
            let sx = sgn[i].x;
            let sy = sgn[i].y;
            let x0 = sx * bx;
            // horizontal arm along y = sy*by
            col += C1 * band(p.y, sy * by, 1.4)
                 * span(p.x, min(x0, x0 - sx * Lb), max(x0, x0 - sx * Lb)) * 0.5;
            // vertical arm along x = x0
            col += C1 * band(p.x, x0, 1.4)
                 * span(p.y, min(sy * by, sy * by - sy * Lb), max(sy * by, sy * by - sy * Lb)) * 0.5;
        }

        // edge tick-rulers
        col += ruler(p, t, 1.0, u.aspect, C1, hud);
        col += ruler(p, t, -1.0, u.aspect, C1, hud);

        // callouts flanking the globe: upper-right and lower-left (diagonal balance).
        // The left variant mirrors x; its direction keeps +y so it lands below.
        col += callout(p, G, R, t, 0.0, vec2<f32>(0.80, -0.60), C1, C2, hud * 0.85);
        col += callout(vec2<f32>(-p.x + 2.0 * G.x, p.y), G, R, t, 1.0, vec2<f32>(0.80, 0.60), C1, C2, hud * 0.70);
    }

    // =====================================================================
    // POST: scanlines, vignette, grain, linearize (house style)
    // =====================================================================
    let shim = inter * 1.4 * sin(t * 9.0 + frag.y * 0.05);
    let scan = 0.92 + 0.08 * sin(frag.y * (sline / res.y) * 6.2831853 + shim);
    col *= scan;

    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.78, 1.0)));
    col *= mix(0.48, 1.0, vig);

    // linearize: the swapchain target sRGB-encodes on write (house style)
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    // static dither against banding in the deep falloffs (post-linearize)
    col += (hash12(frag.xy + fract(t) * 137.0) - 0.5) * (1.4 / 255.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Scanline density", min: 8.0, max: 160.0, def: 72.0 },
        super::EffectParam { name: "Spin rate", min: 0.0, max: 3.0, def: 0.55 },
        super::EffectParam { name: "Scan sweep", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Holo glow", min: 0.15, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Orbit rings", min: 0.0, max: 1.0, def: 0.75 },
        super::EffectParam { name: "HUD detail", min: 0.0, max: 1.0, def: 0.8 },
        super::EffectParam { name: "Accent hue", min: 0.0, max: 1.0, def: 0.15 },
        super::EffectParam { name: "Interference", min: 0.0, max: 1.0, def: 0.35 },
    ],
};