//! BLACKWALL v4 — the actual Blackwall from Cyberpunk 2077.
//! A defensive grid of hair-thin red data lines that undulate side-to-side like a
//! wind-tossed curtain (per refs: Blade Runner / CP2077 datastorm walls), grouped in
//! luminous clouds and corroded dark hollows, with rare blue-violet decay patches.
//! Rogue AIs buffet the wall — bright surge waves sweep horizontally while individual
//! filaments sway fluidly across every line (no discrete jumps).
//!
//! v4 fixes over v3:
//!  * Rectangular cutoff artifacts eliminated. Root cause: `hollow`/`zone` were built from
//!    smoothstep() thresholds on plain (un-warped) value-noise fbm; the threshold saturated
//!    into flat 0/1 plateaus whose boundaries followed the axis-aligned noise lattice cells,
//!    and mix(0.10,...) crushed those plateaus to near-black boxes. Now: domain-warped fbm
//!    (lattice structure broken), wide soft transition band, and a floor that keeps every
//!    strand faintly lit. The old quantized cell-grid micro-scan (`scan` over
//!    floor(px.x/cellw) x floor(pn.y*0.5)) was removed for the same reason; tick() survives
//!    only as fine per-pixel static grain, never as structure.
//!  * Horizontal wind sway added: every filament wobbles left/right through a smooth
//!    (y,t) fbm displacement field before the strand grid is evaluated — fluid curtain
//!    undulation across each line instead of pure vertical surging. Controlled by new
//!    param slot 5 "Wind sway" (uniform params[4] -> p1.x, default 0.8).
//!
//! Purely procedural; pixel-space strand grid keeps lines hair-thin on any monitor;
//! no textures; allocation-free per frame.

pub const EFFECT: super::Effect = super::Effect {
    id: "blackwall",
    name: "Black Wall",
    description:
        "The CP2077 Blackwall: a curtain of red data lines swaying horizontally like wind-tossed fabric.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=intensity y=line density z=fluctuation w=glitch
    p1: vec4<f32>, // p1.x = wind sway amplitude (param slot 5) [default 0.8]
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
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

// Quantized-in-time hash: fine data-static grain ONLY. Never use for structure/zones —
// flooring spatial coordinates here was the secondary source of blocky artifacts in v3.
fn tick(x: f32, y: f32, t: f32, rate: f32) -> f32 {
    return hash12(vec2<f32>(x * 1.618 + 0.37, y + floor(t * rate) * 0.0173));
}

// Domain-warped fbm: offsets the sample point by another smooth noise field before
// evaluating. This bends what would be axis-aligned value-noise lattice isocontours into
// organic curves — essential for killing rectangular artifacts when thresholding.
fn wfbi(p: vec2<f32>) -> f32 {
    let w1 = fbm(p + vec2<f32>(5.2, 1.3));
    let w2 = fbm(p + vec2<f32>(1.7, 9.4));
    return fbm(p + (vec2<f32>(w1, w2) - 0.47) * 1.6);
}

// ---- Curtain sway field: bounded, smooth horizontal displacement in ~[-0.5, 0.5]. ----
// A function of (x, y, t): whole columns move as flowing waves rather than jittering per-cell.
// Two smoothly drifting fbm layers give organic gusts; domain warping keeps the ripple fronts
// from following straight lattice lines. This is what makes each strand undulate like fabric.
fn sway_field(pn: vec2<f32>, t: f32, fluct: f32) -> f32 {
    let drift = vec2<f32>(-t * 0.10, -t * (0.28 + 0.40 * fluct)); // gusts travel across the wall
    let slow  = wfbi(pn * vec2<f32>(0.9, 1.6) + drift * 0.5);
    let fast  = vnoise(pn * vec2<f32>(1.7, 4.1) + drift);
    return mix(slow, slow * 0.55 + fast * 0.45, 0.5) - 0.47; // centered near zero -> sway both ways
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var px = frag.xy;                        // pixel space: hairline strands stay thin anywhere
    let pn = (2.0 * frag.xy - res) / res.y;  // normalized: y in [-1,1], x aspect-scaled
    let t  = u.time;

    let intensity = max(u.p0.x, 0.05);
    let density   = clamp(u.p0.y, 8.0, 48.0);
    let fluct     = clamp(u.p0.z, 0.0, 1.0);
    let glitch    = clamp(u.p0.w, 0.0, 1.0);
    // Param slot 5 (u.p1.x): wind sway amplitude — how hard the curtain blows. Default 0.8.
    let wind      = clamp(u.p1.x, 0.0, 2.0);

    let cellw = max(2.0, res.x / (density * 16.0)); // px per strand cell

    // ---- breach blooms: sparse hot spots where something is attacking the wall ----
    let b_rate   = 0.22 + fluct * 0.5;
    let b_slot   = floor(t * b_rate);
    let b_ph     = fract(t * b_rate);
    let bloom_on = step(1.0 - (0.30 + 0.45 * fluct), hash11(b_slot * 3.7));
    let bc = vec2<f32>((hash11(b_slot * 5.1) * 2.0 - 1.0) * u.aspect,
                       (hash11(b_slot * 9.3) * 2.0 - 1.0) * 0.8);
    let bd   = length(pn - bc);
    let bloom = bloom_on * smoothstep(0.85, 0.0, bd) * sin(3.14159 * b_ph);

    // ---- wind sway (BUG #2 FIX): displace px.x through a smooth (y,t) field BEFORE the
    //      strand grid is evaluated, so every vertical line snakes side-to-side as one
    //      continuous curtain wave — fluid across each line, no discrete per-cell jumps. ----
    let sway = sway_field(pn, t, fluct);
    px.x += sway * (10.0 + 24.0 * fluct) * wind;

    // During a bloom the strands near it shear sideways harder (continuous fbm field now,
    // replacing v3's per-2px-band floor(px.y*0.5) quantized shear).
    // Bloom-gate guard (bit-identical): bloom is a product of non-negative factors
    // (step * smoothstep * sin(pi*fract)), so it is exactly +0 outside active blooms —
    // most of the screen, and entire off-slots. There the added term is ±0 and no later
    // use of px.x (floor / i32 hash keys / fx) distinguishes the sign of zero, so
    // skipping the wfbi fbm evaluation for those pixels changes nothing bit-for-bit.
    if (bloom > 0.0) {
        let shear = (wfbi(vec2<f32>(pn.y * 2.6 - t * 1.1, b_slot * 0.37)) - 0.47);
        px.x += shear * 18.0 * glitch * bloom;
    }

    // ---- fluctuation surge: a slow bright wave sweeping horizontally across the wall ----
    let nx   = pn.x / max(u.aspect, 0.001);   // [-1,1] regardless of monitor shape
    let wob  = (wfbi(vec2<f32>(pn.y * 1.5 + t * 0.05, pn.x * 0.8 - t * 0.06)) - 0.47) * 1.2;
    let sweep = mix(-1.4, 1.4, fract(t * (0.03 + 0.085 * fluct)));
    let wave = smoothstep(0.75, 0.0, abs(nx - sweep + wob)) * (0.35 + 0.65 * fluct);

    // ---- hairline vertical strand grid (pixel space) ----
    let cx = floor(px.x / cellw);
    let fx = px.x / cellw - cx;                     // [0,1) inside the cell

    let h1 = hash11(cx * 1.37 + 2.1);
    let h2 = hash11(cx * 2.71 + 5.3);
    let h3 = hash11(cx * 5.19 + 0.7);

    // filament core inside the cell: thin, width varies per strand
    let dc      = abs(fx - 0.5) * 2.0;              // 0 center -> 1 edges
    let core_w  = mix(0.30, 0.74, h2);
    let filament = smoothstep(core_w + 0.30, core_w, dc);

    // per-strand shimmer: each line pulses at its own slow rate/phase (continuous)
    let pulse = 0.72 + 0.28 * sin(t * mix(0.6, 2.6, h3) + h1 * 6.2831);

    // ---- wall zones: luminous drift clouds and corroded hollows ----
    // BUG #1 FIX: domain-warped fields (no axis-aligned lattice plateaus) with a WIDE soft
    // transition band; floors keep strands visible everywhere — no more black rectangles.
    let zone   = wfbi(vec2<f32>(pn.x * 1.7 + t * 0.045, pn.y * 1.1 - t * 0.02));
    let cav    = wfbi(vec2<f32>(pn.x * 2.6 + 8.7, pn.y * 1.9 - t * 0.03));       // corrosion mask
    let hollow = smoothstep(0.62, 0.05, cav);                                     // wide soft band

    var heat = filament * pulse * mix(0.45, 1.08, zone) * mix(0.38, 1.0, hollow);

    // surge band: strands brighten as the wave passes (fine per-pixel grain, no structure)
    heat *= 1.0 + wave * (1.2 + 1.6 * tick(px.x * 0.5, px.y * 0.5, t, 6.0));

    // occasional burnt-out dead columns (softened: strands dim to ~18%, not 15%-flat boxes)
    heat *= mix(0.18, 1.0, smoothstep(0.02, 0.09, h3));

    // ---- breach bloom light with grainy core ----
    heat += bloom * smoothstep(0.9, 0.0, bd)
          * (1.4 + 1.2 * tick(px.x * 0.5, px.y * 0.5, t, 24.0));

    // ---- rare white-hot horizontal flare scan (+ soft reflection below) ----
    let f_slot = floor(t * 0.11);
    let f_ph   = fract(t * 0.11);
    let flare_on = step(0.72, hash11(f_slot * 7.9))
                 * pow(sin(3.14159 * clamp(f_ph / 0.5, 0.0, 1.0)), 2.0);
    let fy = mix(-0.55, 0.65, hash11(f_slot * 3.3));
    let dy = pn.y - fy;
    let flare_line = exp(-abs(dy) * 110.0) + 0.45 * exp(-abs(dy) * 22.0);
    let refl = step(0.0, dy) * 0.35 * exp(-dy * 16.0);
    // continuous sine grain along x (replaces v3's floor(px.x*0.25) column blocks)
    let flare_grain = 0.8 + 0.4 * (0.5 + 0.5 * sin(px.x * 1.7 + f_slot * 3.1));
    heat += flare_on * (flare_line + refl) * flare_grain;

    // ---- blue-violet corrosion patches (clustered decay, not per-column noise) ----
    let pur_zone = smoothstep(0.58, 0.86, wfbi(vec2<f32>(pn.x * 1.0 - t * 0.02 + 21.0, pn.y * 1.3)));
    let violet = filament * pulse * pur_zone * mix(0.4, 1.0, hollow);

    // ---- color: deep crimson -> red -> hot pink-white ----
    var col = vec3<f32>(0.58, 0.020, 0.045) * heat;
    col += vec3<f32>(1.00, 0.10, 0.16) * pow(heat, 2.2) * 0.9;
    col += vec3<f32>(1.00, 0.62, 0.72) * pow(max(heat - 1.05, 0.0), 1.4);

    // violet strands read as a separate corrosion layer
    col += vec3<f32>(0.16, 0.10, 0.55) * violet * (0.5 + 0.5 * zone);

    // bloom pushes the local hue toward white heat
    col += vec3<f32>(1.0, 0.45, 0.55) * bloom * 0.22;

    // ---- fine data-static grain inside hot zones (per-pixel tick; texture only, subtle) ----
    let grain = (tick(px.x, px.y, t, 9.0 + 30.0 * wave) - 0.5)
              * (0.10 + 0.45 * wave + 0.35 * bloom + 0.25 * flare_on);
    col += grain * vec3<f32>(1.0, 0.35, 0.40);

    // ---- floor sparkle band: data dust pooling at the base of the wall (continuous field) ----
    let spark_field = vnoise(vec2<f32>(px.x * 0.5 + t * 2.7, (pn.y + 2.0) * 160.0));
    let spark = smoothstep(0.985, 0.999, spark_field);
    col += vec3<f32>(0.85, 0.06, 0.10) * spark * smoothstep(-0.75, -1.05, pn.y) * (0.4 + zone);

    // ---- vignette + slow breathing of the whole grid ----
    let vig = smoothstep(1.9, 0.45, length(pn * vec2<f32>(0.55, 1.0)));
    let breath = 0.88 + 0.12 * sin(t * 0.37);

    col *= vig * intensity * breath;
    // slight lift so dark strands don't crush to pure black on OLED panels
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(0.92));

    return vec4<f32>(col, 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Intensity", min: 0.2, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Line density", min: 8.0, max: 48.0, def: 40.0 },
        super::EffectParam { name: "Fluctuation", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Glitch", min: 0.0, max: 1.0, def: 0.4 },
        // Param slot 5 (uniform params[4] -> p1.x): horizontal wind-sway amplitude — the
        // curtain-undulation strength for every filament. 0 = still columns, 2 = gale.
        super::EffectParam { name: "Wind sway", min: 0.0, max: 2.0, def: 0.8 },
    ],
};