//! PINE FOREST — layered spruce ridges receding into drifting fog. Five depth
//! bands of jagged conifer silhouettes dissolve from dark blue-green in front to
//! pale haze at the horizon (aerial perspective); fbm mist banks crawl between
//! them under soft overcast light, with near trunks and a foreground fringe for
//! the "standing among the spruces" note.

pub const EFFECT: super::Effect = super::Effect {
    id: "emerald_pine",
    name: "Pine Forest",
    description: "Misty conifer forest — layered spruce ridges fading into drifting fog.",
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
// Precision-safe fract hashes (the usual sin-based ones band into hard blocks on
// GPU-trig range reduction once coordinates grow — visible as rectangular glitches).
fn hash11(p: f32) -> f32 {
    var q = fract(vec3<f32>(p) * 0.1031);
    q += dot(q, q.yzx + 19.19);
    return fract((q.x + q.y) * q.z);
}
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 19.19);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(q: vec2<f32>) -> f32 {
    let i = floor(q);
    let f = fract(q);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1.0, 0.0)), w.x),
               mix(hash12(i + vec2<f32>(0.0, 1.0)), hash12(i + vec2<f32>(1.0, 1.0)), w.x), w.y);
}
fn fbm(q: vec2<f32>) -> f32 {
    return 0.55 * vnoise(q) + 0.27 * vnoise(q * 2.13 + 7.31) + 0.14 * vnoise(q * 4.71 + 13.7);
}

// Conifer silhouette height (fraction of layer height) at cell coordinate u.
// Each cell grows one fir: a slim smooth leader (spire top) rising out of a
// tiered crown whose flanks step down in whorls of boughs — shallow sawtooth
// treads with notches between them, biting deeper toward the base than near
// the tip — instead of one straight triangular side. Per-cell hashes vary
// crown fullness (bushy vs sparse-spire), flank taper (plump vs slender),
// whorl count and phase, notch depth and a slight lean, so neighbours read as
// different trees without any new parameters. jf carries the fine needle-fuzz
// frequency in cell units, clipped per layer so it never aliases; det scales
// that fuzz only, keeping the tier structure at det = 0. hb raises the minimum
// body height; uc is the understorey floor keeping rows continuous like a real
// tree wall — high for far rows (solid pincushion band), low for near ones; hf
// is the even-aged-stand cluster frequency (tracks cell size).
fn spruce(u: f32, wx: f32, seedv: f32, det: f32, jf: f32,
          hb: f32, uc: f32, hf: f32) -> f32 {
    let c = floor(u);
    let hm = 0.64 + 0.36 * vnoise(vec2<f32>(wx * hf, seedv * 0.7)); // stands share heights
    var h = 0.0;
    for (var k = -1; k <= 1; k++) {
        let cc = c + f32(k);
        let r1 = hash11(cc * 12.9898 + seedv);
        let r2 = hash11(cc * 39.346 + seedv + 11.17);
        let ht = (hb + (1.0 - hb) * r2) * hm;                 // height variety, clumped
        let cx = cc + 0.18 + 0.64 * r1;                       // trunk offset in cell
        let full = hash11(cc * 7.713 + seedv + 3.3);          // crown fullness: slim..bushy
        let hw = mix(0.62, 1.00, full);                       // max half-width of the crown
        let skw = hash11(cc * 5.317 + seedv + 8.9) - 0.5;     // lean: flanks slope unevenly
        let hwd = hw * (1.0 + select(0.20 * skw, -0.20 * skw, u >= cx));
        let d = abs(u - cx) / hwd;                            // 0 on trunk, 1 at crown edge
        // Smooth conifer envelope; taper runs from straight-sided to slender spire.
        let tap = mix(1.28, 0.85, hash11(cc * 2.629 + seedv + 17.3));
        var s = pow(clamp(1.0 - d, 0.0, 1.0), tap);
        // Whorl tiers: bough layers stack down the trunk, so the notches ride the
        // height coordinate (s), stepping the flank edge like overlapping branches
        // — slower drop along a bough, sharper rise at the notch. A noise wobble
        // bends each tread and per-whorl depth varies, so tiers never read as
        // regular plates; the fade near the tip keeps the smooth leader.
        let nT = floor(5.0 + 7.0 * hash11(cc * 9.97 + seedv + 21.7) + 0.5);
        let wob = 0.38 * vnoise(vec2<f32>(s * 4.0 + r1 * 13.0, d * 2.0 + cc));
        let f = fract(s * nT + r1 * 7.31 + wob);              // per-tree phase, bent treads
        let k0 = floor(s * nT + r1 * 7.31 + wob);             // whorl index for depth jitter
        let drop = smoothstep(0.0, 0.62, f) - 0.42 * smoothstep(0.62, 1.0, f);
        let amp = mix(0.16, 0.32, hash11(cc * 4.19 + seedv + 33.1))
                * (0.55 + 0.45 * hash11(k0 * 6.53 + cc * 1.71 + seedv))
                * (1.0 - smoothstep(0.70, 0.95, s));          // calm leader on top
        s *= 1.0 - amp * drop;
        // Fine needle fuzz on the silhouette (the only det-scaled part).
        let jag = 0.9 * sin(u * (jf * 0.53) + r1 * 61.0)
                + 0.55 * sin(u * jf - r1 * 23.0);
        s *= 1.0 + jag * 0.16 * det * (0.3 + 0.7 * clamp(s, 0.0, 1.0));
        var th = ht * clamp(s, 0.0, 1.4);
        let re = hash11(cc * 3.71 + seedv + 29.5);           // occasional emergent spire
        if (re > 0.86) {
            let he = hm * (0.98 + 0.30 * hash11(cc * 9.13 + seedv));
            th = max(th, he * pow(clamp(1.0 - d / (0.42 + 0.16 * r1), 0.0, 1.0), 0.72));
        }
        h = max(h, th);
    }
    let g = uc * (0.55 + 0.90 * vnoise(vec2<f32>(wx * 1.3 + seedv * 0.37, seedv)));
    return max(h, g);                                        // understorey wall
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up

    let t     = u.time;
    let dens  = clamp(u.p0.x, 2.0, 14.0);
    let fogA  = clamp(u.p0.y, 0.0, 1.5);
    let drift = clamp(u.p0.z, 0.0, 2.0);
    let det   = clamp(u.p0.w, 0.0, 1.5);
    let tone  = clamp(u.p1.x, 0.0, 1.0);   // 0 cool blue-spruce -> 1 mossy green
    let lum   = clamp(u.p1.y, 0.4, 1.8);

    // Muted overcast palette: grey-white fog above, desaturated blue-green forest below.
    let breathe = 1.0 + 0.02 * sin(t * 0.11) + 0.012 * sin(t * 0.043 + 1.7); // slow light shift
    let fogHi = mix(vec3<f32>(0.850, 0.882, 0.896), vec3<f32>(0.862, 0.890, 0.866), tone) * lum * breathe;
    let fogMid = mix(vec3<f32>(0.615, 0.690, 0.700), vec3<f32>(0.640, 0.700, 0.665), tone) * (0.55 + 0.45 * lum);
    let nearTree = mix(vec3<f32>(0.034, 0.075, 0.086), vec3<f32>(0.042, 0.090, 0.062), tone);

    // Sky: soft fog glow that brightens upward, brightest at the ridge horizon.
    var col = mix(fogMid * breathe, fogHi, smoothstep(-0.55, 1.05, p.y));
    col += vec3<f32>(0.045, 0.052, 0.050) * lum
         * exp(-pow((p.y - 0.48) * 2.4, 2.0)) * (1.0 + 0.3 * sin(t * 0.07));

    let aa = max(2.6 / res.y, 0.002); // ~3px silhouette soften

    // Five conifer ridges, far -> near; each layer's fill is washed toward the
    // fog by depth plus a drifting wisp field, so mist visibly sits between trees.
    for (var i = 0; i < 5; i++) {
        let df = f32(i) / 4.0;                              // 0 far ... 1 near
        let seedv = 13.0 + f32(i) * 47.0;
        let baseYc = mix(0.38, -1.15, pow(df, 1.12));      // nearer rows sit lower (terrain-center baseline)
        let hgt   = mix(0.20, 1.35, pow(df, 1.70));        // and rise taller
        let cpp   = dens * mix(2.8, 1.05, df);             // cells per x unit: far = fine spikes
        let jf = clamp(res.x / (1.2 * u.aspect * cpp), 6.0, 64.0); // ~4px branch notches

        // Sky-skip guard (bit-identical): a strict upper bound on this layer's edge
        // over ALL screen x. spruce() < 1.4 always (ht = (hb+(1-hb)*r2)*hm < 1 with
        // clamp(s,0,1.4); emergent spires < 1.28; understorey g <= uc*1.45 <= 0.435)
        // and the rolling-terrain vnoise stays within +-half its amplitude, so
        // edge < baseYc + (0.08+0.14df)/2 + hgt*1.4. Pixels at least 2aa above that
        // bound get inside == exactly 0 from smoothstep saturation, leaving col
        // bit-unchanged — the whole layer body (terrain vnoise, spruce k-loop, both
        // fbm fields) is skipped for them instead.
        let edgeUB = baseYc + (0.08 + 0.14 * df) * 0.5 + hgt * 1.4;
        if (p.y < edgeUB + 2.0 * aa) {
            let baseY = baseYc
                      + (vnoise(vec2<f32>(p.x * (0.9 + 0.6 * df) + f32(i) * 3.1, seedv * 0.61)) - 0.5)
                        * (0.08 + 0.14 * df);              // rolling terrain per row

            let edge = baseY + hgt * spruce(p.x * cpp + seedv * 0.37, p.x, seedv, det, jf,
                                            mix(0.30, 0.58, df),   // min body height
                                            mix(0.30, 0.12, df),   // understorey floor
                                            cpp / 4.5);            // stand-cluster scale
            let inside = 1.0 - smoothstep(-aa, aa, p.y - edge);

            // Aerial perspective: far ridges are mostly fog; only wisps touch the near ones.
            let aer = pow(1.0 - df, 1.35);
            let mottle = fbm(vec2<f32>(p.x * 3.1 + seedv, p.y * 2.2));           // interior texture
            var fill = nearTree * (mix(0.78, 0.60, df) + 0.42 * mottle);         // solid tree colour
            fill *= 1.0 - 0.38 * df * smoothstep(0.15, -1.0, p.y);               // shade toward floor

            let wp = vec2<f32>(p.x * (1.9 - 0.7 * df) - t * drift * (0.05 + 0.10 * df),
                               p.y * (3.0 + 1.0 * df) + seedv);                  // elongated banks
            let wn = fbm(wp) * 0.78 + 0.22 * fbm(wp * vec2<f32>(2.3, 1.4) + 9.1);
            let wisp = smoothstep(0.52, 0.88, wn);                               // distinct drifting banks
            let band = exp(-abs(p.y - edge) * 3.2);                              // mist hugs the canopy line
            var wash = clamp(aer * (0.30 + 0.40 * fogA)
                           + wisp * fogA * (0.10 + 0.85 * band) * mix(0.75, 0.45, df), 0.0, 1.0);
            let hazeC = mix(fogMid, fogHi, smoothstep(-0.35, 0.95, p.y)) * breathe;
            col = mix(col, mix(fill, hazeC, wash), inside);
        }
    }

    // A whisper of drifting mist across the upper scene (fog sheets in front of ridges).
    let gq = vec2<f32>(p.x * 0.95 + p.y * 0.3, p.y * 2.1 - p.x * 0.18);
    let gw = fbm(gq - vec2<f32>(t * drift * 0.045, 0.0) + 4.7);
    col = mix(col, fogHi, smoothstep(0.60, 0.96, gw) * 0.10 * smoothstep(-0.9, 0.35, p.y));

    // Nearest fringe: fine conifer texture crossing the forest floor so the dark
    // foreground mass reads as treetops rather than a flat gradient.
    let fc = dens * 2.6;
    let fjf = clamp(res.x / (1.5 * u.aspect * fc), 8.0, 80.0);
    let fedge = -1.02 + 0.42 * spruce(p.x * fc + 3.7, p.x, 317.0, det, fjf, 0.60, 0.13, fc / 3.5);
    let fringe = 1.0 - smoothstep(-aa, aa, p.y - fedge);
    col = mix(col, nearTree * (0.60 + 0.34 * vnoise(p * vec2<f32>(5.5, 4.0))) * breathe, fringe * 0.85);

    // A few near trunks rising out of the canopy — quiet vertical rhythm, fading
    // into fog rather than cutting the bright sky.
    let tc = p.x * 0.62;
    var trunkA = 0.0;
    for (var k = -1; k <= 1; k++) {
        let cc = floor(tc) + f32(k);
        let rj = hash11(cc * 5.7 + 2.9);
        if (rj > 0.42) {
            let tx = (cc + 0.25 + 0.5 * hash11(cc * 8.3 + 1.1)) / 0.62;
            let wx = 0.016 + 0.024 * rj;
            let m = clamp(1.0 - abs(p.x - tx) / wx, 0.0, 1.0);
            trunkA = max(trunkA, m * (0.45 + 0.30 * hash11(cc * 3.1)));
        }
    }
    col = mix(col, vec3<f32>(0.026, 0.046, 0.047) * breathe,
              trunkA * (1.0 - smoothstep(-0.35, 0.90, p.y)));

    // Forest floor: quiet darkening with a faint cold mist pool at the very bottom.
    col *= 1.0 - 0.28 * smoothstep(-0.45, -1.05, p.y);
    let pool = fbm(vec2<f32>(p.x * 1.8 + t * drift * 0.03, 7.7));
    col += mix(fogMid, vec3<f32>(0.16, 0.24, 0.19), 0.5)
         * smoothstep(-0.76, -1.04, p.y) * (0.10 + 0.5 * pool) * 0.18;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Tree density", min: 2.0, max: 14.0, def: 7.0 },
        super::EffectParam { name: "Fog amount", min: 0.0, max: 1.5, def: 0.85 },
        super::EffectParam { name: "Fog drift", min: 0.0, max: 2.0, def: 0.7 },
        super::EffectParam { name: "Branch detail", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Forest tone", min: 0.0, max: 1.0, def: 0.5 },
        super::EffectParam { name: "Mist luminance", min: 0.5, max: 1.6, def: 1.0 },
    ],
};