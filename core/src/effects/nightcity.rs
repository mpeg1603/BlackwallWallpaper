//! NIGHT CITY — a rainy neon megacity skyline, painted the way the Cyberpunk
//! refs read at a glance: canyons of near-black towers stacked in five depth
//! layers, every facade pricked with hashed window grids whose hue family is
//! rolled PER BUILDING (sodium gold / cool blue-white / cyan / rare magenta-teal
//! districts), rooflines varied with setbacks, slopes and rooftop clutter (AC
//! blocks, water towers, construction cranes), saturated neon strips and glowing
//! billboard panels riding the mid-ground walls, smog fog dissolving each layer
//! toward a hot horizon glow, a dark reflective street under a STRAIGHT curb with
//! only a dim curb-hugging bleed and sparse light speckles (no red wash), faint
//! drizzle and one slow searchlight stirring
//! the haze. Purely procedural in normalized coords: works portrait -> ultrawide
//! because every feature is hashed from world-space cells, never from screen
//! position. Colors are authored display-referred and linearized on write
//! (sRGB swapchain), like its siblings.

pub const EFFECT: super::Effect = super::Effect {
    id: "nightcity",
    name: "Night City",
    description: "Rainy neon megacity skyline: layered towers, window grids, glowing signs, wet-street light pools.",
    wgsl: r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>, // x=density y=window lights z=haze w=warmth
    p1: vec4<f32>, // x=neon amount y=motion
}

@group(0) @binding(0) var<uniform> u: Uniforms;

fn hash12(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn hash11(p: f32) -> f32 {
    return fract(sin(p * 269.5) * 43758.5453);
}

// smooth value noise, quintic interpolation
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

// three rotated octaves; rotation keeps lattice cell structure off the axes
fn fbm(x0: vec2<f32>) -> f32 {
    let m = mat2x2<f32>(0.8, 0.6, -0.6, 0.8);
    var x = x0;
    var s = 0.74 * vnoise(x);
    x = m * x * 2.03;
    s += 0.20 * vnoise(x + vec2<f32>(31.7, 11.3));
    x = m * x * 2.01;
    s += 0.06 * vnoise(x + vec2<f32>(-7.1, 43.9));
    return s;
}

// Sign palette straight from the refs: red dominates, then cyan, magenta,
// orange sodium, with a rare acid-green accent (refs 28-31 are red-heavy).
fn neonPalette(h: f32) -> vec3<f32> {
    if (h < 0.36) {
        return vec3<f32>(1.00, 0.15, 0.22);            // neon red
    } else if (h < 0.60) {
        return vec3<f32>(0.18, 0.90, 1.00);            // electric cyan
    } else if (h < 0.78) {
        return vec3<f32>(1.00, 0.24, 0.78);            // hot magenta
    } else if (h < 0.92) {
        return vec3<f32>(1.00, 0.52, 0.16);            // sodium orange
    }
    return vec3<f32>(0.35, 1.00, 0.55);                // rare acid green
}

// per-layer city stats: (roof base, roof range, gap-skip chance) keyed on layer id
fn layerStats(li: f32) -> vec3<f32> {
    if (li < 0.5) {
        return vec3<f32>(0.10, 0.92, 0.05);   // far spires peeking over everything
    } else if (li < 1.5) {
        return vec3<f32>(-0.12, 0.86, 0.07);
    } else if (li < 2.5) {
        return vec3<f32>(-0.40, 0.84, 0.10);  // the neon mid-wall
    } else if (li < 3.5) {
        return vec3<f32>(-0.72, 0.96, 0.12);  // billboard wall
    }
    return vec3<f32>(-1.04, 0.66, 0.18);      // foreground rooftops, dark and low
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.resolution;
    var p = (2.0 * frag.xy - res) / res.y; // aspect-corrected, y up after flip
    p.y = -p.y;

    let density  = clamp(u.p0.x, 8.0, 24.0);          // tower width divisor
    let winAmt   = clamp(u.p0.y, 0.0, 2.0);           // window lights amount
    let haze     = clamp(u.p0.z, 0.0, 1.0);           // smog / fog depth cue
    let warmth   = clamp(u.p0.w, 0.0, 1.0);           // sodium vs cool-light bias
    let neonA    = clamp(u.p1.x, 0.0, 2.5);           // sign amount + brightness
    let motion   = clamp(u.p1.y, 0.0, 3.0);           // animation speed
    let tM = u.time * motion;

    // ---------- smoggy sky: murky top falling into a hot city glow band ----
    var col = mix(vec3<f32>(0.038, 0.045, 0.068), vec3<f32>(0.075, 0.058, 0.060),
                  smoothstep(0.9, -0.35, p.y));
    // horizon smog glow (the refs' pink-orange haze behind the towers)
    col += vec3<f32>(0.17, 0.075, 0.055) * exp(-abs(p.y + 0.24) * 2.6) * (0.55 + warmth * 0.8);
    // broad central bloom where the canyon lights stack up
    col += vec3<f32>(0.10, 0.06, 0.05) * exp(-length(vec2<f32>(p.x * 0.9, p.y + 0.3)) * 1.5);
    // slow cloud texture inside the smog so the sky never reads as a gradient strip
    let clouds = fbm(vec2<f32>(p.x * 0.8 + tM * 0.006, p.y * 1.4 - tM * 0.003));
    col += vec3<f32>(0.05, 0.035, 0.04) * clouds * exp(-abs(p.y + 0.1) * 1.8);

    // ---------- five tower layers, far -> near (painter's order) -----------
    for (var li: f32 = 0.0; li < 5.0; li += 1.0) {
        let d = li / 4.0;                              // 0 far .. 1 near
        let st = layerStats(li);

        // ultra-slow drift only on the two nearest walls: life without shimmer
        let drift = tM * mix(0.0, 0.006, max(d - 0.5, 0.0) * 2.0);
        let xw = p.x + drift;

        // cell grid for towers (world-space -> aspect-agnostic tiling)
        let bw = mix(0.34, 1.05, pow(d, 1.25)) * (14.0 / density);
        let ci = floor(xw / bw);
        let cx = (ci + 0.5) * bw;

        // per-cell hashes: one lookup bundle shared by everything below
        let hA = hash12(vec2<f32>(ci * 1.71 + li * 17.3, li * 5.1 + 0.7));
        let hB = hash12(vec2<f32>(ci * 2.93 + li * 11.9, li * 9.4 + 3.1));
        let hC = hash12(vec2<f32>(ci * 4.17 + li * 23.7, li * 2.8 + 8.9));

        // extra per-cell trait lotteries (all hashed, no params): roof style, slope
        // direction, and floor-grid density — these keep the skyline from reading as
        // a row of identical rectangular slabs
        let hS  = hash12(vec2<f32>(ci * 6.97 + li * 5.31, li * 8.30 + 0.4));
        let hS2 = hash12(vec2<f32>(ci * 8.11 + li * 3.77, li * 4.60 + 5.9));
        let hF  = hash12(vec2<f32>(ci * 2.35 + li * 13.7, li * 1.00 + 2.2));

        // gap cells: slivers of glowing smog between towers (all the refs have them)
        let skipP = st.z;
        let halfW = bw * mix(0.34, 0.50, hB);
        let dx = abs(xw - cx + (hA - 0.5) * bw * 0.18);
        let topY = st.x + st.y * pow(hC, 1.7);

        // sloped roofs: ~20% of towers get their roofline skewed across the facade
        // width (classic angled corporate tops) instead of a flat slab crown
        let slopeK = select(0.0, mix(-0.14, 0.14, hS2), hS > 0.80);
        let topR = topY + slopeK * clamp((xw - cx) / halfW, -1.0, 1.0); // sloped roofline (per-fragment)
        let inMain = step(dx, halfW) * step(p.y, topR);

        // setback tiers: narrower boxes stacked above the roof (varied silhouettes).
        // "crown band" cells (hS 0.62..0.80) stack more aggressively -> stronger
        // stepped/art-deco profiles among the flat tops; band stays disjoint from
        // the sloped-roof band (>0.80) so no cell gets both
        let crownBand = step(0.62, hS) * (1.0 - step(0.80, hS));
        let tThr = mix(0.45, 0.28, crownBand);
        var tier = 0.0;
        for (var k: f32 = 1.0; k < 3.0; k += 1.0) {
            let hk = hash12(vec2<f32>(ci * 7.7 + k * 13.1, li * 6.3));
            if (hk > tThr) {
                let tw = halfW * (0.62 - 0.20 * k);
                let tt = topY + mix(0.07, 0.22, hk) * k;
                tier = max(tier, step(dx, tw) * step(p.y, tt));
            }
        }

        // antenna spire on tall-ish roofs (vestigial always-true factor dropped);
        // anchored at cell center where the sloped roofline equals topY anyway
        let ha = hash12(vec2<f32>(ci * 5.3 + li * 29.7, li * 3.9));
        let antH = mix(0.06, 0.34, ha) * step(0.55, hB);
        let inAnt = step(dx, bw * 0.018) * step(p.y, topY + antH);

        let inBuilding = clamp(inMain + tier + inAnt, 0.0, 1.0);
        let onFacade = inBuilding > 0.5;

        // ----- facade body: near-black pricked with a hashed window grid ----
        var fcol = vec3<f32>(0.0);
        if (onFacade) {
            // silhouette shade with per-building variation and a faint sky rim
            let rim = 1.0 + 0.6 * smoothstep(topR - 0.45, topR, p.y);
            fcol = mix(vec3<f32>(0.012, 0.014, 0.026), vec3<f32>(0.022, 0.020, 0.032), d)
                 * (0.8 + 0.5 * hA) * rim;

            // windows: world-space grid, softened edges to keep small cells from aliasing.
            // Column pitch AND floor height are both rolled per tower via hF, so some
            // buildings read as dense tight office floors and others as sparse lofts —
            // no two towers share the same window rhythm anymore.
            let cw = mix(46.0, 27.0, d) * mix(0.78, 1.30, hF);   // columns per world unit
            let rf = cw * mix(1.05, 1.50, fract(hF * 7.31));     // floor pitch (own roll)
            let g = vec2<f32>(xw * cw + hA * 9.0, p.y * rf + hB * 7.0);
            let gi = floor(g);
            let gf = fract(g) - 0.5;
            let wmx = smoothstep(0.34, 0.20, abs(gf.x));
            let wmy = smoothstep(0.38, 0.24, abs(gf.y));
            let winMask = wmx * wmy;

            // lit decision: more lights on nearer buildings, scaled by param, with a
            // per-tower lottery (hF) so neighboring buildings differ in occupancy —
            // some dark after-hours slabs beside brightly lit ones; the foreground
            // layer (li 4) stays sparse so the bottom reads calm for icons
            let litP = clamp(mix(0.34, 0.58, d) * min(winAmt, 1.6)
                       * mix(0.72, 1.18, fract(hF * 3.77))
                       * mix(1.0, 0.5, step(3.5, li)), 0.0, 0.92);
            let hl = hash12(gi + vec2<f32>(li * 37.7, li * 5.2));
            if (hl < litP) {
                // per-building light identity: each tower rolls ONE dominant hue
                // family — sodium gold, cool office blue-white, electric cyan district,
                // rare magenta wash / pale teal — so the skyline reads as distinct lit
                // districts instead of one uniform palette. The warmth param slides the
                // family bands (high warmth crowds cells toward gold, low opens them
                // to the cooler/rarer families). Hardcoded variety, not a new knob.
                let wb = hash12(vec2<f32>(ci * 5.17 + li * 7.9, li * 3.1 + 4.2));
                let t1 = mix(0.36, 0.60, warmth);              // gold band ceiling
                let t2 = t1 + mix(0.27, 0.19, warmth);          // + blue-white band
                let t3 = t2 + mix(0.18, 0.11, warmth);          // + cyan band
                var wcol = vec3<f32>(1.00, 0.73, 0.40);         // sodium gold district
                if (wb >= t1) {
                    wcol = vec3<f32>(0.60, 0.79, 1.00);         // cool office blue-white
                }
                if (wb >= t2) {
                    wcol = vec3<f32>(0.42, 0.95, 1.00);         // electric cyan tower
                }
                if (wb >= t3 && wb < t3 + mix(0.14, 0.06, warmth)) {
                    wcol = vec3<f32>(1.00, 0.48, 0.82);         // magenta wash building
                }
                if (wb >= t3 + mix(0.14, 0.06, warmth)) {
                    wcol = vec3<f32>(0.55, 1.00, 0.70);         // rare pale teal (~4-5% left)
                }

                // a few windows per tower break family with white fluorescent —
                // tenants vary even inside one colored building
                let wv = hash12(gi * 1.61 + 4.7);
                wcol = mix(wcol, vec3<f32>(0.85, 0.92, 1.0), step(0.94, wv));

                // a few windows flicker slowly (never strobe: smooth sinusoids only)
                let hf = hash12(gi + 19.1);
                var flk = 1.0;
                if (hf > 0.93) {
                    flk = 0.45 + 0.55 * (0.5 + 0.5 * sin(tM * (0.6 + hf * 2.0) + hf * 41.0));
                }

                // occasional bright "open office" window punches through the fog
                let boost = select(1.0, 1.9, hl > litP - 0.05);
                fcol += wcol * winMask * flk * boost * (0.35 + 0.75 * hl / max(litP, 0.001))
                      * min(winAmt, 2.0) * mix(0.6, 0.95, d);
            }

            // faint cool rim light along rooflines: the refs' towers catch a thin
            // edge glow from the sky, which makes silhouettes read as buildings —
            // follows topR so sloped roofs get their lit edge too
            let rimLine = smoothstep(0.022, 0.004, abs(p.y - topR)) * step(dx, halfW);
            fcol += vec3<f32>(0.55, 0.62, 0.70) * rimLine * 0.14 * (0.5 + 0.5 * haze)
                  * mix(0.35, 1.0, d);
        }

        // aerial perspective: far layers wash toward pink smog, mid stays partially
        // veiled, near walls stay crisp dark silhouettes with rim glow — three distinct
        // depth planes instead of one flat darkness
        let fogCol = mix(vec3<f32>(0.145, 0.085, 0.095), vec3<f32>(0.030, 0.032, 0.048), smoothstep(0.0, 0.65, d));
        let fogAmt = clamp(haze * mix(1.15, 0.12, pow(d, 0.7)) + 0.04, 0.0, 0.98);
        if (onFacade) {
            col = mix(col, mix(fcol, fogCol, fogAmt), 1.0);
            
            // atmospheric haze bands between layers: mid-ground gets partially occluded
            let bandHaze = exp(-abs(p.y + 0.25) * 3.8) * smoothstep(-0.6, -0.05, p.y);
            col += fogCol * bandHaze * mix(0.12, 0.35, d) * haze;
        }

        // ----- neon signage: hashed per cell, lives on the facade ----------
        // probability by depth (NB: step(edge,x) is 1 when x >= edge): distant
        // specks -> dense mid/billboard walls; foreground stays sign-free
        let signProb = mix(mix(0.05, 0.12, step(0.5, li)),
                           mix(0.34, 0.38, step(2.5, li)), step(1.5, li)) * min(neonA, 1.0);
        let signOk = step(hB, signProb); // outer gate below also drops the foreground
        if (signOk > 0.5 && li < 4.0) { // explicitly gate foreground out
            // Sign colors CYCLE through palette slots by cell index so neighboring
            // towers always differ (uniform per-cell hashes clustered badly on small
            // samples — whole skylines rendered mono-orange). Slots map to safe hue
            // centers with margin from band edges: signs NEVER change color over time.
            let slotAbs = abs((ci + li * 7.0) * 2.0);
            let slot5 = floor(slotAbs) - floor(floor(slotAbs) / 5.0) * 5.0; // 0..4 cycler
            let hueC = mix(mix(0.10, 0.50, step(0.5, slot5)),   // red | cyan
                           mix(0.69, 0.85, step(2.5, slot5)),   // magenta | orange
                           step(1.5, slot5));                    // slot>=2 ? second pair : first
            let scol = neonPalette(hueC);
            let depthDim = mix(0.65, 1.0, d);  // less attenuation on near layers

            // hero billboards: ~20% of mid/billboard-wall sign cells become one
            // LARGE glowing panel with strong bloom — the composition anchors the
            // refs (29's big blue/red verticals, 30's bright posters) are built on.
            let hHero = hash12(vec2<f32>(ci * 17.9 + li * 7.1, li * 4.9 + 2.6));
            let isHero = step(0.72, hHero) * step(1.5, li);

            var core = vec3<f32>(0.0);
            var halo = vec3<f32>(0.0);

            if (isHero > 0.5) {
                // the li=2 mid-wall hero leans electric cyan (refs 29's big blue
                // verticals); li=3 keeps its cycled hue — guarantees a cool anchor
                let hcol = mix(scol, vec3<f32>(0.18, 0.90, 1.00), step(1.5, li) - step(2.5, li));
                // oversized billboard: spans most of the facade, tall poster crop,
                // bright mottled content, wide soft bloom reaching into the smog
                let pw = halfW * mix(0.78, 1.0, hA);
                let ph = mix(0.30, 0.52, hash12(vec2<f32>(ci * 3.9, li * 12.7)));
                let ycen = topY - ph * 0.62;
                let dvec = vec2<f32>(max(abs(xw - cx) - pw, 0.0), max(abs(p.y - ycen) - ph * 0.5, 0.0));
                let dsd = length(dvec);
                let inside = smoothstep(0.018, 0.005, dsd);
                let scan = 0.84 + 0.16 * sin(p.y * 190.0 + ci * 2.0);
                // broad content blotches (low frequency reads as "ad imagery");
                // white-hot core kept tight so panels stay tinted, not blown out
                let mottle = 0.62 + 0.38 * fbm(vec2<f32>(xw * 9.0, p.y * 11.0 - tM * 0.04));
                let bright = mix(hcol, vec3<f32>(1.0, 0.97, 0.92), smoothstep(0.93, 1.0, mottle))
                           * mottle * scan * inside;
                core = bright * 2.9;
                halo = hcol * (exp(-dsd * 7.0) * 0.5 + exp(-dsd * 2.6) * 0.30);
            } else {
            let typeH = hash12(vec2<f32>(ci * 6.1 + li * 41.3, li * 2.3));
            if (typeH < 0.45) {
                // vertical edge strip (the classic HK sign tube)
                let side = select(-1.0, 1.0, hC > 0.5);
                let xe = cx + side * (halfW - bw * 0.10);
                let yTop = topY - mix(0.06, 0.16, hA);
                let len = mix(0.18, 0.62, hash12(vec2<f32>(ci * 9.7, li * 8.8)));
                let yc = yTop - len * 0.5;
                let dvec = vec2<f32>(max(abs(xw - xe) - bw * 0.045, 0.0), max(abs(p.y - yc) - len * 0.5, 0.0));
                let dsd = length(dvec);
                core = scol * smoothstep(0.020, 0.006, dsd) * 2.6;
                halo = scol * (exp(-dsd * 26.0) * 0.5 + exp(-dsd * 8.0) * 0.20);
            } else if (typeH < 0.80) {
                // horizontal band under the roofline — refs' long red strips/rings:
                // push whatever palette hue landed on hard toward hot sodium red
                let scol = mix(scol, vec3<f32>(1.00, 0.24, 0.18), 0.7);
                let yb = topY - mix(0.035, 0.10, hA);
                let th = bw * mix(0.028, 0.055, hB);
                let dvec = vec2<f32>(max(dx - halfW * 0.92, 0.0), max(abs(p.y - yb) - th * 0.5, 0.0));
                let dsd = length(dvec);
                core = scol * smoothstep(0.022, 0.007, dsd) * 2.4;
                halo = scol * (exp(-dsd * 22.0) * 0.45 + exp(-dsd * 7.0) * 0.18);
            } else {
                // glowing billboard panel with mottled "content" and scanlines —
                // sized to read as a poster ON the tower, never a floating sun
                let pw = min(halfW * mix(0.45, 0.75, hA), bw * 0.30);
                let ph = mix(0.11, 0.24, hash12(vec2<f32>(ci * 3.9, li * 12.7)));
                let ycen = topY - ph - mix(0.05, 0.16, hB);
                let dvec = vec2<f32>(max(abs(xw - cx) - pw, 0.0), max(abs(p.y - ycen) - ph * 0.5, 0.0));
                let dsd = length(dvec);
                let inside = smoothstep(0.016, 0.004, dsd);
                let scan = 0.86 + 0.14 * sin(p.y * 230.0 + ci * 2.0);
                let mottle = 0.74 + 0.26 * fbm(vec2<f32>(xw * 22.0, p.y * 22.0 - tM * 0.05));
                let bright = mix(scol, vec3<f32>(1.0, 0.97, 0.92), smoothstep(0.93, 1.02, mottle))
                           * mottle * scan * inside;
                core = bright * 2.4;
                halo = scol * (exp(-dsd * 14.0) * 0.5 + exp(-dsd * 5.0) * 0.28);
            }
            } // end non-hero sign branch

            // gentle sign breathing: most signs steady, a few dim slowly
            let hsFlick = hash12(vec2<f32>(ci * 12.9 + li * 3.3, li * 6.1));
            var sigM = 1.0;
            if (hsFlick > 0.86) {
                sigM = 0.78 + 0.22 * sin(tM * (0.5 + hsFlick * 1.5) + hsFlick * 53.0);
            }

            // distant signs lose saturation into the smog; near ones punch through
            let hazeMix = mix(0.45, 0.06, d) * haze;
            core = mix(core, fogCol, hazeMix) * sigM * depthDim * (0.5 + 0.5 * min(neonA, 1.5));
            halo = mix(halo, fogCol, hazeMix * 0.7) * sigM * depthDim;

            // core only lights actual facade pixels; halo blooms into gaps/sky too
            if (onFacade) {
                col += core * min(neonA, 2.5);
            }
            col += halo * (0.6 + 0.4 * haze) * min(neonA, 2.5);
        }

        // ----- red aviation beacons on selected midscape roofs -------------
        if (li > 0.5 && li < 3.5 && hC > 0.72 && antH > 0.1) {
            let tipY = topY + antH;
            let bd = length(vec2<f32>(xw - cx, p.y - tipY));
            let blink = pow(max(sin(u.time * motion * mix(1.2, 2.0, hA) + ci * 1.7), 0.0), 14.0);
            col += vec3<f32>(1.0, 0.10, 0.14) * exp(-bd * 60.0) * blink * 2.2;
        }

        // ----- rooftop clutter: AC penthouses / water-tower blocks ----------
        // small dark masses sitting on the roofline (up to two per tower); they
        // break up flat slab tops. Sizes are ABSOLUTE world units — physical
        // objects must not scale with building width or wide foreground towers
        // get monolith slabs. Drawn after fog so they read as silhouettes
        // against the smog behind, with a thin lit top edge for definition.
        let hK1 = hash12(vec2<f32>(ci * 9.71 + li * 6.13, li * 3.37));
        let hK2 = hash12(vec2<f32>(ci * 4.53 + li * 8.91, li * 7.79 + 1.1));
        for (var k: f32 = 1.0; k < 3.0; k += 1.0) {
            let hkk = select(hK1, hK2, k > 1.5);
            if (hkk > mix(0.62, 0.82, k - 1.0)) {
                let sgn = select(-1.0, 1.0, fract(hkk * 7.31) > 0.5);
                let bx = cx + sgn * bw * mix(0.08, 0.26, fract(hkk * 3.97));
                let kw = mix(0.010, 0.026, fract(hkk * 5.13));   // half-width, world units
                let kh = mix(0.028, 0.075, fract(hkk * 9.71));   // height above roofline
                let roofAtBx = topY + slopeK * clamp((bx - cx) / halfW, -1.0, 1.0);
                let boxM = step(abs(xw - bx), kw) * step(p.y, roofAtBx + kh);
                col = mix(col, mix(vec3<f32>(0.008, 0.009, 0.016), fogCol, fogAmt * 0.6), boxM);
                // thin top edge catches the sky so the mass reads against dark facades
                col += vec3<f32>(0.45, 0.50, 0.58)
                     * smoothstep(0.008, 0.0025, abs(p.y - (roofAtBx + kh)))
                     * step(abs(xw - bx), kw) * 0.10;
            }
        }

        // ----- rooftop construction cranes: mast + jib notch ---------------
        // ~10% of the two mid walls carry a thin crane silhouette with a slow
        // warm hazard light at the jib tip — the "city under construction" beat.
        // Again absolute world-unit sizes so they stay dainty on every layer.
        let hCr = hash12(vec2<f32>(ci * 11.3 + li * 27.9, li * 5.7));
        if (hCr > 0.90 && li > 0.5 && li < 3.5) {
            let sgn = select(-1.0, 1.0, hK2 > 0.4);
            let mH = mix(0.07, 0.15, fract(hCr * 6.7));   // mast height above roof
            let jL = mix(0.06, 0.13, fract(hCr * 3.1));   // jib reach (working side)
            let tx = (xw - cx) * sgn;                     // signed distance along jib axis
            let mastM = step(abs(xw - cx), 0.0045) * step(p.y, topY + mH);
            // horizontal jib at the mast head: long working side + short counter-stub
            let jibM = step(abs(p.y - (topY + mH)), 0.004) * step(-bw * 0.16, tx) * step(tx, jL);
            let craneM = max(mastM, jibM);
            col = mix(col, mix(vec3<f32>(0.015, 0.014, 0.022), fogCol, 0.25), craneM);
            // slow-blinking amber marker at the jib tip keeps the notch alive
            let bd = length(vec2<f32>(xw - (cx + sgn * jL), p.y - (topY + mH)));
            let cblink = pow(max(sin(u.time * motion * 0.9 + ci * 2.7), 0.0), 8.0);
            col += vec3<f32>(1.0, 0.55, 0.25) * exp(-bd * 90.0) * (0.35 + 0.65 * cblink) * 1.5;
        }
    }

    // ---------- wet street strip: calm rain-slick road ---------------------
    // near-black asphalt wearing only two quiet reflection layers: a dim color
    // bleed hugging the curb (city light spilled on wet pavement, pure 1D column
    // noise = perfectly stretched vertical smear) and sparse hashed speckle dots
    // standing in for skyline lights broken up by the road texture — the refs'
    // pixel-reflection look. The curb is a CONSTANT y: the previous vnoise-wobbled
    // boundary made every street feature trace an ugly horizontal wave through the
    // tower bases — that artifact is gone.
    // 2026-12 user fix ("ugly red layer at the bottom"): the old wide neon pools
    // ran full palette saturation (neonPalette includes pure red) at gain 0.42
    // with a decay too shallow for the band's 0.28-unit depth, so overlapping
    // pools stacked into an opaque red slab across the whole foreground. The bleed
    // now stays dim, decays steeply hugging the curb, and the dot field never draws
    // a red family — the strip reads as dark reflective road with scattered lights.
    let gLine = -0.72;   // straight curb line
    if (p.y < gLine) {
        let depth = gLine - p.y;                             // 0 at curb, grows toward viewer
        // base asphalt: dark and quiet, gently lighter toward the curb lip
        let up = smoothstep(gLine - 0.5, gLine, p.y); // 0 far below .. 1 at skyline edge
        col = mix(col, mix(vec3<f32>(0.014, 0.016, 0.028), vec3<f32>(0.030, 0.027, 0.042), up), 0.9);

        let poolA = min(neonA / 1.2, 1.0);
        if (poolA > 0.05) {
            var glowSum = vec3<f32>(0.0);
            for (var j: f32 = 0.0; j < 4.0; j += 1.0) {
                let hj1 = hash11(j * 7.3 + 1.9);
                let hj2 = hash11(j * 3.1 + 8.4);
                let px = (hj1 - 0.5) * u.aspect * 1.8 + sin(tM * 0.05 + j * 2.3) * 0.07;

                // wide soft pools: low frequency along x, never per-pixel chop
                let pw = mix(0.3, 0.8, hj2);
                let poolMask = exp(-pow(abs(p.x - px) / pw, 2.0));

                // smear streaks: column noise sampled WITHOUT a y term (perfectly
                // vertical stretch), plus one finer octave that still stays broad
                let wob  = vnoise(vec2<f32>(p.x * 9.0 + tM * 0.12 * (hj2 - 0.5), j * 7.7));
                let fine = vnoise(vec2<f32>(p.x * 28.0, j * 3.3));
                let streak = 0.45 + 0.40 * wob + 0.15 * fine;

                // the bleed hugs the curb and is gone by mid-band — light spill on
                // road receding away from the skyline (a shallow decay stretched it
                // into a continuous wash across the strip, hence this steepness)
                let fall = exp(-depth * mix(6.5, 9.5, hj1));

                glowSum += neonPalette(fract(hj1 * 4.1 + j * 0.31)) * poolMask * streak * fall;
            }
            // low gain: even overlapping pure-red pools peak at a dim wine tone,
            // never an opaque slab (ref 5's field stays near-black with dark lights)
            col += glowSum * 0.16 * mix(0.35, 1.0, poolA);

            // one broad wet sheen under the curb (soft band, not sin-stripes)
            col += vec3<f32>(0.10, 0.10, 0.12) * exp(-abs(p.y - gLine + 0.06) * 9.0) * 0.45;
        }

        // ----- sparse reflection speckles across the whole band ---------------
        // hashed cell grid, ~10% of cells light as a dim dot in one of the
        // skyline's hue families (mostly sodium gold, rare cyan/magenta accents —
        // no red family here so the field can never wash warm-red). Static hash:
        // identical at every timestamp and motion setting, keeps the road calm.
        let cg = vec2<f32>(p.x * 30.0, p.y * 46.0);
        let cci = floor(cg);
        let hd = hash12(cci + vec2<f32>(57.3, 91.7));
        if (hd < 0.10) {
            let hh = hash12(cci * 1.37 + vec2<f32>(8.1, 3.9));
            var dcol = vec3<f32>(1.00, 0.62, 0.30);                 // sodium gold
            if (hh > 0.80) { dcol = vec3<f32>(0.35, 0.85, 1.00); }  // cyan accent
            if (hh > 0.94) { dcol = vec3<f32>(0.95, 0.40, 0.75); }  // magenta accent
            let cf = fract(cg) - 0.5;
            let dm = smoothstep(0.30, 0.16, max(abs(cf.x), abs(cf.y)));
            let hb = hash12(cci * 2.11 + vec2<f32>(4.7, 9.3));
            let dAmp = mix(0.10, 0.30, hb) * exp(-depth * 2.2) * mix(0.3, 1.0, poolA);
            col += dcol * dm * dAmp;
        }

        // curb lip: faint warm line where the tower bases meet the road
        col += vec3<f32>(0.10, 0.068, 0.058) * exp(-abs(p.y - gLine) * 14.0);
    }

    // ---------- one slow searchlight stirring the smog ---------------------
    // kept as a whisper of moving haze — refs have no hard beams, and frozen
    // wedges in stills read as artifacts; fades out entirely at motion=0
    if (motion > 0.01) {
        let org = vec2<f32>(0.5, -0.28);
        let v = p - org;
        if (v.y > 0.0) {
            let ang = atan2(v.y, v.x);
            let aim = 1.9 + sin(tM * 0.06 + 1.3) * 0.45;
            let da = abs(atan2(sin(ang - aim), cos(ang - aim)));
            let beam = exp(-pow(da / 0.11, 2.0)) * exp(-length(v) * 0.7);
            col += vec3<f32>(0.40, 0.50, 0.58) * beam * (0.25 + 0.75 * haze) * clamp(motion, 0.0, 1.0) * 0.16;
        }
    }

    // ---------- faint drizzle: soft streaks in mid frame, never on the road -
    let rn = vnoise(vec2<f32>(p.x * 90.0 + p.y * 14.0, (p.y + tM * 1.7) * 4.5));
    // rain lives between skyline and street; zero below the curb line so the
    // wet-road band stays perfectly calm, thinner up in the smog sky
    let rainZone = smoothstep(-0.52, -0.05, p.y) * (1.0 - smoothstep(0.45, 0.95, p.y));
    let drops = smoothstep(0.86, 1.0, rn) * rainZone;
    col += vec3<f32>(0.55, 0.65, 0.75) * drops * 0.035;

    // ---------- atmosphere & grade -----------------------------------------
    // drifting fog band hugging the skyline base (depth between near and far walls)
    let mist = fbm(vec2<f32>(p.x * 1.3 + tM * 0.02, p.y * 2.6 - tM * 0.008));
    col += vec3<f32>(0.075, 0.045, 0.055) * mist * haze * exp(-abs(p.y + 0.18) * 2.1);

    // bottom third settles darker and quieter so desktop icons stay readable
    col *= mix(0.58, 1.0, smoothstep(-0.95, -0.05, p.y));
    // soft vignette keeps edges from buzzing
    let vig = smoothstep(2.45, 0.75, length(p * vec2<f32>(0.74, 1.0)));
    col *= mix(0.68, 1.0, vig);
    // gentle saturation lift: neon should sing against the smog grays
    let lum = dot(col, vec3<f32>(0.30, 0.59, 0.11));
    col = mix(vec3<f32>(lum), col, 1.10);

    // linearize: sRGB swapchain target re-encodes on write (house style)
    col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(2.2));
    // static dither against banding in the deep smog falloffs (post-linearize)
    col += (hash12(frag.xy) - 0.5) * (1.4 / 255.0);

    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#,
    params: &[
        super::EffectParam { name: "Skyline density", min: 8.0, max: 24.0, def: 14.0 },
        super::EffectParam { name: "Window lights", min: 0.0, max: 2.0, def: 1.0 },
        super::EffectParam { name: "Haze / smog", min: 0.0, max: 1.0, def: 0.6 },
        super::EffectParam { name: "Warmth", min: 0.0, max: 1.0, def: 0.55 },
        super::EffectParam { name: "Neon glow", min: 0.0, max: 2.5, def: 1.2 },
        super::EffectParam { name: "Motion", min: 0.0, max: 3.0, def: 1.0 },
    ],
};