//! ROSE QUARTZ — one tumbled rose-quartz stone resting on a pastel-pink
//! backdrop (ref: BlackwallReferences/20.jpg, extrapolated to a single
//! specimen). The silhouette is a low-amplitude noise-lobed disc; the body is
//! shaded as a fake sphere with wrap-around diffuse, soft specular sheen and a
//! back-lit transmission term that reads as subsurface scatter. FBM cloudiness
//! and faint streaks drift slowly inside the volume; an elliptical contact
//! shadow grounds it on the invisible surface below.
//! Palette: pastel pink (#e8c5d8 stone / #f5e6ef backdrop), airy studio light.
//!
//! **Param slots** (engine seeds params[] sequentially into p0.x..p3.w). The v6
//! palette controls are strictly APPENDED after the original six, so every saved
//! state.toml assignment keeps its meaning and needs no layout-version bump
//! (config.rs: "effects that only gained params ... survive"). Slots 10-15 stay
//! unused/zero. All four new defaults reproduce the pre-v6 output bit-exactly:
//! each new term is scaled by a factor that is exactly 0 or 1 at default, and
//! the pass-through paths (mix t=0, *1.0, +vec3(0)) are IEEE identities — so
//! exports taken with sliders untouched do not change by even one LSB.
//!
//!   p0.x Stone size          silhouette radius factor                  [0.6..1.5] def 1.0
//!   p0.y Tint (cool-warm)    lavender-pink <-> peachy blush shift      [-1..+1] def 0.0
//!   p0.z Cloudiness          milky fbm clouds + fracture streaks       [0..2]   def 1.0
//!   p0.w Shimmer             sparkle twinkle amount on the lit face    [0..1.5] def 0.6
//!   p1.x Shadow strength     contact-shadow depth under the stone      [0..2]   def 1.0
//!   p1.y Glow (translucency) INNER back-lit transmission through body [0..2]   def 1.0
//!   p1.z Background hue      v6: ground/haze peach-cream <-> lavender-blue [-1..+1] def 0.0
//!                            Shifts both gradient stops + light pool inside the
//!                            soft-pastel family only (max ~±0.04/channel) — never neon.
//!   p1.w BG brightness       v6: luminance multiplier on the backdrop ONLY [0.3..2] def 1.0
//!                            (gradient, pool, shadow tint and any cast light; the
//!                            stone's own shading is computed separately, untouched).
//!   p2.x Quartz color        v6: milky white-pink <-> saturated rose-magenta [-1..+1] def 0.0
//!                            Luma-pivot saturation + small hue nudge on the three
//!                            body colors; keeps wrap-diffuse/transmission character.
//!   p2.y Outer glow          v6: halo hugging the silhouette + warm caustic pools
//!                            cast on the ground beside the contact shadow (light
//!                            shining THROUGH the stone — distinct from p1.y which
//!                            only brightens the interior). [0..1.5] def 0.0 = off,
//!                            exactly like the shipped effect had no cast light.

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
    p2: vec4<f32>, // x=quartz color  y=outer glow   (z,w reserved → zero)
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

// Chroma edit around the Rec.709 luma pivot: k > 1 saturates, k < 1 washes out.
// k = 1.0 is a bit-exact pass-through (mix with t=1 returns y unchanged), which
// lets palette knobs default to "no-op" without branching.
fn satur(c: vec3<f32>, k: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return mix(vec3<f32>(l), c, k);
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
    // v6 palette controls (all default to the pre-v6 shipped values):
    //   p1.z background hue      -1 peach/cream .. +1 lavender/blue
    //   p1.w background brightness  backdrop luminance multiplier
    //   p2.x quartz color        -1 milky pale .. +1 rich rose-magenta
    //   p2.y outer glow          halo + ground caustic cast by the stone (0 = off)
    let size   = clamp(u.p0.x, 0.6, 1.5);
    let tint   = clamp(u.p0.y, -1.0, 1.0);
    let cloudA = clamp(u.p0.z, 0.0, 2.0);
    let shimA  = clamp(u.p0.w, 0.0, 1.5);
    let shadA  = clamp(u.p1.x, 0.0, 2.0);
    let glowA  = clamp(u.p1.y, 0.0, 2.0);
    let bgHue   = clamp(u.p1.z, -1.0, 1.0);
    let bgBri   = clamp(u.p1.w, 0.3, 2.0);
    let qtzCol  = clamp(u.p2.x, -1.0, 1.0);
    let glowAcc = clamp(u.p2.y, 0.0, 1.5);

    // ---- palette ----------------------------------------------------------
    let coolTint = vec3<f32>(-0.015, -0.010, 0.020);  // toward lavender-pink
    let warmTint = vec3<f32>(0.020, 0.004, -0.012);   // toward peachy blush
    let tintShift = mix(coolTint, warmTint, tint * 0.5 + 0.5) * (abs(tint));

    var deepC   = vec3<f32>(0.741, 0.463, 0.604) + tintShift; // shadowed rose
    var midC    = vec3<f32>(0.895, 0.722, 0.818) + tintShift * 0.6; // dusty rose body
    var hiC     = vec3<f32>(0.980, 0.938, 0.958);      // milky cloud white-pink

    // p2.x "Quartz color": -1 washes the mineral toward milky white-pink (pale
    // rose quartz), +1 deepens it into saturated rose-magenta while keeping the
    // wrap-diffuse / transmission shading that sells the translucency intact —
    // only chroma and hue lean move, never the light rig. qRich/qPale are
    // mutually exclusive halves; at qtzCol = 0 both are exactly zero and every
    // mix/satur below degenerates to a bit-exact identity on the shipped palette.
    let qRich = max(qtzCol, 0.0);   // saturated-direction amount
    let qPale = max(-qtzCol, 0.0);  // milky-direction amount
    let magNudge = vec3<f32>(0.055, -0.024, 0.014) * qRich; // rose -> magenta-red lean
    let milkC   = vec3<f32>(0.968, 0.944, 0.952);           // milky wash target
    deepC = mix(satur(deepC + magNudge * 1.20, 1.0 + 0.42 * qRich), milkC, 0.20 * qPale);
    midC  = mix(satur(midC  + magNudge,        1.0 + 0.42 * qRich), milkC, 0.38 * qPale);
    hiC   = satur(hiC + magNudge * 0.35, 1.0 + 0.22 * qRich) * (1.0 - 0.05 * qPale);

    // ---- backdrop: clean pastel gradient (#f5e6ef family) ------------------
    // v6 p1.z "Background hue": -1 slides the ground toward warm peach/cream,
    // +1 toward cool lavender-blue. Scaled by |h| so 0 is the exact shipped
    // gradient; endpoints stay within ±0.042/channel — a pastel detour, never neon.
    let bgWarm = vec3<f32>(0.042, 0.012, -0.030);   // toward peach/cream
    let bgCool = vec3<f32>(-0.024, -0.010, 0.038);  // toward lavender-blue
    let bgTint = mix(bgWarm, bgCool, bgHue * 0.5 + 0.5) * abs(bgHue);
    var col = mix(vec3<f32>(0.962, 0.900, 0.934) + bgTint,
                  vec3<f32>(0.893, 0.792, 0.851) + bgTint * 1.25, // deeper ground takes more shift
                  smoothstep(-1.05, 0.55, -p.y));
    // soft pool of light behind the stone keeps it airy and makes it pop
    col += (vec3<f32>(0.024) + bgTint * 0.5)
         * exp(-dot(p - vec2<f32>(0.0, 0.16), p - vec2<f32>(0.0, 0.16)) * 1.4);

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
        // shadow core rides the background hue so the ground family stays coherent
        col = mix(col, vec3<f32>(0.80, 0.71, 0.77) + bgTint * 0.8, clamp(core, 0.0, 0.35) * 0.45);
    }

    // ---- v6 p2.y "Outer glow": light the stone CASTS onto its surroundings ---
    // Distinct from p1.y (which only brightens the interior): this adds a soft
    // halo hugging the tumbled silhouette plus warm caustic pools on the ground
    // beside the contact shadow — key light shining *through* the quartz and
    // landing on the surface below, offset to the lower-right (the key comes
    // from upper-left). Tints ride the stone's own palette so Quartz-color and
    // Background-hue edits stay coherent. Default 0 adds nothing at all: the
    // shipped effect had no cast light, so exports are unchanged until moved.
    if (glowAcc > 0.0) {
        let haloC = mix(hiC, midC, 0.45);                    // warm rose-white
        let dOut = max(rr - 1.0, 0.0);                       // 0 at the silhouette edge
        col += haloC * exp(-dOut * dOut * 30.0) * (glowAcc * 0.22);
        // caustic: two overlapping flattened ellipses hugging the ground line
        let gy  = ctr.y - R * 0.98;
        let u1x = (p.x - (ctr.x + R * 0.34)) / (R * 0.44);   // explicit squares — pow()
        let u1y = (p.y - gy) / (R * 0.15);                   // with negative bases is
        let e1  = u1x * u1x + u1y * u1y;                     // undefined in WGSL
        let u2x = (p.x - (ctr.x + R * 0.64)) / (R * 0.30);
        let u2y = (p.y - (gy + R * 0.05)) / (R * 0.11);
        let e2  = u2x * u2x + u2y * u2y;
        col += mix(hiC, deepC, 0.25) * (exp(-e1 * 2.6) * 0.7 + exp(-e2 * 3.0) * 0.45)
             * (glowAcc * 0.34);
    }

    // v6 p1.w "BG brightness": one clean multiplier over the whole non-stone
    // backdrop (gradient, pool, shadow, cast light). Default 1.0 is an exact
    // IEEE pass-through; stone shading below never sees this factor.
    col *= bgBri;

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
    // a wet/polished rim; keep it faint so the stone stays soft. (v6) Outer glow
    // tightens this line a touch too, tying halo and body together — 0 = shipped.
    sc += hiC * (1.0 - smoothstep(0.86, 1.0, rr)) * (0.045 + 0.045 * glowAcc);

    col = mix(col, clamp(sc, vec3<f32>(0.0), vec3<f32>(1.0)), mask);
    col += (hash12(frag.xy) - 0.5) * 0.012; // dither vs banding on smooth bg

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        // slots 0-5: frozen originals — names/ranges/defaults must not change so
        // saved state.toml assignments survive the upgrade untouched.
        super::EffectParam { name: "Stone size", min: 0.6, max: 1.5, def: 1.0 },          // p0.x
        super::EffectParam { name: "Tint (cool-warm)", min: -1.0, max: 1.0, def: 0.0 },   // p0.y
        super::EffectParam { name: "Cloudiness", min: 0.0, max: 2.0, def: 1.0 },          // p0.z
        super::EffectParam { name: "Shimmer", min: 0.0, max: 1.5, def: 0.6 },             // p0.w
        super::EffectParam { name: "Shadow strength", min: 0.0, max: 2.0, def: 1.0 },     // p1.x
        super::EffectParam { name: "Glow (translucency)", min: 0.0, max: 2.0, def: 1.0 }, // p1.y inner only
        // slots 6-9: v6 palette additions (appended — see slot map in the module doc).
        super::EffectParam { name: "Background hue", min: -1.0, max: 1.0, def: 0.0 },     // p1.z peach <-> lavender
        super::EffectParam { name: "BG brightness", min: 0.3, max: 2.0, def: 1.0 },       // p1.w backdrop luminance mult
        super::EffectParam { name: "Quartz color", min: -1.0, max: 1.0, def: 0.0 },       // p2.x pale <-> rich magenta-rose
        super::EffectParam { name: "Outer glow", min: 0.0, max: 1.5, def: 0.0 },          // p2.y halo + caustic; 0 = off
    ],
};