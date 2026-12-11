//! ARASAKA MAINFRAME — interior server hall of the Arasaka tower, straight out
//! of the Cyberpunk refs: a one-point-perspective corridor lined with tall rack
//! cabinets divided into unit slots, each front pricked with dense grids of tiny
//! red/amber status LEDs (hashed on/off states, slow blinks, whole rows pulsing),
//! vertical red light bars between bays washing the dark panels, cool-white strip
//! fixtures overhead for contrast, and a glossy black floor that mirrors the hall
//! by casting y-flipped rays back into it. Everything is projected from one
//! vanishing point through real depth math, so it stays coherent portrait ->
//! ultrawide; fog eats the far end into deep shadow and keeps frame center calm
//! enough for desktop icons. A slow continuous camera dolly glides down the hall
//! (Camera speed param): every surface pattern is sampled at world-z plus the
//! travel offset, so cabinets grow and slide past while fresh racks emerge from
//! the fog ahead — floor reflections track their sources automatically. Pure
//! fragment-shader geometry.

pub const EFFECT: super::Effect = super::Effect {
    id: "mainframe",
    name: "Arasaka Mainframe",
    description: "Server hall of the Arasaka tower: rack cabinets, blinking red status LEDs, light bars and reflections on a glossy floor — with a slow forward camera dolly.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=rack scale y=led activity z=blink rate w=red intensity
    p1: vec4<f32>, // x=floor reflection y=cool accents z=camera speed (dolly)
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash12(p: vec2<f32>) -> f32 { return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453); }
fn hash11(p: f32) -> f32 { return fract(sin(p * 269.5) * 43758.5453); }

// ---- corridor camera (world units, one-point perspective down the hall) ----
const HPOFF = 0.10;  // horizon lift above frame center (screen units)
const WALLD = 1.05;  // wall-plane constant: side-wall depth z = WALLD / |x|
const EYEH  = 1.12;  // camera height above the floor plane (world y=0)
const FOCY  = 1.50;  // vertical focal length: Yw = EYEH + (y-HPOFF)*z/FOCY
const CEILH = 2.30;  // ceiling height

// ---- camera dolly -------------------------------------------------------------
// Continuous forward travel along the hall in world units. Every surface pattern
// (cabinet seams, LED grid, light bars, ceiling/floor slab joints, strip fixtures)
// is sampled at `z + camZ()` instead of raw depth: features ride outward from the
// vanishing point, growing as they near the frame edges and exiting behind the
// camera while fresh ones emerge in the fog — a classic dolly-forward move. Fog,
// LED fade and strip glow stay keyed to *relative* depth `z`, so the mist hangs
// around the camera and advancing racks brighten out of it. Deliberately no
// modulo wrap: pattern hashes key on absolute cell indices, so the motion can run
// forever with zero loop seams (f32 travel stays far below sub-cell jitter for
// any realistic session length at these rates).
const DOLLY = 1.35;  // world units per second at Camera speed = 1 (slow stroll)

fn camZ() -> f32 { return u.time * clamp(u.p1.z, 0.0, 2.0) * DOLLY; }

struct Mat {
    base: vec3<f32>,   // lit albedo (suppressed on reflection passes)
    emit: vec3<f32>,   // self-lit light: LEDs, bars, strips
}

const RED     = vec3<f32>(1.00, 0.085, 0.05);
const DEEPRED = vec3<f32>(0.45, 0.020, 0.015);
const STRIP   = vec3<f32>(0.78, 0.86, 1.00);

// ---- rack-cabinet wall surface at world (z along hall, y height) -----------
// `soft` widens the LED kernels for reflection samples (glossy smear, no alias).
fn wallMat(z: f32, yw: f32, sside: f32, soft: f32) -> Mat {
    let t     = u.time;
    let rs    = clamp(u.p0.x, 0.5, 2.0);   // rack/LED scale multiplier
    let ledA  = clamp(u.p0.y, 0.0, 2.0);   // LED activity: lit fraction + gain
    let blink = clamp(u.p0.z, 0.0, 3.0);   // blink rate
    let redI  = clamp(u.p0.w, 0.0, 2.0);   // red light bars / wash intensity
    let cool  = clamp(u.p1.y, 0.0, 1.5);   // accent-LED amount
    let breathe = 0.90 + 0.10 * sin(t * 0.45);          // slow hall-wide pulse

    var m: Mat;
    let ffwz = fwidth(z) + 1e-4;
    let fwyz = fwidth(yw) + 1e-4;

    // absolute world coordinate along the hall including camera travel — patterns
    // slide past with the dolly; fog/fade below stay on relative `z` instead
    let zt = z + camZ();

    // cabinet body: dark slate face plates, per-cabinet variation. The faces are
    // lit by a fake ambient term (below) so seams and slots stay readable —
    // refs' cabinets are dim but never pure black paper.
    let cw = 0.55 * rs;                             // one cabinet along the hall
    let cabId = floor(zt / cw);
    let fz = fract(zt / cw);
    let hCab = hash12(vec2<f32>(cabId * 1.93 + sside * 7.31, 2.7));
    m.base = mix(vec3<f32>(0.078, 0.080, 0.102), vec3<f32>(0.140, 0.130, 0.152), hCab)
           * (0.9 + 0.2 * hash11(hCab * 91.7));

    // cabinet frame: dark posts at the seams plus a thin lit bevel edge catching
    // the hall's red ambience — this is what makes columns read as separate racks
    let seamD = min(fz, 1.0 - fz) * cw;
    let seam = exp(-pow(seamD / (ffwz * 1.3 + 0.005), 2.0));
    m.base *= 1.0 - 0.75 * seam;
    let bevel = exp(-pow((seamD - cw * 0.045) / (ffwz * 1.6 + 0.008), 2.0));
    m.base += vec3<f32>(0.16, 0.035, 0.028) * bevel * redI;

    // horizontal unit-slot grooves every rack-unit height: darker inset line
    let uy = 0.26 * rs;
    let fy = fract(yw / uy);
    let gy = min(fy, 1.0 - fy) * uy;                // dist to groove
    m.base *= 1.0 - 0.45 * exp(-pow(gy / (fwyz * 1.3 + 0.005), 2.0));

    // blank-bezel texture: fine vent slots on some unit faces so close-ups show
    // hardware instead of flat color
    let hVent = hash12(vec2<f32>(floor(yw / uy) * 2.17, cabId * 4.7 + sside));
    let vent = 0.5 + 0.5 * sin(fract(yw / (uy * 0.16)) * 6.2831);
    m.base *= mix(1.0, mix(0.80, 0.97, vent), step(hVent, 0.4));

    // kick plate and header: darker bands where racks meet floor/ceiling
    m.base *= 1.0 - 0.5 * (smoothstep(0.16, 0.10, yw) + smoothstep(CEILH - 0.22, CEILH - 0.12, yw));

    // ambient light budget: dim cool overhead sheen fading down the cabinets,
    // warm floor bounce plus a faint red ambience so no bay reads pure black
    m.base *= 0.58 + 0.42 * exp(-(CEILH - yw) * 1.1);
    m.base += vec3<f32>(0.105, 0.016, 0.013) * (exp(-yw * 3.0) + 0.12) * redI;

    // ---- vertical light bars on ~half of the cabinet-group boundaries -------
    let bw = 1.25 * rs;                             // bar pitch (world units)
    let bi = floor(zt / bw);
    let dbz = min(fract(zt / bw), 1.0 - fract(zt / bw)) * bw;
    let hBar = hash12(vec2<f32>(bi * 1.71 + sside * 5.7, 4.9));
    // bars span mid-height with soft rounded ends (refs' glowing red strips)
    let wy = smoothstep(0.30, 0.62, yw) * (1.0 - smoothstep(CEILH - 0.85, CEILH - 0.45, yw));
    if (hBar > 0.50 && wy > 0.01) {
        let bspd = 0.7 + 1.3 * hash11(hBar * 57.0);
        let br = 0.80 + 0.20 * sin(t * bspd + hBar * 43.0);   // per-bar breathing
        let bwid = 0.026 + ffwz * 0.9;
        let core = exp(-pow(dbz / bwid, 2.0));
        let halo = exp(-dbz * 8.0) * 0.45 + exp(-dbz * 2.4) * 0.16;
        m.emit += vec3<f32>(1.00, 0.10, 0.06) * (core * 1.5 + halo) * wy * br * redI;
        // modest diffuse bleed washing the neighboring cabinet faces red
        m.base += vec3<f32>(1.00, 0.10, 0.06)
                * (halo * 0.35 + exp(-dbz * 1.3) * 0.05) * wy * br * redI;
    }

    // ---- status LED grid: dense tiny dots in (depth x height) world cells ---
    let CZ = 0.052 * rs;
    let CY = 0.040 * rs;
    let g = vec2<f32>(zt / CZ, yw / CY);
    let gi = floor(g);
    let gf = fract(g) - 0.5;
    // LEDs cluster into node patches with dark gaps between — uniform scatter
    // reads as confetti; real bezels carry arrays, not sprinkles
    let hNode = hash12(floor(g / vec2<f32>(4.0, 6.0)) + vec2<f32>(sside * 5.9, 8.4));
    let litP = clamp(0.40 * ledA, 0.0, 0.9) * step(hNode, 0.82);
    let hCell = hash12(gi + vec2<f32>(3.7, 9.1) + sside * 3.3);
    if (hCell < litP) {
        // state: mostly steady, some blink smoothly, a few breathe slowly;
        // whole row-groups pulse in sync for the refs' rhythmic banks
        let hb = hash12(gi * 1.618 + vec2<f32>(5.2, 1.3));
        let bspd = (0.6 + 2.2 * hash11(hb * 77.7)) * blink;
        var tw = 1.0;
        if (hb > 0.62) {
            tw = 0.20 + 0.80 * (0.5 + 0.5 * sin(t * bspd + hb * 39.0));
        } else if (hb < 0.10 && blink > 0.01) {
            tw = 0.65 + 0.35 * sin(t * bspd * 0.4 + hb * 71.0);
        }
        let rowId = floor(gi.y / 9.0);
        let hRow = hash12(vec2<f32>(rowId * 3.1 + sside * 9.4, 8.8));
        if (hRow < 0.16) {
            tw *= 0.40 + 0.60 * (0.5 + 0.5 * sin(t * (0.45 + 0.3 * blink) + hRow * 25.0));
        }

        // color: red dominates, a few amber stragglers, rare cyan/green accents
        let hc = hash12(gi * 2.71 + vec2<f32>(11.3, 6.1) + sside);
        var lcol = RED;
        if (hc > 0.94) { lcol = vec3<f32>(0.95, 0.38, 0.08); }          // amber
        else if (hc < 0.035 * (0.5 + cool)) {                            // accent gear LEDs
            lcol = mix(vec3<f32>(0.25, 1.00, 0.65), vec3<f32>(0.30, 0.85, 1.00),
                       hash11(hc * 31.1));
        }

        // round dot with automatic AA: widen the kernel by the pixel footprint
        let fwg = fwidth(g);
        let aa2 = dot(fwg, fwg) * 0.30 + soft * 0.05;
        let rad2 = 0.024;                                // small crisp LED point
        let d2 = dot(gf, gf);
        let keep = rad2 / (rad2 + aa2 + 1e-5);           // energy kept at this scale
        let core = exp(-d2 / (rad2 + aa2)) * keep;
        let halo = exp(-d2 / (0.35 + aa2 * 3.0)) * 0.09 * keep;
        let fade = exp(-z * 0.14);                       // far LEDs sink into the fog
        m.emit += lcol * (core * 1.8 + halo) * tw * min(ledA, 1.5) * fade;
    }

    // distance fog: the hall melts into near-black ahead of the camera
    let fog = 1.0 - exp(-z * z * 0.009);
    m.base = mix(m.base, vec3<f32>(0.005, 0.002, 0.002), fog);
    m.emit *= exp(-z * 0.13);
    return m;
}

// ---- ceiling surface at world (xc across, zc along) -------------------------
fn ceilMat(xc: f32, zc: f32, soft: f32) -> Mat {
    let redI = clamp(u.p0.w, 0.0, 2.0);
    let cool = clamp(u.p1.y, 0.0, 1.5);

    var m: Mat;
    m.base = vec3<f32>(0.016, 0.017, 0.023);

    // absolute depth incl. camera travel: slab joints and fixtures slide past
    let zt = zc + camZ();

    // panel seams across the ceiling slabs
    let sgz = min(fract(zt / 1.3), 1.0 - fract(zt / 1.3)) * 1.3;
    let sgx = min(fract((xc + 1.0) / 0.8), 1.0 - fract((xc + 1.0) / 0.8)) * 0.8;
    m.base *= 1.0 - 0.45 * exp(-pow(sgz / (fwidth(zc) * 1.2 + 0.006), 2.0));
    m.base *= 1.0 - 0.35 * exp(-pow(sgx / (fwidth(xc) + 0.006), 2.0));

    // red wash spilling from the wall junctions onto the ceiling edges
    let edge = exp(-(1.0 - abs(xc)) * 5.0);
    m.base += DEEPRED * edge * 0.24 * redI;

    // cool-white strip fixtures: two dashed rows running into the vanishing
    // point — the refs' only contrast against all that red
    let dx = abs(abs(xc) - 0.45);
    let dzs = abs(fract(zt / 2.3 + 0.5) - 0.5) * 2.3;    // dist to fixture center
    let segm = smoothstep(0.62, 0.44, dzs);
    let wdt = 0.055 + fwidth(xc) * (1.0 + soft * 6.0);   // reflections smear wider
    let bar = exp(-pow(dx / wdt, 2.0));
    let glow = exp(-dx * 3.0) * 0.20;
    m.emit += STRIP * (segm * (bar * 0.85 + glow)) * cool * exp(-zc * 0.22);
    m.base += STRIP * segm * exp(-dx * 1.8) * 0.06 * cool;

    let fog = 1.0 - exp(-zc * zc * 0.014);
    m.base = mix(m.base, vec3<f32>(0.004, 0.002, 0.0025), fog);
    m.emit *= exp(-zc * 0.22);
    return m;
}

// Shaded surface along ray `q` (direct view). .w flags floor pixels so the
// caller can layer reflections on top.
fn scene(q: vec2<f32>) -> vec4<f32> {
    let ax = abs(q.x) + 1e-4;
    let z = min(WALLD / ax, 80.0);                      // depth of the wall-plane hit
    let yw = EYEH + (q.y - HPOFF) * z / FOCY;           // world height at that hit

    // side walls: rack cabinets fill the corridor sides
    if (yw >= 0.0 && yw <= CEILH) {
        let m = wallMat(z, yw, sign(q.x), 0.0);
        return vec4<f32>(m.base + m.emit, 0.0);
    }

    // ceiling: dark slabs with the cool strip fixtures
    if (q.y > HPOFF) {
        let zc = min((CEILH - EYEH) * FOCY / max(q.y - HPOFF, 1e-3), 80.0);
        let xc = q.x * zc / WALLD;
        let m = ceilMat(xc, zc, 0.0);
        return vec4<f32>(m.base + m.emit, 0.0);
    }

    // floor: glossy near-black slate with seams and pale guide lanes
    {
        let zf = min(EYEH * FOCY / max(HPOFF - q.y, 1e-3), 80.0);
        let xf = q.x * zf / WALLD;
        var col = vec3<f32>(0.016, 0.017, 0.024);   // glossy near-black slate

        // slab seams in world space (thin, darker), sliding with the camera dolly;
        // guide lanes are lateral so they rightly stay put while the floor streams by
        let sgz = min(fract((zf + camZ()) / 1.3), 1.0 - fract((zf + camZ()) / 1.3)) * 1.3;
        let sgx = min(fract((xf + 1.0) / 0.8), 1.0 - fract((xf + 1.0) / 0.8)) * 0.8;
        col *= 1.0 - 0.40 * exp(-pow(sgz / (fwidth(zf) * 1.2 + 0.005), 2.0));
        col *= 1.0 - 0.30 * exp(-pow(sgx / (fwidth(xf) + 0.005), 2.0));

        // pale guide lines flanking the walkway, converging on the vanishing point
        let cool = clamp(u.p1.y, 0.0, 1.5);
        let lane = abs(abs(xf) - 0.34);
        let lc = exp(-pow(lane / (0.015 + fwidth(xf) * 1.1), 2.0));
        col += vec3<f32>(0.55, 0.60, 0.68) * lc * (0.14 + 0.24 * cool) * exp(-zf * 0.22);

        let fog = 1.0 - exp(-zf * zf * 0.020);
        col = mix(col, vec3<f32>(0.003, 0.0015, 0.002), fog);
        return vec4<f32>(col, 1.0);
    }
}

// Emissive-only sample of the mirrored ray: a floor point reflects the hall by
// sending a y-flipped ray back into it — where that ray meets a wall at height
// h below the floor we read the material at -h; rays steep enough to slip past
// the flipped ceiling pick up the strip fixtures instead. `soft` blurs kernels.
fn reflAt(q: vec2<f32>) -> vec3<f32> {
    let ax = abs(q.x) + 1e-4;
    let z = min(WALLD / ax, 80.0);
    let h = EYEH + (q.y - HPOFF) * z / FOCY;   // signed hit height (negative here)
    let my = -h;
    if (my >= 0.0 && my <= CEILH) {
        return wallMat(z, my, sign(q.x), 1.0).emit;
    }
    let zc = min((EYEH + CEILH) * FOCY / max(HPOFF - q.y, 1e-3), 80.0);
    let xc = q.x * zc / WALLD;
    return ceilMat(xc, zc, 1.0).emit;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y;   // aspect-corrected, y up after flip
    p.y = -p.y;

    let reflA = clamp(u.p1.x, 0.0, 1.0);     // floor reflection amount
    let redI  = clamp(u.p0.w, 0.0, 2.0);

    let s = scene(p);
    var col = s.rgb;

    // ---- glossy floor: mirrored-hall light smeared into vertical streaks ----
    if (s.w > 0.5 && reflA > 0.0) {
        let d = HPOFF - p.y;                              // depth below horizon
        // three close taps fake the blur of polished concrete/epoxy
        var r = reflAt(p) * 0.5;
        r += reflAt(p + vec2<f32>(0.0,  0.016)) * 0.25;
        r += reflAt(p + vec2<f32>(0.0, -0.024)) * 0.25;
        let fall = exp(-d * 1.9) * 1.6 + 0.12;            // strongest under the source
        col += r * reflA * fall;
    }

    // faint deep-red glow leaking from the far end of the hall (depth cue only —
    // kept small so frame center stays calm for desktop icons)
    let vp = p - vec2<f32>(0.0, HPOFF * 0.5);
    col += vec3<f32>(0.40, 0.03, 0.02)
         * exp(-dot(vp * vec2<f32>(1.6, 3.0), vp * vec2<f32>(1.6, 3.0)) * 7.0)
         * 0.14 * redI;

    // ---- grade: vignette, quiet bottom band for icons, saturation lift ----
    col *= mix(0.85, 1.0, smoothstep(-1.05, -0.35, p.y));           // calm floor front
    let vig = smoothstep(2.6, 0.85, length(p * vec2<f32>(0.72, 1.0)));
    col *= mix(0.62, 1.0, vig);
    let lum = dot(col, vec3<f32>(0.30, 0.59, 0.11));
    col = mix(vec3<f32>(lum), col, 1.10);

    // linearize: sRGB swapchain target re-encodes on write (house style)
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    // static dither against banding in the deep shadows
    col += (hash12(frag.xy) - 0.5) * (1.4 / 255.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Rack scale", min: 0.5, max: 2.0, def: 1.0 },
        super::EffectParam { name: "LED activity", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Blink rate", min: 0.0, max: 3.0, def: 1.0 },
        super::EffectParam { name: "Red intensity", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Floor reflection", min: 0.0, max: 1.0, def: 0.7 },
        super::EffectParam { name: "Cool accents", min: 0.0, max: 1.5, def: 0.8 },
        // index 6 -> p1.z: dolly velocity in "strolls" (world units/s = value*1.35).
        super::EffectParam { name: "Camera speed", min: 0.0, max: 2.0, def: 1.0 },
    ],
};