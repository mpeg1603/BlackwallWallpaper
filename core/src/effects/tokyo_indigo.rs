//! TOKYO INDIGO — flickering neon bars light two parallax layers of slanted rain;
//! lantern bokeh drifts upward while the wet floor below wobbles with reflections.
//! Palette: tokyo-indigo (#101122 / #7aa2f7 / #bb9af7).

pub const EFFECT: super::Effect = super::Effect {
    id: "tokyo_indigo",
    name: "Tokyo Indigo",
    description: "Neon-lit rain over an indigo alley with lantern bokeh.",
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

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    p.y = -p.y; // sky up
    let t = u.time;

    let rainS   = clamp(u.p0.x, 0.1, 3.0);
    let lantern = clamp(u.p0.y, 0.0, 2.0);
    let neonA   = clamp(u.p0.z, 0.0, 1.5);
    let puddle_ = clamp(u.p0.w, 0.0, 1.0);

    let indigo = vec3<f32>(0.063, 0.067, 0.133); // #101122 bg
    let blue   = vec3<f32>(0.478, 0.635, 0.969); // #7aa2f7 cursor
    let purple = vec3<f32>(0.733, 0.604, 0.969); // #bb9af7 url

    var col = indigo + blue * 0.05 * smoothstep(-1.0, 1.2, p.y);

    // neon sign bars: vertical glowing strips at hashed positions; both ends
    // fade over wide smoothsteps so signs never read as hard segment boxes
    for (var i = 0; i < 4; i++) {
        let fi = f32(i);
        let nh = hash11(fi * 13.7 + 3.0);
        let nx = (nh - 0.5) * 3.0;
        let ny0 = -0.9 + hash11(fi * 7.1) * 1.2;
        let hlen = 0.6 + nh * 0.5; // sign height in normalized units
        // flicker: mostly steady with occasional dips
        let flick = step(0.06, fract(sin(floor(t * (3.0 + fi)) * (fi + 1.0) * 91.0) * 437.5));
        let dxs = abs(p.x - nx);
        let win_y = smoothstep(ny0 - 0.28, ny0 + 0.16, p.y)
                  * smoothstep(ny0 + hlen + 0.28, ny0 + hlen - 0.16, p.y);
        let core = exp(-dxs * (34.0 - fi * 4.0));   // bright tube
        let halo = exp(-dxs * (7.0 + fi)) * 0.22;   // glow bleeding into the mist
        col += mix(blue, purple, hash11(fi * 5.3)) * win_y * (core + halo)
             * neonA * (0.26 + 0.14 * flick);
    }

    // rain: two parallax layers of thin slanted streaks (hashed on both cell
    // axes so drops scatter sparsely instead of filling whole columns)
    for (var i = 0; i < 2; i++) {
        let fi = f32(i);
        let sc = 14.0 + fi * 8.0;
        let rp = vec2<f32>(p.x * sc + p.y * 2.0, p.y * sc * 0.5 - t * rainS * (10.0 + fi * 6.0));
        let rc = floor(rp);
        let rh = hash12(rc + vec2<f32>(fi * 7.3, fi * 3.1));
        if (rh > 0.90) {
            // dash fades to zero at both cell ends -> seamless across the wrap
            let fr = fract(rp);
            let drop = smoothstep(0.55, 0.80, fr.y) * (1.0 - smoothstep(0.86, 1.0, fr.y))
                     * smoothstep(0.30, 0.05, abs(fr.x - 0.5));
            col += mix(blue, vec3<f32>(0.85, 0.9, 1.0), 0.5) * drop * (0.16 - fi * 0.06);
        }
    }

    // lantern bokeh: soft cool discs drifting slowly upward (kept inside their
    // cell so neighbor-cell evaluation can't clip them into squares)
    if (lantern > 0.05) {
        let lp = p + vec2<f32>(sin(t * 0.1) * 0.02, -t * 0.02);
        for (var i = 0; i < 6; i++) {
            let fi = f32(i);
            let lg = lp * 2.5 + vec2<f32>(fi * 9.0, fi * 5.0);
            let lc = floor(lg);
            let lh = hash12(lc + fi);
            if (lh < 0.26 * lantern) {
                let sp = (fract(vec2<f32>(hash11(lh * 71.0), hash11(lh * 37.0))) - 0.5) * 0.4;
                let d = length(fract(lg) - 0.5 - sp);
                let tint = mix(purple, blue, hash11(lh * 11.0));
                col += tint * smoothstep(0.26, 0.08, d) * lantern * 0.14
                     * (0.7 + 0.3 * sin(t * 0.8 + lh * 25.0));
            }
        }
    }

    // wet floor reflections: bottom band mirrors neon brightness with wobble
    if (puddle_ > 0.05 && p.y < -0.55) {
        let wob = sin(p.x * 8.0 + t * 2.0) * 0.01 + sin(p.x * 23.0 - t * 3.0) * 0.004;
        // crude mirror: sample the neon logic at flipped y by shifting coordinates
        let mx = p.x + wob * (p.y + 0.55);
        var refl = 0.0;
        for (var i = 0; i < 4; i++) {
            let fi = f32(i);
            let nh = hash11(fi * 13.7 + 3.0);
            let nx = (nh - 0.5) * 3.0;
            refl += exp(-abs(mx - nx) * 8.0);
        }
        col += mix(blue, purple, 0.5) * refl * puddle_ * smoothstep(-0.55, -1.0, p.y) * 0.12;
    }

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Rainfall", min: 0.1, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Lanterns", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Neon glow", min: 0.0, max: 1.5, def: 1.0 },
        super::EffectParam { name: "Wet floor", min: 0.0, max: 1.0, def: 0.8 },
    ],
};
