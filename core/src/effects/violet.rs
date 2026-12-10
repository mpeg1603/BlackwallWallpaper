//! VIOLET NEBULA — deep-space dust clouds in near-black violet air: layered fbm
//! filaments lit royal purple and periwinkle, magenta emission cores where density
//! peaks, a bright star-forming core offset up-left, and thousands of twinkling
//! white-lavender stars. The middle-lower frame stays calm for icon readability.
//! Palette: ThemeSwitcher "Violet" (#08050f / #9e6bff / #ee4684 / #c78cff ...).

pub const EFFECT: super::Effect = super::Effect {
    id: "violet",
    name: "Violet Nebula",
    description: "Layered violet nebula clouds with magenta emission cores, an off-center starlit core and a field of twinkling lavender stars.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=cloud detail y=pink emission z=star density w=twinkle speed
    p1: vec4<f32>, // x=core glow y=drift speed
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// Precision-safe integer-style hash (no sin): stable uniform output at any
// coordinate scale — the sin-dot hash bands into visible cell squares on some GPUs.
fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1, 0)), f2.x),
               mix(hash12(i + vec2<f32>(0, 1)), hash12(i + vec2<f32>(1, 1)), f2.x), f2.y);
}

// Unrolled fbm variants (no dynamic loop bounds — cheap for the compiler too).
fn fbm3(p: vec2<f32>) -> f32 {
    return 0.50 * vnoise(p) + 0.25 * vnoise(p * 2.07 + vec2<f32>(13.1, 7.7))
         + 0.125 * vnoise(p * 4.29 + vec2<f32>(26.9, 18.3));
}
fn fbm4(p: vec2<f32>) -> f32 {
    return fbm3(p) + 0.0625 * vnoise(p * 8.58 + vec2<f32>(41.7, -9.2));
}

// One hashed star layer: jittered cell points, gaussian sprites, per-star
// brightness variance and gentle twinkle. Returns additive light in lavender-white.
fn stars(pp: vec2<f32>, g: f32, thr: f32, sizeK: f32, gain: f32, seed: f32, t: f32, twkAmp: f32) -> vec3<f32> {
    let gp = pp * g;
    let id = floor(gp);
    let h1 = hash12(id + seed);
    if (h1 > thr) { return vec3<f32>(0.0); }
    // rare bright cells get extra size; most are tiny dim pinpoints
    let bv = fract(h1 * 97.31);                 // per-star brightness/size variance
    let mag = pow(bv, 6.0);                     // few big, many small
    let jit = 0.2 + 0.6 * vec2<f32>(hash12(id + seed + 3.1), hash12(id + seed + 7.9));
    let d = length(fract(gp) - jit);
    let kk = sizeK / (0.55 + 1.6 * mag);        // bright stars render a touch larger
    var s = exp(-d * d * kk);
    // gentle twinkle: slow per-star phase, never fully dark
    let ph = hash12(id + seed + 13.7) * 43.0;
    let tw = mix(1.0, 0.65 + 0.35 * sin(t * (1.1 + 2.2 * bv) + ph), twkAmp);
    s *= tw;
    // color: mostly starlight white-lavender, a few tinted pale violet / periwinkle
    let ct = fract(h1 * 53.7);
    var c = vec3<f32>(0.980, 0.969, 1.000);                      // #faf7ff
    if (ct > 0.72) { c = mix(c, vec3<f32>(0.831, 0.722, 1.000), 0.55); }   // #d4b8ff tint
    else if (ct < 0.12) { c = mix(c, vec3<f32>(0.510, 0.510, 0.961), 0.45); } // #8282f5 tint
    let bri = (0.25 + 0.75 * mag) * gain;
    return c * s * bri;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up
    let t = u.time;

    let detail  = clamp(u.p0.x, 0.5, 3.0);   // cloud scale/filament density
    let pe      = clamp(u.p0.y, 0.0, 2.0);   // pink emission: magenta ignition point + strength
    let starD   = clamp(u.p0.z, 0.0, 2.0);   // starfield density
    let twSpd   = clamp(u.p0.w, 0.0, 2.0);   // twinkle speed (amount of motion)
    let coreB   = clamp(u.p1.x, 0.0, 2.0);   // galactic core brightness
    let drift   = clamp(u.p1.y, 0.0, 2.0);   // slow cloud evolution

    // ThemeSwitcher "Violet" palette — every color below is one of its entries.
    let INK    = vec3<f32>(0.0314, 0.0196, 0.0588); // #08050f deep space
    let HAZE   = vec3<f32>(0.1098, 0.0863, 0.1686); // #1c162b violet air
    let DEEPV  = vec3<f32>(0.3294, 0.1098, 0.5882); // #541c96 selection deep violet (cloud shadows)
    let ROYALP = vec3<f32>(0.6196, 0.4196, 1.0000); // #9e6bff royal purple (cloud body)
    let PERI   = vec3<f32>(0.5098, 0.5098, 0.9608); // #8282f5 periwinkle (blue scattering)
    let PINKA  = vec3<f32>(0.9333, 0.2745, 0.5176); // #ee4684 hot pink emission
    let PINKB  = vec3<f32>(0.9608, 0.2667, 0.4745); // #f54479 magenta emission
    let MAGP   = vec3<f32>(0.9098, 0.3686, 0.7686); // #e85ec4 mid emission band
    let HROSE  = vec3<f32>(1.0000, 0.4314, 0.7059); // #ff6eb4 hot knot rose
    let PLEAD  = vec3<f32>(1.0000, 0.6196, 0.8078); // #ff9ece pale rose highlight
    let LAVG   = vec3<f32>(0.7804, 0.5490, 1.0000); // #c78cff lavender glow
    let LDRA   = vec3<f32>(0.8314, 0.7216, 1.0000); // #d4b8ff pale lavender

    // ---- background: near-black violet gradient + faint high-air lift ----
    let up = clamp(p.y * 0.5 + 0.5, 0.0, 1.0);
    var col = mix(INK, HAZE, up * up * 0.30);

    // Very slow parallax drift per depth layer (keeps the scene calm).
    let offF = vec2<f32>(t * 0.010, -t * 0.004) * drift;   // far dust
    let offM = vec2<f32>(t * 0.024, -t * 0.011) * drift;   // main body
    let offN = vec2<f32>(-t * 0.036, t * 0.013) * drift;   // near detail

    // ---- large-scale envelope: an inclined dust band sweeping the frame ----
    // Bright core region offset up-left of center; elongation follows aspect so
    // ultrawide frames keep a full-width sweep. Density gradient only — no curve lines.
    let C = vec2<f32>(-0.55, 0.17);
    let q = p - C;
    let stretch = clamp(u.aspect * 0.85 + 0.45, 1.35, 2.6);
    let ang = -0.42; // band tilted ~-24 degrees
    let ca = cos(ang); let sa = sin(ang);
    let qr = vec2<f32>(q.x * ca + q.y * sa, -q.x * sa + q.y * ca);
    let env  = exp(-dot(vec2<f32>(qr.x / stretch, qr.y / 0.60), vec2<f32>(qr.x / stretch, qr.y / 0.60)) * 1.05);
    let halo = exp(-dot(q, q) * 0.42); // wide sparse outskirts

    // ---- dust density: strongly warped fbm sheets eaten by an erosion mask ----
    let fs = detail * 1.35;
    let nw = p * (fs * 0.85);
    let wX = fbm3(nw + offM) - 0.47;
    let wY = fbm3(nw + vec2<f32>(5.2, 1.3) - offF) - 0.47;
    let wv = vec2<f32>(wX, wY);

    // bent dust sheets: the warp curves iso-contours into long flowing filaments
    let dBody = fbm4(p * fs + wv * 3.4 + offN);
    // erosion noise punches ragged holes through the sheets so clouds have defined
    // borders and deep-space voids read between them (no vein/lace patterning)
    let erosion = smoothstep(0.26, 0.66, fbm3(p * (fs * 1.7) - wv * 1.8 + vec2<f32>(7.3, 2.1)));
    var dens = clamp((dBody - 0.44) * 2.9, 0.0, 1.0);
    dens *= mix(0.16, 1.0, erosion);          // hole interiors keep only faint haze
    dens *= clamp(env + halo * 0.38, 0.0, 1.0);
    // fine turbulence: sparse bright filaments inside dense cloud only (light veins)
    let dFine = fbm4(p * (fs * 3.6) - wv * 2.4 + offN * 1.4);
    let vein = pow(clamp(dFine * 1.55 - 0.48, 0.0, 1.0), 2.0);

    // low-frequency zone mask: where the nebula burns pink vs reflects blue
    let zone = fbm3(p * (fs * 0.55) + vec2<f32>(9.1, -3.7) + offF);
    let warmZone = smoothstep(0.42, 0.68, zone + dens * 0.30 - 0.12);

    // ---- distant dust sheet: huge and dim behind everything (depth layering) ----
    let dFar = fbm3(p * (fs * 0.45) + offF * 0.8);
    let densFar = clamp((dFar - 0.40) * 1.9, 0.0, 1.0) * clamp(halo * 0.8 + env * 0.2, 0.0, 1.0);
    col += mix(DEEPV, PERI, smoothstep(0.35, 0.75, dFar)) * densFar * 0.20;

    // ---- cloud color ramp: deep-violet shadows -> royal purple body ----
    var cc = mix(DEEPV, ROYALP, smoothstep(0.08, 0.52, dens));
    // periwinkle reflection nebula in cool pockets on thin-to-mid clouds
    let coolZone = 1.0 - smoothstep(0.38, 0.64, zone);
    cc = mix(cc, PERI, coolZone * (1.0 - smoothstep(0.50, 0.85, dens)) * 0.85);
    // magenta emission rides density peaks caught by fine filaments, gated by knob
    let thP = 0.64 - 0.12 * pe;
    let pkRaw = smoothstep(thP - 0.10, thP + 0.38, dens) * (0.45 + 0.55 * vein);
    let pk = clamp(pkRaw * clamp(0.45 + 0.5 * pe, 0.0, 1.2), 0.0, 1.0);
    cc = mix(cc, PINKA, clamp(pk * mix(0.60, 1.0, warmZone), 0.0, 1.0));
    // fine magenta light-veins catching inside the densest dust
    cc = mix(cc, MAGP, vein * dens * smoothstep(thP - 0.2, thP + 0.3, dens) * clamp(pe * 0.7, 0.0, 0.8) * warmZone);
    // hottest knots: rose highlights where peaks also catch fine filament light
    let knot = pk * smoothstep(0.58, 0.92, dFine);
    cc = mix(cc, HROSE, clamp(knot * (0.35 + 0.4 * pe), 0.0, 1.0));
    cc = mix(cc, PLEAD, smoothstep(0.85, 1.0, knot) * 0.5);
    // pale lavender scattering glow on mid-density cloud edges
    let rim = smoothstep(0.22, 0.45, dens) * (1.0 - smoothstep(0.45, 0.70, dens));
    cc += LAVG * rim * (0.3 + 0.7 * dFine) * 0.40;
    cc *= 1.10; // modest exposure lift so outer wisps stay readable in deep darks

    // composite cloud light over the background with shaped alpha: soft interiors,
    // defined edges, voids left near-black
    let alpha = smoothstep(0.04, 0.52, dens);
    col = mix(col, cc, alpha);
    // faint magenta airglow hugging dense regions (ionized hydrogen feel)
    col += PINKB * pk * halo * 0.09;
    col += PERI * coolZone * env * 0.028;

    // ---- galactic core: tight white-lavender heart + lavender halo + pink mid-glow ----
    let cq = (p - C) * vec2<f32>(1.0, 1.3);
    let rr = length(cq);
    let cHeart = exp(-rr * rr * 70.0);
    let cHalo  = exp(-rr * 4.2);
    col += mix(LAVG, vec3<f32>(0.980, 0.969, 1.000), smoothstep(0.5, 0.0, rr)) * (cHeart * 0.9 + cHalo * 0.26) * coreB;
    col += mix(PINKA, MAGP, 0.4) * exp(-rr * 2.1) * 0.13 * (0.5 + 0.35 * pe);

    // keep the middle-lower frame calm/dim for desktop icons and the taskbar
    let calm = mix(0.34, 1.0, smoothstep(-0.85, 0.5, p.y));
    col = INK + (col - INK) * calm;

    // ---- starfield: three depth layers of crisp hashed pinpoints ----
    let twAmp = clamp(twSpd, 0.0, 1.0);
    var starCol = vec3<f32>(0.0);
    starCol += stars(p, 46.0, 0.20 * starD, 320.0, 0.50, 11.0, t, twAmp);   // far dust of stars
    starCol += stars(p, 27.0, 0.16 * starD, 120.0, 0.85, 57.0, t, twAmp);   // mid field
    starCol += stars(p, 13.0, 0.075 * starD, 55.0, 1.25, 93.0, t, twAmp);   // rare bright anchors
    col += starCol * mix(0.65, 1.0, smoothstep(-0.9, 0.4, p.y));

    // vignette (resolution-independent)
    let n = (2.0 * frag.xy - res) / res;
    col *= clamp(1.0 - 0.36 * dot(n * vec2<f32>(0.5, 0.6), n * vec2<f32>(0.5, 0.6)), 0.0, 1.0);

    // linearize: the swapchain target sRGB-encodes on write, so authored
    // display values come back out exactly as written here (house style)
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));

    // static dither against banding in the deep falloffs (post-linearize)
    col += vec3<f32>((hash12(frag.xy) - 0.5) * (1.4 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Cloud detail", min: 0.5, max: 3.0, def: 1.4 },
        super::EffectParam { name: "Pink emission", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Star density", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Twinkle speed", min: 0.0, max: 2.0, def: 0.6 },
        super::EffectParam { name: "Core glow", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Drift speed", min: 0.0, max: 2.0, def: 0.5 },
    ],
};
