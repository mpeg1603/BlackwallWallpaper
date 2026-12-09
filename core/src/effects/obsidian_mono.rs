//! OBSIDIAN MONO — dark volcanic glass broken into slow-drifting shards; crack
//! edges glint silver as light bands travel across, fog wisps gather low.
//! Palette: obsidian-mono preset (#0c0d0f / #c8d1da / #828c98).

pub const EFFECT: super::Effect = super::Effect {
    id: "obsidian_mono",
    name: "Obsidian Mono",
    description: "Monochrome obsidian glass shards with glinting cracks.",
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
    let t = u.time;

    let shardS = clamp(u.p0.x, 0.1, 3.0);
    let glintA = clamp(u.p0.y, 0.0, 2.5);
    let dep    = clamp(u.p0.z, 0.2, 2.0);
    let fogA   = clamp(u.p0.w, 0.0, 1.0);

    let obs   = vec3<f32>(0.047, 0.051, 0.059); // #0c0d0f
    let slate = vec3<f32>(0.098, 0.110, 0.125);
    let silv  = vec3<f32>(0.784, 0.820, 0.855); // #c8d1da

    var col = obs;

    // slow voronoi glass shards: nearest/second-nearest distance gives edges
    let gscale = 5.0;
    let gp = p * gscale + vec2<f32>(sin(t * shardS * 0.05), cos(t * shardS * 0.04)) * 0.6;
    let gc = floor(gp);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let c2 = gc + vec2<f32>(f32(ox), f32(oy));
            let hh = hash12(c2);
            let sp = vec2<f32>(hash11(hh * 91.0), hash11(hh * 47.0));
            let d = length(c2 + sp - gp);
            if (d < d1) { d2 = d1; d1 = d; } else { if (d < d2) { d2 = d; } }
        }
    }

    // shard faces: per-cell tonal variation
    let face_h = hash12(gc);
    col += slate * (0.3 + 0.7 * face_h) * 0.25 * dep * smoothstep(0.8, 0.1, d1);

    // crack edges glint as the field slowly drifts
    let edge = d2 - d1;
    let glint_phase = sin(face_h * 40.0 + t * shardS * 0.7);
    col += silv * smoothstep(0.06, 0.0, edge) * (0.25 + 0.75 * max(glint_phase, 0.0)) * glintA * 0.5;

    // travelling light band across the glass
    let band = sin((p.x * 0.8 - p.y * 0.6) * 1.8 - t * shardS * 0.4);
    col += silv * pow(max(band, 0.0), 20.0) * glintA * 0.30;

    // grey fog wisps low in the frame
    if (fogA > 0.05) {
        let fn_ = sin(p.x * 2.0 + t * 0.1) * cos(p.y * 3.0 - t * 0.07);
        col += slate * fogA * pow(max(fn_, 0.0), 2.0) * smoothstep(0.4, -1.0, p.y) * 0.5;
    }

    col += vec3<f32>(hash12(frag.xy * 0.8 + fract(t))) * 0.02; // fine mono grain

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Shard drift", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Crack glint", min: 0.0, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Glass depth", min: 0.2, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Low fog", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
