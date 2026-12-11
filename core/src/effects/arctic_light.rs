//! ARCTIC LIGHT — arctic twilight over an icy plain: teal ray curtains drift through
//! the upper sky while fine crystalline snow grains fall *down* (wind-aware parallax)
//! past pale snow drifts. Palette family of the arctic-light preset: deep navy zenith
//! (#0a333f/#1e4c8c family), ice-blue mids, pale #f2f5fa horizon, url-teal #0e728b glow.

pub const EFFECT: super::Effect = super::Effect {
    id: "arctic_light",
    name: "Arctic Light",
    description: "Arctic twilight: teal ray curtains over icy drifts as fine snow falls downwind.",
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

// One parallax layer of fine snow grains on a jittered lattice. Each cell hosts at most
// ONE grain, kept strictly inside its own cell (jitter band [0.16, 0.84] plus a small sway
// always leaves room for the largest radius), so a single hash per pixel gives uniform
// frame-wide coverage — no neighbour scan, no rectangular gaps, no edge popping as the
// lattice scrolls. Radii are in screen-height units (resolution-relative like the rest of
// the scene) and `hs*hs` warps the size lottery toward micro-specks with only a few larger
// grains; `rCap` keeps even max "Flake size" readings from turning into blobs. Motion is
// fully continuous in t: linear fall/wind drift via `flow`, plus a gentle per-flake sway.
fn speck_layer(col: vec3<f32>, p: vec2<f32>, t: f32, flow: vec2<f32>, densC: f32, fsz: f32,
               scale: vec2<f32>, seedO: f32, thresh: f32, rMin: f32, rMax: f32, rCap: f32,
               alpha: f32) -> vec3<f32> {
    let g = p * scale + flow;
    let cell = floor(g);
    var oc = col;
    // Occupancy is clamped below 1.0 so even max density stays a jittered point pattern
    // instead of collapsing into a fully-populated (visible grid) lattice.
    if (hash12(cell + seedO) < min(thresh * densC, 0.88)) {
        let hv = vec2<f32>(hash12(cell - seedO + 3.7), hash12(cell + seedO + 9.1));
        let hs = hash12(cell + seedO + 17.3);
        var jc = 0.16 + 0.68 * hv; // home-cell centre, wide jitter hides the lattice
        jc.x += 0.05 * sin(t * (0.9 + 1.4 * hv.y) + hv.x * 40.0); // per-flake sway
        let R = min((rMin + (rMax - rMin) * hs * hs) * fsz, rCap);
        // Isotropic distance in screen-height units: dividing the cell offset by `scale`
        // keeps grains round regardless of lattice aspect.
        let dist = length((fract(g) - jc) / scale);
        if (dist < R * 2.0) {
            // Faint cool under-disc — a shadowed grain reads against the pale horizon…
            oc = mix(oc, vec3<f32>(0.58, 0.67, 0.82),
                     (1.0 - smoothstep(R * 0.9, R * 2.1, dist)) * 0.40 * alpha);
            // …while the bright core pops against the dark zenith and aurora rays.
            oc = mix(oc, vec3<f32>(0.96, 0.975, 1.0),
                     (1.0 - smoothstep(R * 0.45, R, dist)) * alpha * mix(0.72, 1.0, hs));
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

    let densC = clamp(u.p0.x, 0.15, 3.0); // snowfall density: min still shows a light fall
    let fsz   = clamp(u.p0.y, 0.5, 2.2);   // flake size multiplier (base radii are tiny)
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

    // SNOW — three parallax layers of tiny grains. Falling is +y flow in this sky-up
    // space (features slide toward screen-down); wind pushes drift toward +x (downwind)
    // with a slow per-layer gust sine. Distant dust is dense/faint/slow, mid grains carry
    // the fall, near grains are sparse/larger/fast for depth. Sizes span ~1px micro-specks
    // up to ~5-6px at default settings; counts run from hundreds (min) to >1000 (max).
    {
        // Distant dust: fine lattice, faint, slow fall, light sway.
        let flowD = vec2<f32>(-wind * 0.55 * t + 0.10 * sin(t * 0.40 + 1.7), 0.32 * t);
        col = speck_layer(col, p, t, flowD, densC, fsz, vec2<f32>(13.0, 10.0), 31.7,
                          0.46, 0.0011, 0.0028, 0.0045, 0.60);

        // Mid grains: the main body of the snowfall — brighter, faster, stronger wind.
        let flowM = vec2<f32>(-wind * 0.64 * t + 0.16 * sin(t * 0.55 + 0.4), 0.48 * t);
        col = speck_layer(col, p, t, flowM, densC, fsz, vec2<f32>(8.5, 6.5), 71.3,
                          0.52, 0.0016, 0.0044, 0.0075, 0.85);

        // Near grains: fewest but largest and fastest — closest parallax layer.
        let flowH = vec2<f32>(-wind * 0.74 * t + 0.22 * sin(t * 0.70 + 2.9), 0.60 * t);
        col = speck_layer(col, p, t, flowH, densC, fsz, vec2<f32>(5.0, 3.8), 13.9,
                          0.40, 0.0022, 0.0056, 0.0090, 0.95);
    }

    // Gentle vignette + static dither to keep the big sky gradients banding-free.
    col *= 1.0 - 0.10 * smoothstep(1.0, 2.4, length(p * vec2<f32>(0.8, 1.0)));
    col += (hash12(frag.xy) - 0.5) * 0.010;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Snowfall", min: 0.15, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Flake size", min: 0.5, max: 2.2, def: 1.1 },
        super::EffectParam { name: "Aurora intensity", min: 0.0, max: 2.5, def: 1.2 },
        super::EffectParam { name: "Wind", min: -1.0, max: 1.0, def: 0.25 },
        super::EffectParam { name: "Aurora flow", min: 0.2, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Horizon glow", min: 0.0, max: 1.0, def: 0.5 },
    ],
};