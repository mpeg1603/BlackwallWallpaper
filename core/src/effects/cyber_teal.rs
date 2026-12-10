//! CYBER TEAL — a procedural teal circuit board: lane-routed copper traces with
//! 45° chamfered hops between rows, via/pad rings at endpoints and junctions,
//! DIP chip footprints with silkscreen labels, dark copper-pour regions on a
//! green-black substrate. Calm signal pulses travel along the runs; density
//! falls off toward the lower center for icon readability.
//! Palette: cyber-teal preset (#090f12 / #26e0c9 / #63d9ff).

pub const EFFECT: super::Effect = super::Effect {
    id: "cyber_teal",
    name: "Cyber Teal",
    description: "Procedural teal PCB — routed traces, via rings and chip footprints with slow signal pulses.",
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

// smoothstep with support for reversed edges
fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn h12(p: vec2<f32>) -> f32 {
    var q = fract(p.xyx * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = h12(i);
    let b = h12(i + vec2<f32>(1.0, 0.0));
    let c = h12(i + vec2<f32>(0.0, 1.0));
    let d = h12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// distance from pp to segment pa-pb
fn sdseg(pa: vec2<f32>, pb: vec2<f32>, pp: vec2<f32>) -> f32 {
    let ba = pb - pa;
    let t = clamp(dot(pp - pa, ba) / max(dot(ba, ba), 1e-9), 0.0, 1.0);
    return length(pp - (pa + ba * t));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let t = u.time;
    var p = (2.0 * frag.xy - res) / res.y;   // y in [-1,1], x scaled by aspect
    let aa = max(2.0 / res.y * 1.15, 3e-4);  // ~pixel footprint

    let dens  = clamp(u.p0.x, 6.0, 24.0);    // trace rows across screen height
    let amp   = clamp(u.p0.y, 0.0, 2.0);     // signal pulse amount
    let spd   = clamp(u.p0.z, 0.0, 2.5);     // signal pulse speed
    let viad  = clamp(u.p0.w, 0.0, 1.0);     // via / pad density
    let chipa = clamp(u.p1.x, 0.0, 2.0);     // chip coverage
    let glo   = clamp(u.p1.y, 0.0, 2.0);     // trace glow

    let h   = 2.0 / dens;                    // lane height
    let amx = max(abs(u.aspect), 1.0);       // horizontal half-extent of p

    let bgA  = vec3<f32>(0.010, 0.034, 0.029);  // deep green-black substrate
    let bgB  = vec3<f32>(0.024, 0.072, 0.056);
    let teal = vec3<f32>(0.10, 0.85, 0.66);     // trace copper-teal
    let tcyn = vec3<f32>(0.30, 0.82, 0.95);     // lighter cyan variant
    let hot  = vec3<f32>(0.74, 1.00, 0.93);     // pulse-hot core

    // ---- substrate: mottled deep green with fine grain ----
    let n1 = vnoise(p * 2.4 + vec2<f32>(4.7));
    let n2 = vnoise(p * 7.5 - vec2<f32>(2.0));
    var col = mix(bgA, bgB, clamp(0.25 + 0.75 * n1, 0.0, 1.0)) * (0.88 + 0.26 * n2);
    col += (h12(frag.xy) - 0.5) * 0.006;

    // ---- copper pour regions: very dark fills with micro-vias and edge contour ----
    let pn   = vnoise(p * vec2<f32>(0.75, 0.95) + vec2<f32>(31.7));
    let pour = sstep(0.62, 0.80, pn);
    col *= 1.0 - 0.30 * pour;
    {
        let sp = max(h * 1.5, 0.06);
        let g  = floor(p / sp);
        let dl = length(fract(p / sp) - vec2<f32>(0.5)) * sp;
        let on = step(0.45, h12(g + vec2<f32>(7.1)));
        col += teal * pour * on * sstep(h * 0.05 + aa, h * 0.04 - aa, dl) * 0.16;
    }
    let cont = exp(-pow((pn - 0.65) / 0.012, 2.0));
    col += vec3<f32>(0.05, 0.28, 0.22) * cont * 0.10;

    // ---- readability calm zone: softer around lower-center for icons (+y is down) ----
    let cd   = vec2<f32>(p.x / 1.35, (p.y - 1.05) / 0.90);
    let calm = exp(-dot(cd, cd) * 1.25);

    // ---- chip footprints (evaluated before traces so bodies occlude them) ----
    var chipocc = 0.0;   // body coverage (darkens wiring underneath)
    var silk    = vec3<f32>(0.0);
    var pins    = vec3<f32>(0.0);
    // anchor QFP placement is decided first so small chips keep clear of it
    let abc = vec2<f32>((h12(vec2<f32>(3.7, 9.1)) - 0.5) * amx * 1.1,
                         -(0.30 + h12(vec2<f32>(8.2, 1.9)) * 0.40));   // upper board area (+y is down)
    let abhs = vec2<f32>(h * (2.6 + 1.2 * h12(vec2<f32>(5.5, 2.2))),
                         h * (2.0 + 1.0 * h12(vec2<f32>(6.6, 4.4))));
    if (chipa > 0.01) {
        let cw = h * 7.5;
        let ch = h * 5.2;
        let cj = floor(p / vec2<f32>(cw, ch));
        let l  = p - (cj + vec2<f32>(0.5)) * vec2<f32>(cw, ch);   // local to chip cell
        let s  = cj * 1.618 + vec2<f32>(13.7, 4.2);
        // presence must be constant per CELL (sample calm at the cell center), or the
        // smooth falloff would clip bodies along curved pixel-level iso-lines
        let cpos = (cj + vec2<f32>(0.5)) * vec2<f32>(cw, ch);
        let ccd  = vec2<f32>(cpos.x / 1.35, (cpos.y - 1.05) / 0.90);
        let calmc = exp(-dot(ccd, ccd) * 1.25);
        // keep small chips out of the anchor chip's footprint + clearance
        let near_anchor = chipa > 0.35 && abs(cpos.x - abc.x) < abhs.x + h * 1.8
                       && abs(cpos.y - abc.y) < abhs.y + h * 2.2;
        let hcell = h12(s) * (1.0 - calmc) * min(chipa, 1.6) / 1.6;   // presence chance
        let hc = select(hcell, -1.0, near_anchor);   // keepout: never place a chip here
        if (h12(s + vec2<f32>(5.9)) < hc) {
            let jit = h22s(s);
            let cc  = vec2<f32>((jit.x - 0.5) * h * 0.3, (jit.y - 0.5) * h * 0.3);
            var hw  = h * (1.05 + 1.45 * jit.x);
            var hh  = h * (0.78 + 1.05 * jit.y);
            if (h12(s + vec2<f32>(9.3)) > 0.7) { let tt = hw; hw = min(hh, cw * 0.5 - h * 1.1); hh = min(tt, ch * 0.5 - h * 1.3); }
            hw = min(hw, cw * 0.5 - h * 1.1);   // keep pins + silkscreen inside the cell
            hh = min(hh, ch * 0.5 - h * 1.3);
            let vert = h12(s + vec2<f32>(3.1)) > 0.6;                        // pin rows on L/R vs T/B
            var q2 = abs(l - cc);
            if (vert) { q2 = q2.yx; }                                         // horizontal-chip space
            let bnd  = max(q2 - vec2<f32>(hw, hh), vec2<f32>(0.0));
            let boxd = length(bnd) + min(max(q2.x - hw, q2.y - hh), 0.0);

            // body fill: darker than substrate
            let body = sstep(aa * 1.5, -aa * 1.5, boxd);
            chipocc = max(chipocc, body);
            col = mix(col, vec3<f32>(0.008, 0.020, 0.019), body * 0.92);

            // silkscreen outline just outside the body + pin-1 dot
            let so   = hw + h * 0.30;
            let shh  = hh + h * 0.30;
            var q3 = abs(l - cc);
            if (vert) { q3 = q3.yx; }
            let bnd2  = max(q3 - vec2<f32>(so, shh), vec2<f32>(0.0));
            var boxd2 = length(bnd2) + min(max(q3.x - so, q3.y - shh), 0.0);
            let stroke = sstep(h * 0.055 + aa, h * 0.028 - aa, abs(boxd2));
            let p1dot = sstep(h * 0.14 + aa, h * 0.10 - aa,
                abs(length((l - cc) - vec2<f32>(-so, shh)) - h * 0.16));   // pin-1 ring at top-left
            silk += vec3<f32>(0.72, 0.86, 0.82) * (stroke * 0.22 + p1dot * 0.14);

            // DIP pin pads along the two long edges (in chip space: top/bottom rows)
            let ps = h * 0.85;                     // pin pitch
            let pdx = abs(fract((q2.x + hw) / ps) - 0.5) * ps;              // dist to nearest pin center x
            let prow = hh + h * 0.36;
            let pdy = abs(q2.y - prow);
            let edge_ok = sstep(hw - ps * 0.4, hw - ps * 1.0, q2.x) ;       // pins only along body width
            let padm = sstep(h * 0.20 + aa, h * 0.16 - aa, pdx)
                     * sstep(h * 0.13 + aa, h * 0.10 - aa, pdy)
                     * edge_ok;
            let pshade = 0.45 + 0.30 * h12(vec2<f32>(floor((q2.x + hw) / ps), select(0.0, 1.0, q2.y > 0.0)));
            pins += vec3<f32>(0.62, 0.78, 0.74) * padm * pshade;

            // tiny silkscreen label dashes near the chip corner
            if (h12(s + vec2<f32>(17.9)) > 0.45) {
                let lx = l - cc - vec2<f32>(-hw, hh + h * 1.0);
                if (lx.x > -h * 0.1 && lx.x < h * 2.0 && abs(lx.y) < h * 0.15) {
                    let idx = floor((lx.x + h * 0.1) / (h * 0.24));
                    if (h12(vec2<f32>(idx, s.x)) > 0.3) {
                        silk += vec3<f32>(0.80, 0.90, 0.86) * 0.07;
                    }
                }
            }
        }
    }

    // ---- one large QFP-style anchor chip at a stable spot in the upper board ----
    if (chipa > 0.35) {
        let bc = abc;
        let bhs = abhs;
        let lp = p - bc;
        let qb   = abs(lp) - bhs;
        let boxb = length(max(qb, vec2<f32>(0.0))) + min(max(qb.x, qb.y), 0.0);
        if (boxb < h * 1.6) {
            let bodyB = sstep(aa * 1.5, -aa * 1.5, boxb);
            chipocc = max(chipocc, bodyB);
            col = mix(col, vec3<f32>(0.008, 0.020, 0.019), bodyB * 0.94);

            // silkscreen frame + pin-1 ring at a corner
            let qb2  = abs(lp) - (bhs + h * 0.35);
            let boxb2 = length(max(qb2, vec2<f32>(0.0))) + min(max(qb2.x, qb2.y), 0.0);
            silk += vec3<f32>(0.72, 0.86, 0.82) * sstep(h * 0.06 + aa, h * 0.03 - aa, abs(boxb2)) * 0.24;
            let p1r = sstep(h * 0.15 + aa, h * 0.11 - aa,
                      abs(length(lp - vec2<f32>(-bhs.x - h * 0.7, bhs.y + h * 0.7)) - h * 0.18));
            silk += vec3<f32>(0.80, 0.90, 0.86) * p1r * 0.16;

            // pins on all four sides (dot rows just outside the body edges)
            let pspc = h * 0.7;
            let tb_ok = sstep(bhs.x - pspc, bhs.x - pspc * 1.8, abs(lp.x));
            let lr_ok = sstep(bhs.y - pspc, bhs.y - pspc * 1.8, abs(lp.y));
            let pdx = abs(fract((lp.x + bhs.x) / pspc) - 0.5) * pspc;
            let tby = abs(abs(lp.y) - (bhs.y + h * 0.34));
            let pm = sstep(h * 0.20 + aa, h * 0.15 - aa, pdx) * sstep(h * 0.13 + aa, h * 0.10 - aa, tby) * tb_ok;
            let pdy = abs(fract((lp.y + bhs.y) / pspc) - 0.5) * pspc;
            let txX = abs(abs(lp.x) - (bhs.x + h * 0.34));
            let pm2 = sstep(h * 0.13 + aa, h * 0.10 - aa, pdy) * sstep(h * 0.20 + aa, h * 0.15 - aa, txX) * lr_ok;
            pins += vec3<f32>(0.62, 0.78, 0.74) * (pm + pm2) * 0.55;

            // silkscreen label dashes above the chip
            let ll = lp - vec2<f32>(-bhs.x, bhs.y + h * 1.0);
            if (ll.x > -h * 0.2 && ll.x < h * 2.4 && abs(ll.y) < h * 0.22) {
                let idx2 = floor((ll.x + h * 0.2) / (h * 0.34));
                if (h12(vec2<f32>(idx2, 7.7)) > 0.3) {
                    silk += vec3<f32>(0.80, 0.90, 0.86) * 0.10;
                }
            }
        }
    }

    // ---- horizontal trace lanes with chamfered level hops ----
    let cs = h * 3.0;                        // cell size along x (routing cells)
    let wbase = h * (0.075 + 0.045 * h12(vec2<f32>(7.7, dens)));
    let i0 = floor((p.y + 1.0) / h);

    for (var k = -1; k <= 1; k += 1) {
        let fi = i0 + f32(k);
        // a minority of lanes drift toward cyan, like mixed mask layers on real boards
        let tcol = mix(teal, tcyn, step(0.72, h12(vec2<f32>(fi, 91.4))) * 0.6);
        let yb = -1.0 + h * (fi + 0.5) + (h12(vec2<f32>(fi, 3.71)) - 0.5) * 0.40 * h;

        // routing node levels and cell presence around p.x
        let jj = floor(p.x / cs);
        let fjj = f32(jj);
        var lvA = h12(vec2<f32>(fjj, fi * 7.31 + 11.0));
        var lvB = h12(vec2<f32>(fjj + 1.0, fi * 7.31 + 11.0));
        let lA = select(0.0, -1.0, lvA < 0.13) + select(0.0, 1.0, lvA > 0.87);
        let lB = select(0.0, -1.0, lvB < 0.13) + select(0.0, 1.0, lvB > 0.87);
        let psj = h12(vec2<f32>(fjj * 1.71 + 9.2, fi * 5.13 + 4.0));
        let psm = h12(vec2<f32>((fjj - 1.0) * 1.71 + 9.2, fi * 5.13 + 4.0));
        let psp = h12(vec2<f32>((fjj + 1.0) * 1.71 + 9.2, fi * 5.13 + 4.0));

        if (psj > 0.26) {
            // polyline: run at level A -> 45° chamfer -> run at level B
            let xa = fjj * cs;
            let xb = xa + cs;
            let ya = yb + h * lA;
            let yd = yb + h * lB;
            let ad = abs(yd - ya);
            let slack = max(cs - ad, h * 0.4);
            let x1 = xa + slack * 0.42;
            let x2 = x1 + ad;
            var d = sdseg(vec2<f32>(xa, ya), vec2<f32>(x1, ya), p);
            d = min(d, sdseg(vec2<f32>(x1, ya), vec2<f32>(x2, yd), p));
            d = min(d, sdseg(vec2<f32>(x2, yd), vec2<f32>(xb, yd), p));

            // bus lanes: a parallel companion trace following the same routing
            if (h12(vec2<f32>(fi, 61.3)) < 0.30) {
                let bs = select(-1.0, 1.0, h12(vec2<f32>(fi, 65.9)) > 0.5);
                let ps2 = p + vec2<f32>(0.0, h * bs * 0.48);
                d = min(d, sdseg(vec2<f32>(xa, ya), vec2<f32>(x1, ya), ps2));
                d = min(d, sdseg(vec2<f32>(x1, ya), vec2<f32>(x2, yd), ps2));
                d = min(d, sdseg(vec2<f32>(x2, yd), vec2<f32>(xb, yd), ps2));
            }

            let cbri = 0.85 + 0.3 * h12(vec2<f32>(fjj, fi * 3.3));
            let brite = (0.55 + 0.55 * h12(vec2<f32>(fi, 19.7))) * cbri;
            let occ = 1.0 - 0.96 * chipocc;
            let calmf = 1.0 - 0.38 * calm;
            let corem = sstep(wbase + aa, wbase - aa, d);
            col += mix(tcol, hot, 0.18) * (corem * brite * occ * calmf * 0.95);
            col += tcol * exp(-max(d - wbase, 0.0) / (h * 0.30)) * 0.10 * glo * occ;

            // signal pulse traveling along the run (direction alternates per lane)
            if (amp > 0.005) {
                let sd = select(-1.0, 1.0, h12(vec2<f32>(fi, 77.7)) > 0.5);
                let wf = 0.30 + 0.16 * h12(vec2<f32>(fi, 88.8));
                let arg = (p.x * sd - t * spd) * wf + fi * 1.73;
                let wv = pow(0.5 + 0.5 * sin(arg), 10.0);
                col += mix(tcol, hot, 0.6) * wv * (corem * 1.6 + exp(-max(d - wbase, 0.0) / (h * 0.3)) * 0.14)
                       * amp * occ * calmf;
            }

            // endpoint pads where the run starts/ends at a presence boundary
            let pr = h * 0.24;
            if (psm <= 0.26) {
                let dd = length(p - vec2<f32>(xa + h * 0.42, ya));
                col += pad_ring(col, dd, pr * occ, teal, aa);   // pads shrink under chips too
            }
            if (psp <= 0.26) {
                let dd = length(p - vec2<f32>(xb - h * 0.42, yd));
                col += pad_ring(col, dd, pr * occ, teal, aa);
            }
        }

        // scattered vias snapped near the lane line (donut: bright ring, dark hole)
        let sv = h * 2.4;
        let vk = floor(p.x / sv);
        let fv = f32(vk);
        let vsd = h12(vec2<f32>(fv, fi * 6.7 + 2.9));
        if (vsd < viad * 0.45) {
            let vx = (fv + 0.30 + 0.5 * h12(vec2<f32>(fv, fi * 9.1))) * sv;
            let vy = yb + (h12(vec2<f32>(fv, fi * 4.4)) - 0.5) * 1.1 * h;
            let rv = h * (0.10 + 0.11 * h12(vec2<f32>(fv, fi * 8.2))) * (1.0 - 0.96 * chipocc);
            let dd = length(p - vec2<f32>(vx, vy));
            col += pad_ring(col, dd, rv, mix(teal, tcyn, h12(vec2<f32>(fv, fi))), aa);
        }
    }

    // ---- vertical stubs with end pads (orthogonal variety) ----
    {
        let sx = h * 3.4;
        let ck = floor(p.x / sx);
        let fck = f32(ck);
        if (h12(vec2<f32>(fck, 8.8)) < 0.5) {
            let xp = (fck + 0.30 + 0.6 * h12(vec2<f32>(fck, 5.5))) * sx;
            let rb = floor(p.y / (h * 4.0));
            let frb = f32(rb);
            let ybase = -1.0 + h * (frb * 4.0 + h12(vec2<f32>(fck, frb + 21.3)) * 2.5);
            let len = h * mix(2.0, 6.0, h12(vec2<f32>(fck, frb + 7.9)));
            if (p.y > ybase - h && p.y < ybase + len + h) {
                let occ = 1.0 - 0.96 * chipocc;
                let d = sdseg(vec2<f32>(xp, ybase), vec2<f32>(xp, ybase + len), p);
                col += mix(teal, hot, 0.15) * sstep(wbase + aa, wbase - aa, d) * 0.75 * occ;
                col += teal * exp(-max(d - wbase, 0.0) / (h * 0.30)) * 0.09 * glo * occ;
                if (amp > 0.005) {
                    let arg = (p.y - t * spd * 0.8) * 0.42 + fck * 2.1;
                    let wv = pow(0.5 + 0.5 * sin(arg), 8.0);
                    col += mix(teal, hot, 0.6) * wv * sstep(wbase + aa, wbase - aa, d) * amp * occ;
                }
                // pad rings capping both ends of the stub
                let pr2 = h * 0.22 * occ;
                col += pad_ring(col, length(p - vec2<f32>(xp, ybase)), pr2, teal, aa);
                if (h12(vec2<f32>(fck, frb + 31.7)) > 0.4) {
                    col += pad_ring(col, length(p - vec2<f32>(xp, ybase + len)), pr2, teal, aa);
                }
            }
        }
    }

    // ---- composite chip silkscreen/pins over traces ----
    col += silk + pins;
    col *= 1.0 - 0.35 * chipocc;   // body slightly darker overall pass (fill already applied)

    // gentle vignette, then done
    col *= smoothstep(2.7, 0.75, length(p * vec2<f32>(0.82, 1.0)));
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

fn h22s(p: vec2<f32>) -> vec2<f32> {
    var q = fract(p.xyx * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yy) * q.zy);
}

// donut pad: color delta for a bright annulus of radius r with a darkened hole
fn pad_ring(base: vec3<f32>, dd: f32, r: f32, tint: vec3<f32>, aa: f32) -> vec3<f32> {
    let th = max(r * 0.42, 1.5 * aa);
    let outer = sstep(r + aa, r - aa, dd);
    let inner = sstep(r - th + aa, r - th - aa, dd);
    return base * (-0.65 * inner) + tint * (outer - inner) * 0.9;
}
"#,
    params: &[
        super::EffectParam { name: "Trace density", min: 6.0, max: 24.0, def: 15.0 },
        super::EffectParam { name: "Signal pulses", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Pulse speed", min: 0.0, max: 2.5, def: 0.8 },
        super::EffectParam { name: "Via density", min: 0.0, max: 1.0, def: 0.75 },
        super::EffectParam { name: "Chip coverage", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Trace glow", min: 0.0, max: 2.0, def: 1.0 },
    ],
};