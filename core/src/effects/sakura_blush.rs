//! SAKURA BLUSH — cherry-blossom boughs sweep across a blush-plum dusk: dark
//! arcing branch silhouettes carry dense clusters of five-petal blossoms
//! (notched petal tips, golden stamen hearts), a blurred far limb and blossom
//! haze give depth, bokeh glows breathe behind, and single petals drift down.
//! Palette family: sakura-blush preset (#141013 plum / #e0aabc blush / #a17d94 mauve),
//! warmed or cooled by the Warmth param; midtones deepened for icon readability.

pub const EFFECT: super::Effect = super::Effect {
    id: "sakura_blush",
    name: "Sakura Blush",
    description:
        "Cherry-blossom boughs with clustered sakura, bokeh haze and drifting petals.",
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

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// point distance to segment ab
fn segDist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let h = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
    return length(p - (a + ab * h));
}

fn qb(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, t: f32) -> vec2<f32> {
    let s = 1.0 - t;
    return s * s * a + 2.0 * s * t * b + t * t * c;
}

// quadratic chain sampled over [0, tEnd]; returns (distance, tapered half-width)
fn chainD(pp: vec2<f32>, c0: vec2<f32>, c1: vec2<f32>, c2: vec2<f32>,
          tEnd: f32, wRoot: f32, wTip: f32) -> vec2<f32> {
    var d = 1e3;
    var w = 0.0;
    for (var i = 0; i < 6; i++) {
        let t0 = tEnd * f32(i) / 6.0;
        let t1 = tEnd * f32(i + 1) / 6.0;
        let sd = segDist(pp, qb(c0, c1, c2, t0), qb(c0, c1, c2, t1));
        if (sd < d) {
            d = sd;
            w = mix(wRoot, wTip, pow(min(1.0, 0.5 * (t0 + t1) * 0.85), 0.8));
        }
    }
    return vec2<f32>(d, w);
}

// one drooping twig hanging from point ot of a parent curve
fn twigD(pp: vec2<f32>, c0: vec2<f32>, c1: vec2<f32>, c2: vec2<f32>,
         ot: f32, len: f32, side: f32) -> vec2<f32> {
    let o = qb(c0, c1, c2, ot);
    let m = o + vec2<f32>(side * 0.45 * len, -0.62 * len);
    let e = o + vec2<f32>(side * 0.90 * len, -len);
    var d = segDist(pp, o, m);
    let d2 = segDist(pp, m, e);
    if (d2 < d) { d = d2; }
    return vec2<f32>(d, mix(0.0125, 0.0048, min(1.0, length(pp - o) / max(len, 1e-3))));
}

// the branch system: two crossing boughs with droop + a lighter right-edge limb
fn branchesAt(pp: vec2<f32>, ex: f32, reach: f32) -> vec2<f32> {
    let A0 = vec2<f32>(-ex * 0.95, 1.45);
    let A1 = vec2<f32>(-ex * 0.15, 0.66);
    let A2 = vec2<f32>( ex * 0.70, 0.22);
    let B0 = vec2<f32>( ex * 0.78, 1.55);
    let B1 = vec2<f32>( ex * 0.04, 0.52);
    let B2 = vec2<f32>(-ex * 0.66, 0.36);
    let D0 = vec2<f32>( ex + 0.18, 0.40);
    let D1 = vec2<f32>( ex * 0.78, 0.58);
    let D2 = vec2<f32>( ex * 0.32, 1.30);

    let teA = clamp(0.40 + 0.75 * reach, 0.6, 1.4);
    var r = chainD(pp, A0, A1, A2, teA, 0.040, 0.011);
    let rb = chainD(pp, B0, B1, B2, teA, 0.036, 0.010);
    if (rb.x < r.x) { r = rb; }
    let rd = chainD(pp, D0, D1, D2, min(teA, 1.05), 0.026, 0.009);
    if (rd.x * 0.85 < r.x) { r = vec2<f32>(rd.x * 0.85, rd.y * 0.8); }

    // twigs ride proportionally along the sampled span so they never float free
    let k = min(1.0, teA / 1.15);
    let rl = clamp(0.45 + 0.60 * reach, 0.45, 1.35);
    var tw = twigD(pp, A0, A1, A2, 0.40 * k, 0.40 * rl, -0.55);
    if (tw.x < r.x) { r = tw; }
    tw = twigD(pp, A0, A1, A2, 0.63 * k, 0.31 * rl, 0.70);
    if (tw.x < r.x) { r = tw; }
    tw = twigD(pp, A0, A1, A2, 0.85 * k, 0.24 * rl, -0.35);
    if (tw.x < r.x) { r = tw; }
    tw = twigD(pp, B0, B1, B2, 0.36 * k, 0.34 * rl, 0.62);
    if (tw.x < r.x) { r = tw; }
    tw = twigD(pp, B0, B1, B2, 0.60 * k, 0.28 * rl, -0.55);
    if (tw.x < r.x) { r = tw; }
    return r;
}

// polyline approximating the bough system (follows the true curves), for gating
fn branchProx(pp: vec2<f32>, ex: f32, reach: f32) -> f32 {
    let A0 = vec2<f32>(-ex * 0.95, 1.45);
    let A1 = vec2<f32>(-ex * 0.15, 0.66);
    let A2 = vec2<f32>( ex * 0.70, 0.22);
    let B0 = vec2<f32>( ex * 0.78, 1.55);
    let B1 = vec2<f32>( ex * 0.04, 0.52);
    let B2 = vec2<f32>(-ex * 0.66, 0.36);
    let D0 = vec2<f32>( ex + 0.18, 0.40);
    let D1 = vec2<f32>( ex * 0.78, 0.58);
    let D2 = vec2<f32>( ex * 0.32, 1.30);

    let teA = clamp(0.40 + 0.75 * reach, 0.6, 1.4);
    let k = min(1.0, teA / 1.15);
    let kD = min(teA, 1.05);

    var d = segDist(pp, qb(A0, A1, A2, 0.00), qb(A0, A1, A2, 0.34 * k));
    d = min(d, segDist(pp, qb(A0, A1, A2, 0.34 * k), qb(A0, A1, A2, 0.68 * k)));
    d = min(d, segDist(pp, qb(A0, A1, A2, 0.68 * k), qb(A0, A1, A2, 1.00 * k)));
    d = min(d, segDist(pp, qb(B0, B1, B2, 0.05), qb(B0, B1, B2, 0.40 * k)));
    d = min(d, segDist(pp, qb(B0, B1, B2, 0.40 * k), qb(B0, B1, B2, 0.72 * k)));
    d = min(d, segDist(pp, qb(B0, B1, B2, 0.72 * k), qb(B0, B1, B2, 1.00 * k)));
    d = min(d, segDist(pp, qb(D0, D1, D2, 0.00), qb(D0, D1, D2, 0.45 * kD)));
    d = min(d, segDist(pp, qb(D0, D1, D2, 0.45 * kD), qb(D0, D1, D2, 0.80 * kD)));
    d = min(d, segDist(pp, qb(D0, D1, D2, 0.80 * kD), qb(D0, D1, D2, 1.05 * kD)));

    // drooping twigs (chord approximations matching twigD's end point)
    let rl = clamp(0.45 + 0.60 * reach, 0.45, 1.35);
    let oa = qb(A0, A1, A2, 0.40 * k);
    d = min(d, segDist(pp, oa, oa + vec2<f32>(-0.55 * 0.90, -1.0) * (0.40 * rl)));
    let oa2 = qb(A0, A1, A2, 0.63 * k);
    d = min(d, segDist(pp, oa2, oa2 + vec2<f32>(0.70 * 0.90, -1.0) * (0.31 * rl)));
    let ob = qb(B0, B1, B2, 0.36 * k);
    d = min(d, segDist(pp, ob, ob + vec2<f32>(0.62 * 0.90, -1.0) * (0.34 * rl)));
    let ob2 = qb(B0, B1, B2, 0.60 * k);
    d = min(d, segDist(pp, ob2, ob2 + vec2<f32>(-0.55 * 0.90, -1.0) * (0.28 * rl)));
    return d;
}

// five-petal sakura blossom: polar lobes + notched tips + golden stamen heart
fn blossom(uv: vec2<f32>, R: f32, seed: f32, hw: f32,
           petalCore: vec3<f32>, petalEdge: vec3<f32>,
           petalDeep: vec3<f32>, stamen: vec3<f32>) -> vec4<f32> {
    // Radius early-out (bit-exact): the mask below is smoothstep(B, B-0.20, rr) with
    // silhouette factor B <= 1 for every angle, so at rr >= 1 its parameter clamps to
    // t <= 0 and m is EXACTLY +0 -> this function returns vec4(0), and the caller's
    // mix(col, 0, s.a*0.97 = +0) is a no-op on strictly-positive col. Skipping the
    // atan2/pow transcendental work for non-covering pixels changes nothing.
    if (length(uv) >= R) { return vec4<f32>(0.0); }
    let a = atan2(uv.y, uv.x) - seed * 6.2831;
    let cA  = abs(cos(2.5 * a));               // shared subexpression (one cos for both powers)
    let lobe = pow(cA, 0.55);   // five-fold petals, broad overlap
    let tip  = pow(cA, 36.0);   // petal centres -> notch dip
    let rr = length(uv) / R;
    let B = 0.71 + 0.29 * lobe - 0.11 * tip;   // silhouette radius in R units
    let m = smoothstep(B, B - 0.20, rr);
    if (m <= 0.0) { return vec4<f32>(0.0); }

    var c = mix(petalEdge, petalCore, smoothstep(B * 1.02, B * 0.34, rr) * (0.6 + 0.4 * hw));
    let valley = pow(1.0 - lobe, 2.0) * smoothstep(B * 0.55, B * 1.05, rr);
    c = mix(c, petalDeep, valley * 0.42);      // deep clefts between petals
    c *= 1.0 - 0.26 * smoothstep(B * 0.72, B, rr) * (1.0 - valley); // soft rim shade
    c = mix(c, stamen * (0.9 + 0.25 * hw), smoothstep(0.40, 0.13, rr) * 0.85);
    c = mix(c, petalDeep, smoothstep(0.15, 0.05, rr) * 0.65);      // tiny pivot dot
    return vec4<f32>(clamp(c * (0.9 + 0.22 * seed), vec3<f32>(0.0), vec3<f32>(1.0)), m);
}

// single falling petal (uv rotated into petal frame, tip toward +y)
fn fallPetal(uv: vec2<f32>, R: f32, seed: f32,
             petalCore: vec3<f32>, petalEdge: vec3<f32>) -> vec4<f32> {
    let e = length(vec2<f32>(uv.x / (0.66 * R), uv.y / R));
    // Radius early-out (bit-exact): the tip dip only lowers B = 1 - 0.34·exp(...) <= 1,
    // so at e >= 1 the mask smoothstep(B, B-0.28, e) clamps to t <= 0 -> m exactly +0 →
    // vec4(0) and the caller's mix with weight s.a*0.9 = +0 is a no-op. Saves the
    // atan2/exp/shading chain for every non-covering pixel of the sparse drift layer.
    if (e >= 1.0) { return vec4<f32>(0.0); }
    let a = atan2(uv.x, uv.y);            // 0 along the tip direction
    let B = 1.0 - 0.34 * exp(-a * a * 4.5); // dip the tip -> sakura petal notch
    let m = smoothstep(B, B - 0.28, e);
    if (m <= 0.0) { return vec4<f32>(0.0); }
    var c = mix(petalEdge, petalCore, smoothstep(1.05, 0.15, e) * (0.22 + 0.34 * seed));
    c *= 0.92 + 0.16 * seed;
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), m * 0.85);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up
    let t = u.time;
    let ex = max(res.x / max(res.y, 1.0), 0.4);

    let blossoms = clamp(u.p0.x, 0.0, 1.0);   // blossom cluster density
    let reach    = clamp(u.p0.y, 0.35, 1.6);  // branch reach across the frame
    let bokeh    = clamp(u.p0.z, 0.0, 1.5);   // bokeh glow amount
    let wind     = clamp(u.p0.w, 0.0, 2.0);   // air motion: sway + drift
    let fallSpd  = clamp(u.p1.x, 0.0, 2.5) * 0.13; // petal fall speed (units/s)
    let warmth   = clamp(u.p1.y * 0.5 + 0.5, 0.0, 1.0); // rose -> peach/cream

    // ---- palette (cool blush / warm peach pairs, lerped by Warmth) ----
    let skyBot = mix(vec3<f32>(0.062, 0.046, 0.074), vec3<f32>(0.078, 0.055, 0.060), warmth);
    let skyMid = mix(vec3<f32>(0.205, 0.148, 0.203), vec3<f32>(0.235, 0.168, 0.180), warmth);
    let skyTop = mix(vec3<f32>(0.475, 0.365, 0.465), vec3<f32>(0.580, 0.440, 0.420), warmth);
    let petalCore = mix(vec3<f32>(0.970, 0.925, 0.940), vec3<f32>(0.975, 0.925, 0.890), warmth);
    let petalEdge = mix(vec3<f32>(0.790, 0.475, 0.605), vec3<f32>(0.835, 0.510, 0.530), warmth);
    let petalDeep = mix(vec3<f32>(0.500, 0.270, 0.390), vec3<f32>(0.550, 0.310, 0.330), warmth);
    let stamenC   = mix(vec3<f32>(0.920, 0.750, 0.440), vec3<f32>(0.930, 0.735, 0.410), warmth);
    let branchCol = mix(vec3<f32>(0.070, 0.046, 0.058), vec3<f32>(0.095, 0.060, 0.052), warmth);
    let bokehA = mix(vec3<f32>(0.925, 0.700, 0.800), vec3<f32>(0.950, 0.740, 0.690), warmth);
    let bokehB = mix(vec3<f32>(0.980, 0.930, 0.950), vec3<f32>(0.990, 0.915, 0.830), warmth);

    // ---- sky gradient + blush glow pools behind the canopy ----
    var col = mix(skyBot, skyMid, smoothstep(-1.05, 0.35, p.y));
    col = mix(col, skyTop, smoothstep(0.02, 1.05, p.y) * 0.8);

    let g1 = p - vec2<f32>(-ex * 0.55, 0.92);
    let g2 = p - vec2<f32>( ex * 0.70, 0.86);
    col += bokehA * exp(-dot(g1, g1) * 3.0) * (0.12 + 0.045 * sin(t * 0.37)) * (0.35 + 0.65 * bokeh);
    col += bokehB * exp(-dot(g2, g2) * 3.4) * (0.09 + 0.035 * cos(t * 0.29)) * (0.35 + 0.65 * bokeh);

    // ---- distant blurred limb sweeping across the sky (depth cue) ----
    let F0 = vec2<f32>(-ex * 1.05, -0.30);
    let F1 = vec2<f32>( ex * 0.05, 0.82);
    let F2 = vec2<f32>( ex * 0.90, 1.45);
    let fd = chainD(p, F0, F1, F2, 1.1, 0.075, 0.022);
    let faa = max(fwidth(fd.x) * 2.2, 1e-4);
    col = mix(col, mix(branchCol, skyMid, 0.35), smoothstep(fd.y + faa, fd.y - faa, fd.x) * 0.26);

    // ---- blossom cloud haze: out-of-focus far canopy along the top ----
    {
        let sc = 2.1;
        let base = floor(p * sc + vec2<f32>(t * 0.010, t * 0.004));
        for (var oy = -1; oy <= 1; oy++) {
            for (var ox = -1; ox <= 1; ox++) {
                let cell = base + vec2<f32>(f32(ox), f32(oy));
                let h = hash12(cell * 1.731 + 4.1);
                if (h < 0.26) {
                    let sp = fract(vec2<f32>(hash11(h * 91.3), hash11(h * 57.1)));
                    let wc = (cell + sp - vec2<f32>(t * 0.010, t * 0.004)) / sc;
                    let rr = length(p - wc);
                    let Rr = 0.13 + 0.19 * hash11(h * 23.7);
                    let soft = smoothstep(Rr, Rr * 0.25, rr);
                    let tint = mix(skyTop, petalEdge, 0.45 + 0.2 * hash11(h * 11.9));
                    col += tint * soft * 0.075 * (0.6 + 0.4 * h) * smoothstep(-0.30, 0.80, p.y);
                }
            }
        }
    }

    // ---- bokeh discs: two drifting layers of big soft circles (world-space) ----
    for (var i = 0; i < 2; i++) {
        let fi = f32(i);
        let sc = 1.7 + fi * 1.5;
        let drift = vec2<f32>(t * (0.016 + fi * 0.011) * (0.4 + 0.6 * wind),
                              sin(t * 0.05 + fi * 2.0) * 0.03);
        let base = floor(p * sc + drift);
        for (var oy = -1; oy <= 1; oy++) {
            for (var ox = -1; ox <= 1; ox++) {
                let cell = base + vec2<f32>(f32(ox), f32(oy));
                let h = hash12(cell * 1.317 + fi * 40.0);
                if (h < 0.15) {
                    let sp = fract(vec2<f32>(hash11(h * 83.7), hash11(h * 47.3)));
                    let wc = (cell + sp - drift) / sc;
                    let rr = length(p - wc);
                    let Rr = 0.11 + 0.15 * hash11(h * 31.9);
                    let soft = smoothstep(Rr, Rr * (0.60 - 0.32 * bokeh), rr);
                    let tint = mix(bokehA, bokehB, hash11(h * 7.7));
                    col += tint * soft * (0.040 + 0.055 * bokeh)
                         * (0.7 + 0.3 * sin(t * 0.5 + h * 20.0))
                         * smoothstep(-1.15, -0.15, p.y); // keep the low zone calm
                }
            }
        }
    }

    // ---- branch silhouettes (with a whisper of wind sway) ----
    let sway = vec2<f32>(sin(t * 0.45 + p.y * 2.0), cos(t * 0.38)) * 0.006 * wind;
    let br = branchesAt(p + sway, ex, reach);
    let baa = max(fwidth(br.x) * 1.4, 1e-4);
    let branchMask = smoothstep(br.y + baa, br.y - baa, br.x);
    col = mix(col, branchCol, branchMask * 0.97);

    // ---- blossom clusters: dense five-petal sprites hugging the branches ----
    {
        let scB = 4.2;
        let base = floor(p * scB + vec2<f32>(3.7, 1.9));
        for (var oy = -1; oy <= 1; oy++) {
            for (var ox = -1; ox <= 1; ox++) {
                let cell = base + vec2<f32>(f32(ox), f32(oy));
                // Cell-level pre-cull (bit-exact): every petal centre fp2 of this cell sits
                // within 0.62·√2/2 / scB ≈ 0.105 world units of the cell centre (jitter is
                // fract(hash)-0.5 in each axis), and branchProx is a point-to-polyline
                // distance — 1-Lipschitz. If the CELL CENTRE is already farther than
                // 0.18 + 0.105 from every branch segment, all five petals fail the > 0.18
                // gate below, so one probe replaces up to five per cell. Margin: 0.286 vs
                // the exact 0.2844 bound (>= 6e-4 ≫ fp noise).
                if (branchProx((cell - vec2<f32>(3.7, 1.9)) / scB, ex, reach) > 0.286) { continue; }
                for (var j = 0; j < 5; j++) {
                    let hA = hash12(cell * 1.37 + f32(j) * 7.71);
                    if (hA > blossoms) { continue; }
                    let jit = fract(vec2<f32>(hash11(hA * 53.0), hash11(hA * 97.0))) - vec2<f32>(0.5);
                    let fp2 = (cell - vec2<f32>(3.7, 1.9) + jit * 0.62) / scB; // world pos (undo grid offset!)
                    if (branchProx(fp2, ex, reach) > 0.18) { continue; }

                    let h = hash12(cell * 2.11 + f32(j) * 3.3);
                    var R = 0.040 + 0.050 * hash11(h * 41.0);
                    if (hash11(h * 71.0) < 0.25) { R *= 0.5; } // a few tight buds
                    let uv = p - fp2;
                    let s = blossom(uv, R, h, hash11(h * 13.0), petalCore, petalEdge, petalDeep, stamenC);
                    col = mix(col, s.rgb, s.a * 0.97);
                }
            }
        }
    }

    // ---- drifting single petals: a sparse layer falling and tumbling ----
    {
        let scP = 5.2;
        let pp = vec2<f32>(p.x - t * 0.085 * wind, p.y + t * fallSpd) * scP;
        let base = floor(pp);
        for (var oy = -1; oy <= 1; oy++) {
            for (var ox = -1; ox <= 1; ox++) {
                let cell = base + vec2<f32>(f32(ox), f32(oy));
                let h = hash12(cell * 1.93 + 5.0);
                if (h > 0.17) { continue; }
                let sp = fract(vec2<f32>(hash11(h * 67.0), hash11(h * 23.0)));
                var q = (pp - cell - sp + vec2<f32>(0.5)) / scP; // p units, petal-centred
                let hR = hash11(h * 89.0);
                var Rp = 0.020 + 0.014 * hR;
                if (hR > 0.72) { Rp *= 1.55; } // one close-to-camera petal now and then
                q.x += sin(t * (0.6 + 0.5 * h) + h * 40.0) * 0.032 * wind; // flutter sway
                let ang = h * 6.2831 + t * ((hR - 0.5) * 1.7) + sin(t * 0.7 + h * 30.0) * 0.45;
                let ca = cos(ang);
                let sa = sin(ang);
                q = vec2<f32>(q.x * ca - q.y * sa, q.x * sa + q.y * ca);
                let s = fallPetal(q, Rp, hR, petalCore, petalEdge);
                col = mix(col, s.rgb, s.a * 0.9);
            }
        }
    }

    // ---- balance: deepen midtones where icons sit + dither against banding ----
    let pc = p - vec2<f32>(0.0, 0.10);
    col *= 1.0 - 0.28 * exp(-dot(pc * vec2<f32>(0.62, 1.0), pc * vec2<f32>(0.62, 1.0)) * 1.2);
    col += (hash12(frag.xy) - 0.5) * 0.010;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Blossoms", min: 0.0, max: 1.0, def: 0.75 },
        super::EffectParam { name: "Branch reach", min: 0.35, max: 1.6, def: 1.0 },
        super::EffectParam { name: "Bokeh glow", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Wind sway", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Petal fall", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Warmth", min: -1.0, max: 1.0, def: 0.0 },
    ],
};