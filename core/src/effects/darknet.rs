//! DARKNET — the original blackwall effect, restored as its own entry.
//! (The `blackwall` id now hosts the CP2077 Black Wall proper.)
//! A dark digital void: a vertical wall of corrupted red data streams, drifting
//! hex-noise blocks, scanline flicker and occasional glitch bursts with RGB split.
//! All procedural; normalized coordinates only (resolution/ratio agnostic).

pub const EFFECT: super::Effect = super::Effect {
    id: "darknet",
    name: "Dark Net",
    description: "Corrupted red data-wall in a dark digital void — the classic look.",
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

// ---- hashes & noise (branch-light, texture-free) ----

fn hash11(p: f32) -> f32 {
    return fract(sin(p * 127.1) * 43758.5453);
}

fn hash12(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// Value noise on a unit grid — cheap and smooth.
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let a = hash12(i + vec2<f32>(0.0, 0.0));
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, f2.x), mix(c, d, f2.x), f2.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        sum += amp * vnoise(q);
        q = q * 2.03 + vec2<f32>(17.3, 9.1);
        amp *= 0.5;
    }
    return sum;
}

// Time-quantized hash: changes value at discrete steps (data flicker).
fn tick_hash(x: f32, y: f32, t: f32, rate: f32) -> f32 {
    return hash12(vec2<f32>(x, y + floor(t * rate) * 0.017));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Normalized space: y in [-1,1], x aspect-corrected — same look at any ratio.
    var p = (2.0 * frag.xy - u.resolution) / u.resolution.y;
    let t = u.time;

    // Tunables: intensity, glitch rate, scanline strength, stream speed.
    let glow_knob = max(u.p0.x, 0.05);
    let glitch_rate = clamp(u.p0.y, 0.0, 3.0);
    let scan_strength = clamp(u.p0.z, 0.0, 1.0);
    let stream_speed = clamp(u.p0.w, 0.2, 4.0);

    // ---- glitch bursts: short windows where everything displaces ----
    let burst_slot = floor(t * glitch_rate);
    let burst_phase = fract(t * glitch_rate);
    let burst_active = step(1.0 - 0.18 * glitch_rate, hash11(burst_slot)) * (1.0 - smoothstep(0.0, 0.35, burst_phase));

    // Horizontal tear during bursts: rows shift sideways.
    let tear_row = floor(p.y * 42.0);
    let tear = (hash12(vec2<f32>(tear_row, burst_slot)) - 0.5) * 0.16 * burst_active;
    p.x += tear;

    // ---- the wall: vertical energy field slightly left/right of center ----
    // Wall core band with noisy edges drifting slowly.
    let edge = fbm(vec2<f32>(p.y * 3.0, t * 0.11)) - 0.5;
    let wall_center = 0.02 * sin(t * 0.07) + edge * 0.10;
    let wall_d = abs(p.x - wall_center);

    // Wall body: dense vertical data streams (columns of scrolling glyphs-noise).
    let col_id = floor((p.x + 4.0) * 90.0);
    let col_speed = (2.0 + tick_hash(col_id, 3.7, t, 6.0) * 9.0) * stream_speed;
    let dir = select(-1.0, 1.0, tick_hash(col_id, 9.1, t, 1.5) > 0.5);
    let scroll = p.y * 1.6 + t * col_speed * dir;
    let cell = vec2<f32>(col_id, floor(scroll * 14.0));
    let glyph = tick_hash(cell.x, cell.y, t + cell.y * 0.13, 9.0);

    // Streams are brighter near the wall center; body falls off with distance.
    let core = exp(-wall_d * 22.0);          // bright inner core
    let body = exp(-wall_d * 4.2) * 0.55;    // wider dim glow
    let streams = body * smoothstep(0.35, 0.95, glyph);

    // Horizontal interference lines crawling across the wall.
    let scan = 0.75 + 0.25 * sin(p.y * 260.0 + t * 8.0 + fbm(vec2<f32>(p.y * 9.0, t * 0.4)) * 12.0);

    var intensity = (core * scan * 1.5) + streams;
    intensity *= 0.85 + 0.15 * sin(t * 47.0);            // mains hum flicker
    intensity += burst_active * 0.35 * vnoise(vec2<f32>(p.y * 90.0, t * 30.0));

    // ---- floating corrupted data blocks (the "leaking" feel) ----
    let block_grid = p * vec2<f32>(6.0, 10.0);
    let bid = floor(block_grid);
    let bhash = hash12(bid + floor(t * 0.9) * 0.37);
    let block_on = step(0.93, bhash) ;
    let block_uv = fract(block_grid) - 0.5;
    let block_mask = block_on * (step(abs(block_uv.x), 0.30) * step(abs(block_uv.y), 0.10));
    // Blocks only visible near the wall, drifting outward with time.
    let drift = fract(t * 0.23 + bhash);
    intensity += block_mask * (1.0 - drift) * exp(-wall_d * 3.0) * 0.9;

    // ---- deep background: faint static void noise ----
    let void_n = fbm(p * 2.4 + vec2<f32>(t * 0.02, -t * 0.015));
    var col = vec3<f32>(0.012, 0.010, 0.016) + void_n * vec3<f32>(0.030, 0.010, 0.014);

    // ---- red wall color with hot core ----
    let red = vec3<f32>(1.00, 0.08, 0.10);
    let hot = vec3<f32>(1.00, 0.55, 0.45);
    col += intensity * glow_knob * mix(red, hot, clamp(core * 0.9, 0.0, 1.0));

    // ---- RGB split during bursts (sample offset cheat on the same field) ----
    if (burst_active > 0.01) {
        let shift = burst_active * 0.012;
        let g2 = exp(-abs(p.x + shift - wall_center) * 20.0);
        let b2 = exp(-abs(p.x - shift - wall_center) * 20.0);
        col.r += g2 * 0.25 * burst_active;
        col.b += b2 * 0.35 * burst_active;
    }

    // ---- global CRT scanlines + vignette ----
    let sl = 1.0 - scan_strength * (0.08 + 0.08 * sin(frag.y * 3.14159));
    col *= sl;
    let vig = 1.0 - 0.45 * dot(p * 0.55, p * 0.55);
    col *= clamp(vig, 0.0, 1.0);

    // dither to kill banding in the dark void
    col += (hash12(frag.xy + fract(t)) - 0.5) / 180.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Intensity", min: 0.2, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Glitch rate", min: 0.0, max: 3.0, def: 1.7 },
        super::EffectParam { name: "Scanlines", min: 0.0, max: 1.0, def: 1.0 },
        super::EffectParam { name: "Stream speed", min: 0.2, max: 4.0, def: 1.0 },
    ],
};