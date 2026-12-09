//! SUNSET SYNTH — a banded magenta-orange sun sinks behind a neon horizon
//! while the perspective grid scrolls toward you; god rays fan upward,
//! stars prickling the upper sky. Palette: sunset-synth (#120b21 / #ff3fa4 / #ff9c6b).

pub const EFFECT: super::Effect = super::Effect {
    id: "sunset_synth",
    name: "Sunset Synth",
    description: "Banded synthwave sun over a scrolling perspective grid.",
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

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up
    let t = u.time;

    let scroll = clamp(u.p0.x, 0.1, 3.0);
    let sunS   = clamp(u.p0.y, 0.2, 2.5);
    let rays   = clamp(u.p0.z, 0.0, 2.0);
    let stars_ = clamp(u.p0.w, 0.0, 1.0);

    let night = vec3<f32>(0.071, 0.043, 0.129); // #120b21
    let hotP  = vec3<f32>(1.0, 0.247, 0.643);   // #ff3fa4
    let orng  = vec3<f32>(1.0, 0.612, 0.420);   // #ff9c6b

    // burning horizon sky
    var col = mix(night, hotP * 0.35, smoothstep(0.9, -0.3, p.y));
    col += orng * 0.15 * exp(-abs(p.y + 0.22) * 6.0);

    // banded synthwave sun: gaps widen toward the disc bottom
    let sc = vec2<f32>(0.0, -0.18);
    let sd = length(p - sc);
    let disc = smoothstep(0.42, 0.40, sd);
    let band_y = (p.y - (sc.y - 0.42)) / 0.84; // 0 top .. ~1 bottom of disc
    let gap_w = mix(0.0, 0.55, clamp(-band_y + 0.55, 0.0, 1.0));
    let gaps = step(fract(band_y * 9.0 - t * scroll * 0.15), gap_w);
    var sun_on = disc;
    if (band_y < 0.62) { sun_on = disc * (1.0 - gaps); }
    col += mix(orng, hotP, smoothstep(0.0, 0.4, sd)) * sun_on * sunS;
    col += hotP * exp(-sd * 3.0) * sunS * 0.35;

    // perspective grid scrolling toward the viewer below the horizon
    if (p.y < -0.24) {
        let dep = (-0.24 - p.y);
        let persp = 1.0 / max(dep, 0.02);
        let gx = p.x * persp * 0.6;
        let gy = persp * 1.2 - t * scroll * 0.5;
        let line = smoothstep(0.94, 1.0, max(cos(gx * 3.14159), cos(gy * 3.14159)));
        col += hotP * line * sunS * smoothstep(0.0, 0.25, dep)
             * (1.0 - smoothstep(0.3, 2.0, dep)) * 1.4;
    }

    // god rays fanning up from behind the sun
    let ang = atan2(p.x - sc.x, max(p.y - sc.y, 0.05));
    let ray = pow(max(sin(ang * 14.0 + t * 0.1), 0.0), 8.0);
    col += orng * ray * rays * smoothstep(-0.2, 0.6, p.y) * exp(-sd * 1.6) * 0.3;

    // stars in the upper sky
    if (stars_ > 0.05) {
        let stc = floor(p * 18.0);
        let sh = hash12(stc + 55.0);
        if (sh > 0.96) {
            col += vec3<f32>(0.9, 0.8, 1.0) * exp(-length(fract(p * 18.0) - 0.5) * 26.0)
                 * stars_ * smoothstep(0.2, 0.9, p.y) * (0.4 + 0.6 * sin(t * 2.5 + sh * 60.0));
        }
    }

    col *= smoothstep(2.7, 0.9, length(p * vec2<f32>(0.78, 1.0))) * 0.35 + 0.65;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Grid scroll", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Sun intensity", min: 0.2, max: 2.5, def: 1.2 },
        super::EffectParam { name: "God rays", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Stars", min: 0.0, max: 1.0, def: 0.6 },
    ],
};
