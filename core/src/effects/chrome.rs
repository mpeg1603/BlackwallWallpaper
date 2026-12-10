//! LIQUID CHROME — broad molten chrome sheets: large slow-folding plates and
//! planks of liquid steel. A low-frequency zone mask opens wide mirror-sheet
//! territories that alternate with folded ripple fields; meandering fold trains
//! run on a diagonal axis while big soft specular sweeps glide across the
//! plates and long anamorphic streaks flare along horizon-tilted crests.
//! Neutral silver-on-black studio palette (no beads, no tendril ribbons).

pub const EFFECT: super::Effect = super::Effect {
    id: "chrome",
    name: "Liquid Chrome",
    description:
        "Broad folding liquid-chrome sheets with slow specular sweeps and anamorphic light streaks.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=plate scale y=flow speed z=ridge sharpness w=sweep strength
    p1: vec4<f32>, // x=fold warp y=gutter contrast
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// Integer bit-mix hash (no sin): correlation-free values for any lattice cell,
// with no argument-reduction precision traps at large coordinates.
fn ihash(x: i32, y: i32) -> f32 {
    let q = vec2<u32>(vec2<i32>(x, y));
    var n = q.x * 747796405u + q.y * 2891336453u + 2778022139u;
    n = (n ^ (n >> 15)) * 2246822519u;
    n ^= n >> 13;
    n = (n ^ (n >> 16)) * 3266489917u;
    n ^= n >> 16;
    return f32(n) * (1.0 / 4294967295.0);
}

fn hash12(p: vec2<f32>) -> f32 { return ihash(i32(floor(p.x)), i32(floor(p.y))); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let ii = vec2<i32>(i);
    let a = ihash(ii.x, ii.y);
    let b = ihash(ii.x + 1, ii.y);
    let c = ihash(ii.x, ii.y + 1);
    let d = ihash(ii.x + 1, ii.y + 1);
    return mix(mix(a, b, f2.x), mix(c, d, f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 3; i += 1) {
        sum += amp * vnoise(q);
        q = q * 2.07 + vec2<f32>(19.7, 7.3);
        amp *= 0.5;
    }
    return sum; // ~[0, 0.875], mean ~0.44
}

// Soft rectangular band: 1 on the plateau [c-w, c+w], easing to 0 over s.
fn band(x: f32, c: f32, w: f32, s: f32) -> f32 {
    return smoothstep(c - w - s, c - w + s, x) * (1.0 - smoothstep(c + w - s, c + w + s, x));
}

// Band with an anti-aliasing floor: edges never get sharper than the local
// per-pixel change of x, so grazing-angle filaments stay clean hairlines.
fn bandAA(x: f32, c: f32, w: f32, s: f32, dx: f32) -> f32 {
    let soft = max(s, dx * 1.5);
    return smoothstep(c - w - soft, c - w + soft, x) * (1.0 - smoothstep(c + w - soft, c + w + soft, x));
}

// Height of the folded-sheet field at sheet-space point q (already rotated/
// scaled), with global time t. Deterministic in every parameter.
fn sheet(q: vec2<f32>, t: f32) -> f32 {
    let scale = clamp(u.p0.x, 0.5, 3.0);
    let sharp = clamp(u.p0.z, 0.6, 4.0);
    let warp  = clamp(u.p1.x, 0.0, 2.0);

    // Low-frequency bend: long lines wander like heavy steel cloth without
    // shredding into fine ripple (that lane belongs to Cobalt Steel).
    let bend = fbm(q * 0.5 + vec2<f32>(t * 0.05, -t * 0.03));
    var hq = q + (bend - 0.44) * warp;

    // Zone mask: broad territories alternate between open mirror plates and folded fabric. fbm averages ~0.44; thresholds straddle that for ~50/50 split.
    let zone = smoothstep(0.28, 0.58, fbm(q * 0.38 + vec2<f32>(5.1 - t * 0.015, 8.9)));

    // Meandering fold train along hq.y: pure sines keep it cheap and smooth;
    // the phase bends long-ways so ridges undulate rather than run straight.
    let ph = hq.y * 5.2
           + 1.45 * sin(hq.x * 0.9 - t * 0.10)
           + 0.70 * sin(hq.x * 0.38 + hq.y * 1.6 + t * 0.06);
    let s = sin(ph);
    // Plate shaping: the power flattens everything near the trough into wide
    // flat plates, concentrating relief into thin sharp ridges at |sin| -> 1.
    let ridge = sign(s) * pow(abs(s), sharp);
    // Segment amplitude breaks each train into broken planks instead of one
    // continuous contour band.
    let segAmp = 0.45 + 0.80 * vnoise(hq * 1.3 + vec2<f32>(9.2, t * 0.04));

    // Open sheets keep a broad slow swell everywhere so mirror plates still
    // drag wide specular sweeps across themselves instead of sitting dead flat.
    let swell = sin(q.x * 0.62 + q.y * 0.31 - t * 0.13) * 0.5
              + (vnoise(q * 0.4 + vec2<f32>(t * 0.03, 1.7)) - 0.44);

    return ridge * segAmp * zone * 1.05 + swell * (0.40 + 0.28 * (1.0 - zone));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time * clamp(u.p0.y, 0.0, 2.0);

    let scale = clamp(u.p0.x, 0.5, 3.0);
    let sweep = clamp(u.p0.w, 0.0, 2.5);
    let gutt  = clamp(u.p1.y, 0.0, 1.0);

    // Diagonal sheet axis (~ -32 deg) so the fold trains shear across frame
    // like poured steel rather than lying in horizontal rows.
    let ca = 0.848;
    let sa = 0.530;
    let q = vec2<f32>(p.x * ca - p.y * sa, p.x * sa + p.y * ca) * scale;

    // Normals via finite differences on the sheet field (unit-z up normal).
    let e = 0.02;
    let h  = sheet(q, t);
    let hx = sheet(q + vec2<f32>(e, 0.0), t);
    let hy = sheet(q + vec2<f32>(0.0, e), t);
    var n = normalize(vec3<f32>((h - hx) * 19.0, (h - hy) * 19.0, 1.0));

    // Amplify slopes once so reflections swing through the studio bands:
    // this is what turns gentle plate tilts into big sliding specular sweeps.
    let na = normalize(vec3<f32>(n.x * 2.1, n.y * 2.1, n.z));
    let rd = reflect(vec3<f32>(0.0, 0.0, -1.0), na);
    let el = rd.y;

    // --- studio environment: stacked mirror bands in reflection elevation --
    // Alternate silver plates over deep voids at several elevations, so every
    // fold flank reflects a crisp bright/black pair like the ref reliefs.
    // Gutter contrast tightens all band edges (crisp metal) or relaxes them
    // into a gradual polished gradient.
    let tw = mix(1.0, 0.28, gutt);           // edge softness scale
    let ew = fwidth(el) + 1e-6;              // per-pixel elevation change (AA floor)
    var col = vec3<f32>(0.016, 0.018, 0.028); // deep void with a whisper of mirror life
    col += vec3<f32>(0.78, 0.82, 0.88) * bandAA(el,  0.58, 0.24, tw * 0.32, ew); // broad silver sky sheet overhead
    col += vec3<f32>(0.56, 0.61, 0.71) * bandAA(el,  0.18, 0.08, tw * 0.24, ew); // upper steel shelf
    col += vec3<f32>(1.00, 0.99, 0.97) * bandAA(el,  0.03, 0.025, tw * 0.11, ew); // razor horizon filament
    col += vec3<f32>(0.38, 0.44, 0.55) * bandAA(el, -0.26, 0.11, tw * 0.28, ew); // lower cool shelf

    // --- anamorphic streaks: long horizontal flares hugging the horizon ----
    let sx = pow(max(sin(rd.x * 2.4 + h * 0.9 - t * 0.10), 0.0), 6.0)
           * exp(-abs(el - 0.08) * 2.3);
    col += vec3<f32>(0.93, 0.96, 1.00) * sx * 0.75 * sweep;
    // fainter counter-streak drifting the other way gives the smear depth
    let s2 = pow(max(sin(rd.x * 1.7 - h * 0.5 + t * 0.07), 0.0), 8.0)
           * exp(-abs(el + 0.34) * 3.2);
    col += vec3<f32>(0.60, 0.70, 0.90) * s2 * 0.35 * sweep;

    // --- fold-trough darkening: deepens the black gutters between crests --
    let trough = smoothstep(-1.1, 0.1, h);
    col *= mix(1.0, mix(0.10, 1.0, trough), gutt * 0.55);

    // Neutral grade: whisper-cool shadows, warm silver highs (like ref stock)
    let lum = dot(col, vec3<f32>(0.34));
    col = mix(col * vec3<f32>(0.97, 0.985, 1.03),
              col * vec3<f32>(1.04, 1.00, 0.95),
              smoothstep(0.35, 1.0, lum));

    // gentle vignette keeps corners as deep mirror black
    col *= mix(0.55, 1.0, smoothstep(2.3, 0.85, length(p * vec2<f32>(0.78, 1.0))));

    // linearize: the swapchain target sRGB-encodes on write, so authored
    // display-referred values come back out exactly as written here
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    // static dither against banding in the deep gutters (post-linearize)
    col += vec3<f32>((hash12(frag.xy) - 0.5) * (1.2 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Plate scale", min: 0.5, max: 3.0, def: 1.25 },
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 0.45 },
        super::EffectParam { name: "Ridge sharpness", min: 0.6, max: 4.0, def: 1.8 },
        super::EffectParam { name: "Specular sweeps", min: 0.0, max: 2.5, def: 1.1 },
        super::EffectParam { name: "Fold warp", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Gutter contrast", min: 0.0, max: 1.0, def: 0.7 },
    ],
};
