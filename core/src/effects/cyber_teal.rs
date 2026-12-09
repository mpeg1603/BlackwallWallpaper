//! CYBER TEAL — luminous teal signal packets sprint along orthogonal circuit traces;
//! junction nodes pulse on arrival while faint cyan data rain drifts behind.
//! Palette: cyber-teal preset (#090f12 / #26e0c9 / #63d9ff).

pub const EFFECT: super::Effect = super::Effect {
    id: "cyber_teal",
    name: "Cyber Teal",
    description: "Teal circuit pulses racing along a dark PCB grid.",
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

    let speed  = clamp(u.p0.x, 0.1, 3.0);   // packet speed
    let dens   = clamp(u.p0.y, 4.0, 28.0);  // trace grid density
    let flash  = clamp(u.p0.z, 0.0, 2.0);   // node flash intensity
    let rain_a = clamp(u.p0.w, 0.0, 1.0);   // background data-rain amount

    let bg    = vec3<f32>(0.030, 0.055, 0.070); // #090f12
    let board = vec3<f32>(0.075, 0.120, 0.145);
    let teal  = vec3<f32>(0.149, 0.878, 0.788); // #26e0c9
    let cyan  = vec3<f32>(0.388, 0.851, 1.000); // #63d9ff

    var col = bg + board * 0.25 * (0.6 + 0.4 * sin(p.y * 3.0));

    // orthogonal circuit traces with gaps
    let g = p * dens;
    let cell = floor(g);
    let f = fract(g) - 0.5;
    let row_h = hash12(vec2<f32>(cell.x, 3.1));
    let col_v = hash12(vec2<f32>(7.7, cell.y));
    var trace = 0.0;
    if (row_h > 0.45) { trace += smoothstep(0.06, 0.02, abs(f.y)); }
    if (col_v > 0.55) { trace += smoothstep(0.06, 0.02, abs(f.x)); }
    col += teal * trace * 0.10;

    // signal packets: bright dashes traveling rows/columns
    let ph_row = fract(t * speed * (0.25 + 0.18 * hash12(cell)) + row_h);
    if (row_h > 0.45) {
        let dx = abs(f.x - (ph_row - 0.5) * 1.6);
        if (abs(f.y) < 0.05 && dx < 0.18) {
            col += mix(teal, vec3<f32>(1.0), 0.4) * smoothstep(0.18, 0.0, dx) * (0.8 + 0.4 * flash);
        }
    }
    let ph_col = fract(t * speed * (0.22 + 0.16 * hash12(cell + 5.0)) + col_v);
    if (col_v > 0.55) {
        let dy = abs(f.y - (ph_col - 0.5) * 1.6);
        if (abs(f.x) < 0.05 && dy < 0.18) {
            col += cyan * smoothstep(0.18, 0.0, dy) * 0.9;
        }
    }

    // junction nodes pulse where a row meets a column
    if (row_h > 0.45 && col_v > 0.55) {
        let pulse = pow(max(sin(t * speed * 2.0 + cell.x * 1.3 + cell.y * 0.7), 0.0), 12.0);
        col += teal * exp(-length(f) * 9.0) * (0.15 + flash * pulse);
    }

    // faint far-background data rain columns
    if (rain_a > 0.02) {
        let rc = floor(p * vec2<f32>(dens * 0.7, dens * 0.16));
        let rh = hash12(vec2<f32>(rc.x, 1.3));
        let drop = fract(p.y * 0.16 + t * (0.1 + rh * 0.2) + rh);
        col += cyan * smoothstep(0.9, 1.0, drop) * rain_a * 0.10;
    }

    col *= smoothstep(2.6, 0.85, length(p * vec2<f32>(0.8, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Packet speed", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Grid density", min: 4.0, max: 28.0, def: 11.0 },
        super::EffectParam { name: "Node flash", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Data rain", min: 0.0, max: 1.0, def: 0.5 },
    ],
};
