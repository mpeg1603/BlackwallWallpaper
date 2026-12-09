//! DIGITAL RAIN — glyph columns falling at varied speeds with hot heads and
//! phosphor trails. Pixel-grid cells so it reads like code rain at any resolution.

pub const EFFECT: super::Effect = super::Effect {
    id: "digitalrain",
    name: "Digital Rain",
    description: "Falling glyph columns with bright heads and fading phosphor trails.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=cell size scale y=speed z=head brightness w=hue shift
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;

    // Cell grid sized off the resolution so glyphs stay legible everywhere.
    let cell_px = max(8.0, res.y / 90.0) * clamp(u.p0.x, 0.5, 2.5);
    let cid = floor(frag.xy / cell_px);       // column id (x), row space (y)
    let cuv = fract(frag.xy / cell_px);

    let col_id = cid.x;
    let speed   = mix(6.0, 22.0, hash11(col_id * 1.37)) * max(u.p0.y, 0.05); // cells/sec
    let cycle   = mix(14.0, 34.0, hash11(col_id * 2.91));          // trail length in cells

    // some columns stay dark the whole time -> breathing structure on screen
    let col_on = step(0.18, hash11(col_id * 4.77));

    // distance of this row behind the falling head (cells), wrapped to 0..cycle
    let head_row = u.time * speed + hash11(col_id * 6.1) * cycle;
    let dist = head_row - cid.y;                 // >0: rows already passed by the head
    let wrapped = dist - floor(dist / cycle) * cycle;               // 0..cycle
    // tight phosphor decay: bright near the head, dark within a few cells behind
    let decay_len = mix(3.0, 18.0, pow(hash11(col_id * 8.3), 1.4));
    let trail = exp(-wrapped / decay_len);

    // glyph identity changes a few times per second per cell
    let tick_rate = mix(3.0, 9.0, hash11(col_id * 5.7));
    let glyph = hash12(vec2<f32>(col_id * 3.1 + cid.y * 0.77, floor(u.time * tick_rate)));

    // cell mask: blocky pseudo-glyph with a hole pattern (not readable text on purpose)
    let m = smoothstep(0.10, 0.2, cuv.x) * smoothstep(0.90, 0.8, cuv.x)
          * smoothstep(0.10, 0.2, cuv.y) * smoothstep(0.90, 0.8, cuv.y);
    let pattern = step(0.45, glyph);

    var bright = col_on * trail * mix(0.12, 0.9, pattern) * m;
    // leading head cell: near-white hot flash right at the front of the trail
    let is_head = step(wrapped, 1.0) * col_on;
    bright += is_head * m * (1.3 + u.p0.z);

    // green base with slight per-column hue variance and warm heads
    let green = vec3<f32>(0.15, 1.0, 0.35);
    let col_tint = mix(green, vec3<f32>(0.4, 1.0, 0.9), hash11(col_id * 7.3) * clamp(u.p0.w, 0.0, 1.0));
    var col = bright * col_tint;
    // head cells go white-hot
    col += is_head * m * vec3<f32>(0.9, 1.0, 0.9) * (0.6 + u.p0.z * 0.5);

    // faint column backing only on active columns (dead space stays black)
    col += col_on * vec3<f32>(0.0, 0.012, 0.004) * m * trail;

    // vignette + dither
    let p = (2.0 * frag.xy - res) / res.y;
    col *= clamp(1.0 - 0.3 * dot(p * 0.45, p * 0.45), 0.0, 1.0);
    col += (hash12(frag.xy + fract(u.time)) - 0.5) / 220.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Cell size", min: 0.5, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Speed", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Head glow", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Hue shift", min: 0.0, max: 1.0, def: 0.35 },
    ],
};