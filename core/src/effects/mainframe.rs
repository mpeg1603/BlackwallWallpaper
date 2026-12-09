//! MAINFRAME — a dark circuit-board substrate with orthogonal glowing traces and
//! bright data packets pulsing along them. Occasional chip packages sit under the
//! wiring; everything is procedural line/grid math on normalized coordinates.

pub const EFFECT: super::Effect = super::Effect {
    id: "mainframe",
    name: "Mainframe",
    description: "Circuit-board traces with data packets pulsing along the wiring.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=trace density y=pulse rate z=glow w=hue (0 red..1 cyan)
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;   // y [-1,1], x aspect-scaled
    let t = u.time;

    let density = clamp(u.p0.x, 6.0, 48.0);  // cells across the height
    let pulse_k = clamp(u.p0.y, 0.0, 3.0);   // packet speed/rate multiplier
    let glow    = max(u.p0.z, 0.05);
    let hue     = clamp(u.p0.w, 0.0, 1.0);

    let accent = mix(vec3<f32>(1.0, 0.16, 0.12), vec3<f32>(0.10, 0.85, 1.0), hue);
    let accent_dim = accent * 0.34;

    // ---- substrate grid ----
    let cs = density / 6.0;                       // cells per normalized unit-ish
    let g = p * cs;
    let cell = floor(g);
    let f = fract(g) - 0.5;                       // [-0.5,0.5] local

    let h_dir  = hash12(cell + vec2<f32>(7.3, 1.9));   // trace orientation per cell
    let h_off  = hash12(cell * 1.7 + 13.1);            // lateral offset of the trace
    let h_live = hash12(cell * 0.9 + 29.7);            // does this cell carry a live packet?

    // Trace runs horizontally (dir<0.5) or vertically, offset within the cell.
    var trace_d = 9.9;                                // distance to trace centerline
    if (h_dir < 0.5) {
        trace_d = abs(f.y - (h_off - 0.5) * 0.34);
    } else {
        trace_d = abs(f.x - (h_off - 0.5) * 0.34);
    }

    // thin copper trace with soft halo
    let core_w = 0.030;
    var col = vec3<f32>(0.008, 0.011, 0.020);         // dark PCB base
    // faint substrate weave
    col += vec3<f32>(0.012, 0.014, 0.020) * (0.5 + 0.5 * sin(cell.x * 2.1) * sin(cell.y * 1.7));

    let trace_line = smoothstep(core_w * 2.6, core_w * 0.4, trace_d);
    let trace_halo = exp(-trace_d * 26.0) * 0.8;
    col += accent_dim * (trace_line + trace_halo) * mix(0.35, 1.0, h_live);

    // ---- data packets: bright dots traveling along live traces ----
    if (h_live > 0.62 && pulse_k > 0.0) {
        let speed = mix(0.5, 1.6, hash12(cell * 3.3)) * pulse_k;
        let pos = fract(t * speed + h_off * 7.0);     // 0..1 along the cell axis
        var d_pos = 9.9;
        if (h_dir < 0.5) {
            d_pos = abs(f.x - (pos - 0.5)) ;          // traveling across x within the row
            d_pos = max(d_pos, trace_d * 6.0);        // keep it on the trace line
        } else {
            d_pos = abs(f.y - (pos - 0.5));
            d_pos = max(d_pos, trace_d * 6.0);
        }
        let pkt = exp(-d_pos * d_pos * 240.0);
        col += mix(accent, vec3<f32>(1.0), 0.55) * pkt * glow * 2.2;
    }

    // ---- occasional chip packages (dark squares with pin glow) ----
    let chip_grid = p * cs * 0.34;
    let chip_cell = floor(chip_grid);
    let ch = hash12(chip_cell + vec2<f32>(3.1, 8.8));
    if (ch > 0.86) {
        let cf = fract(chip_grid) - 0.5;
        let in_chip = step(abs(cf.x), 0.30) * step(abs(cf.y), 0.22);
        col = mix(col, vec3<f32>(0.018, 0.020, 0.026), in_chip);
        // pins: dotted glow along chip edges
        let pin_row = smoothstep(0.02, 0.0, abs(abs(cf.y) - 0.22)) * step(abs(cf.x), 0.30);
        let pin_dots = 0.5 + 0.5 * sin(cf.x * 140.0);
        col += accent_dim * pin_row * pin_dots * glow * (0.6 + 0.4 * sin(t * 2.0 + ch * 40.0));
    }

    // vignette + grain
    let vig = smoothstep(2.4, 0.7, length(p * vec2<f32>(0.8, 1.0)));
    col *= mix(0.5, 1.0, vig) * glow;
    col += (hash12(frag.xy + fract(t)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Trace density", min: 6.0, max: 48.0, def: 20.0 },
        super::EffectParam { name: "Pulse rate", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Glow", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Hue (red-cyan)", min: 0.0, max: 1.0, def: 0.72 },
    ],
};
