//! COBALT STEEL — a field of fine parallel metallic ridgelines folded over
//! themselves like liquid-steel fabric: double domain-warping bends dense sine
//! contour bands until they wander, bunch and merge; raking directional light
//! turns crests to bright silver and troughs to near-black, while slow glossy
//! droplet blobs break the ripple. Cool steel-blue tint throughout.

pub const EFFECT: super::Effect = super::Effect {
    id: "cobalt_steel",
    name: "Cobalt Steel — Folded Waves",
    description: "Fine rippled chrome relief: folded metallic ridgelines under raking light, with drifting glossy droplets.",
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

// Integer bit-mix hash (no sin): correlation-free values for any lattice cell.
fn ihash(x: i32, y: i32) -> f32 {
    let q = vec2<u32>(vec2<i32>(x, y));
    var n = q.x * 747796405u + q.y * 2891336453u + 2778022139u;
    n = (n ^ (n >> 15)) * 2246822519u;
    n ^= n >> 13;
    n = (n ^ (n >> 16)) * 3266489917u;
    n ^= n >> 16;
    return f32(n) * (1.0 / 4294967295.0);
}

// Smooth value noise, quintic fade + fixed lattice rotation: C2-continuous at
// cell borders so heavy domain warps never crease along grid lines.
fn vn(p_in: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.866, 0.50, -0.50, 0.866); // 30 deg — hides axis alignment
    let p = m * p_in;
    let i = floor(p);
    let f = fract(p);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = ihash(i32(i.x), i32(i.y));
    let b = ihash(i32(i.x) + 1, i32(i.y));
    let c = ihash(i32(i.x), i32(i.y) + 1);
    let d = ihash(i32(i.x) + 1, i32(i.y) + 1);
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// Three octaves with a per-octave rotation to kill axis alignment.
fn fbm(p_in: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.80, 0.60, -0.60, 0.80); // ~37 deg rotation
    var p = p_in;
    var s = 0.5333 * vn(p);
    p = m * p * 2.02 + vec2<f32>(19.7, 7.3);
    s += 0.2667 * vn(p);
    p = m * p * 2.03 + vec2<f32>(-4.1, 11.9);
    s += 0.2000 * vn(p);
    return s; // roughly [0, 1]
}

// Folded ripple phase: level sets of sin(phase). Two ingredients keep the
// look coherent like folded sheet metal rather than scribbles: the warp is
// LOW frequency (whole sheets of ridges wander together) and a very-low-freq
// scalar term bunches/rarefies bands into bright and black zones.
fn ripplePhase(q: vec2<f32>, den: f32, fold: f32, t: f32) -> f32 {
    // Broad warp field — single smooth octave so whole sheets of ridges drift
    // together as one piece of fabric with no gradient kinks.
    let n1 = vn(q * 0.45 + vec2<f32>(0.7, t * 0.45));
    let n2 = vn(q * 0.45 + vec2<f32>(-t * 0.35, 4.9));
    var wq = q + fold * 1.6 * (vec2<f32>(n1, n2) - vec2<f32>(0.5));
    // Second warp layer — meander at ~2x scale, kept low-weight so ridgelines
    // wander without pinching into sub-pixel bundles.
    let o3 = fbm(q * 0.9 + fold * (vec2<f32>(n1, n2) - 0.5) * 1.6 + vec2<f32>(9.4, t * 0.3));
    wq += fold * 0.42 * (o3 - 0.5);
    // Directional backbone; the very-low-freq term modulates local band count
    // so trains bunch into silver sheets and thin out to black flats.
    let back = dot(wq, vec2<f32>(0.46, 0.89));
    return 6.28318 * den * (back + fold * 0.30 * (vn(q * 0.25 + vec2<f32>(2.6 - t * 0.1, 8.1)) - 0.5) * 2.0);
}

// Shared droplet geometry so the height flattening and the glossy bead
// shading always agree: drifting metaball centers, varied radii (occasional
// prominent hero bead), all scaled by amt.
fn blobCenter(i: i32, t: f32) -> vec2<f32> {
    let h1 = ihash(i, 901);
    let h2 = ihash(i + 313, 419);
    var c = (vec2<f32>(h1, h2) * 2.0 - 1.0) * vec2<f32>(u.aspect * 0.92, 0.88);
    // slow lazy drift, phase-continuous
    c += 0.07 * vec2<f32>(sin(t * 0.35 + f32(i) * 2.4), cos(t * 0.27 + f32(i) * 1.9));
    return c;
}

fn blobRadius(i: i32, amt: f32) -> f32 {
    let h3 = ihash(i + 727, 163);
    let hero = step(0.74, ihash(i + 151, 83)); // ~1 in 4 beads grows into a big puddle
    return (0.095 + 0.075 * h3 + 0.20 * hero) * amt;
}

// Blob geometry CSE: blobCenter(i, t) / blobRadius(i, amt) are pure functions of
// the bead index and the fragment-invariant (t, blobs) — identical across all four
// finite-difference taps AND the bead-shading loop below. They used to be
// recomputed inside every per-tap kernel loop (4x height + 1x shading); fs_main
// now evaluates them once into these arrays and every consumer reads the same
// values. NOTE: output is equal to the pre-hoist shader down to single-ULP
// rounding at a handful of specular pixels (~26 px of 2.07M at ±1/255, mean
// |diff| 4e-6): the five former inline copies did not all agree bit-for-bit
// under the compiler's FP contraction choices, and unifying them shifts those
// few pixels by one quantization step. No structural change; see
// /tmp/opencode/gpu_opt_worklist/REPORT.md item 1 for the gate evidence.
struct BlobSet {
    centers: array<vec2<f32>, 6>,
    radii: array<f32, 6>,
}

fn blobSetFill(t: f32, amt: f32) -> BlobSet {
    var bs: BlobSet;
    for (var i: i32 = 0; i < 6; i += 1) {
        bs.centers[i] = blobCenter(i, t);
        bs.radii[i] = blobRadius(i, amt);
    }
    return bs;
}

// Raw metaball potential (no threshold): coverage and normal-blend weights
// both derive from this so merged clusters stay smooth.
fn blobAcc(q: vec2<f32>, bs: ptr<function, BlobSet>) -> f32 {
    var acc = 0.0;
    for (var i: i32 = 0; i < 6; i += 1) {
        let c = (*bs).centers[i];
        let r = (*bs).radii[i];
        let d2 = dot(q - c, q - c) + 1e-5;
        acc += (r * r) / d2;
    }
    return acc;
}

fn blobMask(q: vec2<f32>, amt: f32, bs: ptr<function, BlobSet>) -> f32 {
    if (amt <= 0.001) { return 0.0; }
    return smoothstep(0.75, 1.25, blobAcc(q, bs));
}

// Total surface height: asymmetric ripple shaped by contrast, plus droplet
// domes that flatten and cap the ripple beneath them (smooth-min style union).
fn height(q: vec2<f32>, den: f32, fold: f32, cont: f32, blobs: f32, t: f32,
          bs: ptr<function, BlobSet>) -> f32 {
    let m = blobMask(q, blobs, bs);
    var h = tanh(cont * sin(ripplePhase(q, den, fold, t)));
    let dome = m * m * (3.0 - 2.0 * m);
    return h * (1.0 - 0.85 * dome) + dome * 1.1;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y; // y-normalized coords, aspect in x

    let den   = clamp(u.p0.x, 2.0, 48.0);
    let fold  = clamp(u.p0.y, 0.0, 3.0);
    let flow  = clamp(u.p0.z, 0.0, 2.0); // scaled inside to keep the drift slow
    let lang  = u.p0.w;                  // light angle in degrees (trig handles any value)
    let cont  = clamp(u.p1.x, 0.4, 3.0);
    let blobs = clamp(u.p1.y, 0.0, 1.2);

    let t = u.time * flow * 0.55;

    // One evaluation of the droplet geometry for this fragment (see BlobSet above):
    // every FD tap and the bead-shading loop consume these exact values.
    var bs = blobSetFill(t, blobs);

    // Numeric surface normal from the height field (central differences).
    // Step shrinks with ridge density but stays safely above zero.
    let eps = clamp(0.03 / den, 0.0018, 0.004);
    let hx0 = height(p - vec2<f32>(eps, 0.0), den, fold, cont, blobs, t, &bs);
    let hx1 = height(p + vec2<f32>(eps, 0.0), den, fold, cont, blobs, t, &bs);
    let hy0 = height(p - vec2<f32>(0.0, eps), den, fold, cont, blobs, t, &bs);
    let hy1 = height(p + vec2<f32>(0.0, eps), den, fold, cont, blobs, t, &bs);

    let relief = 0.55 + 0.75 * cont; // slope gain — more contrast also reads sharper metal
    let nrm = normalize(vec3<f32>((hx0 - hx1) * relief / (2.0 * eps),
                                  (hy0 - hy1) * relief / (2.0 * eps), 2.0));

    // Raking directional light + glossy specular for crests and droplets.
    let la = radians(lang);
    let lig = normalize(vec3<f32>(cos(la), sin(la), 0.42));
    let hv  = normalize(lig + vec3<f32>(0.0, 0.0, 1.0));

    let diff = max(dot(nrm, lig), 0.0);

    // Broad luminance zones: some sheets of the fabric stay near-black while
    // others flare to silver — keeps the average wallpaper-dark like the refs.
    let zone = vn(p * 0.4 + vec2<f32>(3.1 - t * 0.07, 7.7));
    let zb = smoothstep(0.32, 0.68, zone);
    let litc = pow(diff, 1.25) * mix(0.08, 0.92, zb); // crushed mids; dark flats

    // Glossy response: a tight band glint over the ripple field.
    let ndh = max(dot(nrm, hv), 0.0);
    let spec = pow(ndh, 56.0);

    let dark   = vec3<f32>(0.010, 0.014, 0.022);        // near-black cool troughs
    let silver = vec3<f32>(0.60, 0.70, 0.83);           // steel-blue crest

    var col = dark + silver * litc;
    col += vec3<f32>(0.85, 0.92, 1.0) * spec * (0.10 + 0.34 * zb);

    // Glossy liquid-metal droplets. Each blob is shaded as a true hemisphere:
    // sphere normals weighted by metaball influence, so beads get a broad
    // interior luminance gradient (bright off-center band falling to dark at
    // the rim), a tight cap glint where N meets the half-vector, and a dark
    // contact ring that separates them from the ripple field. Per-blob size
    // and albedo vary so no two beads read alike.
    if (blobs > 0.001) {
        var acc = 0.0;
        var nrmB = vec3<f32>(0.0, 0.0, 0.0);
        var wsum = 0.0;
        var gainW = 0.0;
        for (var i: i32 = 0; i < 6; i += 1) {
            let c = bs.centers[i];
            let r = bs.radii[i];
            let dv = p - c;
            let dd2 = dot(dv, dv) + 1e-5;
            acc += (r * r) / dd2;
            // hemisphere normal: surface point lifted by sqrt(r^2 - d^2)
            let hh = sqrt(max(r * r - min(dd2, r * r), 0.0));
            let n_i = vec3<f32>(dv.x / r, dv.y / r, max(hh / r, 0.08));
            // smooth blend weight: broad enough that overlaps merge like
            // puddles instead of creasing, sharp enough to stay domed
            let w = pow((r * r) / (dd2 + r * r), 2.6);
            nrmB += w * n_i;
            wsum += w;
            gainW += w * (0.82 + 0.45 * ihash(i + 57, 29)); // per-bead albedo variation
        }
        let cov = smoothstep(0.75, 1.25, acc);
        if (cov > 0.003) {
            let N = normalize(nrmB / max(wsum, 1e-6));
            let bd = max(dot(N, lig), 0.0);
            let bh = max(dot(N, hv), 0.0);
            var bead = vec3<f32>(0.028, 0.04, 0.06)             // near-black body → dark rims
                     + silver * (pow(bd, 1.5) * 1.05)            // broad dome gradient
                     + vec3<f32>(0.92, 0.96, 1.0) * pow(bh, 80.0) * 1.5   // tight white cap glint
                     + vec3<f32>(0.88, 0.94, 1.0) * pow(bh, 7.0) * 0.16;  // wide liquid sheen
            let rim = pow(1.0 - clamp(N.z, 0.0, 1.0), 2.5);     // fresnel-ish edge term
            bead += silver * rim * (0.08 + 0.45 * bd) * 0.6;    // faint bright grazing arc
            bead *= gainW / max(wsum, 1e-6);                    // per-bead brightness variation
            bead *= mix(1.0, 0.28, smoothstep(2.0, 0.85, acc)); // dark contact ring at the edge
            col = mix(col, clamp(bead, vec3<f32>(0.0), vec3<f32>(0.94)), smoothstep(0.25, 0.6, cov));
        }
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(0.88)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ridge density", min: 2.0, max: 48.0, def: 20.0 },
        super::EffectParam { name: "Folding", min: 0.0, max: 3.0, def: 1.5 },
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 0.5 },
        super::EffectParam { name: "Light angle °", min: 0.0, max: 360.0, def: 62.0 },
        super::EffectParam { name: "Crest contrast", min: 0.4, max: 3.0, def: 1.5 },
        super::EffectParam { name: "Droplets", min: 0.0, max: 1.2, def: 0.7 },
    ],
};