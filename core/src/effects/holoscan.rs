//! HOLOSCAN — a holographic projection fighting its own interference: a wireframe
//! sphere-ish scan subject rotates in the middle of the frame while horizontal
//! scanlines, rolling refresh bands, RGB misregistration and dropout glitches
//! tear across it. Amber/cyan phosphor look on black glass.

pub const EFFECT: super::Effect = super::Effect {
    id: "holoscan",
    name: "Holo Scan",
    description: "Wireframe hologram with scanlines, RGB misregistration and dropout tears.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=scanline density y=glitch rate z=rotation w=hologram size
    p1: vec4<f32>, // x=misregistration amount y=warm/cool phosphor (0 cyan..1 amber)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash11(p: f32) -> f32 { return fract(sin(p * 127.1) * 43758.5453); }
fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }

// Wireframe subject: latitude/longitude grid sphere with a slow tumble.
fn wire_field(q: vec2<f32>, rot: f32, tilt: f32) -> f32 {
    // fake 3D: map screen y to sphere latitude, x wraps longitude with rotation
    let r = length(q);
    if (r > 1.05) { return 0.0; }                       // outside the subject: empty

    let z = sqrt(max(1.0 - min(r * r, 1.0), 0.0));     // sphere depth at this pixel
    let lat = asin(clamp(-q.y / max(r, 1e-4), -1.0, 1.0)) ;       // latitude angle from screen pos
    var lon = atan2(q.x, max(z, 1e-3));                 // longitude facing the viewer

    // rotate around the vertical axis; add tumble wobble on the latitude axis
    let rl = lon + rot;
    let lt = lat + tilt * sin(rot * 0.7);

    // grid lines: meridian + parallel bands, thin via fract distance
    let merid = abs(fract(rl * 3.8197) - 0.5);         // ~12 meridians (pi spacing / .82)
    let paral = abs(fract(lt * 4.4563) - 0.5);         // parallels
    var g = exp(-merid * 26.0) + exp(-paral * 30.0);

    // equator emphasis ring
    g += exp(-abs(lat) * 14.0) * 0.8;

    // limb darkening: wire fades at the sphere silhouette for volume feel
    g *= smoothstep(1.05, 0.75, r) * (0.35 + 0.65 * z);
    return max(g, 0.0);
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;
    let t = u.time;

    let sline  = clamp(u.p0.x, 8.0, 160.0);   // scanlines across the height
    let grit   = clamp(u.p0.y, 0.0, 3.0);     // glitch frequency/intensity
    let rrate  = clamp(u.p0.z, -2.0, 2.0);    // rotation speed
    let hsize  = max(u.p0.w, 0.15) * 0.9;     // hologram scale
    let misreg = clamp(u.p1.x, 0.0, 1.5);     // RGB separation px-ish

    let phosphor_cyan  = vec3<f32>(0.25, 0.85, 1.0);
    let phosphor_amber = vec3<f32>(1.0, 0.72, 0.25);
    let phosphor = mix(phosphor_cyan, phosphor_amber, clamp(u.p1.y, 0.0, 1.0));

    // ---- hologram center with slight hover bob ----
    var hc = vec2<f32>(0.0, sin(t * 0.8) * 0.03 + 0.02);

    // sample the wire frame three times for RGB misregistration (only when glitching hard?)
    let rot = t * rrate;
    let tilt = 0.25;
    var wire_r = 0.0;
    var wire_g = 0.0;
    var wire_b = 0.0;

    // per-row glitch offsets: whole scanline bands shear sideways at intervals
    let row = floor(frag.y / max(res.y / sline, 2.0));
    let gl_t = floor(t * mix(1.5, 6.0, grit / 3.0));
    let hrow = hash12(vec2<f32>(row, gl_t));
    var shear = (hrow - 0.5) * 0.35 * grit;                 // lateral band tear
    if (hash12(vec2<f32>(row * 3.7, gl_t)) < 0.96 - 0.04 * min(grit, 1.0)) { shear = (hrow - 0.5) * 0.04 * grit; }

    // horizontal roll sweep applied to brightness below (see sweep term)

    let base_q = (p - hc) / hsize;
    let shift = shear / max(hsize, 0.2);
    wire_r = wire_field(base_q + vec2<f32>(shift * 1.4 + misreg * 0.02, 0.0), rot, tilt);
    wire_g = wire_field(base_q + vec2<f32>(shift, 0.0), rot, tilt);
    wire_b = wire_field(base_q + vec2<f32>(shift * 0.6 - misreg * 0.02, 0.0), rot, tilt);

    var col = vec3<f32>(wire_r * phosphor.r, wire_g * phosphor.g, wire_b * phosphor.b) * 1.4;
    // extra channel punch so separated fringes read as color not dim gray
    col += vec3<f32>(abs(wire_r - wire_g), 0.0, abs(wire_g - wire_b)) * misreg * 0.9;

    // ---- projection base: emitter dish glow under the hologram + cone light ----
    let dish = exp(-length((p - vec2<f32>(0.0, -0.78)) * vec2<f32>(1.6, 7.0))) ;
    col += phosphor * dish * (0.5 + 0.2 * sin(t * 9.0));
    // faint volumetric cone from dish to subject
    let cone_w = abs(p.x) - (0.08 + (-p.y - 0.78) * -0.35);   // widens upward... keep subtle:
    let cone = exp(-abs(cone_w) * 10.0) * smoothstep(-0.9, 0.3, p.y) * step(p.y, hc.y + hsize);
    col += phosphor * cone * 0.06;

    // ---- scanlines: fine horizontal modulation + slow bright sweep line ----
    let scan = 0.82 + 0.18 * sin(frag.y * sline * 3.14159);
    col *= scan;
    let sweep_y = fract(t * 0.13) * 2.0 - 1.0;                // screen-space sweep top->bottom loop
    let sweep = exp(-abs(p.y - sweep_y) * 42.0);
    col += phosphor * sweep * (0.25 + wire_g * 0.8);

    // ---- dropout: random horizontal dead bands flicker in and out ----
    if (grit > 0.1 && hash12(vec2<f32>(row, gl_t * 1.7)) > 0.985) {
        col *= 0.06;                                           // this band dies almost completely
    }

    // rolling interference noise overlay on the whole frame (analog feel)
    let an = hash12(vec2<f32>(floor(frag.x * 0.5), floor(frag.y) + gl_t));
    col += vec3<f32>(0.012, 0.014, 0.016) * an * grit;

    // vignette + grain
    let vig = smoothstep(2.5, 0.8, length(p * vec2<f32>(0.78, 1.0)));
    col *= mix(0.5, 1.0, vig);
    col += (hash12(frag.xy + fract(t)) - 0.5) / 200.0;

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Scanline density", min: 8.0, max: 160.0, def: 70.0 },
        super::EffectParam { name: "Glitch rate", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Rotation speed", min: -2.0, max: 2.0, def: 0.6 },
        super::EffectParam { name: "Hologram size", min: 0.15, max: 0.9, def: 0.55 },
        super::EffectParam { name: "Misregistration", min: 0.0, max: 1.5, def: 0.6 },
        super::EffectParam { name: "Phosphor (cyan-amber)", min: 0.0, max: 1.0, def: 0.12 },
    ],
};
