//! RETROWAVE — classic synthwave outrun scene, v7.
//! Horizon sits mid-screen; a dense neon grid runs to the vanishing point beneath
//! LOW-POLY WIREFRAME MOUNTAINS: an explicit screen-space triangulated mesh of
//! jagged triangular peaks (flat near-black faces + crisp neon-blue edges), sitting
//! exactly on the horizon in front of the banded sun — matching retro refs, NOT
//! rolling noise hills. Sky gradient, starfield and subtle CRT treatment on top.
//! Fully procedural, normalized coordinates only (resolution/ratio agnostic).
//! v5: "Sky darkness" scales ONLY the gradient backdrop — stars/sun keep full
//! brightness; each has its own toggle param (hard threshold 0.5).
//! v6: (reverted) raymarched heightfield mountains.
//! v7: mountains rebuilt as an explicit triangle-mesh silhouette: hashed peak
//! apexes form a jagged zigzag ridge; each inter-peak column is triangulated with
//! parity-split diagonals + a mid contour line, edges drawn as analytic segment
//! distances (constant-width AA core + glow) clipped to the silhouette. Static
//! geometry; animation lives in grid scroll / sun bands / star twinkle.
//! v8: density pass against ref 1.jpg — peak cell spacing cut ~2.6x (MTN_CELL
//! 0.31 -> 0.12) so a 16:9 frame carries ~30 apex columns instead of ~11; every
//! column now rides a per-cell FILLER floor (small but distinct triangles, the
//! ridge never flattens into long shallow spans), power-law main peaks gated by
//! cluster + massing envelopes give tall/mid/small variety, and height
//! multipliers rose ~15-20% => one continuous interlocking jagged skyline from
//! edge to edge with no pure-sky gaps above the horizon.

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

// ---------- low-poly wireframe mountains (explicit screen-space triangulation) ----------
// Ref look: distinct jagged TRIANGULAR peaks — straight-edged silhouettes of flat black
// faces outlined in neon blue — sitting exactly on the grid horizon in front of the sun.
// Construction (all in normalized q space, +y up):
//   * Peak apexes A_k live one per column cell (spacing MTN_CELL), x-jittered; each
//     height stacks a per-cell filler floor under a power-law main peak gated by two
//     noise envelopes => dense clusters of small/mid/tall triangular peaks in varied
//     regions, never flat saddles. The ridge polyline through the apexes IS the
//     jagged silhouette (continuous edge-to-edge; every column contributes a triangle).
//   * Each inter-apex column is an explicit quad (A_k, A_k+1 above; base points Cb at
//     the horizon below) split by a parity-chosen diagonal => irregular triangles that
//     share vertices with neighbours (no cracks). A mid-height contour node Q_k per
//     spine adds one crossing line, subdividing the big triangles like the refs.
//   * Every edge is evaluated as an analytic point-to-segment distance; pixels take
//     the min over a local window => constant-width AA wireframe with neon glow,
//     hard-clipped by the silhouette mask (edges terminate exactly on the ridge).
// Faces stay flat near-black; a few columns get the refs' subtle dark-teal facet tint.

const MTN_CELL: f32 = 0.10;   // horizontal spacing between peak apexes (q-x units); v8 density pass (was 0.31)

fn hv(k: f32, salt: f32) -> f32 {
    return hash12(vec2<f32>(k * 1.97 + salt * 19.31, salt * 7.13 - k * 0.61));
}

fn seg_d(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
    return length(p - (a + ab * t));
}

// Peak apex for column k: x jitters within its cell; height stacks a per-cell FILLER
// floor (so every column reads as a small distinct triangle and the skyline never
// flattens) under a power-law main peak gated by two envelopes — `env` clusters tall
// peaks, `env2` masses whole regions small-vs-tall like ref 1.jpg's varying zones.
fn mtn_apex(k: f32, hor: f32, mk: f32) -> vec2<f32> {
    let x = (k + 0.5 + (hv(k, 1.0) - 0.5) * 0.70) * MTN_CELL;
    let env  = vnoise(vec2<f32>(k * 0.55 + 9.2, 4.7));        // main-peak cluster envelope 0..1
    let env2 = vnoise(vec2<f32>(k * 0.13 + 2.8, 6.3));        // slow massing: broad small-vs-tall regions
    let fill = mk * (0.075 + 0.085 * hv(k, 9.0));             // per-cell filler floor => visible small triangles
    let t = pow(hv(k, 2.0), 1.30) * mix(0.42, 1.0, env) * mix(0.60, 1.0, env2);
    return vec2<f32>(x, hor + fill + mk * 0.56 * t);
}

// Base point under column k (rides the horizon; slight x jitter tilts the spines).
fn mtn_base(k: f32) -> vec2<f32> {
    return vec2<f32>((k + 0.5 + (hv(k, 4.0) - 0.5) * 1.10) * MTN_CELL, 0.0); // .y filled by caller
}

// Mid-contour node on spine k at 42-72% of ITS OWN column height with x jitter —
// proportional so it always stays under the ridge, even over short filler peaks.
fn mtn_node(k: f32, hor: f32, mk: f32) -> vec2<f32> {
    let a = mtn_apex(k, hor, mk);
    let c = mtn_base(k);
    return vec2<f32>(mix(a.x, c.x, 0.5 + (hv(k, 6.0) - 0.5) * 0.5),
                     mix(hor, a.y, 0.42 + 0.30 * hv(k, 7.0)));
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

        // ---- Low-poly wireframe mountains (explicit triangulation; see header) ----
        let ic = floor(q.x / MTN_CELL);          // cell column containing this pixel
        let a0 = mtn_apex(ic - 1.0, hor, mk);
        let a1 = mtn_apex(ic,       hor, mk);
        let a2 = mtn_apex(ic + 1.0, hor, mk);

        // Ridge silhouette under this pixel: linear interp along the bracketing apex pair.
        let use_left = step(q.x, a1.x);
        let f01 = (q.x - a0.x) / max(a1.x - a0.x, 1e-4);
        let f12 = (q.x - a1.x) / max(a2.x - a1.x, 1e-4);
        let y_ridge = mix(mix(a1.y, a2.y, clamp(f12, 0.0, 1.0)),
                          mix(a0.y, a1.y, clamp(f01, 0.0, 1.0)), use_left);

        // Base points on the horizon line (y = hor) for spines/diagonals of columns ic-1..ic+1.
        let c_1 = vec2<f32>(mtn_base(ic - 1.0).x, hor);
        let c0 = vec2<f32>(mtn_base(ic).x,       hor);
        let c1 = vec2<f32>(mtn_base(ic + 1.0).x, hor);

        // Mid-contour nodes for the crossing polyline (columns ic-2..ic).
        let q_2 = mtn_node(ic - 2.0, hor, mk);
        let q_1 = mtn_node(ic - 1.0, hor, mk);
        let q0 = mtn_node(ic,       hor, mk);

        // Triangle edges near this pixel: ridge segments, apex spines (A_k -> Cb_k),
        // parity-split diagonals per column, and the mid contour Q_{k-1} -> Q_k.
        var d_min = 1.0e4;
        // Ridge: A_{ic-1}->A_ic , A_ic->A_{ic+1}   (the bracketed one lies on the silhouette)
        d_min = min(d_min, seg_d(q, a0, a1));
        d_min = min(d_min, seg_d(q, a1, a2));
        // Spines: straight-ish drops from each apex to its base point.
        d_min = min(d_min, seg_d(q, a0, c_1));
        d_min = min(d_min, seg_d(q, a1, c0));
        d_min = min(d_min, seg_d(q, a2, c1));
        // Parity diagonals: even columns split A_k -> Cb_{k+1}, odd columns A_{k+1} -> Cb_k.
        let par_1 = step(0.5, fract((ic - 1.0) * 0.5));
        let par0 = step(0.5, fract(ic * 0.5));
        d_min = min(d_min, seg_d(q, mix(a2, a0, par_1), mix(c0, c_1, par_1))); // column ic-1
        d_min = min(d_min, seg_d(q, mix(a0, a2, par0),  mix(c1, c0, par0)));   // column ic
        // Mid contour polyline through the nodes.
        d_min = min(d_min, seg_d(q, q_2, q_1));
        d_min = min(d_min, seg_d(q, q_1, q0));

        // Silhouette mask: opaque inside (q.y <= ridge), AA at the ridge edge only;
        // below the horizon we're in the ground branch anyway, so the base is hard.
        let raa = max(fwidth(y_ridge) * 1.25, 1e-4);
        let mtn_alpha = 1.0 - smoothstep(y_ridge - raa, y_ridge + raa, q.y);

        // Flat face fill: near-black; occasional dark-teal facet tint like the refs.
        var fill = vec3<f32>(0.006, 0.007, 0.016);
        let layer_bit = step(mtn_node(ic, hor, mk).y * 0.5 + hor * 0.5, q.y); // crude upper/lower split
        let face_h = hv(ic * 2.0 + layer_bit + use_left, 12.0);
        if (face_h > 0.74) { fill += vec3<f32>(0.010, 0.085, 0.095); }

        // Wireframe: constant-screen-width AA core + neon glow falloff.
        let ppu = u.resolution.y * 0.5;               // pixels per normalized unit
        let d_px = d_min * ppu;
        let r_px = max(1.25, u.resolution.y * 0.0016); // core half-width in px (scales with res)
        let aa = max(fwidth(d_px), 0.35);
        let core = 1.0 - smoothstep(r_px - aa, r_px + aa, d_px);
        let glow = exp(-d_px * d_px / (r_px * r_px * 10.0)) * 0.42;

        var mtn_col = fill;
        mtn_col += WIRE_BLUE * (core * 1.35 + glow * 0.55);

        // Composite over sky/sun: hard silhouette, wires clipped by the mask…
        col = mix(col, mtn_col, mtn_alpha);
        // …plus a soft outer halo just above the ridge (glow bleeding into sky like refs).
        let above_ridge = max(q.y - y_ridge, 0.0);
        col += WIRE_BLUE * exp(-above_ridge * ppu / 5.0) * 0.20 * (1.0 - mtn_alpha)
             * step(hor, q.y);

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