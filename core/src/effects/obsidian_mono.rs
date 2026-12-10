//! LIQUID CHROME — molten dark-metal sheet: fbm stretched along a tilted flow
//! axis into long streamers, folded around by two layers of drifting noise so
//! the surface curls like poured liquid. Forward-difference normals reflect a
//! fake studio dome (near-black void + one broad steel key bank + cold kicker),
//! giving big mirror gradients across fold faces; razor-white glints ride the
//! crests only, and trough AO sinks valleys to near black so desktop icons stay
//! readable. A very low-frequency tint field drifts the reflections between
//! graphite and steel-blue — monochrome chrome with a cool breath, never flat
//! grey and never literally blue everywhere. Colors are authored
//! display-referred and linearized on write because the swapchain target is
//! sRGB-encoded.

pub const EFFECT: super::Effect = super::Effect {
    id: "obsidian_mono",
    name: "Liquid Chrome",
    description: "Molten dark-chrome folds with razor mirror streaks over black depth.",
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

// Magnitude-safe lattice hash (fract-only, Dave Hoskins style). The obvious
// fract(sin(dot(p,k))*big) hash degenerates once coordinates grow past a few
// thousand — fbm octave scaling gets there easily — and the cell values collapse
// into piecewise-constant stripes perpendicular to k, which shade out as hard
// straight crack lines all over the field. This variant only ever touches
// fract()'d values, so it stays well-distributed at any coordinate magnitude.
fn hash12(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let q3 = fract(vec3<f32>(p3.z, p3.x, p3.y) + vec3<f32>(dot(p3, p3.yzx + 33.33)));
    return fract((q3.x + q3.y) * q3.z);
}

// smooth value noise, QUINTIC interpolation: C2-continuous, which matters here —
// cubic's second-derivative jumps sit on cell borders and the strong normal gain
// below would expose them as a faint shattered-glass grid all over the field
fn vnoise(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let w = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// Three octaves; each octave spun ~-25deg and offset so features never
// lock to the noise lattice or the screen axes (unspun low-frequency fields show
// their cell structure as faint diagonal banding). Weights stay base-heavy: big
// melty shapes with only a whisper of fine detail — high-frequency amplitude in
// the height field shows up as gravel once normals amplify it.
fn fbm(x0: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.91, -0.42, 0.42, 0.91);
    var q = m * x0;
    var s = 0.58 * vnoise(q);
    q = m * q * 2.13 + vec2<f32>(4.7, 1.3);
    s += 0.29 * vnoise(q);
    q = m * q * 2.07 + vec2<f32>(-2.9, 6.1);
    s += 0.13 * vnoise(q);
    return clamp(s, 0.0, 1.0); // octave weights sum to ~1.0
}

// The molten sheet: fbm squashed along one tilted axis so its features stretch
// into long streamers (the refs' sweeping curves, not round blobs), then pushed
// around by two layers of slowly drifting noise — a heavy LOW-frequency pass for
// huge melty S-bends and loops, plus a lighter medium pass to crinkle the fold
// walls. Output ~[0,1].
fn molten(x: vec2<f32>, t: f32, swirl: f32) -> f32 {
    let tilt = mat2x2<f32>(0.97, -0.26, 0.26, 0.97); // ~-15deg flow-axis tilt
    var ax = tilt * x;
    ax.x *= 0.45; // squash: wide flat noise cells -> elongated streamers
    let dvec = vec2<f32>(t * 0.24, -t * 0.15); // slow travel along the flow axis

    // heavy bend at half frequency: displacement is huge relative to feature
    // size, so contours curl into long self-intersecting sweeps like ref 04
    let w1 = vec2<f32>(fbm(ax * 0.5 + dvec * 0.6),
                       fbm(ax * 0.5 + vec2<f32>(3.1, 7.7) - dvec * 0.5));
    var q = ax + (w1 - 0.5) * swirl * 0.95;

    // medium crinkle on the fold walls
    let w2 = vec2<f32>(fbm(q * 0.85 + vec2<f32>(1.4, -5.2) + dvec),
                       fbm(q * 0.85 + vec2<f32>(-8.0, 2.6) - dvec * 0.7));
    q += (w2 - 0.5) * swirl * 0.38;

    let s = clamp(fbm(q), 0.0, 1.0);
    // roll the scalar into folded bands (~3 fat rolls across its range): every
    // iso-contour becomes a smooth valley->crown->valley roll — a tube
    // cross-section flowing along the contour. That rolled profile (rounded
    // crown, tapering flanks) is what makes chrome read as poured liquid
    // instead of faceted plateaus, and the valley lines give the refs' clean
    // dark separations between ribbons. The slow phase term makes ribbons
    // breathe/crawl along their own contours.
    return 0.5 - 0.5 * cos((s * 3.4 + t * 0.16) * 6.28318);
}

// Fake studio dome sampled through the full reflection vector: a graded
// near-black void everywhere, one broad steel key bank high left-of-camera and
// a colder kicker from the right. Tilted faces sweep black -> graphite ->
// silver as they turn into a lobe; that gradient IS the metal read.
fn envMap(r: vec3<f32>, sheen: f32, tintCol: vec3<f32>) -> vec3<f32> {
    let key  = pow(max(dot(r, vec3<f32>(-0.37,  0.79,  0.49)), 0.0), 4.5); // ~unit dirs below
    let kick = pow(max(dot(r, vec3<f32>( 0.83, -0.30,  0.47)), 0.0), 8.5) * 0.5;
    let voidCol = vec3<f32>(0.012, 0.016, 0.026)
                + vec3<f32>(0.022, 0.027, 0.038) * smoothstep(-0.8, 0.9, r.y);
    let steel = mix(vec3<f32>(0.74, 0.76, 0.80), tintCol, 0.55); // graphite <-> cool drift
    return voidCol + (steel * key * 1.05 + vec3<f32>(0.46, 0.56, 0.74) * kick) * sheen;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y; // aspect-corrected, y up after flip
    p.y = -p.y;

    let scale_ = clamp(u.p0.x, 0.4, 4.0);  // fold/streamer size
    let speed  = clamp(u.p0.y, 0.0, 2.0);  // flow rate
    let swirl  = clamp(u.p0.z, 0.0, 2.6);  // melty bend amount
    let sheen  = clamp(u.p0.w, 0.0, 3.0);  // mirror-light + glint intensity
    let focus  = clamp(u.p1.x, 0.0, 1.0);  // crest-glint tightness
    let depth  = clamp(u.p1.y, 0.25, 2.0); // trough-black contrast

    let t = u.time * speed;
    let x = p * scale_;

    // height + forward differences: one gradient drives normal, AO and crest gate
    let e = 0.03;
    let h0 = molten(x,               t, swirl);
    let hx = molten(x + vec2<f32>(e, 0.0), t, swirl);
    let hy = molten(x + vec2<f32>(0.0, e), t, swirl);

    // Surface normal from the gradient (z=1 keeps length >= 1: NaN-proof even on
    // dead-flat spots). Gradient magnitude is soft-compressed first — unclipped,
    // fold creases spike past any sane tilt and shatter into crack lines instead
    // of reading as smooth folded metal. A large-scale "sheet" field then sets
    // per-region relief gain: banks tilt hard into the dome and flare as broad
    // mirror sweeps, flats stay near-zenith facing the void — that adjacency of
    // black rooms and bright mirror territory is what separates liquid chrome
    // from uniform foil.
    let sheet = smoothstep(0.30, 0.78, fbm(p * vec2<f32>(0.62, 0.9) + vec2<f32>(t * -0.05, t * 0.04)));
    var g = vec2<f32>(hx - h0, hy - h0) / e * mix(0.4, 2.0, sheet);
    g /= 1.0 + length(g) * 0.28; // soft knee: tilts asymptote near ~74deg
    let n = normalize(vec3<f32>(-g, 1.0));

    // reflect view (0,0,-1) about n: r = d - 2(d.n)n
    let r = vec3<f32>(2.0 * n.x * n.z, 2.0 * n.y * n.z, 2.0 * n.z * n.z - 1.0);

    // very low-frequency tint field: whole-field drift graphite <-> steel-blue
    // so large faces breathe instead of reading as dead grey
    let tn = vnoise(p * vec2<f32>(0.9, 1.4) + vec2<f32>(t * 0.03, -t * 0.02));
    let tintCol = mix(vec3<f32>(0.58, 0.62, 0.70),   // graphite-neutral (cool-leaning)
                      vec3<f32>(0.50, 0.63, 0.85),   // steel-blue
                      0.30 + 0.50 * tn);

    var col = envMap(r, max(sheen, 0.15), tintCol); // floor keeps min-Sheen from going fully black

    // trough AO: basins starve of light and crush toward black (depth param)
    let ao = mix(1.0, pow(clamp(h0 * 2.3, 0.0, 1.0), depth * 1.25), 0.75);
    col *= ao;

    // razor crest glints: tight Blinn lobe gated onto fold tops so the white
    // streaks ride the crests like the refs instead of dusting every face
    let sharp = mix(14.0, 230.0, focus);
    let sp = pow(max(dot(n, vec3<f32>(-0.25, 0.51, 0.82)), 0.0), sharp); // ~unit half dir
    let crest = smoothstep(0.42, 0.78, h0);
    col += vec3<f32>(0.92, 0.96, 1.0) * sp * sheen * (0.12 + 0.88 * crest) * (0.5 + sheet) * 1.1;

    // linearize: swapchain sRGB-encodes on write, so authored display values
    // come back out exactly as written here
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));

    // static dither against banding in the deep falloffs (post-linearize)
    col += vec3<f32>((hash12(frag.xy) - 0.5) * (1.2 / 255.0));

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Fold scale", min: 0.4, max: 4.0, def: 1.4 },
        super::EffectParam { name: "Flow speed", min: 0.0, max: 2.0, def: 0.55 },
        super::EffectParam { name: "Swirl", min: 0.0, max: 2.6, def: 1.1 },
        super::EffectParam { name: "Sheen", min: 0.0, max: 3.0, def: 1.15 },
        super::EffectParam { name: "Glint focus", min: 0.0, max: 1.0, def: 0.62 },
        super::EffectParam { name: "Depth", min: 0.25, max: 2.0, def: 1.0 },
    ],
};