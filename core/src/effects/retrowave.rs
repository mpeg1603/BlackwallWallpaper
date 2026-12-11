//! RETROWAVE — classic synthwave outrun scene, v6.
//! Horizon sits mid-screen; a dense neon grid runs to the vanishing point while
//! distant mountains render as a TRUE 3D wireframe: one continuous triangulated
//! heightfield raymarched through the same virtual camera as the grid floor, so
//! mesh lines converge on the shared vanishing point and nearer dark peaks
//! occlude farther ones automatically (single surface => no layer seams).
//! Banded retro sun, starfield sky and subtle CRT treatment on top. Fully
//! procedural, normalized coordinates only (resolution/ratio agnostic).
//! v5: "Sky darkness" now scales ONLY the gradient backdrop — stars and sun keep
//! full brightness at any sky setting; each has its own on/off toggle param
//! ("Stars"/"Sun", hard threshold 0.5) with the sun's glow scaling along with it.
//! v6: mountains rebuilt from scratch as the raymarched heightfield above; all
//! other elements (sun, grid, stars, sky, palette) unchanged.

pub const EFFECT: super::Effect = super::Effect {
    id: "retrowave",
    name: "Retrowave Horizon",
    description: "Synthwave grid to the horizon with banded sun and wireframe mesh mountains. Sky darkness dims only the gradient; Stars and Sun have independent on/off toggles.",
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

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        sum += amp * vnoise(q);
        q = q * 2.03 + vec2<f32>(19.7, 7.3);
        amp *= 0.5;
    }
    return sum;
}

// ---------- palette ----------

const SKY_TOP: vec3<f32> = vec3<f32>(0.03, 0.02, 0.10);
const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.18, 0.62);
const MESH_NEAR: vec3<f32> = vec3<f32>(0.35, 0.90, 1.00);   // electric cyan edges
const MESH_FAR: vec3<f32> = vec3<f32>(0.45, 0.45, 1.00);    // dim violet-blue edges

// Constant-screen-width AA grid line at integer cell boundaries.
fn grid_line(v: f32, w: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w + 1e-4), 0.0, 1.0);
}

// ---------- 3D wireframe terrain (raymarched heightfield) ----------
// The mountains share the grid floor's virtual camera: an eye at CAM_H looking
// along +Z with unit focal length, for which a pixel ray through scene coord q
// has direction (q.x, q.y - hor, 1). World position at depth z is therefore
//   x = q.x * z,   y = CAM_H + (q.y - hor) * z,  z = z.
// The terrain rides on a base plane floating slightly ABOVE eye level, so every
// part of the range projects above the horizon line: peaks tower into the sky up
// close while the field compresses and dissolves into haze exactly onto the grid
// at distance (and nothing can ever draw below q.y = hor, so the grid floor is
// never clipped). Rays are marched only from where they rise past that base
// plane — starting earlier would report the empty air under the range as an
// artificial cliff wall. One continuous surface => nearest-hit shading gives
// correct occlusion between ranges for free; misaligned layers are impossible.

const CAM_H: f32 = 0.42;     // virtual camera eye height (same value the grid uses)
const T_LIFT: f32 = 0.10;    // base plane floats this far above the eye
const T_Z0: f32 = 2.0;       // depth where the range fades in (front-edge taper — no clip walls)
const T_FOGK: f32 = 0.16;    // haze density per world unit (march cut-off at ~3.4/T_FOGK past T_Z0)

// Amplitude ramp at the range's front edge: terrain fades up out of nothing over
// a few units instead of starting as a vertical cut-face wall at T_Z0.
fn terrain_taper(z: f32) -> f32 {
    return smoothstep(T_Z0, T_Z0 + 2.5, z);
}

// Corner height fetch for one lattice layer; `corr` blends the hash toward its four
// neighbours' average (renormalising the spread afterwards), so higher corr gives
// gentler, more continuous terrain relief and lower corr spikier silhouettes.
// corr = 0 is plain white-noise hashing.
fn layer_corner(ci: vec2<f32>, seed: vec2<f32>, corr: f32) -> f32 {
    let raw = hash12(ci + seed);
    if (corr <= 0.0) { return raw; }
    let nb = (hash12(ci + vec2(1.0, 0.0) + seed) + hash12(ci - vec2(1.0, 0.0) + seed)
            + hash12(ci + vec2(0.0, 1.0) + seed) + hash12(ci - vec2(0.0, 1.0) + seed)) * 0.25;
    let v = mix(raw, nb, corr);
    return clamp((v - 0.5) / max(0.3, 1.0 - corr * 0.75) + 0.5, 0.0, 1.0);
}

// One layer of the heightfield: corner heights hashed on a square lattice, each
// quad split along a checkerboard diagonal into two flat triangular facets that
// share their corner vertices with neighbouring cells (C0-continuous — there
// are no cracks by construction). This is literally the low-poly triangulated
// terrain of 80s wireframe renders — flat triangular facets with shared corners.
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

    // Barycentric forms; every one reduces exactly to the shared edge values on
    // cell borders and across its own diagonal, so the surface never tears.
    let b_lo = h00 * (1.0 - uv.x) + h10 * (uv.x - uv.y) + h11 * uv.y;  // par 0, u>=v
    let b_hi = h00 * (1.0 - uv.y) + h11 * uv.x + h01 * (uv.y - uv.x);  // par 0, u< v
    let c_lo = h00 * (1.0 - uv.x - uv.y) + h10 * uv.x + h01 * uv.y;    // par 1, u+v<=1
    let c_hi = h10 * (1.0 - uv.y) + h11 * (uv.x + uv.y - 1.0)          // par 1, u+v>=1
            + h01 * (1.0 - uv.x);

    let sel0 = mix(b_hi, b_lo, step(uv.y, uv.x));
    let sel1 = mix(c_lo, c_hi, step(0.0, uv.x + uv.y - 1.0));
    return mix(sel0, sel1, par);
}

// Full terrain height in 0..1. The coarse n1 layer (lightly correlated corners)
// carries the bold pyramidal peaks and spiky silhouettes; the fine n2 layer adds
// only gentle relief on top. max() keeps a fat upper tail, pow() deepens the
// valleys, and a frequent cluster-shaped mask raises isolated tall peaks clearly
// above a lower base ridge (ref-5 style dramatic triangles instead of uniform
// rolling hills). The drawn wireframe lives in smooth ray space (see fs_main), so
// these lattices shape silhouette + facet shading only.
fn terrain_height(xz: vec2<f32>) -> f32 {
    let n1 = terrain_layer(xz, 3.60, vec2<f32>(3.17, 7.71), 0.10);   // coarse pyramid peaks (spiky silhouettes)
    let n2 = terrain_layer(xz, 2.40, vec2<f32>(11.30, 5.90), 0.85);  // fine layer: correlated gentle relief
    // The fine layer contributes only gentle relief; strong per-cell bumps would make
    // the silhouette noisy without adding readable structure at these depths. n1 alone
    // shapes the bold pyramidal peaks.
    let mx = max(n1, n2 * 0.55);
    var hn = pow(mx, 1.6);             // stronger sharpening: valleys sink, peaks stand out
    let mraw = vnoise(vec2<f32>(xz.x * 0.22 + 11.7, xz.y * 0.03));
    let cluster = smoothstep(0.40, 0.64, mraw);   // many peak clusters across the view span
    return clamp(hn * mix(0.28, 1.0, cluster) + 0.04, 0.0, 1.0);
}

// March one view ray (vertical slope m for a pixel at q.y - hor, horizontal
// coordinate px) over the floating terrain slab. Returns vec2(depth, coverage):
// depth <= 0 means the ray never meets the surface (pure sky). A hit requires a
// genuine above-to-below crossing AFTER the ray has risen past the base plane —
// rays skimming underneath the range therefore see haze instead of a phantom
// cross-section. Steps grow with z; coverage linearly interpolates the sub-step
// crossing (used only as a softness hint — never as pixel opacity, since it
// measures world graze angle rather than screen-edge distance).
fn trace_terrain(m: f32, px: f32, drift: f32, y_base: f32, amp: f32) -> vec2<f32> {
    var z = T_Z0;
    let y_top = y_base + amp;
    var prev_d = 1.0e4;   // positive sentinel: "still above the surface"
    var entered = false;  // ray has risen past the base plane yet

    for (var i = 0; i < 72; i++) {
        let yw = CAM_H + m * z;
        if (yw > y_top) { break; }                      // climbed over the whole range
        if ((z - T_Z0) * T_FOGK > 3.4) { break; }      // fully hazed out

        let h = y_base + terrain_height(vec2<f32>(px * z + drift, z)) * amp * terrain_taper(z);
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
    // Normalized space: y in [-1,1] (up), x aspect-corrected. Ratio-agnostic.
    let p = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    var q = vec2<f32>(p.x, -p.y);   // +y up for scene math
    let t = u.time;

    // Tunables (seeded with defaults by the engine).
    let dens = max(u.p0.x, 0.25);          // grid density multiplier
    let spd = u.p0.y;                      // grid scroll speed
    let hor = u.p0.z;                      // horizon height in scene units (-1..1)
    let mtn_h = max(u.p0.w, 0.05);         // mountain height scale (slot 3)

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

        // ---- 3D wireframe mountains: one raymarched heightfield in true perspective.
        // The range rides a base plane floating just above the virtual eye, so it fills
        // the sky band down onto the horizon (never touching the grid). Wireframe lines
        // are drawn in smooth RAY space (q.x, log(1/slope)) — same camera and vanishing
        // point as the floor grid — and nearest-hit shading occludes far wireframes
        // behind near dark peaks: no layers, no seams.
        let y_base = CAM_H + T_LIFT;                // terrain base plane height (world)
        let amp = mtn_h * 5.40;                     // peak amplitude (tall ref-style pyramids)
        let cell = 0.16;                            // fine wireframe lattice spacing (ray-space units)
        let drift = t * spd * 0.12;                 // slow lateral scroll of the range
        let px_scene = 2.0 / u.resolution.y;        // one pixel in scene units

        let m_slope = q.y - hor;                    // pixel ray slope (>= 0 above horizon)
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
                let wxr = q.x / cell + drift / cell;        // horizontal ray lattice coord

                // Triangulated-mesh wireframe (ref-5 signature), drawn in smooth ray space:
                // world-space hit coordinates staircase along the march's depth quantization,
                // but (q.x, log(1/slope)) are exact per-pixel functions — fwidth-AA lines on
                // them stay razor continuous and converge exactly like the floor grid.
                // A C2 column-jitter field (hashed per lattice column AND depth row) is masked
                // by an envelope that vanishes at every row boundary, so the per-row hash
                // seeds can never tear a line; it warps ALL families together into organic
                // irregular triangulation instead of a chain-link fence.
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

                // Families B/C: crossing facet diagonals, gently bent by the same warp —
                // asymmetric slopes keep the pattern from reading as a regular diamond net.
                let vB = wxr - (wzr + jy * 0.7) * 1.9;
                let vC = wxr + (wzr - jy * 0.6) * 1.7;
                e += grid_line(vB, 0.85) * 1.15 + grid_line(vC, 0.85) * 0.90;

                // Faint true contours for surface readability.
                e += grid_line(wzr, 0.8) * 0.12;

                // Crest glow: two upward probes (~2px and ~5px). Pixels whose raised
                // rays escape the silhouette sit near a ridgeline; the two-step test
                // gives a soft bloom gradient below each crest. (Hit coverage fractions
                // must NOT modulate this — they measure world graze angle, not edge
                // distance, and would flood interiors.)
                let hit_up1 = trace_terrain(m_slope + px_scene * 2.0, q.x, drift, y_base, amp);
                let hit_up2 = trace_terrain(m_slope + px_scene * 5.0, q.x, drift, y_base, amp);

                // Fog stays off through the whole readable field — ref-style renders keep
                // the mass near-black almost to the horizon — then dissolves the last few
                // ranges into the glow-pink exactly where they meet the haze.
                let fog = 1.0 - exp(-max(z - 13.0, 0.0) * 0.22);
                let nearness = 1.0 - fog;

                // Facet shade id from a coarse world lattice (same palette recipe as before).
                let gm = vec2<f32>(q.x * z + drift, z) / 2.4;
                let iu = floor(gm);
                let par = step(0.5, fract((iu.x + iu.y) * 0.5));
                let shade = hash12(vec2<f32>(iu.x * 2.0 + par + 9.7, iu.y * 2.0 + 4.2));

                // Dark fill: near-black violet facets with aerial lift toward peaks.
                // Distance dissolves them into the same glow-pink the horizon haze uses,
                // so far ranges melt into the light instead of muddying against the sky.
                var mtn = mix(vec3<f32>(0.016, 0.008, 0.045), vec3<f32>(0.055, 0.02, 0.09), shade);
                let hv = clamp((CAM_H + m_slope * z - y_base) / max(amp, 1e-4), 0.0, 1.0);
                mtn += vec3<f32>(0.10, 0.04, 0.16) * hv * hv * 0.75;
                mtn = mix(mtn, vec3<f32>(0.75, 0.25, 0.55) * 0.40, fog);

                // Lines and rim fade with distance so the compressed far mesh melts
                // into haze instead of aliasing at the horizon. The square curve keeps
                // dense mid-field lattices from flooding faces with AA glow while hot
                // diagonal cores still saturate bright.
                let wire_fade = exp(-max(z - T_Z0, 0.0) * 0.10);
                let edge_col = mix(MESH_FAR * 0.75, MESH_NEAR, nearness);
                mtn += edge_col * e * e * 1.30 * wire_fade;

                let rim = (1.0 - step(0.001, hit_up1.x)) * 0.9
                        + (1.0 - step(0.001, hit_up2.x)) * 0.45;
                mtn += edge_col * min(rim, 1.2) * wire_fade * 1.6;

                // Binary composite: the amplitude taper in trace_terrain already grows
                // the range out of nothing at its front edge (no seam needs an alpha
                // ramp), and sub-step crossing fractions measure world graze angle —
                // not screen-edge distance — so using them as opacity would wash every
                // interior pixel. The crest glow keeps silhouette boundaries soft.
                col = mtn;
            }
        }
        // Atmospheric haze hugging the horizon behind everything.
        col += vec3<f32>(0.75, 0.25, 0.55) * exp(-abs(q.y - hor) * 30.0) * 0.28;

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