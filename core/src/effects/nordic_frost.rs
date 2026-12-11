//! NORDIC LIGHTS — flat-art winter beacon scene, rebuilt from scratch (2026-12) to match
//! reference artwork BlackwallReferences/17.jpg. The old ice-crystal/facet shader is gone;
//! nothing of it remains. Layered pale-blue ridges recede into valley haze beneath a dark
//! pine forest line while a lone lighthouse on the mid ridge sweeps its beam 360° around
//! the clock and snow settles through it all.
//!
//! Identity note (release-notes migration): effect id stays "nordic_frost" so saved daemon
//! state / configs keep resolving, but the display name is now "Nordic Lights" and every
//! parameter slot was remapped — old nordic_frost param values no longer mean anything.
//!
//! Param slot map (engine packs params[16] into p0..p3 vec4s; z/w of p1 unused):
//!   p0.x sweep period  s/revolution   p0.y beam width    (gaussian half-angle, rad)
//!   p0.z beacon glow                      p0.w snowfall density multiplier
//!   p1.x return-beam strength     p1.y valley haze       p1.z snow drift (-1..1 wind)
//!
//! Colour note: the compositor gamma-encodes shader output (values are treated as linear),
//! so every palette entry is authored as its target *display* sRGB value and pushed through
//! SL() to convert into linear space — the tones below are the exact ref-17.jpg swatches.

pub const EFFECT: super::Effect = super::Effect {
    id: "nordic_frost",
    name: "Nordic Lights",
    description: "Flat-art winter peaks and pine silhouettes while a lighthouse beacon sweeps its light around.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=sweep period(s) y=beam width(rad) z=beacon glow w=snowfall
    p1: vec4<f32>, // x=return beam y=valley haze z=snow drift (w reserved = 0)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// sRGB display value -> linear light (pipeline encodes output back to sRGB).
fn linC(c: f32) -> f32 { return select(pow((c + 0.055) / 1.055, 2.4), c / 12.92, c < 0.04045); }
fn SL(r: f32, g: f32, b: f32) -> vec3<f32> { return vec3<f32>(linC(r), linC(g), linC(b)); }

// Smooth 1D/2D value noise + a three-octave fbm used for ridge profiles and cloud ribbons.
fn vnoise(x: f32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(hash11(i), hash11(i + 1.0), w);
}
fn fbm(x: f32) -> f32 {
    return vnoise(x) * 0.55 + vnoise(x * 2.7 + 13.7) * 0.30 + vnoise(x * 6.1 + 41.3) * 0.15;
}

// Periodic triangle wave (0 at cell edges, 1 mid-cell): the base of every tree-tooth line.
fn tw(x: f32) -> f32 { return abs(fract(x) - 0.5) * 2.0; }

// Gaussian bump h*exp(-((x-cx)/s)^2): places the reference's named peaks deterministically.
fn bump(cx: f32, s: f32, h: f32, x: f32) -> f32 {
    let d = (x - cx) / s;
    return h * exp(-d * d);
}

// Wrap an angle to [-pi, pi).
fn wrapPi(a: f32) -> f32 { return a - 6.2831853 * floor((a + 3.1415927) * 0.1591549); }

// ---- ridge profiles (y-normalised units, x spans +-aspect; phase-warped teeth keep the
// treelines irregular instead of zipper-regular) --------------------------------------------
// Far massif: one big central summit with shoulders. Moderate low-frequency warp gives it
// a few broad alpine facets and a pointed top without shredding the silhouette into spikes.
fn ridge1(x: f32) -> f32 {
    let m = exp(-pow((x + 0.06) / 0.48, 2.0)); // proximity to the main peak
    let warp = x + 0.35 * vnoise(x * 1.7 + 9.4);
    return -0.05 + bump(-0.06, 0.36, 0.45, x) + bump(-0.80, 0.42, 0.15, x)
         + bump(0.55, 0.38, 0.13, x)
         + m * ((vnoise(warp * 4.2 + 2.2) - 0.5) * 0.13 + (vnoise(warp * 9.0 + 6.8) - 0.5) * 0.045)
         + (fbm(x * 1.9 + 3.1) - 0.5) * 0.12;
}
// Second range: pointed peak right of the lighthouse + jagged cluster far left. Nearly the
// same tone as ridge1 in the ref — overlaps read through silhouette alone, plus a hint here.
fn ridge2(x: f32) -> f32 {
    return -0.14 + bump(0.82, 0.30, 0.30, x) + bump(-1.15, 0.40, 0.19, x)
         + (vnoise(x * 5.1 + 7.7) - 0.5) * 0.06
         + (fbm(x * 2.6 + 17.9) - 0.5) * 0.10;
}
// Near hills with a faint sawtooth treeline along the crest.
fn ridge3(x: f32) -> f32 {
    let warp = x + 1.6 * vnoise(x * 0.9 + 5.5);
    return -0.24 + (fbm(x * 3.1 + 29.3) - 0.5) * 0.10
         + tw(warp * 9.0 + 4.0) * 0.016 + tw(warp * 23.0 + 8.0) * 0.009;
}
// Transition forested hills (ref's light #6DC0EC band).
fn ridge4(x: f32) -> f32 {
    let warp = x + 1.8 * vnoise(x * 0.8 + 12.7);
    let clump = 0.55 + 0.9 * vnoise(x * 0.55 + 3.3);
    return -0.34 + (fbm(x * 3.7 + 51.7) - 0.5) * 0.08
         + (tw(warp * 12.0 + 2.0) * 0.034 + tw(warp * 29.0 + 6.0) * 0.015) * clump;
}
// Mid forest band (ref's #2F90C4).
fn ridge5(x: f32) -> f32 {
    let warp = x + 2.0 * vnoise(x * 0.7 + 23.1);
    let clump = 0.5 + 1.0 * vnoise(x * 0.45 + 8.8);
    return -0.48 + (fbm(x * 4.3 + 67.1) - 0.5) * 0.09
         + (tw(warp * 8.0 + 7.0) * 0.050 + tw(warp * 19.0 + 3.0) * 0.022) * clump;
}
// Foreground forest mass (ref's near-uniform #17618A bottom fill).
fn ridge6(x: f32) -> f32 {
    let warp = x + 2.2 * vnoise(x * 0.6 + 37.9);
    let clump = 0.55 + 0.9 * vnoise(x * 0.5 + 15.2);
    return -0.63 + (fbm(x * 5.1 + 83.9) - 0.5) * 0.08
         + (tw(warp * 6.5 + 1.0) * 0.052 + tw(warp * 16.0 + 9.0) * 0.024) * clump;
}

// Flat-shaded coverage of everything below a ridge line (aa = one-ish pixel in p units).
fn fill_below(py: f32, ry: f32, aa: f32) -> f32 { return 1.0 - smoothstep(ry - aa, ry + aa, py); }

// Flat conifer silhouette: base yb, height H, max half-width hwM. Deep sawtooth tiers give
// the layered-branch pine edge that reads as flat-art foliage instead of a smooth spike.
fn pine_cov(px: vec2<f32>, xc: f32, yb: f32, H: f32, hwM: f32, aa: f32) -> f32 {
    let h = (px.y - yb) / H;
    if (h < 0.0 || h > 1.04) { return 0.0; }
    let taper = pow(clamp(1.0 - h, 0.0, 1.0), 0.80);
    let tieru = fract(h * 6.0 + 0.37);
    let jag = 0.52 + 0.48 * (1.0 - abs(tieru * 2.0 - 1.0)); // deep branch notches
    let w = taper * hwM * jag;
    return 1.0 - smoothstep(w - aa, w + aa, abs(px.x - xc));
}

// One snow layer: jittered-lattice round flakes falling down (+y flow => screen-down) with
// a gentle per-flake sway and slow horizontal drift. Single lattice sample is enough —
// flake radii stay far below the cell size so nothing crosses a border.
fn snow_layer(col: vec3<f32>, p: vec2<f32>, t: f32, sc: vec2<f32>, thr: f32, fall: f32,
              rMin: f32, rMax: f32, alpha: f32, drift: f32, seed: f32) -> vec3<f32> {
    var oc = col;
    let flow = vec2<f32>(drift * 0.16 + 0.05 * sin(t * 0.23 + seed), fall * t);
    let g = p * sc + flow;
    let cell = floor(g);
    if (hash12(cell + seed) < thr) {
        var jc = 0.16 + 0.68 * vec2<f32>(hash12(cell + seed + 5.1), hash12(cell - seed + 9.7));
        jc.x += 0.06 * sin(t * (0.5 + hash12(cell + seed + 2.2)) + hash12(cell + seed) * 30.0);
        let d = length(g - cell - jc);
        let R = rMin + (rMax - rMin) * hash12(cell + seed + 17.3);
        let a = (1.0 - smoothstep(R * 0.45, R, d)) * alpha;
        oc = mix(oc, SL(0.965, 0.985, 1.0), clamp(a, 0.0, 1.0));
    }
    return oc;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up: +y is the top of the screen
    let t = u.time;
    let aa = 2.4 / res.y; // ~pixel size in these units, for silhouette edges

    let period = clamp(u.p0.x, 8.0, 160.0);   // seconds per full beacon revolution
    let bwid   = clamp(u.p0.y, 0.03, 0.30);   // beam gaussian half-angle (rad)
    let glow   = clamp(u.p0.z, 0.0, 2.0);     // beacon + lamp halo strength
    let snowA  = clamp(u.p0.w, 0.0, 2.0);     // snowfall density multiplier
    let retB   = clamp(u.p1.x, 0.0, 1.0);     // opposing (return) beam strength
    let haze   = clamp(u.p1.y, 0.0, 2.0);     // valley mist / wisp amount
    let drift  = clamp(u.p1.z, -1.0, 1.0);    // snow wind drift

    // ---- sky: ref's near-flat pale polar cyan #D9F1FD with a whisper of gradient ----------
    var col = mix(SL(0.867, 0.949, 0.992), SL(0.835, 0.929, 0.988),
                  smoothstep(-0.15, 0.85, p.y));

    // Flat cloud ribbons (ref: slightly deeper #C3E8FB streaks hugging the peaks). A ribbon
    // is a thin y-gaussian whose length along x is cut by slow 1D noise into segments.
    let ribA = exp(-pow((p.y - 0.34) / 0.050, 2.0)) * smoothstep(0.38, 0.62, vnoise(p.x * 0.55 + 1.9 - t * 0.006));
    let ribB = exp(-pow((p.y - 0.13) / 0.040, 2.0)) * smoothstep(0.42, 0.68, vnoise(p.x * 0.7 + 8.4 + t * 0.005));
    col = mix(col, SL(0.765, 0.898, 0.973), clamp(ribA + ribB, 0.0, 1.0) * 0.55);

    // ---- mountain layers, far -> near ------------------------------------------------------
    // Ref tones: both far ranges share ~#8DCEEE; forest zone steps #6DC0EC -> #2F90C4 -> #17618A.
    let cL1 = SL(0.565, 0.816, 0.937); // far massif   (#90D0EF)
    let cL2 = SL(0.525, 0.792, 0.925); // second range (#86CAEC), barely deeper for depth cue
    let cL3 = SL(0.475, 0.773, 0.929); // near hills + treeline (#79C5ED)
    let cL4 = SL(0.322, 0.663, 0.867); // forested hills   (#52A9DD)
    let cL5 = SL(0.184, 0.565, 0.769); // mid forest       (#2F90C4)
    let cL6 = SL(0.090, 0.380, 0.541); // foreground mass  (#17618A)

    let e = 0.012;
    let R1 = ridge1(p.x);
    var lcol = cL1;
    if (fill_below(p.y, R1, aa) > 0.5) {
        // Sun from upper-left: faces rising to the right catch light -> ref's lit-face tint.
        let slope = (ridge1(p.x + e) - ridge1(p.x - e)) / (2.0 * e);
        lcol = mix(lcol, SL(0.675, 0.871, 0.961), smoothstep(-0.10, 0.85, slope) * 0.45); // #ACDEF5
    }
    col = mix(col, lcol, fill_below(p.y, R1, aa));

    // Valley mist ribbon tucked behind the second range (kept light: flat shapes stay crisp).
    let ribM = exp(-pow((p.y - (-0.06)) / 0.09, 2.0)) * smoothstep(0.45, 0.72, vnoise(p.x * 0.8 + 5.1 - t * 0.008));
    col = mix(col, SL(0.894, 0.961, 0.992), ribM * 0.38 * haze);

    let R2 = ridge2(p.x);
    var lcol2 = cL2;
    if (fill_below(p.y, R2, aa) > 0.5) {
        let slope2 = (ridge2(p.x + e) - ridge2(p.x - e)) / (2.0 * e);
        lcol2 = mix(lcol2, SL(0.640, 0.855, 0.949), smoothstep(-0.10, 0.85, slope2) * 0.4);
    }
    col = mix(col, lcol2, fill_below(p.y, R2, aa));

    col = mix(col, cL3, fill_below(p.y, ridge3(p.x), aa));

    // Ground fog ribbon hugging the forest crests (subtle).
    let ribF = exp(-pow((p.y - (-0.30)) / 0.075, 2.0)) * smoothstep(0.48, 0.76, vnoise(p.x * 1.0 + 14.2 + t * 0.007));
    col = mix(col, SL(0.867, 0.945, 0.984), ribF * 0.26 * haze);

    col = mix(col, cL4, fill_below(p.y, ridge4(p.x), aa));

    // ---- the beacon -------------------------------------------------------------------------
    let LAMP = vec2<f32>(0.0, -0.068);
    let d = p - LAMP;
    let r = length(d);
    let ang = atan2(d.y, d.x);
    let theta = -0.44 + 6.2831853 * t / period; // phase chosen so t=0 aims down-right like ref

    let dA = wrapPi(ang - theta);
    let dB = wrapPi(ang - theta - 3.1415927);

    // Cone profile: bright gaussian core + slight penumbra — crisp flat wedge, not god-rays.
    // Ref beams lift the mountains only ~+18% toward white, so alphas stay modest here.
    let rad = smoothstep(0.035, 0.16, r) * (1.0 - smoothstep(2.2, 3.6, r));
    let beam = exp(-dA * dA / (bwid * bwid)) + 0.22 * exp(-dA * dA / (bwid * bwid * 2.2))
             + retB * 0.55 * (exp(-dB * dB / (bwid * bwid * 1.4)) + 0.18 * exp(-dB * dB / (bwid * bwid * 3.5)));
    let ba = clamp(beam * rad * glow, 0.0, 0.60);
    // Fog-scatter feel: shafts read stronger over dark silhouettes than over pale sky.
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    col = mix(col, SL(0.94, 0.98, 1.0), ba * mix(0.85, 0.45, clamp(lum, 0.0, 1.0)));

    // Lighthouse silhouette on the mid ridge — ref's structure is a mid slate blue that only
    // sinks into darkness where the foreground trees swallow its base (drawn over beams).
    let cTower = SL(0.208, 0.565, 0.741); // #3590BD body
    let cLight = SL(0.290, 0.627, 0.788); // lit left facet
    let cDark   = SL(0.145, 0.455, 0.635); // deck / lantern / dome
    // Tapered body: -0.62 (buried) up to the deck; lighter left facet face.
    let sB = clamp((p.y + 0.62) / 0.47, 0.0, 1.0);
    let hwBody = mix(0.029, 0.020, sB);
    let bodyCov = (1.0 - smoothstep(hwBody - aa, hwBody + aa, abs(p.x)))
                * smoothstep(-0.64, -0.62 + aa, p.y) * (1.0 - smoothstep(-0.150, -0.144, p.y));
    let bodyCol = mix(cTower, cLight, 1.0 - smoothstep(-0.006, 0.006, p.x));
    col = mix(col, bodyCol, clamp(bodyCov, 0.0, 1.0));
    // Gallery deck slab, solid lantern room, dome cap — stacked so no seams can show.
    let deckCov = (1.0 - smoothstep(0.041 - aa, 0.041 + aa, abs(p.x)))
                * smoothstep(-0.152, -0.146, p.y) * (1.0 - smoothstep(-0.124, -0.118, p.y));
    col = mix(col, cDark, clamp(deckCov, 0.0, 1.0));
    let lanternCov = (1.0 - smoothstep(0.0235 - aa, 0.0235 + aa, abs(p.x)))
                   * smoothstep(-0.126, -0.120, p.y) * (1.0 - smoothstep(-0.030, -0.024, p.y));
    col = mix(col, cDark, clamp(lanternCov, 0.0, 1.0));
    let domeR = length((p - vec2<f32>(0.0, -0.028)) / vec2<f32>(0.030, 0.046));
    col = mix(col, cDark, (1.0 - smoothstep(0.92, 1.06, domeR)) * step(-0.028, p.y) * step(p.y, 0.03));

    // Small pale window slit partway up the tower.
    let winD = length((p - vec2<f32>(0.004, -0.305)) / vec2<f32>(0.006, 0.013));
    col = mix(col, SL(0.749, 0.886, 0.957), (1.0 - smoothstep(0.8, 1.2, winD)) * bodyCov);

    // Lamp: soft pale disc set into the lantern face (ref lamp is a gentle glow, not a flare)
    // plus a tight halo that catches the nearby mist.
    let lampR = length(p - LAMP);
    col += SL(0.92, 0.97, 1.0) * (exp(-lampR * 10.0) * 0.34 + exp(-lampR * 4.0) * 0.08)
         * clamp(glow, 0.0, 2.0);
    col = mix(col, SL(0.965, 0.996, 1.0), (1.0 - smoothstep(0.010, 0.0145, lampR)) * clamp(glow + 0.3, 0.0, 1.0));

    // ---- foreground forest: mid band, two hero-tree rows, bottom mass -------------------------
    col = mix(col, cL5, fill_below(p.y, ridge5(p.x), aa));

    // Smaller background conifers peeking over the mid band (a touch darker than cL5).
    let cs2 = 0.47;
    let nI2 = i32(u.aspect / cs2) + 2;
    let cMid = mix(cL5, cL6, vec3<f32>(0.45, 0.45, 0.45));
    for (var i = -nI2; i <= nI2; i++) {
        let fi = f32(i);
        if (hash11(fi * 5.77 + 11.3) < 0.42) { continue; }
        let xc = (fi + 0.5) * cs2 + (hash11(fi * 2.9 + 6.1) - 0.5) * cs2 * 0.7;
        if (abs(xc) < 0.30) { continue; } // keep the lighthouse clearing open, as in ref
        let H = 0.14 + 0.16 * hash11(fi * 8.31 + 2.7);
        let hwM = H * (0.24 + 0.10 * hash11(fi * 3.9 + 8.8));
        let yb = -0.57;
        if (abs(p.x - xc) < hwM * 1.3 && p.y > yb - aa && p.y < yb + H + aa) {
            col = mix(col, cMid, pine_cov(p, xc, yb, H, hwM, aa));
        }
    }

    // Big foreground conifers breaking the skyline, tallest toward the frame edges like ref.
    let cs = 0.62;
    let nI = i32(u.aspect / cs) + 2;
    for (var i = -nI; i <= nI; i++) {
        let fi = f32(i);
        let h0 = hash11(fi * 7.31 + 2.9);
        if (h0 < 0.28) { continue; } // leave gaps so the line stays organic
        let xc = (fi + 0.5) * cs + (hash11(fi * 3.7) - 0.5) * cs * 0.6;
        if (abs(xc) < 0.34) { continue; } // keep the lighthouse clearing open, as in ref
        let edge = smoothstep(0.4, 1.5, abs(xc)); // favour tall trees toward frame edges
        let H = 0.24 + (0.14 + 0.16 * hash11(fi * 9.13 + 5.5)) * edge;
        let hwM = H * (0.24 + 0.10 * hash11(fi * 4.7 + 1.1));
        let yb = -0.68;
        if (abs(p.x - xc) < hwM * 1.3 && p.y > yb - aa && p.y < yb + H + aa) {
            col = mix(col, cL6, pine_cov(p, xc, yb, H, hwM, aa));
        }
    }
    col = mix(col, cL6, fill_below(p.y, ridge6(p.x), aa));

    // ---- snow: sparse distant dust + a few nearer flakes (ref's subtle white speckle) --------
    if (snowA > 0.01) {
        let thrF = 0.36 * min(snowA, 1.6);
        col = snow_layer(col, p, t, vec2<f32>(5.0, 4.0), thrF, 0.055, 0.006, 0.013, 0.78, drift, 31.7);
        col = snow_layer(col, p, t, vec2<f32>(2.6, 2.1), 0.38 * min(snowA, 1.6), 0.105, 0.012, 0.022, 0.90, drift * 1.3, 71.9);
    }

    // Very bottom settles a touch darker for weight (barely-there, keeps the flat-art look).
    col *= 1.0 - 0.05 * smoothstep(-0.82, -1.0, p.y);
    // Static dither against banding in the big sky gradients.
    col += (hash12(frag.xy) - 0.5) * 0.008;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Sweep period", min: 8.0, max: 160.0, def: 42.0 },
        super::EffectParam { name: "Beam width", min: 0.03, max: 0.30, def: 0.09 },
        super::EffectParam { name: "Beacon glow", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Snowfall", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Return beam", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Valley haze", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Snow drift", min: -1.0, max: 1.0, def: 0.3 },
    ],
};