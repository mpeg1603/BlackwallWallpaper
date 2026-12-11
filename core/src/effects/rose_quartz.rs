//! ROSE QUARTZ — one tumbled rose-quartz stone resting on a pastel-pink
//! backdrop (ref: BlackwallReferences/20.jpg, extrapolated to a single
//! specimen). The silhouette is a low-amplitude noise-lobed disc; the body is
//! shaded as a fake sphere with wrap-around diffuse, soft specular sheen and a
//! back-lit transmission term that reads as subsurface scatter. FBM cloudiness
//! and faint streaks drift slowly inside the volume; an elliptical contact
//! shadow grounds it on the invisible surface below.
//! Palette: pastel pink (#e8c5d8 stone / #f5e6ef backdrop), airy studio light.

pub const EFFECT: super::Effect = super::Effect {
    id: "rose_quartz",
    name: "Rose Quartz Specimen",
    description: "A single translucent rose-quartz tumbled stone on a pastel pink backdrop.",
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

fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }
fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }

// smooth value noise on a grid
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// 4-octave fbm; slow drift folded in by the caller via p. Octaves are rotated
// to break up value-noise grid alignment (prevents visible square cells).
fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        v += amp * vnoise(q);
        q = mat2x2<f32>(0.80, -0.60, 0.60, 0.80) * (q * 2.17) + vec2<f32>(5.2, 1.3);
        amp *= 0.5;
    }
    return v; // ~[0, 1)
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // +y up

    let t = u.time;

    // ---- parameter slots -------------------------------------------------
    // p0.x size, p0.y tint (-1 cool lavender .. +1 warm blush),
    // p0.z cloudiness, p0.w shimmer (sparkle twinkle amount)
    // p1.x shadow strength, p1.y transmission (subsurface glow)
    let size   = clamp(u.p0.x, 0.6, 1.5);
    let tint   = clamp(u.p0.y, -1.0, 1.0);
    let cloudA = clamp(u.p0.z, 0.0, 2.0);
    let shimA  = clamp(u.p0.w, 0.0, 1.5);
    let shadA  = clamp(u.p1.x, 0.0, 2.0);
    let glowA  = clamp(u.p1.y, 0.0, 2.0);

    // ---- palette ----------------------------------------------------------
    let coolTint = vec3<f32>(-0.015, -0.010, 0.020);  // toward lavender-pink
    let warmTint = vec3<f32>(0.020, 0.004, -0.012);   // toward peachy blush
    let tintShift = mix(coolTint, warmTint, tint * 0.5 + 0.5) * (abs(tint));

    let deepC   = vec3<f32>(0.741, 0.463, 0.604) + tintShift; // shadowed rose
    let midC    = vec3<f32>(0.895, 0.722, 0.818) + tintShift * 0.6; // dusty rose body
    let hiC     = vec3<f32>(0.980, 0.938, 0.958);      // milky cloud white-pink

    // ---- backdrop: clean pastel gradient (#f5e6ef family) ------------------
    var col = mix(vec3<f32>(0.962, 0.900, 0.934), vec3<f32>(0.893, 0.792, 0.851),
                  smoothstep(-1.05, 0.55, -p.y));
    // soft pool of light behind the stone keeps it airy and makes it pop
    col += vec3<f32>(0.024) * exp(-dot(p - vec2<f32>(0.0, 0.16), p - vec2<f32>(0.0, 0.16)) * 1.4);

    // ---- stone placement & silhouette --------------------------------------
    let R = 0.52 * size;                       // base radius (frame half-height=1)
    var ctr = vec2<f32>(0.0, 0.14);            // slightly above center: room for shadow
    ctr.y += sin(t * 0.21) * 0.012;            // very gentle float
    let qk = (p - ctr) / R;                    // unit-disc coords (~[-1,1] on stone)

    // tumbled-stone outline: small low-frequency lobes only — never faceted
    let th = atan2(qk.y, qk.x);
    let lobe = 1.0
        + 0.055 * sin(3.0 * th + 1.7)
        + 0.040 * cos(2.0 * th - 0.9)
        + 0.022 * sin(7.0 * th + 4.2);
    let rr = length(qk / vec2<f32>(1.0, 1.06)) / lobe;   // >1 outside, <1 inside

    // contact shadow (drawn first so the stone edge stays crisp over it)
    {
        let sy = ctr.y - R * 0.96;             // ground line right at the stone's base
        let d2 = pow((p.x - ctr.x) / (R * 0.95), 2.0) + pow((p.y - sy) / (R * 0.24), 2.0);
        let soft = exp(-d2 * 1.8) * shadA;                  // wide penumbra
        let core = exp(-d2 * 5.0) * shadA * 0.6;            // tighter contact core
        col *= 1.0 - clamp(soft, 0.0, 0.34);
        col = mix(col, vec3<f32>(0.80, 0.71, 0.77), clamp(core, 0.0, 0.35) * 0.45);
    }

    let aa = max(fwidth(rr), 1e-4);
    let mask = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, rr);
    if (mask <= 0.0) {
        col += (hash12(frag.xy) - 0.5) * 0.012; // dither vs banding
        return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
    }

    // ---- fake-sphere body ---------------------------------------------------
    let r2 = min(rr * rr, 0.9995);
    let nz = sqrt(1.0 - r2);                    // z-height of a unit dome here

    // interior texture coords (slow drift = internal shimmer over time)
    let drift = vec2<f32>(t * 0.010, -t * 0.007);
    let texC = qk * 3.6 + drift;
    let cl   = fbm(texC);                       // cloudy body variation
    let streak = vnoise(vec2<f32>(qk.x * 2.8, qk.y * 7.5) - drift * 1.7);

    // normal perturbation from the cloud field: gentle mineral undulation
    let eN = 0.08;
    let dnX = fbm(texC + vec2<f32>(eN, 0.0)) - cl;
    let dnY = fbm(texC + vec2<f32>(0.0, eN)) - cl;

    var N = normalize(vec3<f32>(qk.x * 0.85 + dnX * 1.1, qk.y * 0.90 + dnY * 1.1, nz + 0.25));

    // key light: warm from upper-left-front; soft wrap for a waxy feel
    let L = normalize(vec3<f32>(-0.48, 0.62, 0.62));
    let ndl = dot(N, L);
    let diff = clamp((ndl + 0.65) / 1.65, 0.0, 1.0);          // wrap-around
    let back = clamp(-ndl * 0.5 + 0.28, 0.0, 1.0);            // lit-through term

    // ---- compose the stone body ---------------------------------------------
    var sc = mix(deepC, midC, diff);                            // diffuse core
    sc = mix(sc, hiC, smoothstep(0.52, 0.90, cl) * cloudA * 0.26);   // milky clouds
    sc += (streak - 0.5) * 0.04 * cloudA;                       // faint fracture streaks

    // subsurface glow: brighter where light shines through toward the camera,
    // strongest on the side away from the key light and near thin edges
    let edgeG = smoothstep(0.25, 0.95, rr);
    sc += hiC * (back * back) * 0.34 * glowA;
    sc += hiC * edgeG * edgeG * 0.16 * glowA;

    // soft specular sheen on the upper dome (polished, not mirrored) — kept
    // tight and dim so it reads as a sheen, never as a blown-out hotspot
    let Hv = normalize(L + vec3<f32>(0.0, 0.0, 1.0));
    let spec = pow(max(dot(N, Hv), 0.0), 64.0);
    sc += vec3<f32>(1.0, 0.985, 0.98) * min(spec, 1.6) * (0.20 + 0.04 * sin(t * 0.33));

    // underside falls off darker: contact with the surface it rests on,
    // biased toward deeper rose so the body keeps mineral chroma at depth
    sc = mix(sc, deepC * 0.92, smoothstep(0.15, -0.85, qk.y) * 0.30);

    // a whisper of sparkle twinkles on the lit upper face only
    if (shimA > 0.0) {
        let cell = floor(qk * 34.0);
        let hS = hash12(cell + 7.7);
        if (hS > 0.985) {
            let tw = pow(max(sin(t * (0.6 + hS) + hS * 40.0), 0.0), 12.0);
            sc += vec3<f32>(1.0, 0.97, 0.98) * tw * shimA * 0.35 * smoothstep(0.4, 0.9, diff);
        }
    }

    // edge treatment: thin bright polish line right at the silhouette reads as
    // a wet/polished rim; keep it faint so the stone stays soft
    sc += hiC * (1.0 - smoothstep(0.86, 1.0, rr)) * 0.045;

    col = mix(col, clamp(sc, vec3<f32>(0.0), vec3<f32>(1.0)), mask);
    col += (hash12(frag.xy) - 0.5) * 0.012; // dither vs banding on smooth bg

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Stone size", min: 0.6, max: 1.5, def: 1.0 },
        super::EffectParam { name: "Tint (cool-warm)", min: -1.0, max: 1.0, def: 0.0 },
        super::EffectParam { name: "Cloudiness", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Shimmer", min: 0.0, max: 1.5, def: 0.6 },
        super::EffectParam { name: "Shadow strength", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glow (translucency)", min: 0.0, max: 2.0, def: 1.0 },
    ],
};