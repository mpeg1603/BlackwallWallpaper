//! ORCHID DUSK — luminous ribbons curl and breathe across a dim violet sky
//! above a warm dusk horizon; pollen sparkles drift in the warm air.
//! Palette: orchid-dusk preset (#0e0c12 / #df73ab / #c98ce0).

pub const EFFECT: super::Effect = super::Effect {
    id: "orchid_dusk",
    name: "Orchid Dusk",
    description: "Curling orchid ribbons over a pink-violet horizon.",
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

    let curl   = clamp(u.p0.x, 0.1, 3.0);
    let ribbons= clamp(u.p0.y, 1.0, 5.0);
    let duskA  = clamp(u.p0.z, 0.0, 1.5);
    let polle_ = clamp(u.p0.w, 0.0, 1.0);

    let night = vec3<f32>(0.055, 0.047, 0.071); // #0e0c12
    let pinkO = vec3<f32>(0.875, 0.451, 0.671); // #df73ab
    let violO = vec3<f32>(0.788, 0.549, 0.878); // #c98ce0

    var col = night;

    // horizon dusk: pink low, violet high
    col += mix(pinkO, violO, smoothstep(-0.6, 1.0, p.y)) * duskA
         * (0.10 * smoothstep(1.2, -0.8, abs(p.y + 0.3)));

    // orchid ribbons: double-sine curves curling across the sky
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        if (fi >= ribbons) { break; }
        let yoff = -0.4 + fi * 0.35;
        let ph = t * curl * (0.2 + 0.07 * fi) + fi * 1.9;
        let cy = yoff + sin(p.x * (1.3 + fi * 0.4) + ph) * (0.12 + 0.05 * fi)
               + sin(p.x * 3.1 - ph * 1.3) * 0.04;
        let dy = abs(p.y - cy);
        let ribbon = exp(-dy * (34.0 - fi * 3.0));
        let along = sin(p.x * 0.8 + ph * 0.6) * 0.5 + 0.5;
        col += mix(pinkO, violO, fi / max(ribbons - 1.0, 1.0)) * ribbon * (0.25 + 0.45 * along);
    }

    // pollen sparkles drifting in the warm air
    if (polle_ > 0.05) {
        let pp = p * 8.0 + vec2<f32>(t * 0.05, sin(t * 0.3) * 0.1);
        let cell = floor(pp);
        let h = hash12(cell + 31.0);
        if (h < 0.12 * polle_) {
            let sp = fract(vec2<f32>(hash11(h * 57.0), hash11(h * 23.0)));
            let d = length(fract(pp) - sp);
            col += mix(pinkO, vec3<f32>(1.0, 0.9, 0.8), 0.4) * exp(-d * 30.0)
                 * (0.4 + 0.6 * sin(t * 4.0 + h * 70.0));
        }
    }

    col *= smoothstep(2.6, 0.9, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Ribbon curl", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Ribbon count", min: 1.0, max: 5.0, def: 4.0 },
        super::EffectParam { name: "Dusk glow", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Pollen", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
