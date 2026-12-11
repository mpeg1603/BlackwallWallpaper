//! DATA MOSH — retro synthwave "wireframe data landscape", v2: the horizon ridge is
//! now a TRUE 3D wireframe — one continuous triangulated heightfield raymarched
//! through the same virtual camera as the grid floor (the approach proven by
//! Retrowave Horizon's remake), so mesh lines converge on the shared vanishing
//! point with real depth compression, diagonal facet edges cross both ways over
//! the slopes, and nearer dark peaks occlude farther ranges automatically. The sun
//! lost its outer bloom halo: a crisp banded disc straight against the sky (ref 13).
//! Everything else — neon floor grid, traveling data pulses, starfield, palette,
//! grain — is unchanged; all 8 param slots keep their names/ranges ("Ridge height"
//! now scales the peak amplitude of the 3D range). Fully procedural, aspect-safe.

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

// ---------- hashes / noise (fract-only, no sin-dot: stable at any scale) ----------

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

// ---------- 3D wireframe mountain range (raymarched heightfield) ----------
// The range rides a base plane floating T_LIFT above eye level, so every part of it
// projects ABOVE the horizon line: peaks tower into the sky up close while the field
// compresses and dissolves into haze exactly onto the grid at distance (nothing can
// ever draw below q.y = hy, so the floor is never clipped). Rays are marched only
// from where they rise past that base plane — starting earlier would report the empty
// air under the range as an artificial cliff wall. One continuous surface => nearest-
// hit shading gives correct occlusion between ranges for free; layer seams are impossible.

const T_LIFT: f32 = 0.10;    // base plane floats this far above the eye
const T_Z0: f32 = 2.0;       // depth where the range fades in (front-edge taper — no clip walls)
const T_FOGK: f32 = 0.16;    // haze density per world unit (march cut-off ~3.4/T_FOGK past T_Z0)

// Amplitude ramp at the range's front edge: terrain fades up out of nothing over a
// few units instead of starting as a vertical cut-face wall at T_Z0.
fn terrain_taper(z: f32) -> f32 {
    return smoothstep(T_Z0, T_Z0 + 2.5, z);
}

// Corner height fetch for one lattice layer; `corr` blends the hash toward its four
// neighbours' average (renormalising the spread afterwards), so higher corr gives
// gentler, more continuous terrain relief and lower corr spikier silhouettes.
fn layer_corner(ci: vec2<f32>, seed: vec2<f32>, corr: f32) -> f32 {
    let raw = hash12(ci + seed);
    if (corr <= 0.0) { return raw; }
    let nb = (hash12(ci + vec2(1.0, 0.0) + seed) + hash12(ci - vec2(1.0, 0.0) + seed)
            + hash12(ci + vec2(0.0, 1.0) + seed) + hash12(ci - vec2(0.0, 1.0) + seed)) * 0.25;
    let v = mix(raw, nb, corr);
    return clamp((v - 0.5) / max(0.3, 1.0 - corr * 0.75) + 0.5, 0.0, 1.0);
}

// One layer of the heightfield: corner heights hashed on a square lattice, each quad
// split along a checkerboard diagonal into two flat triangular facets that share their
// corner vertices with neighbouring cells (C0-continuous — no cracks by construction).
// This is literally the low-poly triangulated terrain of 80s wireframe renders.
fn terrain_layer(xz: vec2<f32>, cell: f32, seed: vec2<f32>, corr: f32) -> f32 {
    let g = xz / cell;
    let i = floor(g);
    let uv = g - i;
    let h00 = layer_corner(i, seed, corr);
    let h10 = layer_corner(i + vec2<f32>(1.0, 0.0), seed, corr);
    let h01 = layer_corner(i + vec2<f32>(0.0, 1.0), seed, corr);
    let h11 = layer_corner(i + vec2<f32>(1.0, 1.0), seed, corr);

    // Parity picks the diagonal: 0 -> h00..h11 (split along u=v),
    //                                1 -> h10..h01 (split along u+v=1).
    let par = step(0.5, fract((i.x + i.y) * 0.5));

    // Barycentric forms; every one reduces exactly to the shared edge values on cell
    // borders and across its own diagonal, so the surface never tears.
    let b_lo = h00 * (1.0 - uv.x) + h10 * (uv.x - uv.y) + h11 * uv.y;  // par 0, u>=v
    let b_hi = h00 * (1.0 - uv.y) + h11 * uv.x + h01 * (uv.y - uv.x);  // par 0, u< v
    let c_lo = h00 * (1.0 - uv.x - uv.y) + h10 * uv.x + h01 * uv.y;    // par 1, u+v<=1
    let c_hi = h10 * (1.0 - uv.y) + h11 * (uv.x + uv.y - 1.0)          // par 1, u+v>=1
            + h01 * (1.0 - uv.x);

    let sel0 = mix(b_hi, b_lo, step(uv.y, uv.x));
    let sel1 = mix(c_lo, c_hi, step(0.0, uv.x + uv.y - 1.0));
    return mix(sel0, sel1, par);
}

// Full terrain height in 0..1: the coarse n1 layer (lightly correlated corners) carries
// the bold massifs; the fine n2 layer adds gentle relief on top. max() keeps a fat upper
// tail, pow() deepens valleys and a frequent cluster-shaped mask raises peak groups above
// lower base ridges (ref-11 style dramatic ranges instead of uniform rolling hills).
// The drawn wireframe lives in smooth ray space (see fs_main), so these lattices shape
// silhouette + facet shading only. Seeds/cells are datamosh's own — this range does not
// share its signature peaks with any other effect.
fn terrain_height(xz: vec2<f32>) -> f32 {
    let n1 = terrain_layer(xz, 3.40, vec2<f32>(6.19, 2.71), 0.08);   // coarse pyramid peaks
    let n2 = terrain_layer(xz, 2.30, vec2<f32>(12.80, 9.35), 0.85);  // fine gentle relief
    let mx = max(n1, n2 * 0.55);
    var hn = pow(mx, 1.7);             // valleys sink, peaks stand out
    let mraw = vnoise(vec2<f32>(xz.x * 0.20 - 4.7, xz.y * 0.03));
    let cluster = smoothstep(0.38, 0.62, mraw);   // many peak clusters across the view span
    return clamp(hn * mix(0.22, 1.0, cluster) + 0.04, 0.0, 1.0);
}

// March one view ray (vertical slope m for a pixel at q.y - hy, horizontal coordinate pxx)
// over the floating terrain slab. Returns vec2(depth, coverage): depth <= 0 means the ray
// never meets the surface (pure sky). A hit requires a genuine above-to-below crossing AFTER
// the ray has risen past the base plane — rays skimming underneath the range see haze instead
// of a phantom cross-section. Steps grow with z; coverage linearly interpolates the sub-step
// crossing (a softness hint only — never pixel opacity).
fn trace_terrain(m: f32, pxx: f32, drift: f32, y_base: f32, amp: f32) -> vec2<f32> {
    var z = T_Z0;
    let y_top = y_base + amp;
    var prev_d = 1.0e4;   // positive sentinel: "still above the surface"
    var entered = false;  // ray has risen past the base plane yet

    for (var i = 0; i < 72; i++) {
        let yw = CAM_H + m * z;
        if (yw > y_top) { break; }                      // climbed over the whole range
        if ((z - T_Z0) * T_FOGK > 3.4) { break; }      // fully hazed out

        let h = y_base + terrain_height(vec2<f32>(pxx * z + drift, z)) * amp * terrain_taper(z);
        let d = yw - h;
        if (yw >= y_base) { entered = true; }
        if (entered && d < 0.0 && prev_d > 0.0) {
            let cover = clamp(prev_d / max(prev_d - d, 1e-5), 0.0, 1.0);
            return vec2<f32>(z, cover);
        }
        prev_d = d;
        z += 0.03 + z * 0.075;
    }
    return vec2<f32>(0.0, 0.0);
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

        // ---- 3D wireframe mountains: one raymarched heightfield in true perspective.
        // The range rides a base plane floating just above the virtual eye (shared with
        // the floor grid), so it fills the sky band down onto the horizon. Wireframe
        // lines are drawn in smooth RAY space (q.x, log(1/slope)) — same camera and
        // vanishing point as the floor grid — and nearest-hit shading occludes far
        // wireframes behind near dark peaks: no layers, no seams.
        let y_base = CAM_H + T_LIFT;                // terrain base plane height (world)
        let amp = ridge_h * 4.60;                   // peak amplitude (tall ref-style massifs)
        let cell_w = 0.16 / max(dens, 0.4);         // wireframe lattice spacing (ray-space), dens knob applies
        let drift = t * flow * 0.08;                // imperceptibly slow lateral terrain creep

        let m_slope = q.y - hy;                    // pixel ray slope (> 0 above horizon)
        if (m_slope > 1e-4) {
            let hit = trace_terrain(m_slope, q.x, drift, y_base, amp);
            if (hit.x > 0.0) {
                let z = hit.x;

                // Ray-space wireframe coordinates: horizontal ray coordinate and log-depth.
                // Both are perfectly smooth per pixel — unlike world-space hit coordinates,
                // which staircase along the march's depth quantization — so fwidth-AA lines
                // drawn on them stay razor continuous and converge exactly like the floor
                // grid (same camera, same vanishing point). log(1/slope) contour spacing is
                // hyperbolic in world depth: the classic evenly-stacking perspective terrain
                // contours that compress toward the horizon. Depth-based shading keeps 3D.
                let wzr = log(1.0 / max(m_slope, 1e-4)) * 1.7;    // contour/log-depth axis
                let wxr = q.x / cell_w + drift / cell_w;          // horizontal ray lattice coord

                // Triangulated-mesh wireframe (ref-11 signature), drawn in smooth ray space:
                // a C2 column-jitter field (hashed per lattice column AND depth row) is masked
                // by an envelope that vanishes at every row boundary, so the per-row hash seeds
                // can never tear a line; it warps ALL families together into organic irregular
                // triangulation instead of a chain-link fence.
                let col_i = floor(wxr);
                let cf = wxr - col_i;
                let cs = cf * cf * cf * (cf * (cf * 6.0 - 15.0) + 10.0);   // smootherstep
                let srow = floor(wzr);
                let jr = mix(hash12(vec2<f32>(col_i, srow * 17.7 + 3.1)),
                             hash12(vec2<f32>(col_i + 1.0, srow * 17.7 + 3.1)), cs) - 0.5;
                let env = sin(3.14159265 * fract(wzr));        // 0 at rows, 1 mid-row
                let jy = jr * env * 0.85;                       // shared vertical warp

                // Family A: jagged near-horizontal contour polylines (wobbled by jy).
                var e = grid_line(wzr + jy, 0.8) * 0.95;

                // Families B/C: crossing facet diagonals — the edges running down slopes in
                // both directions (ref-11 look) — gently bent by the same warp; asymmetric
                // slopes keep the pattern from reading as a regular diamond net.
                let vB = wxr - (wzr + jy * 0.7) * 1.9;
                let vC = wxr + (wzr - jy * 0.6) * 1.7;
                e += grid_line(vB, 0.85) * 1.15 + grid_line(vC, 0.85) * 0.90;

                // Faint true contours for surface readability.
                e += grid_line(wzr, 0.8) * 0.12;

                // Crest glow: two upward probes (~2px and ~5px). Pixels whose raised rays
                // escape the silhouette sit near a ridgeline; the two-step test gives a soft
                // bloom gradient below each crest. (Hit coverage fractions must NOT modulate
                // this — they measure world graze angle, not edge distance.)
                let hit_up1 = trace_terrain(m_slope + px * 2.0, q.x, drift, y_base, amp);
                let hit_up2 = trace_terrain(m_slope + px * 5.0, q.x, drift, y_base, amp);

                // Fog stays off through the readable field — ref-style renders keep the mass
                // near-black almost to the horizon — then dissolves the last few ranges into
                // the same glow-pink the horizon haze uses, exactly where they meet the grid.
                let fog = 1.0 - exp(-max(z - 9.0, 0.0) * 0.22);
                let nearness = 1.0 - fog;

                // Facet shade id from a coarse world lattice (datamosh's own dark-violet body).
                let gm = vec2<f32>(q.x * z + drift, z) / 2.4;
                let iu = floor(gm);
                let par = step(0.5, fract((iu.x + iu.y) * 0.5));
                let shade = hash12(vec2<f32>(iu.x * 2.0 + par + 9.7, iu.y * 2.0 + 4.2));

                // Dark fill: near-black violet facets with aerial lift toward peaks; distance
                // dissolves them into the horizon-haze pink instead of muddying against sky.
                var mtn = mix(vec3<f32>(0.028, 0.009, 0.050), vec3<f32>(0.105, 0.032, 0.130), shade);
                let hv = clamp((CAM_H + m_slope * z - y_base) / max(amp, 1e-4), 0.0, 1.0);
                mtn += vec3<f32>(0.10, 0.04, 0.16) * hv * hv * 0.75;
                mtn = mix(mtn, vec3<f32>(0.85, 0.20, 0.48) * 0.38, fog);

                // Traveling "data pulse": a slow brightness wavefront running along the mesh
                // toward the viewer — same direction and camera as the floor grid's pulses, so
                // the whole landscape shares one sense of data flow (static at flow = 0).
                let trav = pow(max(sin(z * 0.75 + t * flow * 1.3), 0.0), 8.0);

                // Lines and rim fade with distance so the compressed far mesh melts into haze
                // instead of aliasing at the horizon; hot diagonal cores still saturate bright.
                let wire_fade = exp(-max(z - T_Z0, 0.0) * 0.10);
                mtn += WIRE_PINK * e * e * 1.30 * wire_fade * (1.0 + trav * 0.9 * nearness);

                let rim = (1.0 - step(0.001, hit_up1.x)) * 0.9
                        + (1.0 - step(0.001, hit_up2.x)) * 0.45;
                mtn += WIRE_PINK * min(rim, 1.2) * wire_fade * 1.6;

                // Binary composite: the amplitude taper grows the range out of nothing at its
                // front edge (no seam needs an alpha ramp), and sub-step crossing fractions
                // measure world graze angle — not screen-edge distance — so using them as
                // opacity would wash every interior pixel. The crest glow keeps silhouette
                // boundaries soft.
                col = mtn;
            }
        }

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