//! CHROME — iridescent liquid metal: a slow-moving fbm height field lit like
//! polished mercury, with thin-film rainbow sheen on the slopes, sharp studio
//! reflections banding across the surface and dark chrome gutters between folds.

pub const EFFECT: super::Effect = super::Effect {
    id: "chrome",
    name: "Liquid Chrome",
    description: "Iridescent liquid-metal field with thin-film sheen and mirror bands.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=flow scale y=speed z=iridescence w=reflection sharpness
    p1: vec4<f32>, // x=warp amount y=tint bias (cool..warm)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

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
        q = q * 2.07 + vec2<f32>(19.7, 7.3);
        amp *= 0.5;
    }
    return sum;
}

// The height field itself (also serves as the "world" we shade).
fn height(q: vec2<f32>, t: f32) -> f32 {
    let w = fbm(q * 1.4 + vec2<f32>(t * 0.10, -t * 0.07));
    let v = q.x * 0.9 + sin(q.y * 1.4 + t * 0.5) * 0.55 + (w - 0.5) * 0.85;
    return v;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time * clamp(u.p0.y, 0.0, 3.0);

    let scale = clamp(u.p0.x, 0.4, 4.0);
    let irid  = clamp(u.p0.z, 0.0, 1.5);
    let sharp = clamp(u.p0.w, 0.2, 3.0);       // how crisp the mirror bands are
    let warp  = clamp(u.p1.x, 0.0, 2.0);

    // domain warp for flowing folds
    let q = p * scale;
    let wx = fbm(q * 0.7 + vec2<f32>(t * 0.06, 0.0));
    var hq = q + (wx - 0.5) * warp;

    // height + analytic-ish normal via finite differences
    let e = 0.035;
    let h  = height(hq, t);
    let hx = height(hq + vec2<f32>(e, 0.0), t);
    let hy = height(hq + vec2<f32>(0.0, e), t);
    // gentler normals: polished metal, not gravel
    let n = normalize(vec3<f32>((h - hx) / e * 0.028, (h - hy) / e * 0.028, 1.0));

    // ---- mirror environment: amplified-normal reflection => visible sweeps ----
    let nb = normalize(vec3<f32>(n.x * 4.5, n.y * 4.5, n.z));
    let rdir = reflect(vec3<f32>(0.0, 0.0, -1.0), nb);

    // studio: bright sky above, dark floor below, hot strip at the horizon line
    var col = mix(vec3<f32>(0.045, 0.050, 0.068), vec3<f32>(0.78, 0.82, 0.92), smoothstep(-0.55, 0.65, rdir.y));
    let horizon = exp(-abs(rdir.y - 0.08) * (7.0 * sharp));
    col += vec3<f32>(1.00, 0.99, 0.96) * horizon * 0.9;
    // vertical strip lights sliding across the metal as the folds move
    let strips = pow(max(sin(rdir.x * 5.0 + h * 1.5), 0.0), 6.0);
    col += vec3<f32>(0.90, 0.95, 1.05) * strips * smoothstep(-0.2, 0.5, rdir.y) * 0.7;

    // ---- thin-film iridescence: phase from view-angle * film thickness (height) ----
    let fres = pow(1.0 - clamp(n.z, 0.0, 1.0), 2.0);
    let film = h * 0.9 + fres * 2.4 + t * 0.05;
    let irid_col = vec3<f32>(
        0.5 + 0.5 * sin(film * 6.28318),
        0.5 + 0.5 * sin(film * 6.28318 + 2.094),
        0.5 + 0.5 * sin(film * 6.28318 + 4.188));
    col = mix(col, col * (0.55 + 0.7 * irid_col), irid * (0.35 + fres));

    // cool/warm tint bias
    let warm = clamp(u.p1.y, -1.0, 1.0);
    if (warm < 0.0) {
        col *= mix(vec3<f32>(1.0), vec3<f32>(0.82, 0.95, 1.20), -warm);
    } else {
        col *= mix(vec3<f32>(1.0), vec3<f32>(1.20, 1.00, 0.82), warm);
    }

    // dark chrome gutters where the field folds steeply (crevice AO)
    let crease = smoothstep(0.45, 0.0, abs(fract(h * 0.55 + 0.5) - 0.5));
    col *= mix(0.35, 1.0, crease);

    // vignette + grain
    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.78, 1.0)));
    col *= mix(0.5, 1.0, vig);
    col += (hash12(frag.xy + fract(u.time)) - 0.5) / 210.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Flow scale", min: 0.4, max: 4.0, def: 1.6 },
        super::EffectParam { name: "Speed", min: 0.0, max: 3.0, def: 0.8 },
        super::EffectParam { name: "Iridescence", min: 0.0, max: 1.5, def: 0.75 },
        super::EffectParam { name: "Reflection sharpness", min: 0.2, max: 3.0, def: 1.4 },
        super::EffectParam { name: "Fold warp", min: 0.0, max: 2.0, def: 0.9 },
        super::EffectParam { name: "Tint (cool-warm)", min: -1.0, max: 1.0, def: 0.0 },
    ],
};
