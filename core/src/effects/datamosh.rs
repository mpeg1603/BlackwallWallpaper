//! DATA MOSH — retro synthwave "wireframe data landscape", v3: mountains completely remade as true-3D low-poly wireframe (ref 6.png). One continuous triangulated heightfield marched through the SAME virtual camera as the grid floor, with mesh edges drawn from PROJECTED triangle vertices using point-to-segment distance => coherent watertight geometry, correct occlusion between ranges, no floating-blob artifacts. Peaks are linear cones art-directed at their own depths; lattice cell lookup is exact O(1) (no ray-space staircase/wobble hacks). Magenta/cyan wire palette matching ref aesthetic. Sun stays banded against sky; floor grid + stars unchanged; all 8 params preserved ("Ridge height" scales peak amplitude).
//! v3.1 refinements after pixel-measured comparison with ref 6.png: peaks LOWERED + footprints WIDENED (gentle rolling chains, w/h ~0.9, tallest summit ~24% of frame above horizon); a broad back dome + saddle filler guarantee ZERO interior sky gaps to the horizon (worst interior column stays ~10% above it); cyan reduced to whisper-subtle checkerboard-spaced face casts (no saturated panels).
//! v3.2 (user-feedback refinement pass, mirrors retrowave d5c11a7): pointy summits — height noise REMOVED (it domed the apexes), every peak apex snapped onto a wireframe-lattice vertex so wires converge INTO each tip; full-coverage uniform-weight wireframe — area/LOD/distance dropouts deleted, lattice coarsened out of the sub-pixel crushing regime, thicker AA'd core with clamped saturation; silhouette rim retightened (wide halo made tips read rounded). Rolling-chain profile + magenta/cyan identity preserved.

pub const EFFECT: super::Effect = super::Effect {
    id: "datamosh",
    name: "Data Mosh",
    description: "Wireframe data landscape: neon floor grid with traveling data pulses, 3D mesh mountains under a banded violet-magenta retro sun.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=grid density y=data flow speed z=sun radius w=sun x offset
    p1: vec4<f32>, // x=mesh peak amplitude (was 2D ridge height) y=glow/bloom z=grain accent w=stars toggle
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// ---------- hashes (fract-only, no sin-dot: stable at any scale) ----------

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

// ---------- palette / shared camera ----------

const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.24, 0.58);   // floor grid neon
const WIRE_PINK: vec3<f32> = vec3<f32>(0.96, 0.30, 0.74);   // ridge mesh edges

// The grid floor and the mountains share ONE virtual camera (eye at CAM_H looking
// along +Z with unit focal length): a pixel ray through scene coord q has direction
// (q.x, q.y - hy, 1), so world position at depth z is x = q.x*z, y = CAM_H+(q.y-hy)*z.
// The floor solves the ground crossing from it and the mountain range marches along
// it — that is why mesh lines converge on exactly the grid's vanishing point.
const CAM_H: f32 = 0.34;

// Constant-screen-width AA line at integer cell boundaries of v (width in px).
fn grid_line(v: f32, w_px: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w_px + 1e-4), 0.0, 1.0);
}

// ---------- LOW-POLY WIREFRAME MOUNTAINS — true-3D pipeline (ref 6.png remake) ----------
// The floor grid implies a pinhole camera: eye CAM_H above ground looking along +Z with unit focal length.
// A world point P projects to    q(P) = ( P.x/P.z , hy + (P.y - CAM_H)/P.z ), the exact inverse of the grid's depth mapping z = CAM_H/(hy - q.y): mountain wireframe converges on SAME vanishing point as pink floor by construction.
// Geometry: coarse heightfield H(X,Z) = max over stretched LINEAR cones — linear falloff makes ridges STRAIGHT (pyramid peaks with true pointy summits where flanks meet; NO noise modulation, which used to dome the tops into rounded humps). Peaks art-directed at screen-space apparent heights A above horizon; apex world h = CAM_H + A*mk*cz puts tip at hy+A on screen. Range stands on ground between Z~16 and Z~58, base meets grid at distance where it fades into haze.
// Wireframe: surface overlaid with regular XZ lattice (cell MTN_S × MTN_SZ) split by hashed diagonals — watertight, crack-free, every wire segment IS an edge of containing triangle. Per pixel: march camera ray for first hit, resolve cell analytically from hit (X,Z), measure distance to three PROJECTED edges in screen space => constant-width AA lines with real perspective convergence.

const MTN_ZNEAR: f32 = 16.0; // nearest marched depth
const MTN_ZFAR: f32 = 58.0;  // furthest marched depth

fn proj(P: vec3<f32>, hor: f32) -> vec2<f32> {
    return vec2<f32>(P.x / P.z, hor + (P.y - CAM_H) / P.z);
}

// Peak table: xy = footprint center (X,Z), zw = radii (SX,SZ). NP=20 distinct peaks. Footprints are BROAD (ref massifs read width >= height: gentle triangular profiles, never steep needles) and overlapping so the skyline is one continuous rolling chain edge-to-edge.
// HARD RULES (user-feedback pass): every apex center sits EXACTLY on a wireframe-lattice
// vertex (X = multiple of MTN_S, Z = multiple of MTN_SZ) so projected wires converge INTO
// the peak tip instead of stopping below it and leaving a bare rounded cap; peaks sharing
// a depth row stay many cells apart in X so no cone merely pokes an "ear" out of its
// neighbour's flank near the summit. Centers were snapped by <=1-2 world units from the
// v3.1 art direction, preserving the rolling-chain silhouette exactly as approved.
const NP: u32 = 20u;
const PKF: array<vec4<f32>, NP> = array<vec4<f32>, NP>(
    vec4<f32>(-78.0, 51.0, 46.0, 14.0),  // far-left mega skirt (edge coverage)
    vec4<f32>(-52.0, 33.0, 14.0, 10.0),  // low left filler near edge margin
    vec4<f32>(-36.0, 27.0, 12.5,  9.5),
    vec4<f32>(-26.0, 24.0, 11.0,  9.0),  // tall left massif (occludes sun like ref; broad shoulders)
    vec4<f32>(-16.0, 33.0, 12.5, 10.0),
    vec4<f32>( -8.0, 27.0, 11.5,  9.5),  // mid-left massif (overlaps sun)
    vec4<f32>(  2.0, 30.0, 12.0, 10.0),
    vec4<f32>( 10.0, 27.0, 10.5,  9.0),  // center-right cluster (broad triangles)
    vec4<f32>( 20.0, 24.0,  9.5,  8.5),
    vec4<f32>( 30.0, 30.0, 11.5,  9.5),  // right cluster start
    vec4<f32>( 40.0, 27.0, 11.0,  9.0),  // tall right massif (prominent but gentle)
    vec4<f32>( 50.0, 33.0, 12.5, 10.0),
    vec4<f32>( 64.0, 30.0, 13.0, 10.0),  // far-right filler before skirt
    vec4<f32>( 80.0, 51.0, 44.0, 14.0),  // far-right mega skirt (edge coverage)
    vec4<f32>(-34.0, 39.0, 12.0, 10.0),  // back-row fillers (depth layering => crossing ridges)
    vec4<f32>( -4.0, 42.0, 12.5, 10.5),
    vec4<f32>( 16.0, 42.0, 12.0, 10.0),
    vec4<f32>( 36.0, 42.0, 12.5, 10.5),
    vec4<f32>(-20.0, 36.0, 10.0,  9.0),  // saddle filler: lifts the low stretch in front of the sun's lower limb (ref shows mountains crossing there) — kills the interior V-notch
    vec4<f32>(  0.0, 54.0, 135.0, 18.0)  // wide back dome: very broad, low continuous ridge behind EVERY gap; with SZ=18 its front rim stays clear of the march start and its flat top keeps interior valleys ~7-12% above horizon
);

// Per-peak apparent apex height A above horizon (screen-space art direction). Measured against ref 6.png:
// tallest summit ~0.48 puts tips at ~24% of frame height above horizon — in the ref's low rolling
// band (~35% max there, but its horizon sits much lower on screen); heights are spread across many
// mid-tier ridges instead of a few dramatic spires, like the ref's chains.
const PKA: array<vec4<f32>, NP> = array<vec4<f32>, NP>(
    vec4<f32>(0.15, 0.0, 0.0, 0.0), // skirt L low edge fade
    vec4<f32>(0.20, 0.0, 0.0, 0.0), // near-edge filler left
    vec4<f32>(0.30, 0.0, 0.0, 0.0),
    vec4<f32>(0.46, 0.0, 0.0, 0.0), // tall left massif (sun occlusion)
    vec4<f32>(0.32, 0.0, 0.0, 0.0),
    vec4<f32>(0.42, 0.0, 0.0, 0.0), // mid-left massif (behind sun)
    vec4<f32>(0.48, 0.0, 0.0, 0.0), // center giant — tallest summit (~24% of frame above horizon)
    vec4<f32>(0.40, 0.0, 0.0, 0.0),
    vec4<f32>(0.34, 0.0, 0.0, 0.0),
    vec4<f32>(0.36, 0.0, 0.0, 0.0), // right cluster variety heights
    vec4<f32>(0.44, 0.0, 0.0, 0.0), // tall right massif (prominent)
    vec4<f32>(0.33, 0.0, 0.0, 0.0),
    vec4<f32>(0.28, 0.0, 0.0, 0.0), // far-right filler tapering to edge
    vec4<f32>(0.14, 0.0, 0.0, 0.0), // skirt R low edge fade
    vec4<f32>(0.26, 0.0, 0.0, 0.0), // back-row mid-height (crossing ridges)
    vec4<f32>(0.28, 0.0, 0.0, 0.0),
    vec4<f32>(0.25, 0.0, 0.0, 0.0),
    vec4<f32>(0.29, 0.0, 0.0, 0.0),
    vec4<f32>(0.26, 0.0, 0.0, 0.0), // saddle filler behind the sun-side low stretch
    vec4<f32>(0.30, 0.0, 0.0, 0.0)  // back dome: unbroken low ridge line; every interior x keeps >=~7% of frame above horizon
);

// Terrain height at world (X,Z): max of stretched LINEAR cones.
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
    // NO height noise here (removed after user review): any additive/multiplicative bump
    // near an apex domes the summit and curves ridge rays into rounded humps — that was
    // exactly the "rounded tops with no wireframe outline" defect. Pure linear cones give
    // pointed summits where cone flanks meet and dead-straight silhouette segments; facet
    // variety comes from the wireframe lattice + per-face fill hashes instead, and the
    // rolling-chain character lives in the peak TABLE (broad overlapping footprints),
    // not in noise.
    return max(h, 0.0);
}

// Wireframe lattice: regular XZ grid; MTN_SZ > MTN_S gives refs' horizontally-elongated
// triangles. Cells are LARGE-ish but not coarse (refs show a dense web of mid-size facets
// on every face): the old 1.45x2.35 lattice projected faces only a few px across whose
// wires degraded into disconnected dashes — the "chaotic lines ending abruptly" regime.
// MTN_S/MTN_SZ also define where peak apexes may sit (see PKF hard rules).
const MTN_S: f32 = 2.0;
const MTN_SZ: f32 = 3.0;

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
    let px = 2.0 / u.resolution.y;             // one pixel in scene units (y spans [-1,1])
    var q = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    q.y *= -1.0;                               // +y up; horizon in the lower third

    let t = u.time;
    let hy = -0.36;                            // horizon line (scene y)

    let dens   = max(u.p0.x, 0.3);             // grid density
    let flow   = clamp(u.p0.y, 0.0, 2.5);      // data-flow speed (scroll + pulses)
    let sun_r  = clamp(u.p0.z, 0.16, 0.75);    // sun radius (height units)
    let sun_x  = u.p0.w;                       // sun x offset (scene units)
    let ridge_h = max(u.p1.x, 0.02);           // mountain peak amplitude scale
    let glow   = clamp(u.p1.y, 0.0, 2.0);      // bloom / glow amount
    let grain  = clamp(u.p1.z, 0.0, 1.0);      // film-grain + glitch accent
    let stars_on = step(0.5, u.p1.w);          // starfield toggle

    var col = vec3<f32>(0.0);

    if (q.y >= hy) {
        // ================= SKY: near-black purple, sparse stars =================
        let sky_t = clamp((q.y - hy) / 1.6, 0.0, 1.0);
        col = mix(vec3<f32>(0.058, 0.020, 0.082), vec3<f32>(0.010, 0.007, 0.034), smoothstep(0.0, 0.8, sky_t));

        // Sparse stars high in the sky; slow twinkle only (no strobing).
        let cell = floor(q * 70.0);
        let sh = hash12(cell);
        let on = step(0.9935, sh) * stars_on;
        let tw = 0.6 + 0.4 * sin(t * (0.5 + sh * 1.2) + sh * 47.0);
        col += vec3<f32>(0.72, 0.76, 0.95) * on * tw
             * smoothstep(0.20, 0.02, length(fract(q * 70.0) - 0.5))
             * smoothstep(hy + 0.40, hy + 0.75, q.y);

        // ---- Sun: crimson upper-left -> hot-pink lower-right disc, faint cuts.
        // Crisp banded disc straight against the sky — NO outer bloom/halo circle
        // (removed; ref 13). Drawn before the ridge so mountains occlude it.
        let sc = vec2<f32>(sun_x, hy + sun_r * 1.18);
        let d = length(q - sc);

        let in_disc = smoothstep(sun_r, sun_r - px * 2.5, d);
        if (in_disc > 0.0) {
            // OutRun-style vertical gradient: violet crown -> hot magenta middle ->
            // pale icy floor; horizontal cutouts thicken toward the disc bottom.
            // (Colors are linear-space: the swapchain encodes to sRGB on write.)
            let gy = clamp((q.y - (sc.y - sun_r)) / (2.0 * sun_r), 0.0, 1.0);
            var disc = mix(vec3<f32>(0.62, 0.85, 0.92), vec3<f32>(0.88, 0.14, 0.47), smoothstep(0.16, 0.52, gy));
            disc = mix(disc, vec3<f32>(0.40, 0.07, 0.88), smoothstep(0.52, 0.82, gy));

            // Rising slit cuts: gaps widen toward the bottom, solid near the crown;
            // slow upward drift keeps it alive without ever strobing.
            let cell = fract(gy * 10.0 - t * 0.016);
            let gap_w = smoothstep(0.70, 0.32, gy) * 0.58;
            disc = mix(disc, vec3<f32>(0.045, 0.018, 0.10), step(cell, gap_w) * 0.94);

            col = mix(col, disc, in_disc);
        }

        // ---- 3D low-poly wireframe mountains: true pipeline (ref 6.png remake) ----
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let slope = q.y - hy;                         // > 0 everywhere in sky branch

        // March camera ray P(u) = (u*q.x, CAM_H + u*slope, u), forward depth u.
        // Track gmax for silhouette coverage: positive => mountain pixel (~0 at edge).
        let ceil_h = CAM_H + 40.0 * min(ridge_h, 2.0);     // above every possible peak tip even at Ridge height = max (tallest apex ~35 world units)
        let u_end = min((ceil_h - CAM_H) / max(slope, 1e-4), MTN_ZFAR);
        var hu = -1.0;                                // forward depth of first hit (negative = miss)
        var gmax = -1.0e4;                            // clearance metric for edge AA + ridge glow
        if (u_end > MTN_ZNEAR) {
            let du = (MTN_ZFAR - MTN_ZNEAR) / 32.0;   // march step ~1.3 units
            var ub = MTN_ZNEAR;                       // last sample above ground
            var u = MTN_ZNEAR;
            loop {
                if (u > u_end) { break; }
                let alt = CAM_H + u * slope;          // ray altitude at depth u
                let hgt = terrain_h(vec2<f32>(u * q.x, u), ridge_h);
                gmax = max(gmax, (hgt - alt) / max(u, 1.0));
                if (alt - hgt < 0.0) {                // first crossing — bisect precisely
                    var la = ub;
                    var lb = u;
                    for (var b = 0; b < 8; b = b + 1) {
                        let m = 0.5 * (la + lb);
                        let gm = CAM_H + m * slope - terrain_h(vec2<f32>(m * q.x, m), ridge_h);
                        if (gm < 0.0) { lb = m; } else { la = m; }
                    }
                    hu = 0.5 * (la + lb);
                    break;
                }
                ub = u;
                u = u + du;
            }
        }

        // Coverage: hit pixels fully opaque; sky-side misses get ~1px soft band from gmax for clean 4K edges.
        let mtn_a = select(clamp(gmax * ppu / 1.2 + 0.5, 0.0, 1.0), 1.0, hu > 0.0);

        // Traveling "data pulse": brightness wavefront running along mesh depth toward viewer (same direction/camera as floor grid). Static at flow=0.
        let trav = pow(max(sin(hu * 0.42 + t * flow * 1.5), 0.0), 9.0) * 0.7;

        var mtn_col = vec3<f32>(0.0);
        if (hu > 0.0) {
            // Resolve lattice cell containing hit — exact O(1), watertight.
            let XH = hu * q.x;
            let i0 = floor(XH / MTN_S);
            let j0 = floor(hu / MTN_SZ);
            let fx = XH / MTN_S - i0;
            let fz = hu / MTN_SZ - j0;

            // Corners of cell, sampled on true surface (shared by neighbours).
            let va = lat_v(i0,         j0,         ridge_h);
            let vb = lat_v(i0 + 1.0,   j0,         ridge_h);
            let vc = lat_v(i0 + 1.0,   j0 + 1.0,   ridge_h);
            let vd = lat_v(i0,         j0 + 1.0,   ridge_h);

            // Hashed diagonal per cell: A-C split or B-D split; pick containing tri.
            let dg = step(0.5, hash12(vec2<f32>(i0 * 1.79 + 6.2, j0 * 2.43 + 8.9)));
            var t0 = va;
            var t1 = vb;
            var t2 = vc;
            if (dg < 0.5) {
                if (fx < fz) { t1 = vc; t2 = vd; }    // tri A-C-D
            } else {
                if (fx + fz > 1.0) { t0 = vb; t1 = vc; t2 = vd; } // tri B-C-D
            }

            // Facet fill: near-black violet with sparse dark tint variations via hash.
            let fh = hash12(vec2<f32>(i0 * 1.79 + dg * 14.8, j0 * 2.43 + 8.9));
            mtn_col = vec3<f32>(0.022, 0.006, 0.045); // base dark violet
            if (fh > 0.87) { mtn_col += vec3<f32>(0.010, 0.035, 0.048); }   // sparse cyan tint
            else if (fh < 0.12) { mtn_col += vec3<f32>(0.038, 0.008, 0.025); } // magenta accent

            // Project triangle vertices with SHARED camera; measure point-to-segment distance in screen space.
            let pa = proj(t0, hy);
            let pb = proj(t1, hy);
            let pc = proj(t2, hy);
            let dmin = min(min(seg_d(q, pa, pb), seg_d(q, pb, pc)), seg_d(q, pc, pa));

            // Sliver guard ONLY: genuinely sub-pixel faces (area < a few px^2) would
            // degenerate into disconnected dashes, so they get a minimal-area fade as
            // anti-aliasing insurance. The old smoothstep(6.5, 13) threshold erased big
            // mid-depth regions on the dense lattice — user saw that as wires ending
            // abruptly; every real face now draws at full brightness.
            let e1 = pb - pa;
            let e2 = pc - pa;
            let tri_px = abs(e1.x * e2.y - e1.y * e2.x) * 0.5 * ppu * ppu;
            let wire_fade = smoothstep(2.0, 6.0, tri_px);

            // Uniform weight: fixed px half-width floor everywhere (never shrinks with
            // perspective), fwidth AA that preserves edge intensity instead of thinning
            // it. The old gradient-LOD dropout (clamp(1.8/fwidth)) and the distance haze
            // fade are DELETED — they blanked whole stretches of wireframe ("chaotic,
            // sometimes end abruptly"); horizon compression is handled by the sliver
            // guard above instead.
            let d_px = dmin * ppu;
            let aa = max(fwidth(d_px), 0.35);

            // Magenta wire with bright core + tight glow (ref palette: dominant magenta/pink). Cyan accent on back rows per ref.
            let r_px = max(1.35, u.resolution.y * 0.0016);   // core half-width px (>= ~2.7px @1080p; old 1.0 floor read as hairlines)
            let core = 1.0 - smoothstep(r_px - aa, r_px + aa, d_px);
            let glow_wire = exp(-d_px * d_px / (r_px * r_px * 6.0)) * 0.28;

            // Cyan presence kept WHISPER-SUBTLE per ref (dark violet-black faces dominate): accent cells only get a faint teal CAST on their dark fill plus a slight cool nudge on their wires — never saturated panels. Checkerboard parity ((i0+j0) even/odd alternates between orthogonal neighbours) guarantees adjacent cells can never BOTH light, so no panel clusters form; threshold ~10% of eligible parity keeps it rare (~5% of faces).
            let back_mask = smoothstep(34.0, 50.0, hu);     // genuinely far hits lean very slightly cyan (mostly hidden behind front rows anyway)
            let par_even = step(0.5, fract((i0 + j0) * 0.5));
            let cell_cy = par_even * step(0.90, hash12(vec2<f32>(i0 * 2.17 + 4.9, j0 * 1.73 + 7.3)));
            if (cell_cy > 0.5) { mtn_col += vec3<f32>(0.006, 0.026, 0.034); }   // faint teal cast on the dark face only
            let cyan_amt = clamp(back_mask * 0.30 + cell_cy * (1.0 - back_mask) * 0.28, 0.0, 0.4);
            let wire_mix = mix(WIRE_PINK, vec3<f32>(0.30, 0.72, 0.95), cyan_amt);

            // Clamp the total so overlapping wires + the traveling data pulse saturate to
            // pure magenta rather than accumulating toward white/hot at junctions.
            let wi = min(core * (1.0 + trav) + glow_wire, 1.0) * wire_fade;
            mtn_col += wire_mix * wi;
        }

        // Composite opaque range over sky/stars/sun (mountains occlude everything).
        col = mix(col, mtn_col, mtn_a);

        // Crisp bright magenta rim right along the silhouette ridge against the sky (ref:
        // peaks get a hot electric outline where they meet the sky). Tight falloffs only —
        // the old wide halo (/3.5 + /14) bloomed over the summit and made tips read as
        // rounded blobs with no wireframe outline.
        let d_out = max(-gmax, 0.0) * ppu;              // px above surface
        col += vec3<f32>(0.98, 0.28, 0.70) * (exp(-d_out / 1.8) * 0.46 + exp(-d_out / 7.0) * 0.12) * (1.0 - mtn_a);

        // Thin horizon haze the ridge stands on.
        col += vec3<f32>(0.85, 0.20, 0.48) * exp(-abs(q.y - hy) * 170.0) * (0.09 + 0.09 * glow);

    } else {
        // ================= FLOOR: receding grid with traveling data pulses ==========
        let z = CAM_H / max(hy - q.y, 1e-3);   // depth toward the vanishing point (shared camera)

        let vz = z * (2.1 * dens) + t * flow * 0.55; // scroll toward viewer
        let vx = q.x * z * (3.0 * dens) + 4.0;       // fan lines from the vanishing point

        let line = max(grid_line(vz, 1.4), grid_line(vx, 1.4) * 0.72);

        // Data pulses: brightness wavelets running toward the camera. Per-column
        // phase offsets make the waves cascade diagonally across the floor.
        let col_id = floor(vx + 0.5);
        let ph = hash12(vec2<f32>(col_id, 3.1));
        let pulse = pow(max(sin((vz - q.x * ph * 7.0) * 0.85), 0.0), 9.0);

        // Depth fade; damp the pulses over lower-center screen for icon readability.
        let fade = exp(-z * 0.32);
        let calm = 1.0 - 0.45 * (1.0 - smoothstep(0.25, 0.95, abs(q.x))) * smoothstep(-0.62, -0.85, q.y);

        col = vec3<f32>(0.030, 0.008, 0.058);
        col += GRID_PINK * line * fade * (0.6 + pulse * flow * 1.5) * calm;

        // Soft pink pool hugging the horizon under the ridge.
        let dh = hy - q.y;
        col += vec3<f32>(0.9, 0.24, 0.54) * exp(-dh * 46.0) * (0.20 + 0.16 * glow);
    }

    // ---- Tape mood: drifting film grain, sparse glitch smear lines, vignette ----
    let g = hash12(frag.xy * vec2<f32>(0.71, 1.13) + vec2<f32>(fract(t * 13.7) * 91.0, fract(t * 7.3) * 57.0));
    col += (g - 0.5) * (0.016 + grain * 0.085);
    let gl = step(0.9975, hash12(vec2<f32>(floor(frag.y / 3.0), floor(t * 0.5))));
    col += vec3<f32>(0.6, 0.2, 0.4) * gl * grain * 0.08;

    let n = vec2<f32>(q.x / max(u.aspect, 0.2), q.y);   // width-normalized -> aspect-stable
    col *= clamp(1.0 - 0.30 * dot(n * vec2<f32>(0.62, 0.52), n * vec2<f32>(0.62, 0.52)), 0.66, 1.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}"#,
    params: &[
        super::EffectParam { name: "Grid density", min: 0.4, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Data flow", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Sun size", min: 0.16, max: 0.75, def: 0.42 },
        super::EffectParam { name: "Sun offset", min: -2.0, max: 2.0, def: -1.0 },
        super::EffectParam { name: "Ridge height", min: 0.05, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glow / bloom", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Grain accent", min: 0.0, max: 1.0, def: 0.35 },
        super::EffectParam { name: "Stars (>=0.5 on)", min: 0.0, max: 1.0, def: 1.0 },
    ],
};