//! Y2K CHROME — molten mirror-metal ribbons flow over a near-black void.
//! A twice domain-warped fbm field is carved by a low-frequency presence mask
//! and ridged into sharp creases, then lit like polished chrome: fake studio
//! strip lights reflect off slope normals as tight white-cyan bands, broad pool
//! regions read as melted mirror blobs, and lit ribbon flanks pick up a faint
//! iridescent fringe (per-channel band offsets). A soft radial mask keeps the
//! screen center calm. Colors are authored display-referred and linearized on
//! write because the swapchain target is sRGB-encoded.

pub const EFFECT: super::Effect = super::Effect {
    id: "tokyo_indigo",
    name: "Y2K Chrome",
    description: "Flowing liquid-chrome ribbons with mirror glints on black.",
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

fn hash12(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// smooth value noise, quintic interpolation
fn vnoise(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// three octaves; rotated between octaves so folds never align to the axes.
// Weights skew toward the base octave: big melty shapes, subtle fine detail.
fn fbm(x0: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    var x = x0;
    var s = 0.74 * vnoise(x);
    x = m * x * 2.03;
    s += 0.20 * vnoise(x + vec2<f32>(31.7, 11.3));
    x = m * x * 2.01;
    s += 0.06 * vnoise(x + vec2<f32>(-7.1, 43.9));
    return s; // ~[0,1]
}

// Low-frequency mask deciding WHERE metal exists at all — its absence is what
// gives the references their big breathing rooms of pure black.
fn presence(x: vec2<f32>, t: f32) -> f32 {
    // rotated input so the value-noise lattice never aligns with screen axes —
    // unrotated low-frequency masks show their cell structure as faint bands
    let m = mat2x2<f32>(0.87, 0.5, -0.5, 0.87);
    // floored so the web never fully vanishes wherever the mask drifts —
    // dim gunmetal tendrils remain in void regions, like ref 03's faint webs
    return 0.12 + 0.88 * smoothstep(0.40, 0.74, fbm(m * x * 0.5 + vec2<f32>(t * 0.10, -t * 0.07)));
}

// Domain warp point: the coordinate is pushed around twice by slowly drifting
// noise so contours fold into melty ribbons instead of plain fbm blobs.
fn warpPoint(x: vec2<f32>, t: f32, melt: f32) -> vec2<f32> {
    let w1 = vec2<f32>(fbm(x + vec2<f32>(0.0, 0.0) + vec2<f32>(t * 0.9, -t * 0.6)),
                       fbm(x + vec2<f32>(5.2, 1.3) + vec2<f32>(-t * 0.7, t * 0.4)));
    var q = x + (w1 - vec2<f32>(0.5)) * (1.4 * melt);
    let w2 = vec2<f32>(fbm(q + vec2<f32>(1.7, 9.2) + vec2<f32>(t * 0.5, t * 0.8)),
                       fbm(q + vec2<f32>(8.3, 2.8) + vec2<f32>(-t * 0.6, -t * 0.9)));
    q += (w2 - vec2<f32>(0.5)) * (0.55 * melt);
    return q;
}

// large-scale brightness sheet: gives the web hierarchy — some regions recede
// into dark gunmetal while others flare, like light raking across real chrome
fn sheet(x: vec2<f32>, t: f32) -> f32 {
    // rotated (and at a different angle than presence's mask) to break lattice
    // alignment with the screen axes
    let m = mat2x2<f32>(0.77, -0.64, 0.64, 0.77);
    return 0.48 + 0.52 * smoothstep(0.25, 0.85, fbm(m * x * 0.33 + vec2<f32>(-t * 0.05, t * 0.06)));
}

// ridged transform: fbm valleys become creases along fold lines
fn ridge(f: f32) -> f32 {
    return 1.0 - abs(f * 2.0 - 1.0);
}

// presence-carved, sharpened ribbon height at one sample point
fn carve(f: f32, pres: f32) -> f32 {
    return pres * pow(ridge(f), 1.5);
}

// Fake studio environment sampled through the reflection vector's vertical
// component: one key softbox strip overhead, a dim cool floor bounce, and a
// faint sky wash. `wide` blurs the strips for big mirror-pool regions.
// Hairline tube light for the crease filaments: only slopes inside a small
// angle window catch it, drawing thin bright threads on black like the refs.
// `w` is widened where folds run steep (screen-space fine detail) — cheap
// anti-shimmer so animation never sparkles.
fn tubeLight(ry: f32, w: f32) -> f32 {
    let b1 = exp(-pow((ry - 0.48) / w, 2.0));              // key strip above
    let b2 = exp(-pow((ry + 0.38) / (w * 1.7), 2.0)) * 0.5; // cool floor bounce
    return b1 + b2 + 0.05 * smoothstep(-1.0, 1.2, ry);     // faint gunmetal fill
}

// Fake studio environment for the broad mirror pools: soft blurred bands.
fn studioEnv(ry: f32) -> f32 {
    let b1 = exp(-pow((ry - 0.48) / 0.38, 2.0));
    let b2 = exp(-pow((ry + 0.38) / 0.62, 2.0)) * 0.40;
    return b1 + b2 + 0.075 * smoothstep(-1.0, 1.2, ry);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y; // aspect-corrected, y up after flip
    p.y = -p.y;

    let scale_ = clamp(u.p0.x, 0.5, 4.0);   // ribbon size
    let speed  = clamp(u.p0.y, 0.0, 2.0);   // flow rate
    let glintA = clamp(u.p0.z, 0.0, 3.0);   // highlight amount
    let iridA  = clamp(u.p0.w, 0.0, 1.0);   // rainbow fringe on edges
    let melt_  = clamp(u.p1.x, 0.2, 2.5);   // molten fold amount

    let t = u.time * speed;
    let x = p * scale_;

    // where does metal exist at all? + large-scale flare hierarchy
    let pres = presence(x, t);
    let shine = sheet(x, t);

    // height samples for forward-difference gradients (shared warp per sample)
    let e = 0.018;
    let f0 = fbm(warpPoint(x,          t, melt_));
    let fx = fbm(warpPoint(x + vec2<f32>(e, 0.0), t, melt_));
    let fy = fbm(warpPoint(x + vec2<f32>(0.0, e), t, melt_));

    // gradients of the carved ribbon field and of the raw fbm (smooth pool
    // bodies) both come free from these three samples
    let c0 = carve(f0, pres);
    let gRaw = vec2<f32>(fx - f0, fy - f0) / e;
    let gRib = vec2<f32>(carve(fx, pres) - c0, carve(fy, pres) - c0) / e;

    // keep the screen center calm for desktop use; ribbons own the edges
    let cDist = length(vec2<f32>(p.x * 0.75, p.y));
    let calm  = mix(0.40, 1.0, smoothstep(0.20, 1.00, cDist));

    // display-referred near-black base with a whisper of cool sky depth
    var col = vec3<f32>(0.004, 0.005, 0.007);

    let ca = iridA * 0.03; // per-channel band offset -> chromatic edge fringe

    // --- melted mirror pools: rare localized chrome bodies ------------------
    // tight windows on both field value and curvature — loose ones select huge
    // plateau territories that smear into flat fog instead of reading as metal
    let poolBody = smoothstep(0.72, 0.92, f0) * pres * calm
                 * smoothstep(0.120, 0.350, length(gRaw));
    if (poolBody > 0.004) {
        let nP = normalize(vec3<f32>(-gRaw.x * 0.95, -gRaw.y * 0.95, 0.9));
        let rY = 2.0 * nP.z * nP.y;
        col += poolBody * vec3<f32>(studioEnv(rY - ca) * 0.88,
                                    studioEnv(rY)      * 0.96,
                                    studioEnv(rY + ca)) * (0.40 + 0.30 * glintA);
    }

    // --- chrome crease filaments: thin bright threads across the whole web -
    // high-contrast hairlines on black; presence/sheet only modulate mildly,
    // never gating geometry off (that caused both foil-density and blackout)
    let presI = 0.75 + 0.35 * pres;
    // threads need real curvature AND fold-crest height: band screen-width
    // scales as 1/|grad rY|, so broad gentle terraces would bloom into fog —
    // carved height peaks at fold crests (threads) and sags on terraces.
    // bandW widens only where folds run genuinely steep (aliasing-prone),
    // keeping fine detail from shimmering between frames
    let creaseA = smoothstep(0.025, 0.120, length(gRib));
    let crest   = mix(0.55, 1.0, smoothstep(0.12, 0.40, c0));
    let bandW = mix(0.075, 0.16, smoothstep(0.15, 0.80, length(gRib)));
    let nR = normalize(vec3<f32>(-gRib.x * 9.0, -gRib.y * 9.0, 1.0));
    let rY = 2.0 * nR.z * nR.y;
    let veinCol = vec3<f32>(tubeLight(rY - ca, bandW), tubeLight(rY, bandW), tubeLight(rY + ca, bandW));
    col += veinCol * creaseA * crest * presI * calm * shine * (1.80 + 0.80 * glintA);

    // tight white-cyan glints where the crease normal bisects light and view;
    // kept moderately soft so animated folds twinkle instead of strobing
    let hv = normalize(vec3<f32>(-0.35, 0.75, 1.5));
    let spec = pow(max(dot(nR, hv), 0.0), 48.0);
    col += vec3<f32>(0.88, 0.97, 1.0) * spec * (0.85 + 0.60 * glintA) * creaseA * crest * presI * calm;

    // iridescent sheen strictly on brightly lit thread cores — hue lives only
    // where light already exists, so the voids stay neutral black
    let veinLum = dot(veinCol, vec3<f32>(0.34)) * creaseA * crest * presI * calm;
    let lit   = smoothstep(0.35, 0.85, veinLum);
    let irid = 0.5 + 0.5 * cos(6.28318 * (f0 * 4.5 + vec3<f32>(0.00, 0.33, 0.67)));
    col += irid * lit * iridA * 0.15 * calm;

    // linearize: the swapchain target sRGB-encodes on write, so authored
    // display values come back out exactly as written here
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));

    // static dither against banding in the deep falloffs (post-linearize)
    col += vec3<f32>((hash12(frag.xy) - 0.5) * (1.2 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ribbon scale", min: 0.5, max: 4.0, def: 0.95 },
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 0.7 },
        super::EffectParam { name: "Glints", min: 0.0, max: 3.0, def: 1.2 },
        super::EffectParam { name: "Iridescence", min: 0.0, max: 1.0, def: 0.5 },
        super::EffectParam { name: "Melt", min: 0.2, max: 2.5, def: 0.85 },
    ],
};