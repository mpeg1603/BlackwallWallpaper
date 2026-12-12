//! RETROWAVE — classic synthwave outrun scene.
//! Horizon sits mid-screen; a dense neon grid runs to the vanishing point beneath
//! WIREFRAME MOUNTAINS built as a true regular QUAD LATTICE draped over a Perlin-noise
//! heightfield, per the user's explicit spec:
//!   * mountains = smooth unfolded long-wavelength Perlin hills/valleys (tops span many
//!     vertices — no single-point spires) + low-weight short ridges for subtle undulation,
//!     under a multiplicative composition GAIN envelope (tall center mass flanking a broad soft
//!     gaussian SUN VALLEY lowered where the disc sits + tall flanking chains on a base plateau,
//!     plus a far blocking wall and a small perspective pedestal that drapes the skirt into the
//!     horizon glow) — no cone tables;
//!   * ONLY quad-cell borders are drawn (row lines at constant depth + column lines at
//!     constant world-X — the shared edges of every cell). Never diagonals, never
//!     individual triangles: the result reads as a clean regular grid of square-ish quads.
//!   * each lattice vertex is sampled exactly on the noise surface and edges are STRAIGHT
//!     3D segments projected through the SAME pinhole camera the floor grid implies, so
//!     every quad shrinks toward the horizon exactly like the magenta grid's cells do;
//!   * in undisplaced/flat regions top and bottom edges stay parallel — a perfectly regular
//!     projected quad lattice with no shear.
//! Sharp triangular summits with clean V-notches come from TENT-FOLDING each Perlin octave
//! (r = 1-|n|): creases run along the noise's zero level curves, so ridgelines are sharp and
//! crossings form single-vertex pyramid tips — while every noise period spans >= ~5 lattice
//! cells per axis, so terrain features never undercut one quad. To keep ZERO bare caps on
//! crests sharper than a cell, each vertex additionally samples its half-cell neighbourhood
//! and takes the max ("crest capture"), so wires hug folded tip lines instead of chord-sagging
//! below them; flat ground is unaffected (own sample dominates). Edges are occlusion-probed as
//! WHOLE segments at their midpoint — drawn fully vertex-to-vertex or not at all, no dangling
//! stubs. The sky/sun/grid/palette blocks below are untouched.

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

// ---------- hashes (sin-free; stable at any coordinate scale) ----------

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// ---------- palette ----------

const SKY_TOP: vec3<f32> = vec3<f32>(0.03, 0.02, 0.10);
const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.18, 0.62);
const WIRE_BLUE: vec3<f32> = vec3<f32>(0.16, 0.52, 1.00);   // electric blue mountain wireframe (ref-matched)

// Constant-screen-width AA grid line at integer cell boundaries.
fn grid_line(v: f32, w: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w + 1e-4), 0.0, 1.0);
}

// ---------- WIREFRAME QUAD-LATTICE MOUNTAINS — Perlin heightfield + true 3D edges ----------
// The grid branch implies a pinhole camera: eye CAM_H above the ground plane looking down +Z
// with focal length 1 in normalized units. A world point P projects to
//     q(P) = ( P.x/P.z , hor + (P.y - CAM_H)/P.z ),
// the exact inverse of the floor grid's depth mapping — mountain quads therefore converge on
// the SAME vanishing point as the pink grid by construction (rule: perspective shrinkage).

const CAM_H: f32 = 0.42;     // eye height above the ground plane — shared with grid mapping
const MTN_ZNEAR: f32 = 10.0; // nearest mountain depth (march start; terrain tapers in from here)
const MTN_ZFAR: f32 = 62.0;  // furthest marched depth

// ---- Perlin noise (classic 2D gradient noise: hashed unit-ish gradients, quintic fade) ----

fn pgrad(h: vec2<f32>) -> vec2<f32> {
    let a = hash12(h + vec2<f32>(17.17, 3.71)) * 6.28318530718;
    return vec2<f32>(cos(a), sin(a));
}

fn pnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);   // quintic fade => C2, no cell creases
    let n00 = dot(pgrad(i),                 f);
    let n10 = dot(pgrad(i + vec2<f32>(1.0, 0.0)), f - vec2<f32>(1.0, 0.0));
    let n01 = dot(pgrad(i + vec2<f32>(0.0, 1.0)), f - vec2<f32>(0.0, 1.0));
    let n11 = dot(pgrad(i + vec2<f32>(1.0, 1.0)), f - vec2<f32>(1.0, 1.0));
    return 1.42 * mix(mix(n00, n10, w.x), mix(n01, n11, w.x), w.y);   // ~[-1,1]
}

// ---- Heightfield: THREE layered Perlin octaves under a composition GAIN envelope ----
// Each octave is TENT-FOLDED (r = 1-|n|): the fold puts a sharp crease exactly along the
// octave's zero level curve — those creases are the ridgelines, and where two crest chains
// cross the summit is a single-vertex triangular peak with clean V-notches either side (the
// ref img-1/img-3 silhouette rhythm). Smooth noise maxima would dome the tops; plain summed
// Perlin gave the rejected "smooth blobs". Every period stays >= ~3 lattice cells in both
// axes, so no terrain feature is ever smaller than a readable few quads.
// The envelope is a pure multiplicative GAIN (never additive shape): base plateau + three
// gaussian ANCHOR CHAINS — tall center mass over the sun, tall left/right chains — on top of
// a far-depth wall that raises back rows into a spiky blocking range, so sight lines never
// thread open "streets" to the horizon. Apparent crest height is depth-invariant by
// construction (h proportional to z), so receding chains stack like the ref instead of
// hugging the horizon; a small perspective PEDESTAL tilts the near skirt up toward the
// camera so the mesh drapes continuously into the horizon glow line instead of ending in
// an unlit gap.

const HCAP: f32 = 0.50;   // world height per unit depth at gain 1 => apparent crest ~ hor + 0.5*gain*h
const PEDW: f32 = 0.13;   // perspective pedestal (apparent): solid skirt fanning down to the glow line

// ---- SUN VALLEY (soft) ---- The disc is drawn centered on screen column q.x = 0 (sun_c in the
// sky block), and proj() maps a world point to q.x = P.x/P.z — so EVERY depth under the sun's
// screen position back-projects onto the same world line X = 0 (independent of horizon param,
// time, or camera). A WIDE smooth gaussian DIP centered on that line lowers the center massif
// into a broad natural pass the sun sits in: gain AND pedestal skirt scale by it so no tall
// crest can bury the disc, but the dip is deliberately SHALLOW (floor keeps ~1/3 of full gain)
// and wider than the disc — the Perlin hills keep rolling THROUGH the valley floor with their
// full uneven character, and the flanks may gently overlap the disc's lower edge corners. The
// sun reads as the focal element set in a pass between two masses, NOT a notch carved for it:
// only its very bottom bands may touch terrain. FWHM ~= 45 world units; residual noise relief
// survives proportionally everywhere (pure multiplicative gain — detail is never smoothed out).
const VALLEY_A: f32 = 0.66;   // dip depth: fraction of total gain removed at X=0 (soft — floor keeps ~34%)
const VALLEY_W: f32 = 27.0;   // gaussian sigma in world-X (wider than the sun's ±~11 @ massif depth)
const PED_FLOOR: f32 = 0.25;  // pedestal retained inside the dip core (drape continuity)

fn sun_valley(x: f32) -> f32 {
    return 1.0 - VALLEY_A * exp(-pow(x / VALLEY_W, 2.0));
}

fn mtn_gain(xz: vec2<f32>) -> f32 {
    var g = 0.42
          + 0.95 * exp(-pow(xz.x / 15.0, 2.0) - pow((xz.y - 27.0) / 14.0, 2.0))         // center giant over the sun
          + 0.80 * exp(-pow((xz.x + 30.0) / 12.0, 2.0) - pow((xz.y - 25.5) / 12.0, 2.0)) // tall left chain
          + 0.76 * exp(-pow((xz.x - 34.0) / 12.5, 2.0) - pow((xz.y - 27.0) / 12.5, 2.0)); // tall right chain
    g += 0.58 * smoothstep(26.0, 58.0, xz.y);   // far wall: back rows tower into a blocking range
    return g * sun_valley(xz.x);                // sun-valley dip (multiplicative — envelope stays pure gain)
}

fn terrain_h(xz: vec2<f32>, mk: f32) -> f32 {
    // TOP LEVEL — smooth, UNFOLDED long-wavelength Perlin: the main hills and valleys. C2
    // quintic noise has no creases at all, so hilltops are broad rounded-elegant rises whose
    // tops span many lattice vertices — a tent-fold here could cusp into isolated single-vertex
    // spires, which is exactly what this layer must never produce.
    let hills = 0.5 + 0.5 * pnoise(xz * vec2<f32>(1.0 / 27.0, 1.0 / 13.0) + vec2<f32>(6.1, -2.7));   // [0,1]
    // LOWER LEVELS — shorter-wavelength folded ridges at LOW weight: subtle undulation ON TOP
    // of the hills ("less artificial"), never enough to form independent spires (weights 0.26 /
    // 0.13 vs hill weight 1.0; finest period still >= ~4.5 x ~4 cells).
    var h = hills
          + 0.26 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 8.5, 1.0 / 5.5) + vec2<f32>(-8.3,  2.9))))
          + 0.13 * (1.0 - abs(pnoise(xz * vec2<f32>(1.0 / 5.6, 1.0 / 5.2) + vec2<f32>(15.9, -6.3))));
    h = h / 1.39;                                        // weighted sum ~[0,1]
    // Pedestal spread over a longer Z (gentler skirt gradient => squarer near-field quads) ...
    // ... and scaled down inside the sun valley (with a small floor) so the skirt cannot draw
    // a low ridge across the disc's bottom limb while the drape into the glow stays continuous.
    let ped = PEDW * (34.0 / (xz.y + 18.0)) * (PED_FLOOR + (1.0 - PED_FLOOR) * sun_valley(xz.x));
    // ... and the near-edge taper stretched across ~2x more world-Z before height kicks in, so
    // the first visible rows climb gradually instead of rearing up as tall vertical rectangles.
    let nz = smoothstep(MTN_ZNEAR + 0.5, MTN_ZNEAR + 17.0, xz.y);
    return nz * mk * xz.y * (HCAP * mtn_gain(xz) * h + ped);
}

const MTN_S: f32 = 0.95;   // vertex column spacing (world X)
const MTN_SZ: f32 = 1.30;  // vertex row spacing (depth Z) — tuned so near-field screen cells are
                           // SQUARE-ish (width ~= height): the smoothed pedestal/nz ramp removed a lot of
                           // apparent rise-per-depth, so rows opened back up toward square aspect

// Scene-space projection of a world point through the grid's pinhole camera.
fn proj(P: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(P.x / P.z, u.p0.z + (P.y - CAM_H) / P.z);
}

// Occlusion probe for a candidate edge point W: hidden iff terrain blocks the eye->W sight
// line. Five interior samples tested against the exact heightfield (early-out on first
// blocker). Called ONCE PER EDGE at its midpoint by seg_wire — whole-edge coherence, so a
// wire either draws fully vertex-to-vertex or not at all: mid-air stubs are structurally
// impossible (user rule 5).
fn seg_hidden(W: vec3<f32>, mk: f32) -> bool {
    let s = (W.y - CAM_H) / W.z;                 // sight-line slope in scene space
    for (var k = 0; k < 5; k++) {
        let uu = W.z * (f32(k) + 0.9) / 6.4;     // interior depths, skipping eye and endpoint
        if (uu <= MTN_ZNEAR) { continue; }
        if (terrain_h(vec2<f32>(uu * W.x / W.z, uu), mk) > CAM_H + uu * s + 0.015) { return true; }
    }
    return false;
}

// Wire coverage (0..~1.24 pre-clamp) contributed by ONE mesh edge V0->V1 at this pixel:
// distance from the pixel to the projected FINITE segment in pixels, analytic AA ramp of
// fixed pixel half-width wpx (uniform weight — wires never thin to hairlines with depth).
// Beyond a vertex the edge does not continue (no floating extensions); the whole-edge
// occlusion test at the midpoint gates draw-vs-skip identically for every pixel.
fn seg_wire(A: vec2<f32>, B: vec2<f32>, w0: vec3<f32>, w1: vec3<f32>,
            q: vec2<f32>, ppu: f32, wpx: f32, mk: f32) -> f32 {
    let ab = B - A;
    let tr = dot(q - A, ab) / max(dot(ab, ab), 1e-9);   // unclamped segment parameter
    var d = 0.0;
    if (tr >= 0.0 && tr <= 1.0) {
        d = length(A + ab * tr - q);                    // perpendicular distance INSIDE the edge
    } else {
        d = min(length(q - A), length(q - B));          // round vertex caps only
        if (d * ppu > wpx) { return 0.0; }
    }
    let dc = d * ppu;
    if (dc > wpx * 3.2 + 4.0) { return 0.0; }           // beyond glow reach: skip the probe
    if (seg_hidden((w0 + w1) * 0.5, mk)) { return 0.0; }   // whole-edge coherence (midpoint probe)
    let core = clamp(1.0 - dc / wpx, 0.0, 1.0);
    let glow = exp(-dc * dc / (wpx * wpx * 6.0)) * 0.24;
    return core + glow;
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
            let band_y = (q.y - (sun_c.y - sun_r)) / (2.0 * sun_r);   // 0 bottom, 1 top
            let cell = fract(band_y * 9.0 - t * 0.06);
            let gap_w = mix(0.55, 0.0, smoothstep(0.15, 0.80, band_y));
            let is_gap = step(cell, gap_w);

            let pulse = 0.92 + 0.08 * sin(t * 3.0);
            col = mix(col, mix(grad_col * pulse, vec3<f32>(0.40, 0.06, 0.22), is_gap), in_disc);
        }

        // ---- 3D quad-lattice wireframe range (pipeline notes above) ----
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let slope = q.y - hor;                        // > 0 everywhere in the sky branch

        // March the camera ray P(u) = (u*q.x, CAM_H + u*slope, u), u = forward depth.
        // Track gmax = max over samples of (terrain - ray altitude)/u: positive => the
        // ray pierces solid ground (mountain pixel; ~0 at the silhouette), negative =>
        // it clears everything by that projected amount (drives edge AA + ridge rim).
        let ceil_h = CAM_H + 66.0 * min(mk, 2.0);     // above every possible peak tip (h <= mk*z*HCAP*1.5)
        let u_end = min((ceil_h - CAM_H) / max(slope, 1e-4), MTN_ZFAR);
        var hu = -1.0;                                // forward depth of first surface hit
        var gmax = -1.0e4;
        if (u_end > MTN_ZNEAR) {
            let du = (MTN_ZFAR - MTN_ZNEAR) / 92.0;   // stride ~0.56 world units — sharp single-vertex
                                                      // summit tips can be narrower than the old ~1.1u stride,
                                                      // letting steep rays slip BETWEEN spikes and land hu behind
                                                      // the visual silhouette (bare band under the skyline)
                                                      // feature spans >= ~4.7 world-z, ample headroom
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
            // ---- true-mesh edge rasterization over a local vertex patch ----
            let wx = hu * q.x;                     // world X of the marched hit point
            let ic = i32(floor(wx / MTN_S));       // lattice column index containing the hit
            let jr = i32(floor(hu / MTN_SZ));      // lattice depth-row index containing it

            // Evaluate a 4x7 patch of surface vertices centred on the hit cell (both edge
            // families draw only from this window). Vertices lie exactly ON y=terrain_h;
            // the segment between neighbours is straight in 3D, so quads chord/sag over
            // ridges exactly like real low-poly geometry.
            var vw: array<vec3<f32>, 32>;          // vertex world positions   (iy*4 + ix)
            var vp: array<vec2<f32>, 32>;          // their scene-space projections
            for (var iy = 0; iy < 7; iy++) {
                let zz = f32(jr - 3 + iy) * MTN_SZ;
                for (var ix = 0; ix < 4; ix++) {
                    let xx = f32(ic - 1 + ix) * MTN_S;
                    let idx = iy * 4 + ix;
                    // Crest capture: sample the surface at the half-cell neighbourhood and take
                    // the max, so folded crest tips that rise between lattice points still get a
                    // wire vertex ON them (flat ground is unaffected — own sample dominates).
                    var hh = terrain_h(vec2<f32>(xx, zz), mk);
                    hh = max(hh, terrain_h(vec2<f32>(xx + MTN_S * 0.5, zz), mk));
                    hh = max(hh, terrain_h(vec2<f32>(xx - MTN_S * 0.5, zz), mk));
                    hh = max(hh, terrain_h(vec2<f32>(xx, zz + MTN_SZ * 0.5), mk));
                    hh = max(hh, terrain_h(vec2<f32>(xx, zz - MTN_SZ * 0.5), mk));
                    vw[idx] = vec3<f32>(xx, hh, zz);
                    vp[idx] = proj(vw[idx]);
                }
            }

            // Flat face fill: near-black with only RARE faint blue-teal quads — refs are
            // predominantly pure black; strict per-CELL constant (hash of the quad index).
            mtn_col = vec3<f32>(0.004, 0.005, 0.013);
            let qh = hash12(vec2<f32>(f32(ic), f32(jr)) * vec2<f32>(1.73, 2.31) + vec2<f32>(5.1, 9.7));
            if (qh > 0.965) { mtn_col += vec3<f32>(0.002, 0.018, 0.026); }

            // Wireframe: exact distance in PIXELS to each candidate edge's projected finite
            // segment; analytic uniform-weight AA ramp; whole-edge occlusion probe. Rows and
            // columns ONLY — the quad-cell borders — so nothing but cell edges is ever drawn.
            let wpx = max(1.35, u.resolution.y * 0.0015);   // core half-width px (~2.9px @1080p)
            var acc = 0.0;

            // Row family (constant-depth cell borders): straight segs V(i,j)->V(i+1,j).
            // Perspective LOD: below ~1px projected spacing a row would alias into speckle,
            // so it fades out THERE only — genuine geometry is never dropped.
            for (var iy = 0; iy < 7; iy++) {
                // NOTE: no convergence-based LOD fade here — it erased rows exactly at convex
                // dome tops and the compressed horizon skirt (bare caps / seam artifacts). Fixed-
                // width AA + occlusion probes keep dense rows clean on their own.
                for (var ix = 0; ix < 3; ix++) {
                    let a = iy * 4 + ix;
                    acc += seg_wire(vp[a], vp[a + 1], vw[a], vw[a + 1], q, ppu, wpx, mk);
                }
            }

            // Column family (constant-world-X cell borders): straight segs V(i,j)->V(i,j+1).
            for (var iy = 0; iy < 6; iy++) {
                for (var ix = 0; ix < 4; ix++) {
                    let a = iy * 4 + ix;
                    acc += seg_wire(vp[a], vp[a + 4], vw[a], vw[a + 4], q, ppu, wpx, mk);
                }
            }

            mtn_col += WIRE_BLUE * min(acc, 1.0);
        }

        // Composite the opaque range over sky/stars/sun (mountains occlude everything).
        col = mix(col, mtn_col, mtn_a);

        // Crisp bright rim right along the silhouette ridge against the sky, with a subtle
        // CYAN accent tint (ref: peaks get an electric outline where they meet the sky).
        let d_out = max(-gmax, 0.0) * ppu;            // px above the surface
        let rim = mix(WIRE_BLUE, vec3<f32>(0.45, 0.95, 1.0), 0.40);
        col += rim * (exp(-d_out / 1.6) * 0.42 + exp(-d_out / 6.0) * 0.10)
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
