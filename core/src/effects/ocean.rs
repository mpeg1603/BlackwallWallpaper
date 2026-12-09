//! NIGHT OCEAN SHIMMER — moonlit water at night: dark rolling swells with a
//! glittering specular path under the moon and sparse star pinpoints above.

pub const EFFECT: super::Effect = super::Effect {
    id: "ocean",
    name: "Night Ocean",
    description: "Moonlit ocean shimmer with a glitter path and calm rolling swells.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=wave choppiness y=glitter amount z=moon height w=coolness
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p); let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash12(i), hash12(i + vec2<f32>(1,0)), f2.x),
               mix(hash12(i + vec2<f32>(0,1)), hash12(i + vec2<f32>(1,1)), f2.x), f2.y);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    // screen space: y up [-1,1], horizon around y=-0.15
    var p = (2.0 * frag.xy - res) / res.y;
    p.y *= -1.0;                              // flip so +y is up on screen
    let t = u.time;

    let choppy  = clamp(u.p0.x, 0.0, 2.0);
    let glitter = clamp(u.p0.y, 0.0, 2.0);
    let moon_h  = clamp(u.p0.z, 0.1, 1.5);

    let horizon = -0.18;
    var col: vec3<f32>;

    if (p.y > horizon) {
        // ---------------- sky ----------------
        let h = (p.y - horizon) / (1.0 - horizon);          // 0 at horizon, 1 top
        col = mix(vec3<f32>(0.03, 0.045, 0.08), vec3<f32>(0.005, 0.008, 0.02), pow(h, 0.7));

        // stars: sparse pinpoints with slow twinkle
        let sg = p * vec2<f32>(60.0, 40.0);
        let sh = hash12(floor(sg));
        if (sh > 0.985) {
            let d = length(fract(sg) - 0.5);
            let tw = 0.6 + 0.4 * sin(t * (1.0 + sh * 3.0) + sh * 40.0);
            col += vec3<f32>(0.8, 0.85, 1.0) * smoothstep(0.12, 0.0, d) * tw * (1.0 - h * 0.4);
        }

        // moon: soft disc + halo, position driven by param
        let moon_pos = vec2<f32>(0.35, horizon + 0.25 + moon_h * 0.35);
        let md = length((p - moon_pos) * vec2<f32>(1.0, 1.0));
        col += vec3<f32>(0.9, 0.92, 1.0) * smoothstep(0.055, 0.045, md);          // disc
        col += vec3<f32>(0.5, 0.6, 0.9) * exp(-md * 9.0) * 0.25;                  // halo

        // thin drifting cloud wisps near horizon catching moonlight
        let cl = vnoise(vec2<f32>(p.x * 2.0 + t * 0.02, p.y * 6.0)) * vnoise(vec2<f32>(p.x * 5.0 - t * 0.01, p.y * 9.0));
        col += vec3<f32>(0.25, 0.3, 0.4) * smoothstep(0.25, 0.6, cl) * (1.0 - h) * 0.18;

    } else {
        // ---------------- water ----------------
        let depth = horizon - p.y;                            // 0 at horizon -> grows downward
        let persp = 1.0 / (depth + 0.08);                     // perspective compression

        // rolling swells: layered noise scrolling toward viewer, compressed by depth
        let flow = t * (0.25 + choppy * 0.35);
        let w1 = vnoise(vec2<f32>(p.x * persp * 1.6, persp * 2.2 - flow));
        let w2 = vnoise(vec2<f32>(p.x * persp * 4.0 + 7.0, persp * 5.0 - flow * 1.4));
        let swell = w1 * 0.65 + w2 * 0.35;

        // base water: nearly black with faint deep-blue variation
        col = mix(vec3<f32>(0.004, 0.010, 0.020), vec3<f32>(0.010, 0.028, 0.050), swell * (0.3 + depth));

        // moon reflection column: x centered under the moon, widening with depth
        let refl_x = 0.35;
        let col_width = 0.06 + depth * 0.5;
        let in_col = exp(-pow((p.x - refl_x) / col_width, 2.0));

        // glitter: high-frequency sparkles that only exist inside the reflection column
        let gg = vec2<f32>(p.x * persp * 22.0, persp * 9.0 - flow * 2.0);
        let gh = hash12(floor(gg) + floor(t * 8.0) * 0.37);   // re-randomized ~8x/sec = twinkle
        let spark = step(0.93, gh) * smoothstep(0.5, 0.1, length(fract(gg) - 0.5));

        col += vec3<f32>(0.75, 0.82, 1.0) * in_col * (swell * 0.35 + spark * glitter * 1.4);
        // soft steady glow line right at the horizon under the moon
        col += vec3<f32>(0.5, 0.6, 0.85) * exp(-depth * 40.0) * in_col * 0.6;

        // foam-less dark foreground: darken bottom slightly for depth
        col *= mix(1.0, 0.75, smoothstep(0.3, 1.2, depth));
    }

    // coolness bias + vignette + dither
    let cool = clamp(u.p0.w, -1.0, 1.0) * 0.5;
    col *= vec3<f32>(1.0 - cool * 0.15, 1.0, 1.0 + cool * 0.1);
    let pp = (2.0 * frag.xy - res) / res.y;
    col *= clamp(1.0 - 0.3 * dot(pp * 0.4, pp * 0.4), 0.0, 1.0);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Wave choppiness", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Glitter", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Moon height", min: 0.1, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Coolness", min: -1.0, max: 1.0, def: 0.3 },
    ],
};