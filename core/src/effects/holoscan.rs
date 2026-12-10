//! HOLOSCAN — dark holographic glass fighting interference: a faint lattice
//! signal under scanlines and a rolling refresh head, torn apart by random
//! corruption blocks (slice-sheared RGB-split copies, dead slabs, static
//! bursts), full-width sync tears and band dropouts. Cyan/amber phosphor on
//! black glass; the lower-center stays calm so desktop icons survive.

pub const EFFECT: super::Effect = super::Effect {
    id: "holoscan",
    name: "Holo Scan",
    description: "Scanline holo-glass torn by random RGB-split glitch blocks and sync tears.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=scanline density y=flicker rate z=patch density w=sweep roll speed
    p1: vec4<f32>, // x=misregistration amount y=warm/cool phosphor (0 cyan..1 amber)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }
fn lum(c: vec3<f32>) -> f32   { return dot(c, vec3<f32>(0.299, 0.587, 0.114)); }

// The "content" glitch blocks displace/clone: a dim holo lattice with a
// travelling refresh head. Kept dark on purpose — wallpaper first, icons win.
fn holo_scene(q: vec2<f32>, sweep_y: f32, shim: f32, phosphor: vec3<f32>) -> vec3<f32> {
    let gx = abs(fract(q.x * 6.0) - 0.5);            // vertical lattice lines
    let gy = abs(fract(q.y * 8.0) - 0.5);            // horizontal lattice lines
    let lat = exp(-gx * 26.0) + exp(-gy * 30.0);     // thin cores, quick falloff

    // refresh head: the sweep band flares the lattice as it rolls down the glass
    let head = exp(-abs(q.y - sweep_y) * 30.0);
    var c = phosphor * lat * (0.05 + head * 0.7);

    // slow interference shimmer so the glass never feels truly still
    c += phosphor * 0.011 * (0.5 + 0.5 * sin(q.y * 3.7 + shim));
    c += phosphor * 0.007;                           // whisper of ambient glow
    return c;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    let p = (2.0 * frag.xy - res) / res.y;           // normalized, +y is screen-down
    let t = u.time;

    let sline  = clamp(u.p0.x, 8.0, 160.0);   // scanlines across the height
    let rate   = clamp(u.p0.y, 0.0, 3.0);     // flicker: re-roll speed of all glitch state
    let dens   = clamp(u.p0.z, 0.0, 1.0);     // patch density (share of blocks that go live)
    let roll   = clamp(u.p0.w, 0.0, 2.0);     // refresh-sweep roll speed
    let misreg = clamp(u.p1.x, 0.0, 1.5);     // RGB separation amount

    let phosphor_cyan  = vec3<f32>(0.25, 0.85, 1.0);
    let phosphor_amber = vec3<f32>(1.0, 0.72, 0.25);
    let phosphor = mix(phosphor_cyan, phosphor_amber, clamp(u.p1.y, 0.0, 1.0));

    // Quantized glitch clock: every flickery element re-rolls on this beat.
    let stepT   = floor(t * mix(0.6, 4.0, rate / 3.0));
    let sweep_y = fract(0.25 + t * roll * 0.13) * 2.3 - 1.15;   // rolls top -> bottom
    let shim    = t * 0.6;

    // ---- per-band lateral shear: whisper of life everywhere, rare hard sync tears ----
    let rowH = max(res.y / sline, 3.0);
    let row = floor(frag.y / rowH);
    let dxRow = (hash12(vec2<f32>(row * 1.7, stepT)) - 0.5)
              * mix(0.008, 0.030, min(rate, 1.5) / 1.5) * smoothstep(0.05, 0.4, rate);

    var tearDx = 0.0;
    let htear = hash12(vec2<f32>(row * 3.7 + 91.0, stepT * 1.31));
    if (htear > 0.972) {   // ~3% of bands snap sideways on the beat: full-width tears
        tearDx = (hash12(vec2<f32>(row * 5.3 + 17.0, stepT * 2.17)) - 0.5) * 0.7;
    }

    // base signal (tears shear the whole row's lattice sideways)
    var col = holo_scene(p + vec2<f32>(dxRow + tearDx, 0.0), sweep_y, shim, phosphor);

    // glint along torn bands: follows the lattice lines, not a flat row wash
    let gx0 = abs(fract(p.x * 6.0) - 0.5);
    let gy0 = abs(fract(p.y * 8.0) - 0.5);
    let lat0 = exp(-gx0 * 26.0) + exp(-gy0 * 30.0);
    col += mix(phosphor, vec3<f32>(1.0), 0.4) * abs(tearDx) * lat0 * 1.2;

    // ---- random glitch patches: rectangular corruption blocks on a coarse grid ----
    if (dens > 0.01) {
        let cs = vec2<f32>(0.48, 0.27);                          // wide cell strips
        let cid = floor((p + vec2<f32>(u.aspect, 1.0)) / cs);    // >= 0 everywhere
        let cmin = cid * cs - vec2<f32>(u.aspect, 1.0);

        // keep the lower-center calm (icon territory): fewer blocks down there
        let dcalm = length((p - vec2<f32>(0.0, 0.45)) * vec2<f32>(0.75, 1.15));
        let pAct = dens * mix(0.22, 1.0, smoothstep(0.15, 0.7, dcalm));

        let rOn = hash12(cid + vec2<f32>(stepT * 7.31, stepT * 5.17) + 3.7);
        if (rOn < pAct) {
            // sub-rectangle inside the cell so block sizes vary
            let rw = mix(0.35, 1.00, hash12(cid + vec2<f32>(11.3, stepT * 3.9))) * cs.x;
            let rh = mix(0.30, 0.85, hash12(cid + vec2<f32>(23.7, stepT * 4.3))) * cs.y;
            let rx = cmin.x + hash12(cid + vec2<f32>(31.1, stepT * 6.1)) * (cs.x - rw);
            let ry = cmin.y + hash12(cid + vec2<f32>(47.9, stepT * 2.9)) * (cs.y - rh);

            if (p.x >= rx && p.x < rx + rw && p.y >= ry && p.y < ry + rh) {
                // horizontal slice shears inside the block: torn-stack displacement
                let sl = floor((p.y - ry) / max(rh / 4.0, 1e-3));
                let hs = hash12(vec2<f32>(cid.x * 3.1 + sl * 7.7, stepT * 9.3 + cid.y));
                let dxP = (hs - 0.5) * mix(0.08, 0.42, fract(hs * 13.7));

                // per-slice datamosh smear: some slices stretch their content
                // horizontally into macroblock bleed streaks, others stay sharp
                let f = mix(1.0, 0.25, step(0.55, fract(hs * 29.7)));
                let sxr = rx + (p.x - rx + dxP) * f;   // sharp: displaced copy; smeared: streaked

                let rT = hash12(cid * vec2<f32>(1.9, 3.3) + vec2<f32>(stepT * 1.7, stepT * 2.3));
                if (rT < 0.50) {
                    // displaced copy of the signal with mild RGB split
                    let ms = misreg * mix(0.012, 0.035, fract(hs * 7.1));
                    let lr = lum(holo_scene(vec2<f32>(sxr + ms, p.y), sweep_y, shim, phosphor));
                    let lg = lum(holo_scene(vec2<f32>(sxr, p.y), sweep_y, shim, phosphor));
                    let lb = lum(holo_scene(vec2<f32>(sxr - ms, p.y), sweep_y, shim, phosphor));
                    col = vec3<f32>(lr, lg, lb) * 2.2 + phosphor * 0.03;
                } else if (rT < 0.68) {
                    // dead slab: signal crushed but still present, faint grain
                    let n = hash12(vec2<f32>(floor(frag.x), floor(frag.y)) + stepT * 5.0);
                    col = holo_scene(p + vec2<f32>(dxP * 0.25, 0.0), sweep_y, shim, phosphor) * 0.22
                        + vec3<f32>(n * 0.008) + phosphor * 0.004;
                } else if (rT < 0.90) {
                    // heavy chroma split: the copy torn far apart into R/B ghosts
                    let ms = misreg * mix(0.05, 0.13, fract(hs * 5.3)) + 0.02;
                    let lr = lum(holo_scene(vec2<f32>(sxr + ms, p.y), sweep_y, shim, phosphor));
                    let lg = lum(holo_scene(vec2<f32>(sxr, p.y), sweep_y, shim, phosphor));
                    let lb = lum(holo_scene(vec2<f32>(sxr - ms, p.y), sweep_y, shim, phosphor));
                    col = vec3<f32>(lr, lg, lb) * 1.8 + phosphor * 0.04;
                } else {
                    // static burst: coarse noise fill flickering on every beat
                    let n = hash12(floor(frag.xy * 0.75) + vec2<f32>(stepT * 37.0, stepT * 91.0));
                    col = mix(vec3<f32>(0.9), phosphor, 0.45) * n * n * 0.45;
                }
            }
        }
    }

    // ---- signal dropouts: rare dead rows blink out on the beat ----
    if (rate > 0.1 && hash12(vec2<f32>(row * 9.1 + 53.0, stepT * 1.7)) > 0.986) {
        col *= 0.07;
    }

    // ---- scanlines over everything: `sline` real lines across the frame height.
    // Shallow depth keeps dark glass clean; bright signal still gets CRT ribbing.
    let scan = 0.91 + 0.09 * sin(frag.y * (sline / res.y) * 6.2831853);
    col *= scan;

    // rolling analog noise floor
    let an = hash12(vec2<f32>(floor(frag.x * 0.5), floor(frag.y) + stepT));
    col += vec3<f32>(0.010, 0.012, 0.014) * an * (0.35 + rate * 0.35);

    // vignette + grain
    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.78, 1.0)));
    col *= mix(0.45, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Scanline density", min: 8.0, max: 160.0, def: 70.0 },
        super::EffectParam { name: "Flicker rate", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Patch density", min: 0.0, max: 1.0, def: 0.35 },
        super::EffectParam { name: "Roll speed", min: 0.0, max: 2.0, def: 0.8 },
        super::EffectParam { name: "Misregistration", min: 0.0, max: 1.5, def: 0.6 },
        super::EffectParam { name: "Phosphor (cyan-amber)", min: 0.0, max: 1.0, def: 0.12 },
    ],
};
