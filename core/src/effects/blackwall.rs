//! BLACKWALL v2 — the Cyberpunk 2077 Blackwall rework (NOT Control's white void).
//! Reference look: a nearly pure-black digital abyss crossed by thin, tall columns of
//! scrolling red data strips; hard-edged glitch rectangles flicker near them; one hot
//! horizontal tear band glows and displaces rows as it crawls. Purely procedural,
//! normalized coordinates (resolution agnostic), no textures.

pub const EFFECT: super::Effect = super::Effect {
    id: "blackwall",
    name: "Blackwall",
    description: "Red data-strip wall in a black void with glitch rectangles and a crawling tear band.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=intensity y=strip density z=glitch rate  w=tear glow
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// Quantized-in-time hash: stable between ticks (glyph/data flicker).
fn tick(x: f32, y: f32, t: f32, rate: f32) -> f32 {
    return hash12(vec2<f32>(x * 1.37 + 0.11, y + floor(t * rate) * 0.0173));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;   // y in [-1,1], x aspect-corrected
    let t = u.time;

    let intensity = max(u.p0.x, 0.05);
    let density   = clamp(u.p0.y, 4.0, 64.0);
    let glitch    = clamp(u.p0.z, 0.0, 1.0);
    let tear_glow = clamp(u.p0.w, 0.0, 2.0);

    // ---------------- global glitch bursts (sparse, short) ----------------
    let burst_slot  = floor(t * (0.6 + glitch * 2.4));
    let burst_phase = fract(t * (0.6 + glitch * 2.4));
    let burst = step(1.0 - 0.25 * glitch, hash11(burst_slot))
              * (1.0 - smoothstep(0.0, 0.30, burst_phase));

    // During a burst some rows tear sideways; the tear band tears harder (below).
    let row = floor(p.y * 64.0);
    p.x += (hash12(vec2<f32>(row, burst_slot)) - 0.5) * 0.10 * burst;

    // ---------------- thin vertical data strips ----------------
    // Strips live on quantized x lanes; each lane hashes to an on/off + phase + speed.
    // density = strips across the central [-1.5, 1.5] span -> ~aspect-scaled count on screen
    let lane_w = 3.0 / density;
    let lane   = floor(p.x / lane_w);
    let lx     = (f32(lane) + 0.5) * lane_w; // strip center x for this pixel's lane

    let on      = step(0.35, tick(lane, 1.7, t, 0.9));            // some lanes dead
    let half_w  = lane_w * mix(0.08, 0.24, hash11(lane * 3.1));   // thin data columns
    let dx      = abs(p.x - lx);
    let profile = 1.0 - smoothstep(half_w * 0.35, half_w, dx);    // hard-ish edges

    // Vertical extent: strips don't span the full screen — hashed spans with soft ends.
    let y0      = mix(-1.6, 0.6, hash11(lane * 7.7));
    let len     = mix(0.9, 3.2, hash11(lane * 5.3));           // tall streaks, often off-screen
    let in_span = smoothstep(y0 - 0.08, y0 + 0.06, p.y) * (1.0 - smoothstep(y0 + len - 0.06, y0 + len + 0.08, p.y));

    // Scrolling glyph dashes inside the strip: bright cells moving up or down.
    let dir     = select(-1.0, 1.0, tick(lane, 9.2, t, 0.5) > 0.5);
    let speed   = mix(3.0, 14.0, hash11(lane * 2.9));
    let scroll  = p.y * 26.0 - t * speed * dir;
    let cell_id = floor(scroll);
    let glyph   = tick(lane * 13.0 + cell_id * 0.71, cell_id, t, 7.0);
    let lit     = step(0.42, glyph);                               // crisp binary glyphs
    let lane_bright = mix(0.35, 1.0, hash11(lane * 11.3));      // per-strip brightness
    // A few very hot "header" glyphs at the leading edge of each stream.
    let head    = smoothstep(0.07, 0.0, abs(fract(scroll * 0.05) - 0.5) - 0.43) * step(0.9, glyph);

    var strip = on * profile * in_span * lane_bright * (lit * 0.85 + head * 1.6);
    // Faint continuous carrier line so strips read as full columns at distance.
    strip += on * profile * in_span * lane_bright * 0.10;

    // ---------------- glitch rectangles ----------------
    // Hard-edged blocks that snap on near strips for a few frames.
    let bgrid = p * vec2<f32>(7.0, 13.0);
    let bid   = floor(bgrid);
    let bh    = hash12(bid + floor(t * (2.0 + glitch * 6.0)) * 0.53);
    let bon   = step(1.0 - 0.06 * (0.3 + glitch), bh);
    let buv   = fract(bgrid) - 0.5;
    // rectangle mask with an offset slice: two stacked slabs, like corrupted UI blocks
    let slab1 = step(abs(buv.x), 0.42) * step(abs(buv.y + 0.12), 0.16);
    let slab2 = step(abs(buv.x - 0.18), 0.20) * step(abs(buv.y - 0.24), 0.09);
    // Blocks hug the strips: only render where a strip is close-ish or random bursts hit.
    let near_strip = smoothstep(0.5, 0.1, min(dx / lane_w, 1.0));
    let block = bon * max(slab1, slab2) * (near_strip + burst);

    // ---------------- the tear band: one hot horizontal line that crawls ----------------
    let band_y   = -0.15 + 0.45 * sin(t * 0.13) + 0.08 * sin(t * 0.041 + 1.7);
    let band_d   = abs(p.y - band_y);
    // core line + tight glow + wide soft halo
    let core     = exp(-band_d * 260.0);
    let glow     = exp(-band_d * 28.0) * 0.5;
    let halo     = exp(-band_d * 7.0) * 0.14;
    // the band tears: rows within it slide sideways in quantized slices
    let slice    = floor(p.y * 90.0);
    let tear_amt = (1.0 - smoothstep(0.0, 0.22, band_d)) * (0.5 + 0.5 * sin(t * 2.3));
    p.x += (hash12(vec2<f32>(slice, floor(t * 9.0))) - 0.5) * 0.06 * tear_amt;
    // bright dashes running along the band
    let run     = 0.6 + 0.4 * sin(p.x * 40.0 - t * 22.0 + hash11(slice) * 6.0);
    let band    = (core * 1.8 + glow + halo) * tear_glow * run;

    // ---------------- compose ----------------
    var col = vec3<f32>(0.004, 0.003, 0.006);                      // near-pure black void
    // ultra-faint red ambient so the void isn't dead flat
    let amb = hash12(frag.xy * 0.5 + floor(t * 8.0) * 0.01);
    col += vec3<f32>(0.014, 0.002, 0.003) * amb;

    let red  = vec3<f32>(0.95, 0.06, 0.08);
    let hot  = vec3<f32>(1.00, 0.45, 0.35);
    col += intensity * (strip * mix(red, hot, clamp(head, 0.0, 1.0)));

    // glitch blocks: flat red slabs with a bright top edge line
    let edge = step(abs(buv.y + 0.12 - 0.16), 0.02) * slab1;
    col += intensity * block * (red * 0.55 + edge * hot * 0.8);

    // tear band color runs deep red -> white-hot core
    col += mix(vec3<f32>(0.7, 0.02, 0.04), vec3<f32>(1.0, 0.65, 0.55), clamp(core * 1.4, 0.0, 1.0)) * band;

    // burst flash: brief full-frame red static
    col += burst * vec3<f32>(0.10, 0.008, 0.01) * hash12(frag.xy + fract(t));

    // subtle scanlines + vignette + dither
    col *= 0.94 + 0.06 * sin(frag.y * 3.14159);
    let vig = clamp(1.0 - 0.5 * dot(p * 0.5, p * 0.5), 0.0, 1.0);
    col *= vig;
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Intensity", min: 0.2, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Strip density", min: 6.0, max: 40.0, def: 18.0 },
        super::EffectParam { name: "Glitch rate", min: 0.0, max: 1.0, def: 0.45 },
        super::EffectParam { name: "Tear glow", min: 0.0, max: 2.0, def: 1.0 },
    ],
};