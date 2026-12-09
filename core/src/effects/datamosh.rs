//! DATA MOSH — compressed-video corruption as a wallpaper: the screen is cut
//! into blocks that shear, slide and smear chroma against each other. The
//! "source" under the mosh is a slow neon gradient field re-evaluated at each
//! block's displaced coordinate (single-pass, no framebuffer feedback).

pub const EFFECT: super::Effect = super::Effect {
    id: "datamosh",
    name: "Data Mosh",
    description: "Blocky compression-corruption mosh sliding neon fields into smeared shards.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=block size y=mosh rate z=displacement w=color bleed
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// The smooth "source video": drifting neon gradient bands.
fn source(q: vec2<f32>, t: f32) -> vec3<f32> {
    var c = vec3<f32>(0.015, 0.010, 0.030);
    let b1 = sin(q.x * 1.7 + t * 0.21) + sin(q.y * 2.3 - t * 0.17);
    let b2 = sin((q.x + q.y) * 1.3 - t * 0.11);
    c += vec3<f32>(0.85, 0.10, 0.45) * smoothstep(0.2, 1.6, b1);            // magenta field
    c += vec3<f32>(0.05, 0.65, 0.95) * smoothstep(0.3, 1.7, b2);            // cyan field
    c += vec3<f32>(1.00, 0.55, 0.10) * pow(max(sin(q.x * 0.8 - q.y * 1.1 + t * 0.13), 0.0), 6.0); // amber seam
    return c;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time;

    let bsize  = clamp(u.p0.x, 8.0, 96.0);   // blocks across the height
    let mrate  = clamp(u.p0.y, 0.0, 3.0);    // how often blocks re-roll / shove
    let mdisp  = clamp(u.p0.z, 0.0, 1.0);    // displacement strength
    let cbleed = clamp(u.p0.w, 0.0, 1.0);    // chroma separation amount

    // ---- block grid + per-block time slice (mosh re-rolls in steps) ----
    let slot_t = floor(t * mix(0.4, 2.4, mrate / 3.0));
    let bg = p * bsize;
    let block = floor(bg);

    let h1 = hash12(block + vec2<f32>(slot_t * 0.017, 3.3));
    let h2 = hash12(block * 1.9 + vec2<f32>(7.1, slot_t * 0.023));
    let h3 = hash12(block * 0.7 + 19.4);

    // Most blocks idle; a fraction shear/slide hard each slice (rate-scaled).
    let is_active = step(1.0 - 0.28 * clamp(mrate, 0.15, 3.0), h1);
    var off = vec2<f32>(0.0);
    if (is_active > 0.5) {
        off.x = (h2 - 0.5) * 2.4 * mdisp;             // horizontal shove in block units
        off.y = (h3 - 0.5) * 0.5 * mdisp;             // slight vertical drag
    }

    // Displaced sample position back to screen space, then to source coords.
    // shove in normalized-screen units so shards actually detach from the grid
    var sp = p + off * mix(0.05, 0.34, mdisp);

    // Macroblock edge darkening sells the "codec grid" look on shoved blocks.
    let local = fract(bg) - 0.5;
    var col = source(sp * 3.4 + 3.7, t);

    if (is_active > 0.5) {
        // chroma bleed: re-evaluate R/B at offset coords for smeared fringes
        let rC = source((sp + vec2<f32>(0.02 * cbleed, 0.0)) * 3.4 + 3.7, t).r;
        let bC = source((sp - vec2<f32>(0.02 * cbleed, 0.0)) * 3.4 + 3.7, t).b;
        col = vec3<f32>(mix(col.r, rC, 0.8), col.g, mix(col.b, bC, 0.8));

        // block edge artifact lines
        let edge = smoothstep(0.46, 0.5, max(abs(local.x), abs(local.y)));
        col *= 1.0 - edge * 0.65;
        // occasional fully-collapsed block: flat smear of its average tint
        if (h3 > 0.93) {
            let avg = source((block + 0.5) / bsize * 3.4 + 3.7, t);
            col = mix(col, avg * 0.6 + vec3<f32>(0.04), 0.75);
        }
    }

    // constant macroblock seams: the codec grid is always visible, calm or not
    let seam_x = smoothstep(0.47, 0.5, abs(local.x));
    let seam_y = smoothstep(0.47, 0.5, abs(local.y));
    let calm_seam = select(0.22, 0.0, is_active > 0.5);
    col *= 1.0 - max(seam_x, seam_y) * calm_seam;

    // mild posterization: color steps read as quantized DCT coefficients
    col = floor(col * 9.0 + 0.5) / 9.0;

    // faint global scan texture keeps it video-ish even when calm
    col *= 0.94 + 0.06 * sin(frag.y * 3.14159);
    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.78, 1.0)));
    col *= mix(0.6, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Block size", min: 8.0, max: 96.0, def: 34.0 },
        super::EffectParam { name: "Mosh rate", min: 0.0, max: 3.0, def: 1.2 },
        super::EffectParam { name: "Displacement", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Color bleed", min: 0.0, max: 1.0, def: 0.6 },
    ],
};
