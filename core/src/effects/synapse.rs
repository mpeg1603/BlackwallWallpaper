//! SYNAPSE NETWORK — liquid metal meeting circuit board. A dark PCB substrate
//! (mottled green-black, routed teal trace lanes with chamfered hops, vias and
//! pads) carries a neural mesh of molten-chrome filaments: curved strands swell
//! and thin like mercury threads, shaded as real metal by reflecting a banded
//! studio environment off noise-field normals. Glowing synapse nodes sit at the
//! junctions with slow staggered pulses, and bright signal packets glide along
//! individual strands. Density/brightness fall off around the lower center for
//! icon readability. Palette identity: cool silver chrome + teal circuit glow;
//! linearized output (swapchain sRGB-encodes on write).

pub const EFFECT: super::Effect = super::Effect {
    id: "synapse",
    name: "Synapse Network",
    description: "Molten-chrome filaments strung over a dark circuit board, with glowing nodes and signal pulses gliding along the strands.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=strand density y=signal pulses z=pulse speed w=glow
    p1: vec4<f32>, // x=circuit visibility y=metal polish z=strand gauge
}

@group(0) @binding(0) var<uniform> u: Uniforms;

// Integer bit-mix hash (no sin): the classic sin-dot degenerates into blocky
// bands on this GPU; fract-only Hoskins/bit-mix forms stay clean at any coord.
fn ihash(x: i32, y: i32) -> f32 {
    let q = vec2<u32>(vec2<i32>(x, y));
    var n = q.x * 747796405u + q.y * 2891336453u + 2778022139u;
    n = (n ^ (n >> 15)) * 2246822519u;
    n ^= n >> 13;
    n = (n ^ (n >> 16)) * 3266489917u;
    n ^= n >> 16;
    return f32(n) * (1.0 / 4294967295.0);
}

// Lattice hash from any float pair (floors internally). Salts at every call are
// integer-valued so distinct salts land on distinct, decorrelated cells.
fn h1(p: vec2<f32>) -> f32 { return ihash(i32(floor(p.x)), i32(floor(p.y))); }

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let f2 = f * f * (3.0 - 2.0 * f);
    let ii = vec2<i32>(i);
    let a = ihash(ii.x, ii.y);
    let b = ihash(ii.x + 1, ii.y);
    let c = ihash(ii.x, ii.y + 1);
    let d = ihash(ii.x + 1, ii.y + 1);
    return mix(mix(a, b, f2.x), mix(c, d, f2.x), f2.y);
}

// smoothstep with support for reversed edges (coverage masks)
fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// distance to segment pa-pb plus the clamped along-segment parameter
fn sdsegT(pa: vec2<f32>, pb: vec2<f32>, pp: vec2<f32>) -> vec2<f32> {
    let ba = pb - pa;
    let tt = clamp(dot(pp - pa, ba) / max(dot(ba, ba), 1e-9), 0.0, 1.0);
    return vec2<f32>(length(pp - (pa + ba * tt)), tt);
}

// donut pad: bright annulus with a darkened hole (via / trace endpoint)
fn pad_ring(base: vec3<f32>, dd: f32, r: f32, tint: vec3<f32>, aa: f32) -> vec3<f32> {
    let th = max(r * 0.42, 1.5 * aa);
    let outer = sstep(r + aa, r - aa, dd);
    let inner = sstep(r - th + aa, r - th - aa, dd);
    return base * (-0.65 * inner) + tint * (outer - inner) * 0.9;
}

// Node position of grid cell c — single source of truth shared by the node beads
// and the filament endpoints (identical output guaranteed at both call sites).
fn nodeAt(c: vec2<f32>, gs: f32) -> vec2<f32> {
    return (c + vec2<f32>(0.2 + 0.6 * h1(c + vec2<f32>(53.0, 7.0)),
                          0.2 + 0.6 * h1(c + vec2<f32>(97.0, 13.0)))) * gs;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let t = u.time;
    var pw = (2.0 * frag.xy - res) / res.y;   // +y is down
    let aa = max(2.0 / res.y * 1.1, 3e-4);

    let dens  = clamp(u.p0.x, 3.0, 10.0);
    let sig   = clamp(u.p0.y, 0.0, 2.0);
    let spd   = clamp(u.p0.z, 0.0, 2.0);
    let glo   = max(u.p0.w, 0.1);
    let cvis  = clamp(u.p1.x, 0.0, 1.5);
    let pol   = clamp(u.p1.y, 0.0, 1.0);
    let gauge = clamp(u.p1.z, 0.4, 2.2);

    // palette (display-referred; linearized at the end)
    let teal = vec3<f32>(0.10, 0.56, 0.46);   // trace copper-teal
    let tcyn = vec3<f32>(0.20, 0.64, 0.70);   // lighter mask-layer variant
    let acc  = vec3<f32>(0.30, 0.85, 0.80);   // synapse halo accent
    let hotc = vec3<f32>(0.86, 1.00, 0.97);   // signal-hot near-white

    // ---- substrate: mottled green-black board with dark copper pours ----
    let n1 = vnoise(pw * 2.5 + vec2<f32>(4.7));
    let n2 = vnoise(pw * 8.0 - vec2<f32>(2.0));
    var col = mix(vec3<f32>(0.010, 0.014, 0.015), vec3<f32>(0.016, 0.030, 0.026),
                  clamp(0.2 + 0.8 * n1, 0.0, 1.0)) * (0.9 + 0.22 * n2);
    col += (h1(frag.xy) - 0.5) * 0.004;
    let pn = vnoise(pw * vec2<f32>(0.7, 0.9) + vec2<f32>(31.7));
    col *= 1.0 - 0.24 * sstep(0.62, 0.82, pn);   // pour regions sink darker

    // readability calm zone around the lower center for icons (+y is down)
    let cd = vec2<f32>(pw.x / 1.40, (pw.y - 0.90) / 0.80);
    let calm = exp(-dot(cd, cd) * 1.35);
    let tv = cvis * (1.0 - 0.72 * calm);         // trace visibility factor

    // ---- routed trace lanes: run at level A -> 45 deg chamfer -> run at B ----
    let hl = 0.16;
    let cs = hl * 2.8;
    let i0 = floor((pw.y + 1.0) / hl);

    for (var k = -1; k <= 1; k += 1) {
        let fi = i0 + f32(k);
        let yb = -1.0 + hl * (fi + 0.5) + (h1(vec2<f32>(fi, 3.7)) - 0.5) * 0.35 * hl;
        let tcol = mix(teal, tcyn, step(0.74, h1(vec2<f32>(fi, 9.1))) * 0.7);
        let wb = hl * (0.06 + 0.035 * h1(vec2<f32>(fi, 2.3)));

        let jx = floor(pw.x / cs);
        let lvA = h1(vec2<f32>(jx, fi) + vec2<f32>(5.0, 11.0));
        let lA = select(0.0, -1.0, lvA < 0.15) + select(0.0, 1.0, lvA > 0.85);
        let lvB = h1(vec2<f32>(jx + 1.0, fi) + vec2<f32>(5.0, 11.0));
        let lB = select(0.0, -1.0, lvB < 0.15) + select(0.0, 1.0, lvB > 0.85);
        let psj = h1(vec2<f32>(jx, fi) + vec2<f32>(37.0, 19.0));
        let psm = h1(vec2<f32>(jx - 1.0, fi) + vec2<f32>(37.0, 19.0));
        let psp = h1(vec2<f32>(jx + 1.0, fi) + vec2<f32>(37.0, 19.0));

        if (psj > 0.30 && tv > 0.003) {
            let xa = jx * cs;
            let xb = xa + cs;
            let ya = yb + hl * lA;
            let yd = yb + hl * lB;
            let ad = abs(yd - ya);
            let slack = max(cs - ad, hl * 0.4);
            let x1 = xa + slack * 0.42;
            let x2 = x1 + ad;
            var d = sdsegT(vec2<f32>(xa, ya), vec2<f32>(x1, ya), pw).x;
            d = min(d, sdsegT(vec2<f32>(x1, ya), vec2<f32>(x2, yd), pw).x);
            d = min(d, sdsegT(vec2<f32>(x2, yd), vec2<f32>(xb, yd), pw).x);

            // occasional parallel bus companion following the same routing
            if (h1(vec2<f32>(fi, 61.3)) < 0.28) {
                let bs = select(-1.0, 1.0, h1(vec2<f32>(fi, 65.9)) > 0.5);
                let ps2 = pw + vec2<f32>(0.0, hl * bs * 0.46);
                d = min(d, sdsegT(vec2<f32>(xa, ya), vec2<f32>(x1, ya), ps2).x);
                d = min(d, sdsegT(vec2<f32>(x1, ya), vec2<f32>(x2, yd), ps2).x);
                d = min(d, sdsegT(vec2<f32>(x2, yd), vec2<f32>(xb, yd), ps2).x);
            }

            let brite = 0.4 + 0.25 * h1(vec2<f32>(fi, 19.7));
            let corem = sstep(wb + aa, wb - aa, d);
            col += tcol * (corem * brite * 0.55) * tv;
            col += tcol * exp(-max(d - wb, 0.0) / (hl * 0.3)) * 0.045 * tv * glo;

            // endpoint pads where the run meets a presence boundary
            let pr = hl * 0.24;
            if (psm <= 0.30) { col += pad_ring(col, length(pw - vec2<f32>(xa + hl * 0.42, ya)), pr, teal, aa); }
            if (psp <= 0.30) { col += pad_ring(col, length(pw - vec2<f32>(xb - hl * 0.42, yd)), pr, tcol, aa); }
        }

        // sparse vias snapped near the lane line (donut: bright ring, dark hole)
        let sv = hl * 2.6;
        let vk = floor(pw.x / sv);
        if (h1(vec2<f32>(vk, fi) + vec2<f32>(71.0, 5.0)) < 0.42 * cvis && tv > 0.003) {
            let vx = (f32(vk) + 0.28 + 0.5 * h1(vec2<f32>(vk, fi) + vec2<f32>(9.1, 87.0))) * sv;
            let vy = yb + (h1(vec2<f32>(vk, fi) + vec2<f32>(4.4, 51.0)) - 0.5) * 1.1 * hl;
            let rv = hl * (0.10 + 0.10 * h1(vec2<f32>(vk, fi) + vec2<f32>(8.2, 63.0)));
            col += pad_ring(col, length(pw - vec2<f32>(vx, vy)), rv, mix(teal, tcyn, h1(vec2<f32>(vk, fi) + vec2<f32>(21.0, 3.0))), aa);
        }
    }

    // ---- vertical stubs with end pads (orthogonal variety between lanes) ----
    {
        let sx = hl * 4.6;
        let ck = floor(pw.x / sx);
        if (h1(vec2<f32>(ck, 8.8)) < 0.45 && tv > 0.003) {
            let xp = (f32(ck) + 0.3 + 0.6 * h1(vec2<f32>(ck, 5.5))) * sx;
            let rb = floor(pw.y / (hl * 4.0));
            let ybase = -1.0 + hl * (f32(rb) * 4.0 + h1(vec2<f32>(ck, rb) + vec2<f32>(21.3, 0.0)) * 2.5);
            let len = hl * mix(1.6, 4.5, h1(vec2<f32>(ck, rb) + vec2<f32>(7.9, 33.0)));
            if (pw.y > ybase - hl && pw.y < ybase + len + hl) {
                let d = sdsegT(vec2<f32>(xp, ybase), vec2<f32>(xp, ybase + len), pw).x;
                let wb = hl * 0.085;
                col += teal * sstep(wb + aa, wb - aa, d) * 0.4 * tv;
                col += pad_ring(col, length(pw - vec2<f32>(xp, ybase)), hl * 0.20, teal, aa);
                if (h1(vec2<f32>(ck, rb) + vec2<f32>(31.7, 45.0)) > 0.4) {
                    col += pad_ring(col, length(pw - vec2<f32>(xp, ybase + len)), hl * 0.20, teal, aa);
                }
            }
        }
    }

    // ---- studio environment for the metal: computed once per pixel ----
    // The neural layer breathes on a tiny shared drift so strands hover over
    // the (static) board with a hint of parallax.
    let q = pw + vec2<f32>(sin(t * 0.04), cos(t * 0.031)) * 0.05;

    // ---- neural mesh scaffold: cell grid + neighbour node positions ----
    // chord H1: right link of the fragment's own cell [nC -> nR]
    let gs = 2.0 / dens;                       // cell size in world units
    let base = floor(q / gs);

    var sl     = vec3<f32>(0.0);               // strand light: chrome reflections + aura/pulses
    var msum   = 0.0;                          // total strand coverage (contact shading)
    var glowS  = vec3<f32>(0.0);               // node emissive accumulation

    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let cell = base + vec2<f32>(f32(ox), f32(oy));
            if (h1(cell + vec2<f32>(17.0, 5.0)) > 0.34) {          // node present?
                let np = nodeAt(cell, gs);

                // synapse node: bright bead core + soft halo, slow staggered pulse
                let ph = h1(cell + vec2<f32>(71.0, 29.0));
                let rt = 0.30 + 0.22 * h1(cell + vec2<f32>(13.0, 83.0));   // ~14-21 s period
                let w = pow(0.5 + 0.5 * sin(t * rt + 6.28318 * ph), 7.0);
                let rc = gs * (0.07 + 0.05 * h1(cell + vec2<f32>(41.0, 23.0)));
                let d = length(q - np);
                // synapse bead core: ascending builtin smoothstep mask — a bright dot at
                // the junction pulsing between accent teal and hot white (the soft halo
                // is added just below). Reversed-edge custom sstep removed; this built-in
                // ascending form is proven safe here.
                let bead = 1.0 - smoothstep(rc * 0.40 + aa, rc + aa, d);
                glowS += mix(acc, hotc, 0.30 + 0.50 * w) * bead * (0.55 + 1.25 * w) * glo;

                glowS += acc * exp(-pow(d / (gs * 0.36), 2.0)) * (0.10 + 0.22 * w) * glo;

                // ---- filaments render in the flat top-level pass below ----
            }
        }
    }

    // ---- neural filament mesh — flat, loop-free pass ----
    // This naga/GPU stack silently DROPS position-dependent accumulator writes made
    // inside deeply nested for/if loops (node beads render; identical strand code in
    // the same loop vanishes), so all strand geometry lives here at top level: exactly
    // four candidate chords can cross a fragment's cell — the right-chords of its own
    // and left-neighbour cells, and the down-chords of its own and up-neighbour cells.
    // Each link bows through a per-link jittered midpoint (two straight sub-segments),
    // swells like molten glass as it travels, reflects a banded studio environment off
    // a slow noise field, and some carry signal packets. Only ops proven on this stack:
    // sdsegT / nodeAt / h1 / min / max / select / fract-arithmetic (no spatial sin).

    let nC = nodeAt(base, gs);
    let cR = base + vec2<f32>(1.0, 0.0);
    let cD = base + vec2<f32>(0.0, 1.0);
    let cL = base - vec2<f32>(1.0, 0.0);
    let cU = base - vec2<f32>(0.0, 1.0);
    let nR = nodeAt(cR, gs);
    let nD = nodeAt(cD, gs);
    let nL = nodeAt(cL, gs);
    let nU = nodeAt(cU, gs);

    // node presence — must mirror the bead gate in the loop above exactly
    let prC = select(0.0, 1.0, h1(base + vec2<f32>(17.0, 5.0)) > 0.34);
    let prR = select(0.0, 1.0, h1(cR + vec2<f32>(17.0, 5.0)) > 0.34);
    let prD = select(0.0, 1.0, h1(cD + vec2<f32>(17.0, 5.0)) > 0.34);
    let prL = select(0.0, 1.0, h1(cL + vec2<f32>(17.0, 5.0)) > 0.34);
    let prU = select(0.0, 1.0, h1(cU + vec2<f32>(17.0, 5.0)) > 0.34);

    // chord H1: right link of the fragment's own cell [nC -> nR]
    let gH1 = prC * prR * select(0.0, 1.0, h1(base + vec2<f32>(61.0, 3.0)) > 0.48);
    let mH1 = (nC + nR) * 0.5
            + (vec2<f32>(h1(base + vec2<f32>(67.0, 31.0)), h1(base + vec2<f32>(83.0, 11.0)))
               - vec2<f32>(0.5)) * gs * 0.40;
    let sH1a = sdsegT(nC, mH1, q);
    let sH1b = sdsegT(mH1, nR, q);
    let dH1  = min(sH1a.x, sH1b.x);
    let tH1  = select(0.5 + 0.5 * sH1b.y, 0.5 * sH1a.y, sH1a.x < sH1b.x);

    // chord H2: right link of the left-neighbour cell [nL -> nC]. CRITICAL: uses the
    // SAME hash constants as H1 so that both frames (owner via H1, right-side neighbour
    // via H2) draw an identical curve and agree on link presence for a shared chord.
    // Mismatched per-cell constants made neighbouring cells disagree at lattice lines,
    // painting hard-edged cell-aligned patches wherever a wide cone/coverage crossed one.
    let gH2 = prL * prC * select(0.0, 1.0, h1(cL + vec2<f32>(61.0, 3.0)) > 0.48);
    let mH2 = (nL + nC) * 0.5
            + (vec2<f32>(h1(cL + vec2<f32>(67.0, 31.0)), h1(cL + vec2<f32>(83.0, 11.0)))
               - vec2<f32>(0.5)) * gs * 0.40;
    let sH2a = sdsegT(nL, mH2, q);
    let sH2b = sdsegT(mH2, nC, q);
    let dH2  = min(sH2a.x, sH2b.x);
    let tH2  = select(0.5 + 0.5 * sH2b.y, 0.5 * sH2a.y, sH2a.x < sH2b.x);

    // chord V1: down link of the fragment's own cell [nC -> nD]
    let gV1 = prC * prD * select(0.0, 1.0, h1(base + vec2<f32>(63.0, 5.0)) > 0.48);
    let mV1 = (nC + nD) * 0.5
            + (vec2<f32>(h1(base + vec2<f32>(69.0, 33.0)), h1(base + vec2<f32>(85.0, 14.0)))
               - vec2<f32>(0.5)) * gs * 0.40;
    let sV1a = sdsegT(nC, mV1, q);
    let sV1b = sdsegT(mV1, nD, q);
    let dV1  = min(sV1a.x, sV1b.x);
    let tV1  = select(0.5 + 0.5 * sV1b.y, 0.5 * sV1a.y, sV1a.x < sV1b.x);

    // chord V2: down link of the up-neighbour cell [nU -> nC]. Same hash constants as
    // V1 for cross-frame continuity (see H2 note above).
    let gV2 = prU * prC * select(0.0, 1.0, h1(cU + vec2<f32>(63.0, 5.0)) > 0.48);
    let mV2 = (nU + nC) * 0.5
            + (vec2<f32>(h1(cU + vec2<f32>(69.0, 33.0)), h1(cU + vec2<f32>(85.0, 14.0)))
               - vec2<f32>(0.5)) * gs * 0.40;
    let sV2a = sdsegT(nU, mV2, q);
    let sV2b = sdsegT(mV2, nC, q);
    let dV2  = min(sV2a.x, sV2b.x);
    let tV2  = select(0.5 + 0.5 * sV2b.y, 0.5 * sV2a.y, sV2a.x < sV2b.x);

    // ---- STEP C: per-pixel metal shading + travelling swell + signal packets. ----
    // Every per-link hash (swell phase, packet gate/direction/phase) is evaluated on the
    // OWNER cell with identical constants in both frames that draw a shared chord, so all
    // fields are continuous across lattice lines (the mirror bug that caused boxes).
    let strandF   = 1.0 - 0.55 * calm;               // icon-readability falloff
    let bodEdge   = vec3<f32>(0.040, 0.070, 0.085);  // dark petrol rim (linear) — metal gutters read dark
    let bodCore   = vec3<f32>(0.62, 0.70, 0.82);     // silver core of the cylindrical cross-section
    let hotW      = vec3<f32>(1.05, 1.12, 1.20);     // razor specular white-blue

    // H1 — own-cell right link [nC -> nR]; owner cell = base
    let phH   = h1(base + vec2<f32>(29.0, 57.0));
    let swctr = fract(phH + t * 0.045);                          // molten swell centre drifts slowly
    let swH1  = exp(-pow((tH1 - swctr) / 0.30, 2.0));            // gaussian bulge travelling along tt
    let rH1   = gs * gauge * 0.15 * (0.80 + 0.40 * swH1) * (1.0 - 0.28 * calm);
    let xH1   = dH1 / max(rH1, 1e-4);
    let covH1 = gH1 * max(0.0, 1.0 - xH1 * xH1);                 // quadratic coverage (tube mask)
    let axH1  = exp(-xH1 * xH1 * mix(2.0, 5.0, pol));            // cylindrical cross-section gradient
    let capDk1 = smoothstep(0.72, 1.0, abs(tH1 * 2.0 - 1.0));    // darker toward link caps (rim read)
    sl += (mix(bodEdge, bodCore, axH1) * (1.0 - 0.55 * capDk1)
           + hotW * pow(axH1, mix(24.0, 60.0, pol)) * (1.0 - capDk1)) * covH1;

    // H2 — left-neighbour right link [nL -> nC]; owner cell = cL (SAME constants as H1)
    let phHb  = h1(cL + vec2<f32>(29.0, 57.0));
    let swctrB = fract(phHb + t * 0.045);
    let swH2  = exp(-pow((tH2 - swctrB) / 0.30, 2.0));
    let rH2   = gs * gauge * 0.15 * (0.80 + 0.40 * swH2) * (1.0 - 0.28 * calm);
    let xH2   = dH2 / max(rH2, 1e-4);
    let covH2 = gH2 * max(0.0, 1.0 - xH2 * xH2);
    let axH2  = exp(-xH2 * xH2 * mix(2.0, 5.0, pol));
    let capDk2 = smoothstep(0.72, 1.0, abs(tH2 * 2.0 - 1.0));
    sl += (mix(bodEdge, bodCore, axH2) * (1.0 - 0.55 * capDk2)
           + hotW * pow(axH2, mix(24.0, 60.0, pol)) * (1.0 - capDk2)) * covH2;

    // V1 — own-cell down link [nC -> nD]; owner cell = base (down-link constant set)
    let phV   = h1(base + vec2<f32>(31.0, 59.0));
    let svctr = fract(phV - t * 0.045);
    let swV1  = exp(-pow((tV1 - svctr) / 0.30, 2.0));
    let rV1   = gs * gauge * 0.15 * (0.80 + 0.40 * swV1) * (1.0 - 0.28 * calm);
    let xV1   = dV1 / max(rV1, 1e-4);
    let covV1 = gV1 * max(0.0, 1.0 - xV1 * xV1);
    let axV1  = exp(-xV1 * xV1 * mix(2.0, 5.0, pol));
    let capDk3 = smoothstep(0.72, 1.0, abs(tV1 * 2.0 - 1.0));
    sl += (mix(bodEdge, bodCore, axV1) * (1.0 - 0.55 * capDk3)
           + hotW * pow(axV1, mix(24.0, 60.0, pol)) * (1.0 - capDk3)) * covV1;

    // V2 — up-neighbour down link [nU -> nC]; owner cell = cU (SAME constants as V1)
    let phVb  = h1(cU + vec2<f32>(31.0, 59.0));
    let svctrB = fract(phVb - t * 0.045);
    let swV2  = exp(-pow((tV2 - svctrB) / 0.30, 2.0));
    let rV2   = gs * gauge * 0.15 * (0.80 + 0.40 * swV2) * (1.0 - 0.28 * calm);
    let xV2   = dV2 / max(rV2, 1e-4);
    let covV2 = gV2 * max(0.0, 1.0 - xV2 * xV2);
    let axV2  = exp(-xV2 * xV2 * mix(2.0, 5.0, pol));
    let capDk4 = smoothstep(0.72, 1.0, abs(tV2 * 2.0 - 1.0));
    sl += (mix(bodEdge, bodCore, axV2) * (1.0 - 0.55 * capDk4)
           + hotW * pow(axV2, mix(24.0, 60.0, pol)) * (1.0 - capDk4)) * covV2;

    // ---- signal packets: ~38% of links carry one; polynomial bump glides along tt. ----
    // CRITICAL FIX: the emission MUST be gated by an explicit per-pixel distance
    // falloff around each chord. sdsegT's along-strand parameter has plateau regions
    // far from the segment, so a packet term driven by tt alone leaks onto whole
    // half-planes/cells; per-cell gates then clip the leak into hard-edged lattice-
    // aligned rectangles (the historic "boxes"). The Gaussian below is evaluated from
    // pixel-to-chord distance directly and vanishes away from the strand.
    // Gate/direction/phase come from the OWNER cell with constants shared by both
    // frames, so a packet stream stays continuous as it crosses cell borders. ----
    if (sig > 0.004) {
        // horizontal links (owner = base for H1, cL for H2)
        let pkH  = select(0.0, 1.0, h1(base + vec2<f32>(45.0, 91.0)) > 0.62);
        let dirH = select(-1.0, 1.0, h1(base + vec2<f32>(23.0, 71.0)) > 0.5);
        let fpH  = fract(phH * 2.7 + t * 0.16 * spd * dirH);
        let dwH  = abs(tH1 - fpH);
        let pH   = max(0.0, 1.0 - dwH / 0.13);
        let gsH1 = exp(-pow(dH1 / max(rH1 * 2.4, 1e-5), 2.0));   // per-pixel glow neighborhood
        sl += hotc * gH1 * pkH * pH * pH * (0.30 + 2.2 * covH1) * gsH1 * sig;

        let pkHb = select(0.0, 1.0, h1(cL + vec2<f32>(45.0, 91.0)) > 0.62);
        let dirHb = select(-1.0, 1.0, h1(cL + vec2<f32>(23.0, 71.0)) > 0.5);
        let fpHb = fract(phHb * 2.7 + t * 0.16 * spd * dirHb);
        let dwHb = abs(tH2 - fpHb);
        let pHb  = max(0.0, 1.0 - dwHb / 0.13);
        let gsH2 = exp(-pow(dH2 / max(rH2 * 2.4, 1e-5), 2.0));
        sl += hotc * gH2 * pkHb * pHb * pHb * (0.30 + 2.2 * covH2) * gsH2 * sig;

        // vertical links (owner = base for V1, cU for V2)
        let pkV  = select(0.0, 1.0, h1(base + vec2<f32>(46.0, 92.0)) > 0.62);
        let dirV = select(-1.0, 1.0, h1(base + vec2<f32>(24.0, 72.0)) > 0.5);
        let fpV  = fract(phV * 2.7 - t * 0.16 * spd * dirV);
        let dwV  = abs(tV1 - fpV);
        let pV   = max(0.0, 1.0 - dwV / 0.13);
        let gsV1 = exp(-pow(dV1 / max(rV1 * 2.4, 1e-5), 2.0));
        sl += hotc * gV1 * pkV * pV * pV * (0.30 + 2.2 * covV1) * gsV1 * sig;

        let pkVb = select(0.0, 1.0, h1(cU + vec2<f32>(46.0, 92.0)) > 0.62);
        let dirVb = select(-1.0, 1.0, h1(cU + vec2<f32>(24.0, 72.0)) > 0.5);
        let fpVb = fract(phVb * 2.7 - t * 0.16 * spd * dirVb);
        let dwVb = abs(tV2 - fpVb);
        let pVb  = max(0.0, 1.0 - dwVb / 0.13);
        let gsV2 = exp(-pow(dV2 / max(rV2 * 2.4, 1e-5), 2.0));
        sl += hotc * gV2 * pkVb * pVb * pVb * (0.30 + 2.2 * covV2) * gsV2 * sig;
    }

    msum = min(covH1 + covH2 + covV1 + covV2, 1.0);

    col *= 1.0 - 0.38 * msum;   // strands hover: the board sinks beneath them   // strands hover: board sinks beneath them  
    col += sl * strandF;        // icon readability: strand light recedes lower-center
    col += glowS * (1.0 - 0.60 * calm);

    // gentle vignette keeps the corners deep
    col *= mix(0.52, 1.0, smoothstep(2.6, 0.85, length(pw * vec2<f32>(0.80, 1.0))));

    // whisper split-tone: cool shadows echo the board, warm highs the chrome
    let lum = dot(col, vec3<f32>(0.34));
    col = mix(col * vec3<f32>(0.97, 0.99, 1.05), col * vec3<f32>(1.05, 1.00, 0.96),
              smoothstep(0.40, 1.0, lum));

    // linearize: the swapchain sRGB-encodes on write, so authored display-referred
    // values come back out exactly as written here (no washed pastel)
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    col += vec3<f32>((h1(frag.xy + vec2<f32>(fract(t * 7.13), fract(t * 3.7))) - 0.5) * (1.3 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Strand density", min: 3.0, max: 10.0, def: 5.0 },
        super::EffectParam { name: "Signal pulses", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Pulse speed", min: 0.0, max: 2.0, def: 0.7 },
        super::EffectParam { name: "Glow", min: 0.2, max: 2.5, def: 1.1 },
        super::EffectParam { name: "Circuit visibility", min: 0.0, max: 1.5, def: 0.7 },
        super::EffectParam { name: "Metal polish", min: 0.0, max: 1.0, def: 0.65 },
        super::EffectParam { name: "Strand gauge", min: 0.4, max: 2.2, def: 1.0 },
    ],
};