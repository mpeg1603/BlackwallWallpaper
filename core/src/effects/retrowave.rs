//! RETROWAVE — classic synthwave outrun scene, v5.
//! Horizon sits mid-screen; a dense neon grid runs to the vanishing point while
//! distant mountains render as pure wireframe polygon meshes (edges glowing on
//! near-black facets), sitting right on the grid plane. Banded retro sun,
//! starfield sky and subtle CRT treatment on top. Fully procedural, normalized
//! coordinates only (resolution/ratio agnostic).
//! v5: "Sky darkness" now scales ONLY the gradient backdrop — stars and sun keep
//! full brightness at any sky setting; each has its own on/off toggle param
//! ("Stars"/"Sun", hard threshold 0.5) with the sun's glow scaling along with it.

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

// True distance from point p to segment a-b in scene space: wire edges built
// on this are guaranteed perfectly straight (no band-space warping).
fn sd_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

// Wire edge mask from a pixel-space distance: ~1px crisp AA core + soft fringe.
fn wire_edge(d_px: f32) -> f32 {
    let core = smoothstep(1.4, 0.5, d_px);
    return core + exp(-d_px * 0.55) * 0.22;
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

        // ---- Wireframe mesh mountains: two parallax ridgelines sitting on the grid plane.
        // Each layer is a triangulated strip whose vertices live at integer column
        // boundaries; the silhouette is PURELY piecewise-linear (shared vertex hashes,
        // no smooth noise) and every wire edge is an explicit scene-space segment —
        // straight lines, peaks connect exactly, crisp AA core + soft fringe.
        let px_scene = 2.0 / u.resolution.y;                 // one pixel in scene units
        for (var layer = 0; layer < 2; layer++) {
            let fl = f32(layer);   // 0 = far, 1 = near

            let cols = mix(4.6, 3.1, fl) * max(dens, 0.5);       // columns across the view
            let drift = t * spd * mix(0.10, 0.18, fl) + fl * 61.0;
            let seed_y = fl * 7.31 + 2.0;

            let cx = q.x * cols + drift;
            let ci = floor(cx);
            let cf = fract(cx);

            // Vertex heights (biased: mostly low, occasional tall peaks). Adjacent
            // columns share the same hash at their common boundary -> connected peaks.
            let h0 = pow(hash12(vec2<f32>(ci, seed_y)), 1.7);
            let h1 = pow(hash12(vec2<f32>(ci + 1.0, seed_y)), 1.7);

            // Silhouette: strictly linear between the two vertex heights (no noise).
            let amp = mtn_h * mix(0.62, 0.42, fl) * 0.88;
            let T = hor + mix(h0, h1, cf) * amp;

            if (q.y < T + px_scene * 8.0) {   // small margin so the AA fringe isn't clipped
                // Vertex positions in scene space (shared by both neighboring columns).
                let xa = (ci - drift) / cols;                  // screen x of vertex ci
                let xb = xa + 1.0 / cols;                      // screen x of vertex ci+1
                let Vk = vec2<f32>(xa, hor + h0 * amp);        // left peak/base point
                let Vk1 = vec2<f32>(xb, hor + h1 * amp);       // right point

                // Local band coords for facet shading only (not edge geometry).
                let v = clamp((q.y - hor) / max(T - hor, 1e-4), 0.0, 1.0);

                // Alternating facet diagonal between shared vertices:
                //   alt==0: base(xa) -> Vk1;  alt==1: Vk -> base(xb).
                let alt = step(0.5, fract(ci * 0.5));
                let dA = vec2<f32>(xa, mix(hor, Vk.y, alt));
                let dB = vec2<f32>(xb, mix(Vk1.y, hor, alt));

                // Triangle side bit via cross product (facet tint id).
                let rel = q - dA;
                let dir = dB - dA;
                let side = step(0.0, dir.x * rel.y - dir.y * rel.x);

                let tri = ci * 2.0 + side + fl * 971.0;
                let shade = hash12(vec2<f32>(tri, seed_y));
                var body = mix(vec3<f32>(0.016, 0.008, 0.045), vec3<f32>(0.055, 0.02, 0.09), shade);
                // Aerial-perspective lift toward the ridgeline (stronger for far layer).
                body += mix(vec3<f32>(0.10, 0.04, 0.16), vec3<f32>(0.0, 0.0, 0.0), fl) * v * v;

                // Wire edges: true segment distances in PIXELS -> constant-width + straight.
                let pxs = u.resolution.y * 0.5;    // scene units -> pixels (y spans 2.0)
                let edge_col = mix(MESH_FAR * 0.75, MESH_NEAR, fl);

                let e_ridge = wire_edge(sd_seg(q, Vk, Vk1) * pxs) * 1.3;          // silhouette top
                let e_diag = wire_edge(sd_seg(q, dA, dB) * pxs) * 0.9;            // facet diagonal
                let e_vert = wire_edge(sd_seg(q, vec2<f32>(xa, hor), Vk) * pxs);  // left seam

                let glow = max(max(e_ridge, e_diag), e_vert * 0.85);

                // Anti-aliased fill against the sky: smooth over ~3px at the ridge line.
                let fill_aa = smoothstep(0.0, px_scene * 2.5, T - q.y);
                col = mix(col, body + edge_col * glow * mix(0.7, 1.0, fl), fill_aa);

                // Near layer occludes: painted far-to-near.
                if (layer == 1) { break; }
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