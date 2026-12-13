//! EMBERS — long-exposure campfire sparks: fine grains and rare wiggly filament
//! streaks lift off a soft warm fire-glow at the bottom edge, drifting on turbulent
//! currents in a plume that is narrow and dense near the source and fans out gently
//! as it climbs; embers cool from gold-white through orange to deep red before they die.

pub const EFFECT: super::Effect = super::Effect {
    id: "embers",
    name: "Rising Embers",
    description: "Campfire sparks rise in a widening, wiggling plume from a warm fire glow — tiny embers and long light-trail streaks cooling from gold-white to deep red.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=spark density y=rise speed z=turbulence w=trail length
    p1: vec2<f32>, // x=spark glow y=fire glow
}

@group(0) @binding(0) var<uniform> u: Uniforms;

const BED_Y: f32 = -1.04;   // sparks are born just below the bottom edge, inside the fire glow
const TOP_Y: f32 = 1.38;    // ...and burn out around or past the top edge

// Precision-safe hashing: sin() loses uniformity for large arguments on some GPUs, so
// every hash here keeps its sine argument under ~3k radians. Structured ids (column,
// particle-in-column) stay small integers and get folded by modest weights; attribute
// variety comes from a per-particle tag rather than big float seeds.
fn sh(a: f32, b: f32, c: f32) -> f32 {
    return fract(sin(a * 3.7 + b * 17.3 + c * 23.7) * 43758.5453);
}
fn hash12(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(29.46, 71.31))) * 43758.5453);
}
// dither noise: direct from pixel coords, tiny weights keep the argument small
fn pixnoise(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(0.0137, 0.0413)) + 7.7) * 43758.5453);
}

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

// Spark colour by life: born gold-white (#ffd27a-ish) -> orange -> deep red -> out.
fn ember_col(life: f32) -> vec3<f32> {
    var c = mix(vec3<f32>(1.0, 0.87, 0.55), vec3<f32>(1.0, 0.44, 0.09), smoothstep(0.02, 0.45, life));
    c = mix(c, vec3<f32>(0.50, 0.055, 0.018), smoothstep(0.45, 0.92, life));
    // white-hot kernel in the first instants of life
    c += vec3<f32>(0.20, 0.15, 0.08) * (1.0 - smoothstep(0.0, 0.12, life));
    return c;
}

// Lateral sway field — the plume rides slow convective air currents. Crucially it is
// evaluated in *world space* (x AND y), not per-spark life phase: two positions close
// together on screen always get nearly the same displacement, so trail heads and tails,
// neighbouring columns and glow halos all bend along shared streamlines. That spatial
// coherence is what keeps the candidate-column query windows in fs_main from ever
// culling a live spark mid-glow (the old life-phase-anchored field desynchronised the
// warp anchor from actual particle displacement and cut sparks off along moving
// straight boundaries). Amplitude grows with altitude — thermals shear harder away from
// the fire — while structures drift slowly upward, so motion reads as buoyant convection:
// a dominant rise plus gentle lateral wobble, continuous in time.
fn sway_x(x: f32, y: f32, t: f32, turb: f32) -> f32 {
    let h = clamp((y - BED_Y) / (TOP_Y - BED_Y), 0.0, 1.0); // 0 at the bed, 1 aloft
    let drift = t * (0.24 + 0.16 * turb);                   // slow upward convection scroll
    let w1 = vnoise(vec2<f32>(x * 1.55 + 3.7, y * 1.02 - drift));
    let w2 = vnoise(vec2<f32>(x * 3.10 - 1.9, y * 1.94 - drift * 1.6) + vec2<f32>(8.2, 5.1));
    let wiggle = ((w1 - 0.5) + 0.38 * (w2 - 0.5)) * turb * (0.06 + 0.30 * h);
    // deterministic plume divergence: thermals fan gently outward with altitude, giving
    // every streamline the reference's widening-cone shape on top of the turbulent wiggle
    let fan = x * 0.24 * h * h;
    return wiggle + fan;
}

// Height of a spark at life L (per-spark easing: some accelerate, some drift lazily).
fn ember_y(ez: f32, L: f32) -> f32 {
    return mix(BED_Y, TOP_Y, pow(clamp(L, 0.0, 1.3), ez));
}

// Full position of a spark: home column + bounded jitter, displaced by the coherent sway
// field sampled at its own current altitude — a smooth, gently curving trajectory.
fn ember_pos(hx: f32, jx: f32, ez: f32, L: f32, t: f32, turb: f32) -> vec2<f32> {
    let y = ember_y(ez, L);
    return vec2<f32>(hx + jx + sway_x(hx + jx, y, t, turb), y);
}

// Plume density envelope: gaussian around the source, half-width widening with life —
// narrow and dense near the fire, fanning out gently up-frame like a cone.
fn plume_env(lane_x: f32, L: f32) -> f32 {
    let hw = mix(0.34, 1.30, pow(clamp(L, 0.0, 1.0), 1.15));
    let dc = lane_x / hw;
    return exp(-dc * dc * 4.2);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y;                              // flip: the fire lives at the bottom edge

    let t = u.time;
    let dens  = clamp(u.p0.x, 8.0, 96.0);    // columns of spark candidates across the width
    let rise  = max(u.p0.y, 0.05);
    let turb  = clamp(u.p0.z, 0.0, 2.0);     // wiggle / shear strength
    let trail = clamp(u.p0.w, 0.0, 1.5);     // long-exposure streak length
    let glowk = max(u.p1.x, 0.0);
    let fireg = max(u.p1.y, 0.0);

    var col = vec3<f32>(0.004, 0.003, 0.005);   // near-black scorched base

    // ---- fire glow: soft warm radial pool hugging the bottom edge (forge mouth) ----
    let breath = 0.82 + 0.18 * sin(t * 0.8) * sin(t * 0.47 + 1.7);
    let shim = 0.78 + 0.34 * vnoise(vec2<f32>(p.x * 6.5 - t * 0.25, t * 0.4));
    let gq = vec2<f32>(p.x / 0.62, (p.y + 1.10) / 0.27);
    let pool = exp(-dot(gq, gq));
    col += vec3<f32>(1.0, 0.40, 0.10) * pool * shim * breath * fireg * 0.55;
    // faint warm ambient lift so the bottom edge doesn't cut off hard
    col += vec3<f32>(0.26, 0.075, 0.018) * exp(-(p.y + 1.0) * 5.0) * fireg * breath * 0.18;

    // ---- fine grain field: many tiny sparks, heavily skewed brightness/size ----
    var sum = vec3<f32>(0.0);
    let GA = max(dens * 0.75, 4.0);           // candidate columns per world unit
    let lane_w = 1.0 / GA;
    // Anchor the column search at the pixel's OWN screen position: sway is coherent in
    // world space, so particles whose glow reaches this pixel have home columns within a
    // couple of lanes of (p.x - warpA). The +-4 window then provably contains every live
    // candidate — sparks and their halos are never clipped by the search grid.
    let warpA = sway_x(p.x, p.y, t, turb);
    for (var li = -4; li <= 4; li++) {       // jitter(±1.2) + halo extent + shear margin
        let col_id = floor((p.x - warpA) * GA) + f32(li);
        // a few stable "stray" columns carry wind-blown sparks high up, off-cone
        let stray = step(0.94, sh(col_id, 5.0, 0.4)) * 0.10;
        for (var ei = 0; ei < 3; ei++) {
            let fe = f32(ei);
            if (sh(col_id, fe, 0.13) > clamp(0.12 + dens / 96.0 * 0.85, 0.05, 0.95)) { continue; }

            // life cycles upward at per-spark speed with its own phase
            let rate = rise * mix(0.55, 1.35, sh(col_id, fe, 1.7)) * 0.14;
            let cyc = fract(t * rate + sh(col_id, fe, 2.9));
            // (ez hoisted above the attribute block so the vertical pre-cull below can
            //  test this spark's altitude band before any sway/position work is done)
            let ez = mix(0.95, 1.45, sh(col_id, fe, 25.7));   // rise easing: acceleration variety

            // skewed distribution: mostly tiny and dim, a few bright ones;
            // fresh sparks near the fire run bigger/hotter than ageing ones aloft
            let bg = mix(0.62, 2.4, pow(sh(col_id, fe, 4.1), 3.0))
                   * (1.0 + 0.9 * (1.0 - smoothstep(0.03, 0.35, cyc)));
            let rad = mix(0.0042, 0.0105, pow(sh(col_id, fe, 5.3), 2.2)) * mix(1.15, 0.6, cyc);

            // Sub-quantization halo cull (conservative bound, see REPORT): the spark's
            // contribution to this pixel is at most
            //   col(<=1.2) · [exp(-q^2) + exp(-d/(4rad))·0.05] · env(<=1.1) · bg(<=4.56)
            //   · fl(<=1) · amax(<=1) · (1+2.6·pulse <= 3.6) · glow·1.35 (<= 3.375 at the
            //   registry max p1.x=2.5)  ≈  73.5 · amt,
            // and d >= |p.y - spark_y| always. At |Δy| > 40·rad: core < e^-1600, halo
            // term < 0.05·e^-10 → total < 1.7e-4 ≈ 0.04/255 — under a sixteenth of the
            // effect's own ±0.64/255 dither, so removing it is invisible and pop-free
            // (the cut boundary carries no luminance edge). Everything below — jx hash,
            // ember_pos/sway_x (2 vnoises), plume_env, flicker sins, both exps, ember_col
            // and the pop/die smoothsteps — is skipped for this candidate.
            if (abs(p.y - ember_y(ez, cyc)) > 40.0 * rad) { continue; }

            // rare "pop" sparks: flare brightly then burn out early
            let is_pop = step(0.94, sh(col_id, fe, 6.7));
            let pop_ph = mix(0.15, 0.80, sh(col_id, fe, 7.9));
            let pulse = exp(-pow((cyc - pop_ph) / 0.07, 2.0)) * is_pop;
            let popkill = 1.0 - is_pop * smoothstep(pop_ph + 0.04, pop_ph + 0.32, cyc);

            // ignite fast; fade out over a per-spark window (some linger, then die).
            // Most grains die in the lower/middle frame so density thins with altitude —
            // only rare strays carry faint sparks to the very top, like ref photos.
            let die_at = mix(0.46, 0.85, sh(col_id, fe, 9.1));
            let fend = die_at + (1.0 - die_at) * 0.75;
            let amax = smoothstep(0.0, 0.045, cyc)
                     * (1.0 - smoothstep(die_at, fend, cyc))
                     * popkill;

            // bounded per-spark jitter breaks the column grid without leaving the query window
            let lane_x = (col_id + 0.5) / GA;
            let jx = (sh(col_id, fe, 10.3) - 0.5) * lane_w * 2.4;
            // easing > 1: sparks spend more life low over the fire and coast higher up —
            // dense bright cluster near the source, sparse embers aloft (campfire convection).
            let pos = ember_pos(lane_x, jx, ez, cyc, t, turb);

            // envelope keeps the base narrow and dense; strays only appear up high
            let env = plume_env(pos.x, cyc) + stray * smoothstep(0.15, 0.6, cyc);

            let fl = 0.70 + 0.30 * sin(t * mix(7.0, 15.0, sh(col_id, fe, 11.9)) + sh(col_id, fe, 13.7) * 40.0);
            let d = length(vec2<f32>(p.x - pos.x, p.y - pos.y));
            let q = d / rad;
            var amt = exp(-q * q);                                   // tight core
            amt += exp(-d / (rad * 4.0)) * 0.05 * smoothstep(0.9, 2.0, bg);   // halo: bright sparks only

            sum += ember_col(cyc) * amt * env * bg * fl * amax * (1.0 + 2.6 * pulse);
        }
    }

    // ---- filament streaks: rare long wiggly light-trails (long-exposure quality) ----
    let GB = max(GA * 0.40, 2.0);           // coarser columns than the grain field
    for (var li = -4; li <= 4; li++) {      // same coherent-anchor window as the grains
        let bid = floor((p.x - warpA) * GB) + f32(li);
        let bw = 1.0 / GB;
        let bstray = step(0.95, sh(bid, 6.0, 0.7)) * 0.08;
        for (var ei = 0; ei < 3; ei++) {
            let fe = f32(ei);
            if (sh(bid, fe, 0.31) > clamp(dens / 96.0 * 2.2, 0.05, 0.9)) { continue; }

            let rate = rise * mix(0.50, 1.20, sh(bid, fe, 1.9)) * 0.14;
            let cyc = fract(t * rate + sh(bid, fe, 3.3));

            // trail length moderately skewed: plenty of medium streaks plus a few long
            // curving filaments (long-exposure quality), like the reference plumes
            let dl = trail * mix(0.04, 0.30, pow(sh(bid, fe, 4.7), 2.6));
            let Lb = max(cyc - dl, 0.0);

            // (ez and rB hoisted above the position work so the vertical pre-cull below
            //  can bound the whole capsule before any sway/ember_pos evaluation)
            let ez = mix(0.95, 1.45, sh(bid, fe, 26.3));
            let rB = mix(0.0026, 0.0052, sh(bid, fe, 5.9));    // thin filament core…

            // Sub-quantization halo cull (conservative bound; same class as the grain
            // loop's): ember_y is monotone in L on [0,1.3] (ez > 0), so the capsule's
            // vertical span is exactly [ember_y(ez,Lb), ember_y(ez,cyc)] and every point
            // of it is at least dySeg away from this pixel. The contribution is bounded by
            //   col(<=1.2) · [exp(-qB^2) + exp(-dT/(4·rB))·0.07] · taper(<=1) · envb(<=1.08)
            //   · bs(<=2.1) · flb(<=1) · amaxb(<=1) · glow·1.35 (<= 3.375)  ≈  9.3 · amt,
            // and at dySeg > 33·rB that is < 1.8e-4 ≈ 0.05/255 — below the dither floor,
            // invisible, pop-free. Skipped for culled candidates: both ember_pos/sway_x
            // chains (the audit's dominant filament cost), capsule math, three exps, the
            // brightness pow and both flicker sins.
            let yA = ember_y(ez, cyc);
            let yBc = ember_y(ez, Lb);
            let dySeg = max(max(min(yA, yBc) - p.y, p.y - max(yA, yBc)), 0.0);
            if (dySeg > 33.0 * rB) { continue; }

            let lane_x = (bid + 0.5) / GB;
            let jx = (sh(bid, fe, 10.9) - 0.5) * bw * 2.0;
            // capsule from head (current position) back along the streamline: both ends
            // sample the same world-space sway at their own altitude, so the trail curves
            // gently like a real ember swept by air currents instead of drawing a ruler line.
            let a = ember_pos(lane_x, jx, ez, cyc, t, turb);
            let b = ember_pos(lane_x, jx, ez, Lb, t, turb);
            let ab = b - a;
            let ll = max(dot(ab, ab), 1e-6);
            let sp = clamp(dot(p - a, ab) / ll, 0.0, 1.0);
            let dT = length(p - (a + ab * sp));

            let qB = dT / mix(rB, rB * 0.45, sp);              // …tapering to a hair-thin tail
            var amt = exp(-qB * qB) + exp(-dT / (rB * 4.0)) * 0.07;

            // skewed brightness: mostly faint, a few brilliant streaks; gentle flicker
            let bs = mix(0.55, 2.1, pow(sh(bid, fe, 8.3), 3.0));
            let flb = 0.80 + 0.20 * sin(t * mix(4.0, 9.0, sh(bid, fe, 9.7)) + sh(bid, fe, 14.3) * 40.0);

            // streaks live long — many reach high into the plume before cooling out
            let die_at = mix(0.60, 0.94, sh(bid, fe, 12.1));
            let fend2 = die_at + (1.0 - die_at) * 0.7;
            let amaxb = smoothstep(0.0, 0.06, cyc) * (1.0 - smoothstep(die_at, fend2, cyc));

            let envb = plume_env(a.x, cyc) + bstray * smoothstep(0.2, 0.7, cyc);
            // taper toward the tail and reach exactly zero at the capsule end: the old
            // mix(1.0, 0.28, sp) left a blunt bright stub where every trail was sliced
            // off mid-air — now streaks cool away to nothing like real long exposures.
            amt *= (1.0 - smoothstep(0.35, 1.0, sp)) * mix(1.0, 0.45, sp);

            sum += ember_col(cyc) * amt * envb * bs * flb * amaxb;
        }
    }

    col += sum * glowk * 1.35;

    let vig = smoothstep(2.5, 0.7, length(vec2<f32>(p.x * 0.8, (p.y + 0.15))));
    col *= mix(0.5, 1.0, vig);
    col += (pixnoise(frag.xy + vec2<f32>(fract(t) * 91.0, fract(t * 1.7) * 57.0)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Spark density", min: 8.0, max: 96.0, def: 72.0 },
        super::EffectParam { name: "Rise speed", min: 0.05, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Turbulence", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Trail length", min: 0.0, max: 1.5, def: 0.8 },
        super::EffectParam { name: "Spark glow", min: 0.2, max: 2.5, def: 1.0 },
        super::EffectParam { name: "Fire glow", min: 0.0, max: 2.0, def: 0.8 },
    ],
};