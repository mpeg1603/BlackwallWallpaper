//! NIGHT OCEAN SHIMMER — moonlit water at night: dark rolling swells with an
//! anisotropic glitter path under the moon, a misty atmospheric horizon (fog
//! band, hugging cloud banks, faint far-off landforms) and sparse stars above.

pub const EFFECT: super::Effect = super::Effect {
    id: "ocean",
    name: "Night Ocean",
    description: "Moonlit ocean with a streaked glitter path, misty horizon haze and calm rolling swells.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=wave choppiness y=glitter amount z=moon height w=coolness
    p1: vec4<f32>, // x=horizon haze amount y=cloud wisps z,w unused (prefix view)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const HZ: f32 = -0.18;      // horizon line, screen space (+y up)
const MOON_X: f32 = 0.35;   // moon / reflection-column centerline (composition anchor)

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
// Sin-free 2D hash (Hoskins-style): the sin-dot variant develops correlated
// plateaus on some software GL backends, which quantizes into visible blocks
// in near-black scenes. This one stays well-conditioned everywhere.
fn hash12(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x).yxz * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1,0)), f2.x),
               mix(hash12(i + vec2<f32>(0,1)), hash12(i + vec2<f32>(1,1)), f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var s = 0.0; var a = 0.5; var q = p;
    for (var i = 0; i < 4; i++) { s += a * vnoise(q); q = q * 2.07 + vec2<f32>(13.1, 7.7); a *= 0.5; }
    return s;   // ~[0, 0.94], mean ~0.47
}

// One candidate moon-glint: a horizontally stretched gaussian sliver living in
// grid cell `cell`, seen from grid-space offset `off` relative to the pixel's
// own cell. `lit` (0..1) is how brightly this patch of water should sparkle;
// each cell draws its own soft occupancy lottery, twinkle phase and rate out
// of hashes, so neighbours never blink in unison. Widely sampled around the
// cell (caller sweeps dx=-1..1) so slivers are never clipped by cell edges.
// `ky` is the vertical stiffness — scaled per-pixel with the on-screen row
// height so every sliver stays a thin shimmer no matter how big its cell grew.
fn glint(cell: vec2<f32>, off: vec2<f32>, lit: f32, kx: f32, ky: f32, t: f32) -> f32 {
    let hA = hash12(cell + vec2<f32>(17.17, 9.23));        // x jitter + twinkle phase
    let hB = hash12(cell * 1.13 + vec2<f32>(41.50, 23.70)); // y jitter + phase b
    let hC = hash12(cell * 0.87 + vec2<f32>(83.29, 5.91));  // occupancy lottery + brightness
    let hD = hash12(cell * 1.61 + vec2<f32>(29.40, 61.80)); // twinkle rate

    let ox = off.x - (hA - 0.5) * 0.55;  // loose scatter along the ripple
    let oy = off.y - (hB - 0.5) * 0.3;   // tight rows: slivers stay inside their row band

    let kk = kx * (0.7 + 0.6 * hA);      // per-glint length variation — no uniform dashes
    let g = exp(-ox * ox * kk - oy * oy * ky);             // wide + thin = streak, never a dot
    let tau = 0.34 + 0.66 * hC;                            // per-glint occupancy threshold
    let pres = smoothstep(tau, tau + 0.28, lit);           // dark water stays dark: no lottery floor

    let tw = 0.5 + 0.5 * sin(t * (2.5 + hD * 8.0) + hA * 41.0 + hB * 17.0);
    let bri = (0.30 + 0.70 * tw * tw) * (0.35 + 0.65 * fract(hC * 7.31));
    return g * pres * bri;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // screen space: y up [-1,1], horizon around y=HZ
    var p = (2.0 * frag.xy - res) / res.y;
    p.y *= -1.0;                              // flip so +y is up on screen
    let t = u.time;

    let choppy  = clamp(u.p0.x, 0.0, 2.0);
    let glitter = clamp(u.p0.y, 0.0, 2.0);
    let moon_h  = clamp(u.p0.z, 0.1, 1.5);
    let haze    = clamp(u.p1.x, 0.0, 2.0);   // horizon atmosphere amount
    let clouds  = clamp(u.p1.y, 0.0, 2.0);   // wisp density
    let hz_vis  = smoothstep(0.02, 0.60, haze); // islands/fret/banks fade out at haze=0

    let moon_y = HZ + 0.25 + moon_h * 0.35;
    let flow = t * (0.25 + choppy * 0.35);
    var col: vec3<f32>;

    if (p.y > HZ) {
        // ---------------- sky ----------------
        let h = (p.y - HZ) / (1.0 - HZ);          // 0 at horizon, 1 top
        let dy_s = p.y - HZ;
        col = mix(vec3<f32>(0.030, 0.045, 0.080), vec3<f32>(0.005, 0.008, 0.020), pow(h, 0.7));

        // stars: jittered soft gaussian pinpoints (no lattice, no hard cutoff),
        // swallowed by the haze near the horizon
        let sg = p * vec2<f32>(60.0, 40.0);
        let sc = floor(sg);
        let sh = hash12(sc);
        if (sh > 0.985) {
            let jit = vec2<f32>(hash12(sc + 3.1), hash12(sc + 7.7)) - 0.5;
            let d = fract(sg) - 0.5 + jit * 0.7;
            let tw = 0.65 + 0.35 * sin(t * (1.0 + sh * 3.0) + sh * 40.0);
            col += vec3<f32>(0.8, 0.85, 1.0) * exp(-dot(d, d) * 160.0) * tw * smoothstep(0.04, 0.30, dy_s);
        }

        // moon halo + wide atmospheric bloom (crisp disc goes on last, over the fog)
        let md = length(p - vec2<f32>(MOON_X, moon_y));
        col += vec3<f32>(0.5, 0.6, 0.9) * exp(-md * 9.0) * 0.25;
        col += vec3<f32>(0.4, 0.5, 0.8) * exp(-md * 2.6) * 0.07;

        // soft fbm cloud wisps: streaky stratus with wide feathered ramps only
        if (clouds > 0.001) {
            let cw = fbm(vec2<f32>(p.x * 1.7 + t * 0.025, p.y * 5.5 - 3.1));
            let shape = smoothstep(0.42, 0.85, cw);
            let env = (1.0 - h) * smoothstep(0.015, 0.16, dy_s);      // hug sky above horizon, fade to zenith
            let side = 0.55 + 0.45 * exp(-abs(p.x - MOON_X) * 0.7);   // brighter on the moon's side
            col += vec3<f32>(0.22, 0.26, 0.36) * shape * env * side * (0.16 * clouds);
        }

    } else {
        // ---------------- water ----------------
        let depth = HZ - p.y;                            // 0 at horizon -> grows toward viewer
        let persp = 1.0 / (depth + 0.08);                // perspective compression

        // rolling swells: layered noise scrolling toward viewer, compressed by depth
        let w1 = vnoise(vec2<f32>(p.x * persp * 1.6, persp * 2.2 - flow));
        let w2 = vnoise(vec2<f32>(p.x * persp * 4.0 + 7.0, persp * 5.0 - flow * 1.4));
        let swell = w1 * 0.65 + w2 * 0.35;

        // aerial perspective: far water loses its texture and goes glassy before
        // the fog band takes over — no shimmer crunch at the horizon
        let detail = smoothstep(0.0, 0.38, depth);
        let swell_col = mix(vec3<f32>(0.004, 0.010, 0.020), vec3<f32>(0.010, 0.028, 0.050), swell * (0.3 + depth));
        col = mix(vec3<f32>(0.006, 0.014, 0.030), swell_col, detail);

        // moon reflection column: soft gaussian sheen widening with depth (no edges)
        let col_width = 0.06 + depth * 0.5;
        let cdw = (p.x - MOON_X) / col_width;
        let in_col = exp(-cdw * cdw);
        col += vec3<f32>(0.75, 0.82, 1.0) * in_col * swell * 0.18 * mix(0.25, 1.0, detail);

        // moon glitter: anisotropic streak glints riding the ripple faces.
        // Grid scales with perspective — cells (and their slivers) grow toward
        // the viewer; rows scroll shoreward with the swells and each row is
        // staggered sideways by a hash so sparkles never line up in lattices.
        // Three-cell sweep in x keeps every sliver whole no matter how far it
        // strays from its cell.
        if (glitter > 0.001) {
            let pp = 1.0 / (depth + 0.16);
            var G = vec2<f32>(p.x * pp * 9.5, pp * 10.0 - flow * 2.8);
            G.x += hash12(vec2<f32>(floor(G.y), 7.31));     // per-row lateral stagger
            let cell = floor(G);
            let F = G - cell - vec2<f32>(0.5);

            let crest = smoothstep(0.22, 0.88, w2);           // only ripple faces leaning our way catch light
            let clear_air = smoothstep(0.015, 0.14, depth);   // none inside the far mist strip
            let lit = clamp(in_col * (0.38 + 1.35 * crest * crest) * glitter * clear_air, 0.0, 1.0);
            let kx = mix(30.0, 5.0, smoothstep(0.12, 1.05, depth)); // nearer glints stretch into long streaks
            // rows compress toward the horizon (dGy/dd ~ pp^2): stiffen the sliver's
            // vertical gaussian in proportion so its on-screen thickness stays a few px
            let ycw = 1.0 / (10.0 * pp * pp);                 // world depth one row covers here
            let ky = clamp(pow(ycw * 125.0, 2.0), 25.0, 2600.0);

            var acc = glint(cell + vec2<f32>(-1.0, 0.0), F - vec2<f32>(-1.0, 0.0), lit, kx, ky, t);
            acc = max(acc, glint(cell, F, lit, kx, ky, t));
            acc = max(acc, glint(cell + vec2<f32>(1.0, 0.0), F - vec2<f32>(1.0, 0.0), lit, kx, ky, t));

            // square the field: bright pinpoint cores with tight halos instead of soft blobs
            let shim = acc * acc * 1.8;
            col += vec3<f32>(0.80, 0.86, 1.0) * shim * (0.45 + in_col * 0.85);
        }

        // foam-less dark foreground: darken bottom slightly for depth
        col *= mix(1.0, 0.75, smoothstep(0.3, 1.2, depth));
    }

    // ---------------- horizon atmosphere (continuous over both sides) --------
    let dy = p.y - HZ;
    let ady = abs(dy);

    // undulating fog band: locally variable width so its edges never read as a line
    let fn1 = fbm(vec2<f32>(p.x * 1.15 + t * 0.018, p.y * 2.4) + vec2<f32>(3.7, 8.2));
    let bw = 0.075 + 0.090 * fn1;
    let q = ady / bw;
    let fog = exp(-q * q * 1.6);

    var fog_col = vec3<f32>(0.075, 0.095, 0.150);              // lighter than both sky and sea here
    let cdz = (p.x - MOON_X) / (0.30 + ady * 2.0);                 // silvered where the moon column meets the sea
    fog_col += vec3<f32>(0.09, 0.11, 0.16) * exp(-cdz * cdz);

    col = mix(col, fog_col, clamp(fog * (0.45 + 0.55 * fn1), 0.0, 0.92) * min(haze * 1.2, 1.0));

    // thin bright sea-fret hugging the waterline, noise-broken and drifting
    let fret = exp(-ady * 26.0) * (0.55 + 0.45 * vnoise(vec2<f32>(p.x * 3.0 + t * 0.05, 0.5)));
    col += mix(vec3<f32>(0.055, 0.070, 0.105), vec3<f32>(0.16, 0.19, 0.26), exp(-cdz * cdz)) * fret * hz_vis;

    // distant cloud banks: darker strata silhouetted inside/above the fog band
    if (dy > -0.02) {
        let sb = fbm(vec2<f32>(p.x * 2.1 - t * 0.028, dy * 8.5 + 12.7));
        let bank = smoothstep(0.55, 0.90, sb) * exp(-max(dy, 0.0) / 0.12) * smoothstep(-0.01, 0.025, dy);
        col = mix(col, fog_col * vec3<f32>(0.45, 0.50, 0.62), clamp(bank, 0.0, 1.0) * 0.75 * hz_vis);
    }

    // distant landforms: dark ridgelines emerging through the haze (static —
    // land does not drift), noise-ragged skyline with feathered tops; their
    // bases stay dissolved in the fog band, only upper ridges break the mist.
    if (dy > -0.01 && dy < 0.12) {
        let gate_l = 1.0 - smoothstep(-0.25, 0.15, p.x);          // broad mass left of the moon column
        let gate_r = smoothstep(1.05, 1.45, p.x);                 // faint islet at the far right
        let jag = (vnoise(vec2<f32>(p.x * 55.0, 2.9)) - 0.5) * 0.006;
        let ridge_l = HZ + 0.010 + fbm(vec2<f32>(p.x * 1.6 + 23.7, 7.31)) * 0.055 + jag;
        let ridge_r = HZ + 0.006 + fbm(vec2<f32>(p.x * 2.3 - 8.9, 4.17)) * 0.028 + jag;
        let m_l = 1.0 - smoothstep(ridge_l - 0.004, ridge_l + 0.016, p.y);
        let m_r = 1.0 - smoothstep(ridge_r - 0.003, ridge_r + 0.012, p.y);
        let isl = max(m_l * gate_l, m_r * gate_r * 0.6)
                * smoothstep(-0.005, 0.014, dy)                   // never tint the water below the waterline
                * (0.20 + 0.80 * smoothstep(-0.005, 0.055, dy));  // fade in with elevation: bases in fog
        col = mix(col, vec3<f32>(0.014, 0.021, 0.038), clamp(isl, 0.0, 1.0) * 0.9 * hz_vis);
    }

    // moon core stays crisp — composited after the atmosphere so nothing eats its edge
    let md2 = length(p - vec2<f32>(MOON_X, moon_y));
    col += vec3<f32>(0.90, 0.92, 1.0) * (1.0 - smoothstep(0.040, 0.058, md2));

    // coolness bias + vignette + dither
    let cool = clamp(u.p0.w, -1.0, 1.0) * 0.5;
    col *= vec3<f32>(1.0 - cool * 0.15, 1.0, 1.0 + cool * 0.1);
    col *= clamp(1.0 - 0.3 * dot(p * 0.4, p * 0.4), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Wave choppiness", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glitter", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Moon height", min: 0.1, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Coolness", min: -1.0, max: 1.0, def: 0.3 },
        super::EffectParam { name: "Horizon haze", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Cloud wisps", min: 0.0, max: 2.0, def: 1.0 },
    ],
};
