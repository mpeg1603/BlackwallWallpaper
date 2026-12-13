# BlackwallWallpaper v0.6.0 — Param Migration Guide

> **HISTORICAL DOCUMENT.** This file records the parameter-layout migration that shipped
> with v0.6.0/v0.6.1 (2026-12-11) and is kept for reference only — it does NOT describe
> current param layouts. Today, each effect's authoritative layout is its registry
> default: inspect ranges/meanings with `blackwall help` or live in the TUI's params
> panel. Since v0.6.1 stale saved params migrate automatically via the
> `# blackwall-layout=N` stamp in state.toml — nothing here needs manual action on modern
> versions, and effects/layout changes after v0.6.0 are not covered below.

## Overview
This release contains **18 effect remakes/fixes** and TUI enhancements. Several effects had parameter layout changes due to complete replacement or major restructuring of visual concepts. This guide documents old→new slot mappings for saved assignments.

---

## Effect ID Preservation Status
All 43 registered effects preserve their internal `id` field — existing daemon config/state assignments continue working without modification to assignment IDs themselves. However, **parameter semantics changed** for these effects:

### Critical Layout Changes (old values will misinterpret under new slots)

| Effect | Old Semantics | New Semantics | Notes |
|--------|---------------|---------------|-------|
| `gas_giant` | Planet size / Band turbulence / Ring inner edge / Ring detail / Palette 0-3 / Accent glow / Moon hue blend / Count / Size / Orbit speed / Brightness | Band light R/G/B + Drift speed; Band dark R/G/B + Axial tilt; Ring R/G/B + Width; Moon R/G/B + Star density | **Complete replacement** — fixed palette system removed, all colors now independent RGB accents per element (p0-p3 vec4s). Old parameter values are meaningless. Migration: drop old params entirely and re-seed defaults. |
| `nordic_frost` → "Nordic Lights" | Ice crystal facets / Shimmer intensity / Color shift / Frost density | Sweep period / Beam width / Beacon glow / Snowfall; Return beam / Valley haze / Snow drift | **From-scratch replacement** — rotating beacon scene replaces ice-crystal concept. All 7 param slots reassigned with new meanings. Migration: drop old params, re-seed defaults. |
| `cyber_teal` → Light sheets | Trace width / Via density / Chip count / Signal pulse speed; Grid spacing / Trace opacity | Drift speed / Glow / Edge sharpness / Grain; Depth sheets (indigo + navy layers) | **From-scratch replacement** — PCB circuit visualization replaced with volumetric teal/blue gradient sheets. Complete slot remap required. Migration: drop old params, re-seed defaults. |
| `holoscan` → HOLOGLOBE | Glitch intensity / Scanline offset / RGB split amount; Noise seed / Interference rate | Scanline density / Spin rate / Scan sweep / Holo glow; Orbit rings / HUD detail / Accent hue (cyan→magenta) / Interference | **From-scratch replacement** — RGB-split glitch blocks concept replaced with rotating wireframe hologram globe. New 8-param layout. Migration: drop old params, re-seed defaults. |
| `tokyo_indigo` → Y2K QuickSilver Splash | Flow speed / Fold scale / Ribbon length; Reflection strength / Anisotropy / Sheen spread; Noise frequency | Flow speed / Splash scale / Tendril reach / Drift range; Aberration (dispersion strength) / Surface detail / Reflection contrast / Highlight gain | **From-scratch replacement** — flowing ribbons replaced with isolated splash clusters + chromatic aberration post-process. Post-process channel sampling replaces per-band reflection shading. Migration: drop old params, re-seed defaults. |
| `rose_quartz` → Rose Quartz Specimen | Facet density / Shimmer strength / Color tint; Glow intensity / Crystal size variance | Stone size / Tint (cool-warm) / Cloudiness / Shimmer; Shadow strength / Glow (translucency) | **From-scratch replacement** — Voronoi crystal field replaced with single tumbled specimen object. Organic lobed silhouette + dome shading replaces faceted geometry approach. Migration: drop old params, re-seed defaults. |
| `arctic_light` Snowflake size/density fix | Same param names but different ranges/defaults | **Same 6 params** preserved semantically; Snowfall range changed from [0,2]→[0.15,3]; Flake size multiplier unchanged definition but produces much smaller grains due to underlying speck layer rewrite | Default behavior significantly altered: ~600+ tiny grains vs old sparse giant dendrites. Existing saved overrides may need adjustment for desired density level. Migration: acceptable as-is if you liked default snowfall amount; adjust if previous custom settings look wrong. |
| `rainglass` | Streak runnels / Tail elongation added (was implicit before) | **Added p2.x=streak runnels** (0–6 def 3), **p2.y=tail elongation multiplier** (0–1.5 def 0.9); previous params unchanged | New controls for full-height sinuous channels + teardrop neck-length scaling. Existing saved overrides compatible. Migration: automatic—new slots get defaults, no breaking change. |
| `mainframe` Camera speed param added | p1.z was unused before → now "Camera speed" (0–2 def 1) | Forward dolly velocity control via u.time*p1.z*DOLLY applied to surface pattern coordinates | New feature: camera moves continuously forward through corridor; previous static view becomes animated stroll. Old assignments with ≤6 params work fine—p1.z defaults to 1 when unset. Migration: fully backward-compatible by design. |

### Minor Changes (semantic preserved, ranges may differ)

| Effect | Change Summary | Impact Level |
|--------|----------------|--------------|
| `blackwall` | Added "Wind sway" param at p1.x slot (min 0/max 2/def 0.8); domain-warped fbm replaces axis-aligned value-noise plateaus causing boxy cutoffs | **Low**—existing assignments work, optional Wind sway enhancement |
| `retrowave` | True 3D wireframe mountains replacing flat silhouette layers; Ray-marched heightfield uses same camera as floor grid for VP convergence. All existing params kept (grid density/scroll speed/horizon height/mountain height/sky darkness/stars toggle/sun toggle) | **None**—backward-compatible unless you relied on specific visual quirk of old flat ridges |
| `hyperspace` Wormhole Drive | Eliminated atan2 branch-cut seam discontinuities; non-periodic angle input converted to trig-space closed loop for nebula walls, lane counts rounded + float-mod wrapped for streaks. **No param changes**—internal logic fixes only | **None** — pure bugfix, fully backward-compatible |
| `nightcity` Bottom wave removed, building variety added; No new params—all variation hardcoded/hashed per constraint (slope %, crown tiers, floor rhythms, hue families, rooftop clutter/cranes). Warmth param still biases window color family selection | **Low** — improved aesthetics within existing param framework |
| `embers` Rising Embers fixed chaotic motion + rectangular mask artifacts; World-space coherent flow field replaces life-phase sampling for candidate culling. All 8 params preserved semantics (spark density/rise speed/turbulence/trail length/spark glow/fire glow) | **None**—fully backward-compatible bugfix pass |
| `searchlights` Downward rain with natural variation + building detail pass; Screen-lane sampling replaced drifting grid per-layer, fbm storm-cell patches gate density spatially/temporally. Five roof profiles, antenna masts/water tanks/AC banks added. All 8 params unchanged in position and meaning | **None**—pure quality enhancement within existing framework |
| `emerald_pine` Pine Forest realistic pine silhouettes via tiered whorls per ref 19; Asymmetric sawtooth notches replace smooth cones, per-cell hashed character (crown fullness/lean/taper variety/emergent spires). **No param changes** — existing semantics fully preserved | **None**—polish pass within established structure |
| `datamosh` True 3D wireframe mountains + sun halo removal per refs 11&13; Ray-marched heightfield with shared camera for floor grid and terrain rays. Removed outer bloom term from striped disc eliminating unwanted background circle. **No new params**, "Ridge height" now scales peak amplitude coherently | **None**—geometry quality improvement without param disruption |

---

## Migration Instructions for Users

### For Completely Replaced Effects (gas_giant, nordic_frost/cyber_teal/holoscan/tokyo_indigo/rose_quartz):
1. Your saved per-effect parameter overrides in state.toml/config files will be read incorrectly under new slot layouts since old values meant different things.
2. **Recommended**: Delete any custom param overrides for these effect IDs OR manually reset them to defaults after upgrading. The engine seeds all slots before applying indexed overrides, so unset params automatically get correct default behavior.
3. If you want to preserve exact prior visual appearance (unlikely given complete conceptual changes), you'd need to experimentally map old values → new ranges—but since the underlying algorithms changed fundamentally this isn't possible pixel-perfectly anyway. Better approach: accept fresh defaults and explore newly available controls that weren't previously exposed.

### For Param Additions/Renames (rainglass/mainframe/blackwall):
- Automatic migration happens on first run after upgrade—unused slots get default values, existing overrides stay compatible where semantics match.
- Review updated param lists via `blackwall list <effect_id>` or TUI Effects tab to see new controls and current mappings.

### For Range/Default Changes Only (arctic_light):
- Existing saved params may produce unexpected results if old range limits no longer apply—for example, Snowfall setting at max=2 might now correspond to moderate rather than maximum density due to changed clamping logic.
- Test each affected effect visually after upgrade and adjust sliders as needed using TUI Controls or CLI `--params` override syntax.

---

## Summary Table: What Changed When?

| Commit Date | Effect ID | Change Type | Breaking? | User Action Required |
|-------------|-----------|-------------|-----------|----------------------|
| 2026-12-11 | tokyo_indigo | From-scratch replacement (quicksilver splash + CA) | **YES** | Reset param overrides / re-seed defaults |
| 2026-12-11 | nordic_frost | From-scratch replacement (beacon scene) | **YES** | Reset param overrides / re-seed defaults |
| 2026-12-11 | cyber_teal | From-scratch replacement (light sheets) | **YES** | Reset param overrides / re-seed defaults |
| 2026-12-11 | holoscan | From-scratch replacement (HOLOGLOBE) | **YES** | Reset param overrides / re-seed defaults |
| 2026-12-11 | rose_quartz | From-scratch replacement (single specimen) | **YES** | Reset param overrides / re-seed defaults |
| 2026-12-11 | gas_giant | Complete rewrite (RGB accent params + ring occlusion fix) | **YES** | Drop old palette-index style params, use RGB triples instead |
| 2026-12-11 | arctic_light | Snowflake density/size rewrite; param ranges adjusted | **Partial** | Check saved overrides for reasonable snowfall/flake-size values post-upgrade |
| 2026-12-11 | rainglass | Added p2.x/p2.y controls (runnels/tail elongation); existing params preserved | No | Automatic—new slots get defaults, old ones unchanged |
| 2026-12-11 | mainframe | Added Camera speed param at previously-unused slot; backward-compat seeding ensures ≤6-param assignments work fine | No | Fully compatible by design |
| 2026-12-11 | blackwall | Added Wind sway enhancement param; root cause fix for rectangular cutoffs via domain-warped fbm | No | Optional exploration of new control; all existing params still meaningful |
| All others (retrowave/hyperspace/nightcity/embers/searchlights/emerald_pine/datamosh) | Quality fixes within established frameworks, no layout disruptions | None | Nothing—existing configurations work identically or better than before |

---

## Questions / Issues During Migration?

If your saved param overrides cause weird visuals after upgrade:
1. Check whether effect appears in "Completely Replaced Effects" section above — those require explicit reset
2. Use `blackwall export <effect_id> --params ""` to see default render, compare against current custom settings via TUI preview pane
3. Consult individual commit messages for detailed code-level rationale behind each change

Remember: **id preservation guarantees assignment survival**, but param layout changes demand awareness when reusing old configurations across versions.
