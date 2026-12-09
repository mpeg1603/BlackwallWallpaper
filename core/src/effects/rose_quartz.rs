//! ROSE QUARTZ — a faceted mineral surface; each facet catches pink or violet
//! light as the illumination slowly orbits, seams glimmer faintly.
//! Palette: rose-quartz preset (#0b0810 / #f062a8 / #d682f0).

pub const EFFECT: super::Effect = super::Effect {
    id: "rose_quartz",
    name: "Rose Quartz",
    description: "Faceted crystal field glowing rose-violet with internal light.",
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

    let dens  = clamp(u.p0.x, 2.0, 18.0);
    let orb   = clamp(u.p0.y, 0.0, 3.0);
    let seamA = clamp(u.p0.z, 0.0, 1.5);
    let dep   = clamp(u.p0.w, 0.2, 2.0);

    let base = vec3<f32>(0.043, 0.031, 0.063); // #0b0810
    let rose = vec3<f32>(0.941, 0.384, 0.659); // #f062a8
    let viol = vec3<f32>(0.839, 0.510, 0.941); // #d682f0

    var col = base;

    // rose-quartz geode: voronoi crystal grains — one 3x3 pass yields each
    // grain's distance, its neighbour seam (d2-d1) and a stable per-grain hash
    let gp = p * dens + vec2<f32>(sin(t * 0.04), cos(t * 0.033)) * 0.5;
    let gc = floor(gp);
    var d1 = 8.0;
    var d2 = 8.0;
    var nh = 0.0; // hash of the nearest grain
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let c2 = gc + vec2<f32>(f32(ox), f32(oy));
            let hh = hash12(c2);
            let sp = vec2<f32>(hash11(hh * 91.0), hash11(hh * 47.0));
            let d = length(c2 + sp - gp);
            if (d < d1) { d2 = d1; d1 = d; nh = hh; } else { if (d < d2) { d2 = d; } }
        }
    }

    // per-grain tint plus a facet axis radiating from the grain centre; each
    // crystal catches the orbiting light on one side only. NOTE: no normalize()
    // here — the raw vector can pass through zero and normalization would blow
    // up into per-pixel noise; the clamped dot is smooth everywhere instead.
    let tint = mix(rose, viol, fract(nh * 7.31));
    let fcg = fract(gp);
    let rtilt = vec2<f32>(hash11(nh * 13.0) - 0.5, hash11(nh * 29.0) - 0.5) * 0.6;
    let ang = t * orb * 0.4 + nh * 6.28;
    let light = vec2<f32>(cos(ang), sin(ang));
    let face = clamp(0.5 + 1.3 * dot(fcg - 0.5 + rtilt, light), 0.0, 1.0);

    // grain bodies fade toward their seams so tonal jumps between grains stay soft
    let body_fade = smoothstep(0.52, 0.16, d1);
    col += tint * (0.30 + 0.70 * face) * body_fade * (0.09 + 0.08 * dep);

    // seam lines where grains meet: pale glimmer modulated by facet facing
    let edge = d2 - d1;
    col += mix(rose, vec3<f32>(1.0), 0.55) * smoothstep(0.06, 0.0, edge)
         * seamA * (0.20 + 0.80 * face) * 0.45;

    // travelling sheen band across the whole field
    let sweep = sin((p.x + p.y) * 1.5 - t * orb * 0.6);
    col += viol * pow(max(sweep, 0.0), 8.0) * 0.05;

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Facet density", min: 2.0, max: 18.0, def: 7.0 },
        super::EffectParam { name: "Light orbit", min: 0.0, max: 3.0, def: 0.8 },
        super::EffectParam { name: "Seam glimmer", min: 0.0, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Internal depth", min: 0.2, max: 2.0, def: 1.0 },
    ],
};
