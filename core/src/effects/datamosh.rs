//! DATA MOSH — retro synthwave "wireframe data landscape": a glowing magenta
//! perspective floor grid recedes to the horizon while slow brightness pulses
//! ("data flow") ripple down its rows; a wire-mesh mountain ridge with neon
//! contours stands on the horizon under an OutRun-style banded sunset disc
//! (violet crown, hot magenta middle, icy pale floor) with cutout slits.
//! Near-black starry sky with film grain carries the "corrupted source tape"
//! mood. Fully procedural, aspect-safe.

pub const EFFECT: super::Effect = super::Effect {
    id: "datamosh",
    name: "Data Mosh",
    description: "Wireframe data landscape: neon floor grid with traveling data pulses, mesh mountains under a banded violet-magenta retro sun.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=grid density y=data flow speed z=sun radius w=sun x offset
    p1: vec4<f32>, // x=ridge height y=glow/bloom z=grain accent w=stars toggle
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

// ---------- palette / helpers ----------

const GRID_PINK: vec3<f32> = vec3<f32>(1.00, 0.24, 0.58);   // floor grid neon
const WIRE_PINK: vec3<f32> = vec3<f32>(0.96, 0.30, 0.74);   // ridge mesh edges

// Constant-screen-width AA line at integer cell boundaries of v (width in px).
fn grid_line(v: f32, w_px: f32) -> f32 {
    let dd = abs(fract(v - 0.5) - 0.5);
    return clamp(1.0 - dd / (fwidth(v) * w_px + 1e-4), 0.0, 1.0);
}

// True scene-space distance from p to segment a-b: wire edges stay perfectly straight.
fn sd_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h);
}

// Pixel-space wire mask: crisp AA core + tight glow fringe.
fn wire_edge(d_px: f32) -> f32 {
    let core = smoothstep(1.5, 0.45, d_px);
    return core + exp(-d_px * 0.7) * 0.26;
}

// Ridge weight over world x: layered value noise -> chunky clustered massifs with
// smaller jaggedness, continuous so neighbouring columns share exact vertex values.
fn ridge_w(qx: f32, cols: f32, drift: f32) -> f32 {
    let a = vnoise(vec2<f32>(qx * cols * 0.50 + drift * 0.5 + 7.9, 6.2));   // massif envelope
    let b = vnoise(vec2<f32>(qx * cols * 1.25 - drift * 0.2, 2.9));         // ridgeline shape
    let c = vnoise(vec2<f32>(qx * cols * 2.80 + drift, 9.4));               // small jags
    // Shape the envelope so massifs rise only where noise is high; valleys stay low.
    let m = smoothstep(0.30, 0.92, a);
    return m * 0.74 + b * 0.30 + c * 0.10;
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
    let ridge_h = max(u.p1.x, 0.02);           // mountain height scale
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

        // ---- Sun: crimson upper-left -> hot-pink lower-right disc, faint cuts ----
        let sc = vec2<f32>(sun_x, hy + sun_r * 1.18);
        let d = length(q - sc);

        // Outer bloom (drawn before the ridge so mountains occlude it).
        col += vec3<f32>(1.0, 0.14, 0.40) * exp(-max(d - sun_r, 0.0) * 7.5) * (0.13 + 0.15 * glow);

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

        // ---- Wire-mesh mountain ridge on the horizon.
        // Silhouette is strictly piecewise-linear from shared per-vertex hashes
        // (a low-frequency swell clusters peaks like the ref); every facet edge is
        // a true scene-space segment rasterized at constant pixel width.
        let cols = 9.0 * dens;                 // columns across the visible span
        let drift = t * flow * 0.025;          // imperceptibly slow terrain creep

        let cx = q.x * cols + drift;
        let ci = floor(cx);
        let cf = fract(cx);

        let xa = (ci - drift) / cols;          // world x of the shared left vertex
        let xb = xa + 1.0 / cols;              // world x of the shared right vertex

        let amp = ridge_h * 0.58;
        let ha = ridge_w(xa, cols, drift);     // continuous: seam-free between columns
        let hb = ridge_w(xb, cols, drift);

        let T = hy + mix(ha, hb, cf) * amp + px * 3.0;           // silhouette height

        if (q.y < T) {
            // Dark faceted fill with a violet aerial lift toward the ridge line.
            let v = clamp((q.y - hy) / max(T - hy, 1e-4), 0.0, 1.0);
            var body = mix(vec3<f32>(0.028, 0.009, 0.050), vec3<f32>(0.105, 0.032, 0.130), v * v);

            // Wire edges: ridge silhouette + alternating facet diagonal + column seam.
            let Vk = vec2<f32>(xa, hy + ha * amp);
            let Vk1 = vec2<f32>(xb, hy + hb * amp);
            let alt = step(0.5, fract(ci * 0.5));
            let dA = vec2<f32>(xa, mix(hy, Vk.y, alt));
            let dB = vec2<f32>(xb, mix(Vk1.y, hy, alt));

            let pxs = u.resolution.y * 0.5;    // scene units -> pixels
            var wire = max(
                wire_edge(sd_seg(q, Vk, Vk1) * pxs),
                max(wire_edge(sd_seg(q, dA, dB) * pxs) * 0.60,
                    wire_edge(sd_seg(q, vec2<f32>(xa, hy), Vk) * pxs) * 0.42));

            // Draped contour rows: horizontal wires at even heights within the band,
            // so the front face reads as a mesh draped over the slope (ref look).
            let row_n = 5.0;
            let row_d = abs(fract(v * row_n) - 0.5);
            wire += smoothstep(0.12, 0.03, row_d) * 0.36 * smoothstep(hy + px * 8.0, hy + 0.10, q.y);

            // Occasional "data peak": a few columns carry an extra-hot slow pulse.
            let hot = step(0.93, hash12(vec2<f32>(ci * 1.7 + drift * cols, 11.3)));
            wire *= 1.0 + hot * (0.5 + 0.3 * sin(t * 0.6 + ci)) * glow;

            // Faint vertical data-streak shimmer inside the mesh body.
            let streak = pow(vnoise(vec2<f32>(cx * 5.0, q.y * 1.2 - t * flow * 0.12)), 5.0);
            wire += streak * (1.0 - v) * 0.4;

            col = mix(col, body + WIRE_PINK * min(wire, 1.8) * 0.9, smoothstep(0.0, px * 2.0, T - q.y));
        }

        // Thin horizon haze the ridge stands on.
        col += vec3<f32>(0.85, 0.20, 0.48) * exp(-abs(q.y - hy) * 170.0) * (0.09 + 0.09 * glow);

    } else {
        // ================= FLOOR: receding grid with traveling data pulses ==========
        let cam_h = 0.34;
        let z = cam_h / max(hy - q.y, 1e-3);   // depth toward the vanishing point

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
}
"#,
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