//! CYBER TEAL — sweeping volumetric light sheets ("aurora meets studio spotlight").
//! Rebuilt from scratch (v0.5+): the old PCB/circuit-trace concept is gone entirely.
//! The frame is crossed by broad diagonal sheets of glow, each a soft gradient field
//! in rotated band-space: the front teal sheet carries a razor-bright white-cyan edge
//! line with a wide luminous body falling off into near-black; behind it an indigo
//! under-sheet peeks out lower-left with a thin lavender seam-light where it vanishes,
//! and a faint navy wash hints at a far plane in the upper right. Motion is calm and
//! continuous: edges undulate on long slow waves scrolling along the band, lines drift
//! on per-layer phases (parallax), luminance fields breathe over tens of seconds.
//! Palette: deep teal/cyan over black with cool blue-violet depth accents only.
//!
//! NOTE — parameter slots were remapped for this new concept (old PCB knobs are gone):
//!   p0.x Drift speed | p0.y Glow | p0.z Edge sharpness | p0.w Grain | p1.x Depth sheets

pub const EFFECT: super::Effect = super::Effect {
    id: "cyber_teal",
    name: "Cyber Teal",
    description: "Sweeping volumetric sheets of teal light with razor-lit edges drifting over near-black depth.",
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

// ---------- hashes / noise (Dave-Hoskins style: stable at large magnitudes) ----------

fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(0.1031, 0.1030));
    q += dot(q, q.yx + 33.33);
    return fract((q.x + q.y) * q.x);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    // quintic interpolation — zero 1st/2nd derivatives at cell borders, so the
    // classic cubic form's faint lattice creases never show in smooth gradients
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// ---------- palette (cool aquatic tones only — no greens/violets beyond depth accents) ----

const TEAL_BRIGHT: vec3<f32> = vec3<f32>(0.34, 0.78, 0.76);  // lit aqua near the edge
const TEAL_DEEP:   vec3<f32> = vec3<f32>(0.055, 0.26, 0.27); // falloff body, green-teal dark
const EDGE_CORE:   vec3<f32> = vec3<f32>(0.88, 0.99, 0.99);  // blown white-cyan edge line
const INDIGO:      vec3<f32> = vec3<f32>(0.075, 0.095, 0.27);// deep blue-violet under-sheet
const INDIGO_RIM:  vec3<f32> = vec3<f32>(0.17, 0.19, 0.46);  // violet ridge on its top edge
const SEAM_LIGHT:  vec3<f32> = vec3<f32>(0.56, 0.61, 0.92);  // lavender leak at the seam
const NAVY_WASH:   vec3<f32> = vec3<f32>(0.12, 0.16, 0.40);  // far-plane haze, upper right

// Gentle large-scale undulation of a sheet's edge line as it runs along the band
// (long wavelength in `sa`, very slow scroll with time — organic, never rigid).
fn edge_warp(sa: f32, t: f32, sd: f32) -> f32 {
    let a = sa * 0.62 + sd;
    return 0.105 * sin(a * 1.7 - t * 0.052 + sd * 3.1)
         + (vnoise(vec2<f32>(a * 1.35 + t * 0.014, sd + 4.7)) - 0.5) * 0.17;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // Normalized space, y in [-1,1] (+y down as in framebuffer), x aspect-scaled.
    let p = (2.0 * frag.xy - res) / res.y;

    let spd   = clamp(u.p0.x, 0.0, 2.0);    // drift speed multiplier
    let glw   = clamp(u.p0.y, 0.2, 2.0);    // overall glow
    let sharp = clamp(u.p0.z, 0.3, 2.5);    // edge-line focus (higher = narrower)
    let grn   = clamp(u.p0.w, 0.0, 2.0);    // film grain amount
    let dep   = clamp(u.p1.x, 0.0, 2.0);    // depth sheets (indigo + navy layers)
    let t     = u.time * spd;               // scene clock (frozen at speed 0)
    let tr    = u.time;                     // raw clock for grain tick

    // ---- background: near-black with a whisper of cool cast, corners sunk further ----
    var col = vec3<f32>(0.006, 0.008, 0.014);
    col *= 1.0 - 0.30 * smoothstep(0.9, 2.6, length(p * vec2<f32>(0.62, 1.0)));

    // ======================================================================
    // FRONT SHEET — the great teal band. Rotated band-space: `sT` measures
    // perpendicular distance below the sheet line (+y down), `saT` runs along
    // it (toward lower right). Light lives just under a razor-bright edge.
    // ======================================================================
    let mT = 0.60;                                  // band slope (left-high → right-low)
    let iT = 1.0 / sqrt(1.0 + mT * mT);
    let sT  = (p.y - mT * p.x) * iT;
    let saT = (p.x + mT * p.y) * iT;

    // Edge line: base offset + slow parallax drift + gentle undulation.
    let eT = -0.62 + 0.055 * sin(t * 0.047 + 0.8) + edge_warp(saT, t, 2.9);
    let x  = sT - eT;                              // <0 above line, >0 into the body
    let xd = max(x, 0.0);

    // Luminance field drifting ALONG the band: bright mid-span, fading toward
    // the right end (which sinks into deep green-black) — plus slow cloud mottle.
    var Lt = 0.26 + 0.90 * vnoise(vec2<f32>(saT * 0.55 - t * 0.012, 7.31));
    Lt *= mix(1.0, 0.14, smoothstep(0.30, 1.60, saT));
    let cm = 0.90 + 0.22 * vnoise(vec2<f32>(saT * 2.2 - t * 0.017, xd * 3.0 - t * 0.014));

    // Far navy plane hint ABOVE the line: a wash that gathers toward the edge
    // from the dark above it, strongest in the upper-right corner region.
    {
        let above = 1.0 - smoothstep(-0.05, 0.30, x);           // kill wash below the line
        let corner = smoothstep(0.30, 2.40, saT);               // upper-right emphasis
        let breathe = 0.80 + 0.20 * sin(t * 0.070 + 1.0);
        col += NAVY_WASH * exp((x - 0.9) * 0.80) * above * corner * 0.26 * breathe * dep;
    }

    // ---- body: bright aqua hugging the edge, wide deep-teal falloff below ----
    // Strongly asymmetric: above the line light collapses within a few hundredths
    // (the razor cut), leaving only a faint teal shoulder-wash toward upper-left.
    let upcut = exp(min(x, 0.0) * 16.0);
    let body = (exp(-xd / 0.17) * 0.58 + exp(-xd / 0.75) * 0.40) * upcut;
    let tint = mix(TEAL_BRIGHT, TEAL_DEEP, clamp(xd * 1.2, 0.0, 1.0));
    col += tint * body * Lt * cm * glw;
    // Faint broad shoulder above the line only (upper-left of frame — the
    // upper-right stays black navy there in the reference).
    let shoulder = exp(min(x, 0.0) * 1.5) * (1.0 - smoothstep(-0.02, 0.25, x))
                 * (1.0 - smoothstep(0.45, 1.60, saT));
    col += TEAL_DEEP * shoulder * 0.38 * cm * glw;

    // ---- razor edge: blown white-cyan core + soft aqua halo straddling the line.
    // Brightness follows its own slow field and dies with the body's right end, so
    // the line sinks into black before the frame edge, like a spotlight sweep. ----
    let we = 0.0075 / sharp;                     // narrow gaussian — catches the light
    let lum_line = (0.30 + 0.85 * vnoise(vec2<f32>(saT * 0.8 - t * 0.020, 4.4)))
                 * mix(1.0, 0.14, smoothstep(0.30, 1.35, saT));
    let ecore = exp(-(x * x) / (we * we));
    col += EDGE_CORE * ecore * lum_line * 1.15 * glw;
    let ehalo = exp(-(x * x) / (0.045 * 0.045));
    col += TEAL_BRIGHT * ehalo * lum_line * 0.32 * glw;

    // ======================================================================
    // UNDER-SHEET — indigo/violet band fanning slightly shallower than the
    // front sheet so their separation breathes along the span. Soft top
    // penumbra (no razor edge), fading into black toward the lower-left,
    // with a thin lavender seam-light where it vanishes past its far border.
    // ======================================================================
    let mI = 0.53;
    let iI = 1.0 / sqrt(1.0 + mI * mI);
    let sI  = (p.y - mI * p.x) * iI;
    let saI = (p.x + mI * p.y) * iI;

    let eI = 0.30 + 0.050 * sin(t * 0.041 + 2.2) + edge_warp(saI, t, 9.7);
    let xI = sI - eI;

    // Soft rise from black into indigo over a wide penumbra, then fade to black.
    let rise = smoothstep(-0.30, -0.02, xI);
    let fade = exp(-max(xI + 0.04, 0.0) / 0.26);
    var Li = 0.24 + 0.95 * vnoise(vec2<f32>(saI * 0.48 - t * 0.015, 11.3));
    Li *= 1.0 - 0.75 * smoothstep(0.70, 2.20, saI);      // dissolves toward the right end
    let prof = rise * fade * max(Li, 0.0);

    col += INDIGO * prof * 0.48 * dep;
    // Violet ridge catching light along its soft top boundary.
    let rd = (xI + 0.04) / 0.10;
    col += INDIGO_RIM * exp(-rd * rd) * 0.26 * max(Li, 0.0) * dep;

    // Seam-light: thin lavender leak where the under-sheet ends into black,
    // strongest mid-span, breathing slowly — light between two panels.
    let xS = xI - 0.38;
    let smask = exp(-((saI + 0.20) * (saI + 0.20)) / 0.72);   // localized lower-left/mid span
    let breath = 0.75 + 0.25 * sin(t * 0.090 + 4.0);
    col += SEAM_LIGHT * (exp(-(xS * xS) / (0.035 * 0.035)) * 0.45
                       + exp(-(xS * xS) / (0.18 * 0.18)) * 0.16)
           * smask * breath * dep;

    // ---- grain: static fine granularity inside lit regions (like the ref's
    // film texture) + a slow ~6 Hz shimmer tick, and dark-region dithering ----
    let lit = clamp(Lt * body, 0.0, 1.5);
    col *= 1.0 + (vnoise(frag.xy * vec2<f32>(0.90)) - 0.5) * 0.16 * min(lit, 1.0) * grn;
    col += vec3<f32>((hash12(frag.xy + vec2<f32>(floor(tr * 6.0) * 37.7)) - 0.5)
                     * (0.030 * lit + 0.004) * grn);
    col += vec3<f32>((hash12(frag.xy + fract(tr) * 7.0) - 0.5)) * (1.0 / 230.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Drift speed",    min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glow",           min: 0.2, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Edge sharpness", min: 0.3, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Grain",          min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Depth sheets",   min: 0.0, max: 2.0, def: 1.0 },
    ],
};