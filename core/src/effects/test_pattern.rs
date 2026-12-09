//! Pipeline-validation effect: animated diagonal color bars + moving grid.
//! Exists to prove the engine works end-to-end; not a "real" wallpaper.

pub const EFFECT: super::Effect = super::Effect {
    id: "test",
    name: "Test Pattern",
    description: "Animated bars/grid used for pipeline validation.",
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

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalized coords, y in [-1,1], x aspect-corrected. Ratio-agnostic by design.
    let uv = (2.0 * frag.xy - u.resolution) / u.resolution.y;

    var col = 0.5 + 0.5 * cos(u.time + uv.xyx + vec3<f32>(0.0, 2.0, 4.0));

    // Moving grid lines (width independent of resolution).
    let g = abs(fract(uv * 8.0 + vec2<f32>(u.time * 0.1, 0.0)) - 0.5);
    let line = smoothstep(0.02, 0.0, min(g.x, g.y));
    col = mix(col, vec3<f32>(1.0), line * 0.6);

    // Subtle noise dither to catch banding.
    col += (hash(frag.xy) - 0.5) / 255.0;

    return vec4<f32>(col, 1.0);
}
"#,
    params: &[],
};