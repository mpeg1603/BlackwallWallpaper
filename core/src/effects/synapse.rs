//! SYNAPSE — a neural node network floating in dark space: cells hold nodes that
//! pulse in staggered rhythm, nearest neighbours are linked by faint synapse
//! filaments, and activity waves travel along the links. The whole mesh drifts.
//!
//! NOTE: wires are drawn as unions of small glow discs sampled along each link
//! (lerp positions), NOT via point-to-segment projection math — that pattern
//! miscompiled to a zero baseline on this naga stack during development, so we
//! keep the provably-working disc-accumulation form here.

pub const EFFECT: super::Effect = super::Effect {
    id: "synapse",
    name: "Synapse Network",
    description: "Pulsing neuron-like node mesh with signals traveling along synapses.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=node density y=pulse rate z=link visibility w=glow
    p1: vec4<f32>, // x=hue (0 violet..1 cyan)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    // slow global drift of the whole tissue
    p += vec2<f32>(sin(u.time * 0.05), cos(u.time * 0.04)) * 0.12;

    let t = u.time;
    let density = clamp(u.p0.x, 3.0, 12.0);   // cells across the height-ish
    let prate   = clamp(u.p0.y, 0.0, 3.0);
    let link_k  = clamp(u.p0.z, 0.0, 1.5);
    let glowk   = max(u.p0.w, 0.1);
    let hue     = clamp(u.p1.x, 0.0, 1.0);

    let c_accent = mix(vec3<f32>(0.65, 0.25, 1.0), vec3<f32>(0.15, 0.85, 1.0), hue);
    let c_hot    = mix(vec3<f32>(1.0, 0.45, 0.95), vec3<f32>(0.6, 1.0, 0.95), hue);

    var col = vec3<f32>(0.006, 0.005, 0.012);

    // ---- nodes on a jittered grid: check the 3x3 neighbourhood for connections ----
    let gs = 2.4 / density;               // world units per cell (density ~ cells across height)
    let g = p / gs;
    let base = floor(g);

    var node_sum = vec3<f32>(0.0);        // additive light accumulation (no sorting needed)

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let cell = base + vec2<f32>(f32(ox), f32(oy));
            // node position inside its cell (deterministic jitter)
            let h1 = hash12(cell * 1.31 + 4.7);
            let h2 = hash12(cell * 2.17 + 9.3);

            // link presence masks (multiplicative — no early-outs in this loop)
            let cell_alive = step(0.25, h1);
            let is_right_or_up = select(0.0, 1.0, (ox == 1 && oy == 0) || (ox == 0 && oy == 1));

            if (cell_alive > 0.5) {
                let np = (cell + vec2<f32>(0.2 + 0.6 * h1, 0.2 + 0.6 * h2)) * gs;

                // node pulse: staggered sine bursts
                let ph = hash12(cell) * 6.28318;
                let burst = pow(max(sin(t * prate * mix(0.6, 1.4, hash12(cell * 3.7)) + ph), 0.0), 6.0);

                // node body: bright core + soft soma halo
                let d = length(p - np);
                let rad = gs * mix(0.05, 0.10, hash12(cell * 5.1));
                node_sum += c_accent * exp(-pow(d / rad, 2.0)) * (0.3 + burst * 1.4) * glowk;

                // ---- filament toward the fragment's CENTER cell: union of glow discs ----
                // (this iteration only runs for offsets (1,0)/(0,1), so every right/up
                // neighbour pair gets drawn exactly once: cell <-> base)
                if (is_right_or_up > 0.5) {
                    let bh1 = hash12(base * 1.31 + 4.7);
                    // organic gaps: empty centre node or unlinked pair contribute nothing
                    let pair_keep = step(0.25, bh1)
                        * step(0.42, hash12(cell * 7.7 + vec2<f32>(base.y * 0.31, base.x * 0.17)));

                    if (pair_keep > 0.5) {
                        let np2 = (base + vec2<f32>(0.2 + 0.6 * bh1, 0.2 + 0.6 * hash12(base * 2.17 + 9.3))) * gs;

                        // signal packet position sweeping along the wire when firing
                        let sig_pos = fract(t * prate * 0.55 + hash12(cell) * 3.0);

                        for (var si = 0; si < 20; si++) {
                            let ft = (f32(si) + 0.5) / 20.0;
                            let sp = mix(np, np2, ft);
                            let dsq = dot(p - sp, p - sp);

                            // faint constant filament (discs overlap into a smooth thread)
                            node_sum += c_accent * exp(-dsq * 3800.0) * link_k * 0.24;

                            // traveling signal bump (brighter while the source fires)
                            let bump = exp(-pow((ft - sig_pos) * 6.5, 2.0));
                            node_sum += c_hot * exp(-dsq * 3800.0) * bump * (burst * 1.4 + 0.06);
                        }
                    }
                }
            }
        }
    }

    col += node_sum;

    // background faint membrane texture
    let mem = sin(p.x * 3.0 + t * 0.1) * sin(p.y * 2.6 - t * 0.08);
    col += vec3<f32>(0.004, 0.003, 0.009) * (0.5 + 0.5 * mem);

    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.76, 1.0)));
    col *= mix(0.55, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 210.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Node density", min: 3.0, max: 12.0, def: 6.5 },
        super::EffectParam { name: "Pulse rate", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Synapse visibility", min: 0.0, max: 1.5, def: 0.9 },
        super::EffectParam { name: "Glow", min: 0.2, max: 2.5, def: 1.1 },
        super::EffectParam { name: "Hue (violet-cyan)", min: 0.0, max: 1.0, def: 0.3 },
    ],
};
