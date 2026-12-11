//! RETROWAVE — classic synthwave outrun scene, v9.
//! Horizon sits mid-screen; a dense neon grid runs to the vanishing point beneath
//! LOW-POLY WIREFRAME MOUNTAINS rebuilt FROM SCRATCH as true 3D geometry: a coarse
//! heightfield of stretched LINEAR cones (straight ridge rays => pyramid peaks with
//! straight silhouette edges) is ray-marched per pixel through the SAME pinhole camera
//! the floor grid implies, and the hit resolves to a cell of a watertight triangulated
//! XZ lattice whose wireframe is drawn from the triangle's PROJECTED 3D edges in screen
//! space — coherent mesh, true perspective convergence with the grid, mountains occlude
//! sun/stars. Sky gradient, starfield and subtle CRT treatment on top. Fully procedural,
//! normalized coordinates only (resolution/ratio agnostic).
//! v5: "Sky darkness" scales ONLY the gradient backdrop — stars/sun keep full
//! brightness; each has its own toggle param (hard threshold 0.5).
//! v6/v7/v8 history: three rejected mountain attempts (raymarched smooth blobs with
//! world-lattice staircase artifacts; screen-space per-column spike triangulation that
//! read as "needles with random lines"). All of that code is deleted; only the sky /
//! sun / grid paths it sat between survive.

pub const EFFECT: super::Effect = super::Effect {
    id: "retrowave",
    name: "Retrowave Horizon",
    description: "Synthwave grid to the horizon with banded sun and jagged low-poly wireframe mountains. Sky darkness dims only the gradient; Stars and Sun have independent on/off toggles.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>,
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// ---------- hashes / noise (sin-free; stable at any coordinate scale) ----------

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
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

// ---------- palette ----------

const SKY_TOP: vec3<f32> = vec3<f32>(0.03, 0.02, 0.10);
const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.18, 0.62);
const WIRE_BLUE: vec3<f32> = vec3<f32>(0.30, 0.70, 1.00);   // neon azure mountain wireframe

// Constant-screen-width AA grid line at integer cell boundaries.
fn grid_line(v: f32, w: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w + 1e-4), 0.0, 1.0);
}

// ---------- LOW-POLY WIREFRAME MOUNTAINS — true 3D pipeline (rebuilt from scratch) ----------
// The grid branch already implies a pinhole camera: eye CAM_H above the ground plane,
// looking down +Z with focal length 1 in normalized units. A world point P therefore
// projects to    q(P) = ( P.x/P.z , hor + (P.y - CAM_H)/P.z ),
// the exact inverse of the grid's own depth mapping z = CAM_H/(hor - q.y): mountain
// wireframe converges on the SAME vanishing point as the pink floor by construction.
//
// Geometry: a coarse heightfield H(X,Z) = max over stretched LINEAR cones — linear cone
// falloff makes every ridge ray and silhouette segment STRAIGHT (pyramid peaks, never
// needles or noise mounds), lightly modulated by low-frequency noise for facet variety.
// Peaks are authored as screen-space apparent heights A at their own depth cz: world apex
// h = CAM_H + A*mk*cz puts the tip at exactly hor + A*mk on screen — art-directed, but
// fully 3D-consistent. The range stands on the ground plane between Z~16 and Z~60, just
// beyond where the grid resolves, so its base sits on the horizon glow line.
// Wireframe: the surface is overlaid with a regular XZ lattice (cell MTN_S x MTN_SZ)
// split by hashed diagonals — watertight, crack-free, every wire segment IS an edge of
// the triangle containing the pixel. Per pixel: march the camera ray for the first
// terrain hit, resolve the cell analytically from the hit (X,Z), then measure distances
// to that triangle's three PROJECTED edges in screen space with fwidth AA. Wires can
// only ever come from projected 3D positions — march-depth/ray-space artifacts are
// structurally impossible.

const CAM_H: f32 = 0.42;    // eye height above the ground plane — shared with grid mapping
const MTN_ZNEAR: f32 = 16.0; // nearest mountain depth (march start)
const MTN_ZFAR: f32 = 62.0;  // furthest marched depth

fn proj(P: vec3<f32>, hor: f32) -> vec2<f32> {
    return vec2<f32>(P.x / P.z, hor + (P.y - CAM_H) / P.z);
}

// Peak table: xy = footprint center (X,Z), zw = footprint radii (SX,SZ).
const NP: u32 = 14u;
const PKF: array<vec4<f32>, NP> = array<vec4<f32>, NP>(
    vec4<f32>(-72.0, 46.0, 40.0, 13.0),  // far-left mega skirt (edge-to-edge coverage)
    vec4<f32>(-42.0, 37.0, 12.0,  9.0),
    vec4<f32>(-28.0, 28.0,  9.0,  8.0),  // tall left pyramid (tight footprint => sharp)
    vec4<f32>(-16.0, 34.0,  8.0,  7.0),
    vec4<f32>( -7.0, 26.0,  7.5,  7.0),
    vec4<f32>(  3.0, 30.0,  8.5,  8.0),  // center giant (overlaps the sun like the ref)
    vec4<f32>( 13.0, 27.0,  7.5,  7.0),
    vec4<f32>( 25.0, 35.0,  9.5,  8.0),
    vec4<f32>( 39.0, 30.0, 10.0,  8.5),  // tall right pyramid
    vec4<f32>( 70.0, 45.0, 38.0, 13.0),  // far-right mega skirt
    vec4<f32>(-50.0, 31.0,  9.0,  8.0),
    vec4<f32>(-21.0, 42.0, 10.0,  8.0),  // back-row fillers (depth layering => crossing ridges)
    vec4<f32>(  8.0, 42.0,  9.5,  8.0),
    vec4<f32>( 33.0, 44.0, 10.0,  8.0)
);
// Per-peak apparent apex height A above the horizon (screen-space art direction).
const PKA: array<vec4<f32>, NP> = array<vec4<f32>, NP>(
    vec4<f32>(0.17, 0.0, 0.0, 0.0), vec4<f32>(0.30, 0.0, 0.0, 0.0),
    vec4<f32>(0.55, 0.0, 0.0, 0.0), vec4<f32>(0.34, 0.0, 0.0, 0.0),
    vec4<f32>(0.47, 0.0, 0.0, 0.0), vec4<f32>(0.58, 0.0, 0.0, 0.0),
    vec4<f32>(0.44, 0.0, 0.0, 0.0), vec4<f32>(0.38, 0.0, 0.0, 0.0),
    vec4<f32>(0.50, 0.0, 0.0, 0.0), vec4<f32>(0.17, 0.0, 0.0, 0.0),
    vec4<f32>(0.20, 0.0, 0.0, 0.0), vec4<f32>(0.24, 0.0, 0.0, 0.0),
    vec4<f32>(0.26, 0.0, 0.0, 0.0), vec4<f32>(0.22, 0.0, 0.0, 0.0)
);

// Terrain height at world (X,Z): max of linear cones + gentle low-frequency modulation.
fn terrain_h(xz: vec2<f32>, mk: f32) -> f32 {
    var h = 0.0;
    for (var k = 0u; k < NP; k = k + 1u) {
        let f = PKF[k];
        let dx = (xz.x - f.x) / f.z;
        let dz = (xz.y - f.y) / f.w;
        let r = sqrt(dx * dx + dz * dz);
        let apex = CAM_H + PKA[k].x * mk * f.y;   // world height of this peak's tip
        h = max(h, apex * max(0.0, 1.0 - r));     // LINEAR falloff => straight ridge rays
    }
    // Low-frequency modulation only: breaks perfect cones into facets without rounding
    // ridges or turning the silhouette into noise bumps. Kept subtle — the refs' faces
    // are crisp planar facets, not lumpy domes.
    let n = vnoise(xz * 0.17 + vec2<f32>(3.7, 9.1)) - 0.5;
    h *= 1.0 + 0.20 * n;
    h += 0.16 * (vnoise(xz * 0.55) - 0.5) * clamp(h * 0.5, 0.0, 1.0);
    return max(h, 0.0);
}

// Wireframe lattice: regular XZ grid over the whole band; MTN_SZ > MTN_S gives the
// refs' horizontally-elongated triangles. Cell lookup is exact O(1) (no vertex jitter).
const MTN_S: f32 = 2.7;
const MTN_SZ: f32 = 4.1;

fn lat_v(i: f32, j: f32, mk: f32) -> vec3<f32> {
    let x = i * MTN_S;
    let z = j * MTN_SZ;
    return vec3<f32>(x, terrain_h(vec2<f32>(x, z), mk), z);
}

fn seg_d(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
    return length(p - (a + ab * t));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalized space: y in [-1,1] (up), x aspect-corrected. Ratio-agnostic.
    let p = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    var q = vec2<f32>(p.x, -p.y);   // +y up for scene math
    let t = u.time;

    // Tunables (seeded with defaults by the engine).
    let dens = max(u.p0.x, 0.25);          // grid density multiplier
    let spd = u.p0.y;                      // grid scroll speed
    let hor = u.p0.z;                      // horizon height in scene units (-1..1)
    let mk = max(u.p0.w, 0.05);            // mountain height scale (slot 3)

    var col = vec3<f32>(0.0);
    let is_ground = q.y < hor;

    if (!is_ground) {
        // ================= SKY =================
        let sky_t = clamp((q.y - hor) / (1.9 - hor), 0.0, 1.0);
        col = mix(vec3<f32>(0.45, 0.10, 0.38) * 0.55, SKY_TOP, smoothstep(0.0, 0.62, sky_t));
        col = mix(col, vec3<f32>(0.16, 0.05, 0.30), (1.0 - smoothstep(0.22, 0.68, sky_t)) * 0.6);

        // Sky darkness/brightness (param slot 4 / p1.x): scales ONLY the gradient
        // backdrop above — stars and sun are composited afterwards at full
        // brightness, so they never fade with this knob. 0 = black sky .. 1 default.
        col *= clamp(u.p1.x, 0.0, 1.0);

        // Independent field toggles (param slots 5 & 6 / p1.y, p1.z): hard switch at
        // threshold 0.5 so TUI sliders / CLI values read cleanly (< 0.5 = off).
        let stars_on = step(0.5, u.p1.y);   // "Stars" toggle
        let sun_on = step(0.5, u.p1.z);     // "Sun" toggle (disc + glow scale together)

        // Stars: hashed cells high in the sky, twinkling — unaffected by Sky darkness.
        let star_cell = floor(q * 95.0);
        let star_h = hash12(star_cell);
        let star_on = step(0.986, star_h);
        let twinkle = 0.6 + 0.4 * sin(t * (2.0 + star_h * 6.0) + star_h * 40.0);
        let star_d = length(fract(q * 95.0) - 0.5);
        col += vec3<f32>(0.9, 0.95, 1.0) * star_on * twinkle * stars_on
             * smoothstep(0.16, 0.0, star_d) * smoothstep(hor + 0.18, hor + 0.5, q.y);

        // ---- Retro sun: banded disc, yellow top -> magenta bottom (own toggle) ----
        let sun_c = vec2<f32>(0.0, hor + 0.40);
        let sun_r = 0.42;
        let d = length(q - sun_c);

        col += mix(vec3<f32>(1.0, 0.35, 0.25), vec3<f32>(0.9, 0.2, 0.6), smoothstep(0.0, sun_r * 2.2, d))
             * exp(-max(d - sun_r, 0.0) * 7.0) * 0.5 * sun_on;

        let in_disc = smoothstep(sun_r, sun_r - 0.012, d) * sun_on;
        if (in_disc > 0.0) {
            let gy = clamp((q.y - (sun_c.y - sun_r)) / (2.0 * sun_r), 0.0, 1.0);
            let grad_col = mix(vec3<f32>(0.95, 0.15, 0.55), vec3<f32>(1.0, 0.85, 0.25), gy * gy);

            // Band cuts: dark stripes widening toward the disc bottom, drifting up.
            let band_y = (q.y - sun_c.y + sun_r) / (2.0 * sun_r);   // 0 bottom, 1 top
            let cell = fract(band_y * 9.0 - t * 0.06);
            let gap_w = mix(0.55, 0.0, smoothstep(0.15, 0.80, band_y));
            let is_gap = step(cell, gap_w);

            let pulse = 0.92 + 0.08 * sin(t * 3.0);
            col = mix(col, mix(grad_col * pulse, vec3<f32>(0.40, 0.06, 0.22), is_gap), in_disc);
        }

        // ---- 3D low-poly wireframe mountains (pipeline notes above) ----
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let slope = q.y - hor;                        // > 0 everywhere in the sky branch

        // March the camera ray P(u) = (u*q.x, CAM_H + u*slope, u), u = forward depth.
        // Track gmax = max over samples of (terrain - ray altitude)/u: positive => the
        // ray pierces solid ground (mountain pixel; ~0 at the silhouette), negative =>
        // it clears everything by that projected amount (drives edge AA + ridge halo).
        let ceil_h = CAM_H + 26.0 * min(mk, 2.0);     // above every possible peak tip
        let u_end = min((ceil_h - CAM_H) / max(slope, 1e-4), MTN_ZFAR);
        var hu = -1.0;                                // forward depth of first surface hit
        var gmax = -1.0e4;
        if (u_end > MTN_ZNEAR) {
            let du = (MTN_ZFAR - MTN_ZNEAR) / 28.0;
            var ub = MTN_ZNEAR;                       // last sample still above ground
            var u = MTN_ZNEAR;
            loop {
                if (u > u_end) { break; }
                let alt = CAM_H + u * slope;          // ray altitude at depth u
                let hgt = terrain_h(vec2<f32>(u * q.x, u), mk);
                gmax = max(gmax, (hgt - alt) / max(u, 1.0));
                if (alt - hgt < 0.0) {                // first crossing — bisect it precisely
                    var la = ub;
                    var lb = u;
                    for (var b = 0; b < 7; b = b + 1) {
                        let m = 0.5 * (la + lb);
                        let gm = CAM_H + m * slope - terrain_h(vec2<f32>(m * q.x, m), mk);
                        if (gm < 0.0) { lb = m; } else { la = m; }
                    }
                    hu = 0.5 * (la + lb);
                    break;
                }
                ub = u;
                u = u + du;
            }
        }

        // Silhouette coverage: pixels the marched ray actually pierced are FULLY opaque
        // (bisection put hu at sub-pixel precision, so no interior partial-alpha dither);
        // only sky-side misses get the ~1px soft band from gmax for clean 4K edges.
        let mtn_a = select(clamp(gmax * ppu / 1.1 + 0.5, 0.0, 1.0), 1.0, hu > 0.0);

        var mtn_col = vec3<f32>(0.0);
        if (hu > 0.0) {
            // Resolve the lattice cell containing the hit — exact O(1), watertight.
            let XH = hu * q.x;
            let i0 = floor(XH / MTN_S);
            let j0 = floor(hu / MTN_SZ);
            let fx = XH / MTN_S - i0;
            let fz = hu / MTN_SZ - j0;

            // Corners of the cell, sampled on the true surface (shared by neighbours).
            let va = lat_v(i0,         j0,         mk);
            let vb = lat_v(i0 + 1.0,   j0,         mk);
            let vc = lat_v(i0 + 1.0,   j0 + 1.0,   mk);
            let vd = lat_v(i0,         j0 + 1.0,   mk);

            // Hashed diagonal per cell: A-C split or B-D split; pick the containing tri.
            let dg = step(0.5, hash12(vec2<f32>(i0 * 1.73 + 5.1, j0 * 2.31 + 9.7)));
            var t0 = va;
            var t1 = vb;
            var t2 = vc;
            if (dg < 0.5) {
                if (fx < fz) { t1 = vc; t2 = vd; }    // tri A-C-D
            } else {
                if (fx + fz > 1.0) { t0 = vb; t1 = vc; t2 = vd; } // tri B-C-D
            }

            // Flat face fill: near-black, sparse dark-teal facets like the refs — a pure
            // per-face constant (hash of cell), never a gradient.
            let fh = hash12(vec2<f32>(i0 * 1.73 + dg * 13.7, j0 * 2.31 + 9.7));
            mtn_col = vec3<f32>(0.004, 0.005, 0.013);
            if (fh > 0.86) { mtn_col += vec3<f32>(0.007, 0.062, 0.078); }

            // Wireframe: project the triangle's real vertices with the SHARED camera and
            // measure point-to-segment distance in screen space => constant-width AA lines
            // that converge exactly like the floor grid (they ARE mesh edges). Thin crisp
            // azure core + tight restrained glow — refs read saturated blue on black.
            let pa = proj(t0, hor);
            let pb = proj(t1, hor);
            let pc = proj(t2, hor);
            let dmin = min(min(seg_d(q, pa, pb), seg_d(q, pb, pc)), seg_d(q, pc, pa));
            // Sliver guard: faces crushed to a few px by perspective (far foothills) would
            // degenererate into disconnected dashes — fade their wires out with screen area.
            let e1 = pb - pa;
            let e2 = pc - pa;
            let tri_px = abs(e1.x * e2.y - e1.y * e2.x) * 0.5 * ppu * ppu;
            let wire_fade = smoothstep(20.0, 34.0, tri_px);
            let d_px = dmin * ppu;
            let r_px = max(1.05, u.resolution.y * 0.0012);   // core half-width in px
            let aa = max(fwidth(d_px), 0.30);
            let core = 1.0 - smoothstep(r_px - aa, r_px + aa, d_px);
            let glow = exp(-d_px * d_px / (r_px * r_px * 9.0)) * 0.30;
            // LOD: where the projected line changes faster than a pixel can resolve it
            // (crushed far rows), fade the wire out instead of smearing gray dashes.
            let lod = clamp(1.8 / aa, 0.0, 1.0);
            mtn_col += WIRE_BLUE * (core * 1.05 + glow * 0.42) * wire_fade * lod;
        }

        // Composite the opaque range over sky/stars/sun (mountains occlude everything).
        col = mix(col, mtn_col, mtn_a);

        // Bright blue glow bleeding off the silhouette ridge into the sky (refs' bloom),
        // from the same gmax clearance metric — it also hides residual edge stair.
        let d_out = max(-gmax, 0.0) * ppu;            // px above the surface
        col += WIRE_BLUE * (exp(-d_out / 2.2) * 0.34 + exp(-d_out / 9.0) * 0.13)
             * (1.0 - mtn_a);

        // Cyan glow line right where the range meets the grid (refs show a blue base line).
        col += WIRE_BLUE * exp(-abs(q.y - hor) * ppu / 3.5) * 0.22;

        // Atmospheric haze hugging the horizon behind everything.
        col += vec3<f32>(0.75, 0.25, 0.55) * exp(-abs(q.y - hor) * 30.0) * 0.14;

    } else {
        // ================= GROUND: dense perspective grid =================
        let cam_h = 0.42;
        let z = cam_h / max(hor - q.y, 1e-3);      // depth toward the vanishing point

        // Cell coordinates; +phase scroll makes lines rush toward the camera.
        let vz = z * (1.5 * dens) + t * spd * 2.2;
        let vx = p.x * z * (2.2 * dens) + 0.5;

        // Constant-screen-width AA lines with a soft wide glow around each.
        let lz = grid_line(vz, 1.3) + grid_line(vz, 4.0) * 0.30;
        let lx = grid_line(vx, 1.3) + grid_line(vx, 4.0) * 0.30;

        // Far grid dissolves into the horizon fog before it can alias.
        let fade = exp(-z * 0.55);

        col = vec3<f32>(0.045, 0.010, 0.085);                                   // dark violet floor
        col += GRID_PINK * max(lz, lx) * fade * 1.1;

        // Light pool under the vanishing point (white core -> pink falloff).
        let dh = hor - q.y;
        col += vec3<f32>(1.0, 0.85, 0.95) * exp(-dh * 90.0) * 0.85;
        col += vec3<f32>(1.0, 0.35, 0.70) * exp(-dh * 16.0) * 0.45;
    }

    // ---- Horizon accent line across the whole frame ----
    col += mix(vec3<f32>(1.0, 0.55, 0.85), vec3<f32>(1.0, 0.9, 0.98), 0.4)
         * exp(-abs(q.y - hor) * 300.0) * 0.6;

    // ---- CRT treatment: faint scanlines + vignette + dither ----
    col *= 0.95 + 0.05 * sin(frag.y * 3.14159);
    let vig = clamp(1.0 - 0.35 * dot(p * 0.5, p * 0.5), 0.0, 1.0);
    col *= vig;
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Grid density",     min: 0.4,  max: 2.5, def: 1.0 },
        super::EffectParam { name: "Scroll speed",     min: -1.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Horizon height",   min: -0.25, max: 0.25, def: -0.08 },
        super::EffectParam { name: "Mountain height",  min: 0.2,  max: 2.0, def: 1.0 },
        super::EffectParam { name: "Sky darkness",     min: 0.0,  max: 1.0, def: 1.0 },   // gradient backdrop only; stars/sun unaffected
        super::EffectParam { name: "Stars",            min: 0.0,  max: 1.0, def: 1.0 },   // starfield toggle (>= 0.5 on)
        super::EffectParam { name: "Sun",              min: 0.0,  max: 1.0, def: 1.0 },   // sun + glow toggle (>= 0.5 on)
    ],
};