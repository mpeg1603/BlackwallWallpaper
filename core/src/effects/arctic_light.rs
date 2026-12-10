//! ARCTIC LIGHT — arctic twilight over an icy plain: teal ray curtains drift through
//! the upper sky while six-armed dendrite snowflakes fall *down* (wind-aware parallax)
//! past pale snow drifts. Palette family of the arctic-light preset: deep navy zenith
//! (#0a333f/#1e4c8c family), ice-blue mids, pale #f2f5fa horizon, url-teal #0e728b glow.

pub const EFFECT: super::Effect = super::Effect {
    id: "arctic_light",
    name: "Arctic Light",
    description: "Arctic twilight: teal ray curtains over icy drifts as crystalline snowflakes fall downwind.",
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
fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// Six-armed dendrite snowflake coverage in flake-local coords (|uv| ~ 1 = arm tips).
// The angle is folded onto the nearest of six arm axes, so every arm is mirror-symmetric
// and the crystal has true 6-fold structure: tapered main arms plus two pairs of angled
// side branches. `sd` jitters branch placement/width per instance; `rot` spins the star.
fn crystal(uv: vec2<f32>, rot: f32, sd: f32) -> f32 {
    let r = length(uv);
    if (r > 1.06) { return 0.0; }
    let seg = 1.0471975832; // pi/3 between arm axes
    let a0 = atan2(uv.y, uv.x) + rot;
    let am = a0 + seg * 0.5;
    let dA = abs(am - seg * floor(am / seg) - seg * 0.5); // [0, pi/6]: angle to nearest arm
    let c = r * cos(dA); // distance along that arm axis
    let s = r * sin(dA); // across-axis offset (mirrored by construction)

    // Glowing core hub, slightly scalloped toward the arm roots.
    let rc = 0.155 + 0.045 * cos(dA * 6.0);
    var v = 1.0 - smoothstep(rc - 0.05, rc + 0.05, r);

    // Main arms: thin tapered rays reaching almost to the rim.
    let tA = clamp(c / 0.97, 0.0, 1.0);
    let hwArm = mix(0.080, 0.016, tA) * (0.85 + 0.30 * sd);
    v = max(v, (1.0 - smoothstep(hwArm - 0.030, hwArm + 0.030, s))
             * (1.0 - smoothstep(0.90, 1.02, tA)));

    // Side branch pair 1: rooted mid-arm, angled ~60 deg off the arm, longer outward.
    let b1 = 0.34 + 0.10 * sd;
    let L1 = 0.30 + 0.12 * sd;
    let dir1 = vec2<f32>(0.50, 0.866);
    var e = vec2<f32>(c - b1, s);
    let t1 = dot(e, dir1);
    let p1 = abs(e.x * dir1.y - e.y * dir1.x);
    let hw1 = mix(0.050, 0.014, clamp(t1 / L1, 0.0, 1.0));
    v = max(v, (1.0 - smoothstep(hw1 - 0.030, hw1 + 0.030, p1))
             * smoothstep(-0.02, 0.05, t1)
             * (1.0 - smoothstep(L1 * 0.80, L1 * 1.05, t1)));

    // Side branch pair 2: shorter ticks near the tips, steeper angle.
    let b2 = 0.63 + 0.06 * sd;
    let L2 = 0.20 + 0.08 * (1.0 - sd);
    let dir2 = vec2<f32>(0.26, 0.966);
    e = vec2<f32>(c - b2, s);
    let t2 = dot(e, dir2);
    let p2 = abs(e.x * dir2.y - e.y * dir2.x);
    let hw2 = mix(0.040, 0.012, clamp(t2 / L2, 0.0, 1.0));
    v = max(v, (1.0 - smoothstep(hw2 - 0.030, hw2 + 0.030, p2))
             * smoothstep(-0.02, 0.05, t2)
             * (1.0 - smoothstep(L2 * 0.80, L2 * 1.05, t2)));

    return clamp(v, 0.0, 1.0) * (1.0 - smoothstep(0.98, 1.06, r));
}

// One parallax layer of structured snowflakes on a jittered lattice that scrolls with
// `flow` (falling = +y flow in this sky-up space; wind shifts it negatively in x so
// flakes drift toward +x for wind > 0). A 3x3 cell scan keeps big flakes from clipping.
fn flake_layer(col: vec3<f32>, p: vec2<f32>, t: f32, flow: vec2<f32>, densC: f32, fsz: f32,
               scale: vec2<f32>, seedO: f32, thresh: f32, rMin: f32, rMax: f32) -> vec3<f32> {
    let g = p * scale + flow;
    let cell = floor(g);
    var oc = col;
    for (var kx = -1; kx <= 1; kx++) {
        for (var ky = -1; ky <= 1; ky++) {
            let m = cell + vec2<f32>(f32(kx), f32(ky));
            if (hash12(m + seedO) < thresh * densC) {
                let hv = vec2<f32>(hash12(m - seedO + 3.7), hash12(m + seedO + 9.1));
                // Centre inside the home cell, with a small per-flake flutter wobble.
                var jc = 0.08 + 0.84 * hv;
                jc.x += 0.045 * sin(t * (1.1 + hv.y) + hv.x * 40.0);
                jc.y += 0.030 * cos(t * (0.9 + hv.x) + hv.y * 31.0);
                let d = g - m - jc;
                let R = min((rMin + (rMax - rMin) * hash12(m + seedO + 17.3)) * fsz, 0.46);
                let dist = length(d);
                if (dist < R * 1.35) {
                    let uvq = d / R;
                    let rot = hv.x * 6.2831853;
                    let sdv = hash12(m + seedO + 5.9);
                    let cov = crystal(uvq, rot, sdv);
                    // Slate rim from a ~16% dilated copy — keeps crystals legible on the
                    // pale horizon as well as against the dark zenith.
                    let covO = crystal(uvq * 0.84, rot, sdv);
                    let halo = (1.0 - smoothstep(R * 0.55, R * 1.30, dist)) * 0.15;
                    oc = mix(oc, vec3<f32>(0.47, 0.58, 0.74), halo);
                    oc = mix(oc, vec3<f32>(0.26, 0.37, 0.55), clamp(covO - cov, 0.0, 1.0) * 0.40);
                    oc = mix(oc, vec3<f32>(0.96, 0.975, 1.0), cov * 0.94);
                }
            }
        }
    }
    return oc;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up: +y is the top of the screen
    let t = u.time;

    let densC = clamp(u.p0.x, 0.0, 2.0);   // snowfall density
    let fsz   = clamp(u.p0.y, 0.5, 2.2);   // flake size multiplier
    let aurI  = clamp(u.p0.z, 0.0, 2.5);   // aurora intensity
    let wind  = clamp(u.p0.w, -1.0, 1.0);  // wind: -1 gales left … +1 gales right
    let aflow = clamp(u.p1.x, 0.2, 3.0);   // aurora flow / sway speed
    let hglow = clamp(u.p1.y, 0.0, 1.0);   // horizon glow

    // Twilight sky: pale #f2f5fa horizon melting through ice-blue into a deep navy zenith.
    var col = mix(vec3<f32>(0.949, 0.961, 0.980), vec3<f32>(0.737, 0.847, 0.890),
                  smoothstep(-0.85, -0.05, p.y));
    col = mix(col, vec3<f32>(0.042, 0.128, 0.262), smoothstep(0.02, 0.92, p.y));

    // AURORA — three teal ray curtains in the upper sky. Rays slide and lean with the
    // wind; the whole band sways gently on its own. Emissive so it reads at a glance.
    let aurDeep = vec3<f32>(0.04, 0.36, 0.46);  // deep url-teal in shadowed heights
    let aurMid  = vec3<f32>(0.12, 0.70, 0.72);  // teal-cyan body
    let aurHi   = vec3<f32>(0.58, 0.96, 0.90);  // green-cyan hot filament cores

    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let ph = t * aflow * (0.24 + 0.06 * fi) + fi * 2.15; // slow curtain evolution
        let lean = wind * (0.30 + 0.16 * fi);                // downwind ray tilt

        // Wavy bottom edge of the curtain hanging in the upper sky.
        let baseY = 0.10 + fi * 0.17
                  + sin(p.x * (1.15 + fi * 0.45) + ph * 1.35) * (0.15 - fi * 0.028)
                  + sin(p.x * (2.70 - fi * 0.50) - ph * 0.85) * 0.06;
        let yy = p.y - baseY; // height above the bottom edge

        // Ray coordinate: slides downwind (faster with wind) and shears with altitude,
        // so strong wind visibly tilts and races the rays.
        let rx = p.x * (5.5 + fi * 2.4)
               - t * aflow * (0.55 + wind * 2.1 + fi * 0.2)
               - lean * 2.6 * max(yy, 0.0);

        // Beating sines cluster rays into patches instead of an even comb.
        let beat = sin(p.x * (3.6 + fi * 0.9) - ph * 1.7) * 0.55
                 + sin(p.x * 8.70 + ph * 0.80) * 0.45;
        let rayS = 0.5 + 0.5 * sin(rx);
        let rays = pow(rayS, 4.0) * 0.72 + pow(0.5 + 0.5 * sin(rx * 2.3 + 1.7), 6.0) * 0.55;

        // Bright just above the bottom edge, dissolving with altitude so the deep
        // zenith stays visible between ray clusters.
        let env = smoothstep(-0.10, 0.08, yy) * exp(-max(yy, 0.0) * (1.55 + fi * 0.42));
        let patchy = 0.30 + 0.70 * smoothstep(-0.5, 0.9, beat);

        // Faint sheet-veil first so each curtain reads as a body of light …
        col = mix(col, aurMid, clamp(env * (0.10 - fi * 0.03) * aurI, 0.0, 0.38));
        // … then the emissive rays and hot cores on top.
        let amt = clamp(rays * env * patchy * aurI * (0.85 - fi * 0.18), 0.0, 1.2);
        col += mix(aurMid, aurDeep, clamp(yy * 0.85 + fi * 0.12, 0.0, 1.0)) * amt;
        col = mix(col, aurHi, clamp(amt - 0.75, 0.0, 1.0) * 0.55);
    }

    // Faint warm ivory band hugging the horizon (keeps the old dawn-warmth knob alive).
    let hb = smoothstep(-0.95, -0.30, p.y) * (1.0 - smoothstep(0.05, 0.55, p.y));
    col = mix(col, vec3<f32>(0.965, 0.945, 0.895), hb * hglow * 0.30);

    // SNOWFIELD — a distant ice ridge and pale foreground drifts ground the scene.
    let ridgeY = -0.34 + sin(p.x * 0.75 + 2.0) * 0.10 + sin(p.x * 1.90 - 1.0) * 0.045;
    let rcov = 1.0 - smoothstep(ridgeY - 0.06, ridgeY + 0.04, p.y);
    col = mix(col, vec3<f32>(0.745, 0.826, 0.892), rcov * 0.90);
    col = mix(col, vec3<f32>(0.96, 0.975, 0.99),
              (1.0 - smoothstep(0.012, 0.055, abs(p.y - ridgeY))) * rcov * 0.45);

    let driftY = -0.68 + sin(p.x * 1.25 + 0.8) * 0.075 + sin(p.x * 3.10 + 2.6) * 0.035;
    let dcov = 1.0 - smoothstep(driftY - 0.05, driftY + 0.05, p.y);
    let dshade = mix(vec3<f32>(0.835, 0.882, 0.930), vec3<f32>(0.918, 0.941, 0.965),
                     smoothstep(driftY - 0.42, driftY - 0.02, p.y));
    col = mix(col, dshade, dcov);
    col = mix(col, vec3<f32>(0.97, 0.98, 0.995),
              (1.0 - smoothstep(0.015, 0.06, abs(p.y - driftY))) * dcov * 0.4);

    // SNOW — flakes fall DOWN: a positive flow offset makes lattice features move toward
    // -y (screen down) in this sky-up space; wind pushes them toward +x (downwind).
    if (densC > 0.01) {
        // Distant layer: tiny shaded points on a fine lattice, slow fall, light sway.
        let flowD = vec2<f32>(-wind * 0.59 * t + 0.10 * sin(t * 0.40 + 1.7), 0.34 * t);
        let g = p * vec2<f32>(6.4, 4.6) + flowD;
        let cell = floor(g);
        if (hash12(cell + 31.7) < 0.50 * densC) {
            let jc = 0.12 + 0.76 * vec2<f32>(hash12(cell + 5.1), hash12(cell + 8.8));
            let dist = length(fract(g) - jc);
            let rr = 0.050 + 0.035 * hash12(cell + 13.9);
            if (dist < rr * 1.9) {
                col = mix(col, vec3<f32>(0.62, 0.70, 0.84),
                          (1.0 - smoothstep(rr, rr * 1.8, dist)) * 0.35); // cool halo reads on pale sky
                col = mix(col, vec3<f32>(0.95, 0.97, 1.0),
                          (1.0 - smoothstep(rr * 0.55, rr * 1.05, dist)) * 0.85);
            }
        }

        // Mid crystals and big foreground heroes: faster falls, stronger wind response.
        let flowM = vec2<f32>(-wind * 0.64 * t + 0.16 * sin(t * 0.55 + 0.4), 0.50 * t);
        col = flake_layer(col, p, t, flowM, densC, fsz, vec2<f32>(2.9, 2.1), 71.3, 0.26, 0.13, 0.24);

        let flowH = vec2<f32>(-wind * 0.70 * t + 0.22 * sin(t * 0.70 + 2.9), 0.45 * t);
        col = flake_layer(col, p, t, flowH, densC, fsz, vec2<f32>(2.0, 1.4), 13.9, 0.20, 0.16, 0.30);
    }

    // Gentle vignette + static dither to keep the big sky gradients banding-free.
    col *= 1.0 - 0.10 * smoothstep(1.0, 2.4, length(p * vec2<f32>(0.8, 1.0)));
    col += (hash12(frag.xy) - 0.5) * 0.010;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Snowfall", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Flake size", min: 0.5, max: 2.2, def: 1.1 },
        super::EffectParam { name: "Aurora intensity", min: 0.0, max: 2.5, def: 1.2 },
        super::EffectParam { name: "Wind", min: -1.0, max: 1.0, def: 0.25 },
        super::EffectParam { name: "Aurora flow", min: 0.2, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Horizon glow", min: 0.0, max: 1.0, def: 0.5 },
    ],
};