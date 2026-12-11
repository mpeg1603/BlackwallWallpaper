//! SYNAPSE NETWORK — Y2K quicksilver: melty chrome liquid-metal puddles adrift on
//! pure black (ref 14.jpg). Ten sub-blobs form five choreographed clusters; each
//! pair orbits a shared drifting anchor while their orbit radius breathes between
//! fused and apart, so blobs stretch into peanut/banana shapes, grow thin tendril
//! necks as the metaball fields superpose across gaps, merge outright, then snap
//! elastically back to roundish droplets. Motion periods run ~40-160 s: alive but
//! stately. Surface reads as mirror chrome — finite-difference normals off the
//! metaball dome reflect a banded studio environment (softbox sheets, razor
//! filament, deep voids) in high-contrast monochrome silver; steep silhouette rims
//! catch grazing reflection bands as crisp contour streaks like the ref stock.
//! No neon, no circuits, no glowing nodes — pure liquid mercury aesthetic.
//!
//! Param slots (engine seeds params[] sequentially into p0.x..p3.w):
//!   p0.x Flow speed        — time multiplier for all blob motion
//!   p0.y Puddle size       — scales every blob radius and its orbit
//!   p0.z Tendril reach     — pair orbit swing; low = eternally fused lakes,
//!                            high = wide apart with fast snap-through bridges
//!   p0.w Drift range       — scale of each cluster's slow anchor wander
//!   p1.x Reflection contrast — crushes env midtones toward stark light/dark
//!   p1.y Highlight gain    — brightness of the white studio bands/filament
//!   p1.z Rim light         — extra grazing contour streak on steep rims
//!   p1.w unused (reads as 0)

pub const EFFECT: super::Effect = super::Effect {
    id: "synapse",
    name: "Synapse Network",
    description: "Y2K melty chrome liquid-metal puddles drifting on black, stretching, merging into tendril bridges and snapping back like quicksilver.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=flow speed y=puddle size z=tendril reach w=drift range
    p1: vec4<f32>, // x=reflection contrast y=highlight gain z=rim light w=unused
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const NBLOBS: i32 = 10;   // five clusters of two sub-blobs each

// Integer bit-mix hash (no sin): decorrelated constants for any cell, no
// argument-reduction traps at large coordinates. Proven on this stack.
fn ihash(x: i32, y: i32) -> f32 {
    let q = vec2<u32>(vec2<i32>(x, y));
    var n = q.x * 747796405u + q.y * 2891336453u + 2778022139u;
    n = (n ^ (n >> 15)) * 2246822519u;
    n ^= n >> 13;
    n = (n ^ (n >> 16)) * 3266489917u;
    n ^= n >> 16;
    return f32(n) * (1.0 / 4294967295.0);
}

fn hs(i: i32, s: i32) -> f32 { return ihash(i, s); }

// Band with an anti-aliasing floor: edges never get sharper than the local
// per-pixel change of x, so razor filaments at grazing angles stay clean.
fn bandAA(x: f32, c: f32, w: f32, s: f32, dx: f32) -> f32 {
    let soft = max(s, dx * 1.5);
    return smoothstep(c - w - soft, c - w + soft, x)
         * (1.0 - smoothstep(c + w - soft, c + w + soft, x));
}

// Base radius of blob i (cluster role x per-blob variety x slow breathing),
// scaled by the puddle-size param. Clusters 0-2 are hero puddles, 3 is a mid
// blob, 4 is the tiny satellite bead pair — size variety like the ref stock.
fn blobRadius(i: i32, t: f32) -> f32 {
    let c = i / 2;                          // cluster 0..4
    let cm = f32(c);
    var role = select(0.165, 0.300, cm < 2.5);        // mid vs hero
    role = select(role, 0.080, cm > 3.5);             // satellite beads
    let jit = 0.80 + 0.45 * hs(i, 163);
    let breath = 1.0 + 0.07 * sin(t * 0.21 + f32(i) * 1.7);
    return role * jit * breath * clamp(u.p0.y, 0.5, 2.0);
}

// Position of blob i at time t: drifting cluster anchor + curled counter-orbit.
// Pair members sit on opposite orbit phases of a slowly spinning axis that is
// deliberately curlled off pure opposition (banana/S silhouettes instead of raw
// dumbbells), and the shared orbit radius oscillates between fused and apart —
// the merge/split heartbeat. Every rate lands in the 40-160 s period band.
fn blobCenter(i: i32, t: f32) -> vec2<f32> {
    let c = i / 2;
    let m = f32(i % 2);                     // 0 or 1 within the pair

    // Anchor spread across the frame (tracks ultrawide widths), column-staggered.
    let span = clamp(u.aspect * 0.80, 0.85, 3.00);
    let axk = (f32(c) + 0.5) / 5.0;         // cluster slot across x

    var anc = vec2<f32>((axk * 2.0 - 1.0) * span + (hs(c, 901) - 0.5) * 0.44,
                        (hs(c, 419) * 2.0 - 1.0) * 0.58);

    // Slow anchor drift — quasi-periodic Lissajous wander of the whole cluster.
    let driftAmp = clamp(u.p0.w, 0.0, 2.0);
    anc += driftAmp * vec2<f32>(sin(t * (0.040 + 0.030 * hs(c, 55)) + f32(c) * 1.9),
                                cos(t * (0.033 + 0.027 * hs(c, 87)) + f32(c) * 2.6))
         * vec2<f32>(0.30, 0.24);

    // Pair choreography: shared spin axis with per-member curl offset so the
    // pair leans into teardrops/bananas as it turns.
    let wOrb = 0.055 + 0.045 * hs(c, 713);            // axis spin period ~60-140 s
    let curl = (m - 0.5) * (0.60 + 0.40 * sin(t * (0.05 + 0.03 * hs(c, 37)) + f32(c)));
    let ang = t * wOrb + f32(c) * 2.4 + m * 3.14159 + curl;

    // Orbit-radius heartbeat: both members share the rhythm (small phase skew),
    // sweeping from overlapped to well separated; per-cluster character decides
    // how wide the swing goes and whether pairs ever fully release.
    let wMerge = 0.062 + 0.052 * hs(c, 199);          // merge cycle ~40-100 s
    let osc = 0.5 + 0.5 * sin(t * wMerge + f32(c) * 1.3 + m * 0.25);
    let swing = (0.9 + 2.2 * hs(c, 61)) * clamp(u.p0.z, 0.4, 2.2);
    let orbR = (0.26 + swing * osc) * blobRadius(i, t);

    // Slight ellipse: orbits squash in y so merged shapes lean instead of bloating.
    return anc + vec2<f32>(cos(ang), 0.78 * sin(ang)) * orbR;
}

// Summed metaball potential at p. Per blob g = r^2 / (d^2 + rc^2), summed as
// g^2: bounded at the core (no singularity under finite differences), steep-ish
// falloff keeps distant blobs pure black while neighbours superpose across gaps
// into tendril bridges that pinch and snap — the quicksilver merge behaviour.
fn field(p: vec2<f32>, t: f32) -> f32 {
    var f = 0.0;
    for (var i: i32 = 0; i < NBLOBS; i += 1) {
        let ctr = blobCenter(i, t);
        let r = blobRadius(i, t);
        let rc = r * 0.60;                            // core softening radius
        let q = p - ctr;
        let g = (r * r) / (dot(q, q) + rc * rc);
        f += g * g;
    }
    return f;
}

// Liquid surface height: a near-FLAT mirror plate with two relief sources —
// (1) broad very-low-frequency swell so the mirror drags wide directional
// sweeps of the studio bands across each body (the ref's flowing gradients),
// and (2) a rounded rim wall rising from the f=1 silhouette over a thin field
// window, which flares bright contour highlights like surface tension. The
// swell is masked by the liquid support so black voids stay perfectly flat.
fn pool(q: vec2<f32>, t: f32) -> f32 {
    let f = field(q, t);
    let m = smoothstep(1.0, 1.18, f);          // crisp liquid support mask
    // Swell wavelengths ~1.5-2 world units so a single blob crosses one to two
    // full band cycles — the ref puddles show several reflections per body.
    let sw = sin(q.x * 3.7 + q.y * 1.6 - t * 0.050)
           + 0.8 * sin(-q.x * 2.3 + q.y * 4.2 + t * 0.041 + 1.7)
           + 0.6 * sin((q.x + q.y) * 2.0 - t * 0.033);
    let wall = smoothstep(1.0, 2.4, f);        // thin rounded rim band
    return m * (wall * 0.50 + sw * 0.19);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;   // +y is down

    let t     = u.time * clamp(u.p0.x, 0.0, 2.0);   // flow speed
    let cont  = clamp(u.p1.x, 0.0, 1.0);            // reflection contrast
    let hgain = clamp(u.p1.y, 0.0, 2.5);            // highlight gain
    let rimK  = clamp(u.p1.z, 0.0, 2.0);            // rim light

    // ---- liquid surface: forward-difference normals off the pooled sheet ----
    let e = max(1.6 / res.y, 0.0038);
    let f0 = field(p, t);
    let hz = pool(p, t);
    let hx = pool(p + vec2<f32>(e, 0.0), t);
    let hy = pool(p + vec2<f32>(0.0, e), t);

    // Slope -> normal; the z-scale caps tilt so rims flare but never flip fully
    // sideways. GS calibrates swell to broad sweeps and rim wall to steep flares.
    let GS = 8.0;
    let na = normalize(vec3<f32>((hz - hx) / e * GS, (hz - hy) / e * GS, 9.0));

    // ---- coverage of the liquid over black: fwidth-AA crisp organic silhouette
    let fw = max(fwidth(f0) * 1.6, 0.02);
    let cov = smoothstep(1.0 - fw, 1.0 + fw, f0);

    var col = vec3<f32>(0.0);
    if (cov > 0.001) {
        // Mirror shading: reflect the view ray off the sheet normal into a
        // top-lit studio. Elevation he = -rd.y (screen +y is down, so upward-
        // facing surfaces get positive he): broad silver canopy overhead, razor
        // horizon filament for contour lines, faint cool wash far below — the
        // stark light-top/dark-bottom body shading of the ref puddles. An
        // azimuthal key bias from upper-left breaks ring uniformity so silhouettes
        // flare bright on the key side and sink dark opposite, like real wraps.
        let rd = reflect(vec3<f32>(0.0, 0.0, -1.0), na);
        let he = -rd.y;
        let ew = fwidth(he) + 1e-6;

        let rlen = max(length(rd.xy), 1e-4);
        let azd = dot(rd.xy / rlen, vec2<f32>(-0.55, -0.83)); // key from upper-left
        let azm = 0.62 + 0.55 * smoothstep(-0.9, 0.9, azd);

        let tw = mix(1.0, 0.32, cont);       // contrast tightens every band edge
        col = vec3<f32>(0.016);              // deep studio floor (dark pools)
        col += vec3<f32>(0.58, 0.60, 0.63) * smoothstep(-0.05, 0.55, he) * azm; // overhead soft canopy sweep
        col += vec3<f32>(1.02, 1.01, 1.00) * bandAA(he, 0.03, 0.030, tw * 0.10, ew); // razor horizon filament
        col += vec3<f32>(0.30, 0.34, 0.39) * bandAA(he, -0.55, 0.22, tw * 0.28, ew); // faint cool wall wash below

        // Contrast crush: midtones sink toward the black pools between bright
        // reflections — stark studio separation instead of flat grey concrete.
        col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(mix(1.05, 1.7, cont)));
        col *= hgain;

        // Rim light: small grazing boost on the steepest upper edges only —
        // the canopy does the heavy lifting now.
        let steep = pow(1.0 - na.z, 5.0);
        let dirUp = pow(0.30 + 0.70 * smoothstep(-0.2, 0.9, -na.y), 1.5);
        col += vec3<f32>(0.95, 0.97, 1.0) * steep * dirUp * rimK * 0.40;

        // Gentle grade: whisper-cool shadows, warm silver highs (neutral chrome).
        let lum = dot(col, vec3<f32>(0.34));
        col = mix(col * vec3<f32>(0.97, 0.985, 1.03),
                  col * vec3<f32>(1.04, 1.00, 0.96),
                  smoothstep(0.35, 1.0, lum));

        col *= cov;   // composite over the pure-black void
    } else {
        col = vec3<f32>(0.0);
    }

    // linearize: swapchain sRGB-encodes on write, so authored display-referred
    // values come back out exactly as written here
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    col += vec3<f32>((ihash(i32(frag.x), i32(frag.y)) - 0.5) * (1.2 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Puddle size", min: 0.5, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Tendril reach", min: 0.4, max: 2.2, def: 1.15 },
        super::EffectParam { name: "Drift range", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Reflection contrast", min: 0.0, max: 1.0, def: 0.75 },
        super::EffectParam { name: "Highlight gain", min: 0.0, max: 2.5, def: 1.25 },
        super::EffectParam { name: "Rim light", min: 0.0, max: 2.0, def: 1.0 },
    ],
};