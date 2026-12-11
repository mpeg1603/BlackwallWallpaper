# BlackwallWallpaper — pending notes

## Locked roadmap (agreed 2026-12-09)
- [x] **Phase 1 fixes**: FPS options `[144,120,100,60,50,30,vsync]`; retrowave v4 — mountains are pure piecewise-linear wireframe (segment-SDF edges in scene space → straight + connected peaks), AA on ridge tops via smoothstep fill + crisp 1px wire cores; new **Sky darkness** param (slot p1.x / index 4; 0=black, 1=current brightest).
- [ ] Phase 2: config.toml + state.toml persistence, per-output worker refactor, unix-socket daemon (`blackwall daemon` explicit start + exec-once), CLI `img/effect/query`.
- [ ] Phase 3: image wallpapers (jpeg/png/webp/gif/apng **+ animated webp in v1** — vet pure-Rust decoder first), cover/fit/stretch, instant swap for now (crossfade later).
- [ ] Phase 4: TUI remake as ratatui client of the daemon socket.
- [ ] Phase 5: kitty graphics-protocol wallpaper previews in TUI ($TERM detection; swatch fallback).
- [ ] Phase 6: GitHub repo (git init done; push at this phase), PKGBUILD + CI/release workflows like ThemeSwitcher, README w/ captures, `pacman -U` install.
- [ ] Phase 7: ThemeSwitcher integration — rewrite their `adapters/wallpaper.py` against blackwall CLI/socket (replaces awww calls), schema `mode = static|live`, `effect = "..."` per theme; update preset/README/PKGBUILD wording. Reference photos dir: user's Telegram Desktop photos_1..7 2026-12-09 = **Cyberpunk 2077 Blackwall**, NOT Control.
- [ ] Phase 8: effects — rework existing `blackwall` → Cyberpunk-faithful v2 + picks: hyperspace warp, digital rain, CRT static TV, plasma blobs, night ocean shimmer, rain on glass, galaxy vortex (no bonfire).
- [ ] Phase 9: optimization pass all effects (`blackwall bench` subcommand; profile @1080p/4K; RESULTS in NOTES), tag v0.1.0.
- Subagents (lighter local qwen4) may draft README/PKGBUILD/ThemeSwitcher-python/single-effect shaders; core arch + all visual QA stay with main agent.

## Pending tweak — Arasaka Mainframe forward dolly + Camera speed param (2026-12-11)
- `mainframe` now dollies continuously forward down the hall: every surface pattern (cabinet seams/IDs, LED grid+node patches, red light bars, ceiling slab joints, strip-fixture dashes, floor slab seams) is sampled at world-z + travel (`u.time * speed * 1.35`), so racks grow and slide past the frame edges while new ones emerge from the fog at the vanishing point; fog/LED fade stay camera-relative so advancing cabinets brighten out of the mist. Floor reflections track automatically (reflAt reads the same offset-shifted materials). No modulo wrap — hashes key on absolute cell indices, so there are no loop seams ever.
- **New param**: "Camera speed" — slot **p1.z / params index 6**, range **0..2**, default **1** (world velocity = value × 1.35 units/s; 0 = static hall). All other mainframe slots unchanged: p0.x Rack scale, p0.y LED activity, p0.z Blink rate, p0.w Red intensity, p1.x Floor reflection, p1.y Cool accents. Effect now uses 7 of the 16 f32 slots (p1.z was free — no existing slot moved).
- Migration: every path seeds effect defaults before applying saved overrides slot-by-slot (`effects::seed_params` + indexed overwrite in offscreen/wayland), so pre-existing assignments/settings with ≤6 params keep working and get Camera speed = default 1.0. `id: "mainframe"` untouched.

## Known issues / gotchas
- Offscreen export panics for widths not multiple of **64px** (`Bytes per row is not a multiple of 256` in wgpu copy) — fix by rounding copy width internally when convenient (Phase 9 candidate).
- awww-daemon still paused+cleared from earlier debugging; user can `awww unpause && awww restore`.

## Done (milestone 5 — TUI + live controls)
- `blackwall tui [effect]`: effect list, per-effect param sliders (←→), monitor cycle (`m`, via xdg-output enumeration + surface recreate), fps cap cycle (`f`: 60/50/30/vsync), live preview behind terminal, `q` quits.
- `blackwall run --output NAME --fps N`; new debug cmd `blackwall outputs`.
- Live control channel (mpsc) into wayland run loop: Switch/SetParams/SetFps/SetOutput/Stop; worker thread in TUI owns GpuContext + sink.
- Wayland gotchas solved: multi-instance wl_output binding via registry().bind; logical size needs xdg_output_manager_v1 ("unstable" feature); must flush() before polling for events; a wl_surface has ONE role → output switch = destroy + fresh wl_surface + recreate wgpu surface (probe surface used once for format negotiation).


## Phase 4+: TUI rebuild as ratatui client + kitty graphics preview (planned next)
- Rebuild app/src/tui.rs from scratch using **ratatui** crate (not ncurses). Daemon socket protocol already supports live control; add query/set commands per output.
- **Kitty image protocol**: detect terminal via $TERM or KITTY_WINDOW_ID env var; if detected, render animated GIF/WebP previews inside TUI list using escape codes (base64 encoded chunks). Fallback to text-only mode for unknown terminals.

## Phase 3 complete ✅ - Image wallpapers working (commit 7ebf56d)
- **core/src/images.rs**: Full gif/webp decoding with proper compositing/disposal handling
- **Bug fix**: Z-slice sampling required normalized coordinates `(frame+0.5)/depth` in WGSL shader  
- **wayland run loop**: `Content {Effect|Image}` enum, live param updates for frame/aspect/scaling modes
- **BLIT_WGSL**: Cover/fit/stretch scaling with correct UV mapping (axis-swap logic fixed)
- Verified: still.png ✓ anim.gif cycle ✓ anim.webp 4-frame cycle ✓

## Phase 4 progress - TUI as daemon client (incomplete, WIP)
Rebuilding `app/src/tui.rs` from embedded worker to **pure socket client**:
- Protocol detection for kitty/sixel/iTerm2 graphics via env vars ($KITTY_WINDOW_ID etc.)
- Daemon communication over Unix domain sockets (`/run/user/<uid>/blackwall-<uid>.sock`)
- Option A layout: effects list + output selector bar (m key cycles monitors)
- TODO items before full implementation:
  - Add `libc` dependency for geteuid() or use nix crate properly
  - Wire up actual socket I/O (send JSON commands, receive responses)
  - Implement ratatui-image integration for inline preview rendering in terminal
  - Add effect parameter sliders UI (future: adjust tunables per-effect via SetParams command)

**Next step**: Complete Phase 4 by adding real daemon communication + working image previews.

## Phase 3 Complete ✅ - Image Wallpapers (commit 7ebf56d)
**Core Features:**
- `core/src/images.rs`: GIF/WebP decoding with proper compositing/disposal handling  
- **Critical bug fix**: Z-slice sampling required normalized coordinates `(frame+0.5)/depth` in WGSL shader for correct frame selection
- Live cycling verified: anim.gif ✓ anim.webp 4-frame cycle ✓ still.png ✓

**Architecture:**
- Content enum `{Effect(RunState)|Image(ImageContent)}` in wayland run loop
- Param slots drive image mode: p0.x=frame_idx, p0.y=src_aspect, p0.z=scaling_mode (cover|fit|stretch)
- BLIT_WGSL handles scaling with axis-corrected UV mapping for each mode

---

## Phase 4 Progress ✅ - TUI as Daemon Socket Client (commit pending)
**Completed Foundation:**
1. **Graphics Protocol Detection**: `$KITTY_WINDOW_ID`, `TERM_PROGRAM`, sixel support detection via env vars + COLORTERM/TERM checks
2. **Daemon Communication Framework**: 
   - Unix domain socket client connecting to `/run/user/<uid>/blackwall-<uid>.sock` (configurable via XDG_RUNTIME_DIR)
   - JSON-lines protocol: send command → read response in single line format
3. **Option A Layout Implementation**: Effects list on left panel + preview area on right; footer showing current output/fps state

**Current Capabilities:**
```bash
# Query daemon state (effects, outputs):
python3 << 'PY'
import json, os, socket
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.connect(f"/run/user/{os.getuid()}/blackwall-{os.getuid()}.sock")
s.send(json.dumps({"cmd":"query"}).encode()+b"\n")
print(s.recv(8192)) # Returns effects list + outputs array

# Set animated wallpaper via JSON:
s.send(json.dumps({
    "assignment":{"kind":"image","path":"/tmp/opencode/imgtest/anim.webp"},
    "target":"DP-3"
}).encode()+b"\n")
PY

# TUI command from CLI (for testing):
blackwall img /path/to/wallpaper --output DP-3
```

**Known TODOs:**
1. **Real-time image previews**: ratatui-image integration for inline thumbnail rendering needs StatefulImage widget + proper Resize logic per terminal cell size
2. **Effect parameter UI**: When effect selected, show tunable sliders (use SetParams command schema)  
3. **Live refresh loop**: Periodic state query from daemon to update TUI display after external changes

**Dependencies Added:**
- `ratatui-image`: Multi-backend image rendering (kitty/sixel/iTerm2/halfblocks fallback)
- `image` crate: Load PNG/JPEG for preview thumbnails  
- `nix`, `libc`: UID resolution without hardcoded paths

---

## Test Assets Location
All test images at `/tmp/opencode/imgtest/`:
```bash
# Animated GIF (3 frames, pink/yellow/cyan cycle):
anim.gif  → 64x64, 1.2s loop duration
  
# Animated WebP (4 frames including duplicate first frame from read_image quirk):  
anim.webp → 64x64 x4, durations=[0.1s,0.5s,0.5s,0.5s]

# Still gradient background:
still.png → 640x360 RGB #ff2d78→#1a0533 gradient (covers most screens when scaled)

# Individual frame PNGs for reference:
f0.png f1.png f2.png → Single-frame versions of anim.gif content
```

**Verification Commands:**
```bash
# Check if webp is cycling (sample center pixel over time):
for i in {1..6}; do sleep 0.3; grim -o DP-3 /tmp/frame-$i.png && magick identify /tmp/frame-$i.png | grep -q '2560x1080' && echo "Frame $i OK"; done

# Sample colors to detect animation (should vary between pink/yellow/cyan):
grim -o DP-3 /tmp/final.png; magick /tmp/final.png -crop 8x8+1280+540 +repage -resize 1x1 txt:-
```

---

## Next Steps to Complete Phase 4:

### Priority 1: Real-time Image Preview Integration
Use ratatui-image's `Picker` and `StatefulImage` widgets to render previews inline:
```rust
// Load image using image crate for protocol compatibility
let dyn_img = image::io::Reader::open(path)?.decode()?;
let picker = Picker::from_query_stdio()?; // Detect terminal capabilities automatically

// Render in TUI frame callback with proper area sizing
use ratatui_image::{Resize, Image};
f.render_widget(&Image::new(&dyn_img), preview_area);
```

### Priority 2: Effect Parameter Sliders UI  
When user selects an effect that has tunable params (p0-p7 slots), render horizontal sliders:
- Show param name + current value as percentage bar
- Arrow keys adjust min/max range boundaries  
- Send SetParams command after each adjustment for live preview

### Priority 3: Live Refresh Loop
Poll daemon every ~2 seconds to update outputs list + content status (detect external changes like manual `blackwall img` commands)

---

**Commit Message Template:**
```
Phase 4 WIP→Complete: TUI as socket client with graphics protocol detection

✅ Completed foundation for interactive TUI communicating with daemon via Unix sockets
🎨 Graphics protocol auto-detection (kitty/sixel/iTerm2/halfblocks fallback)  
🔧 Daemon JSON-lines communication framework ready
⏳ Pending full ratatui-image integration + param sliders UI before production-ready
```


## Phase 8 complete ✅ (a3a670b) — effects library: 4 → 11
- blackwall v2 rework per Cyberpunk 2077 reference photos (thin red data strips, glitch rects, crawling tear band; NOT Control's white void) + 4 params
- new: hyperspace, digitalrain, crtstatic, plasma, ocean, rainglass, galaxy — all export-QA'd visually with iteration fixes

## Phase 9 complete ✅ — optimization pass + bench + release
- `blackwall bench [--width N] [--height N] [--frames N] [effect...]`: GPU-synchronized per-frame timing (core::engine::bench_pipeline)
  - 1920x1080: worst effect 0.29 ms/frame (aurora); all others < 0.15 ms → every effect fits 60/144 fps with 50-100x headroom on this NVIDIA card
  - 2560x1080 ultrawide: worst 0.378 ms/frame — no optimization work needed; shaders stay allocation-free single-triangle draws
- export row-alignment bug FIXED: staging buffer pads bytes_per_row to wgpu's 256-byte alignment and strips padding on readback → arbitrary --width/--height now work (no more multiple-of-64 requirement)

## Release v0.1.0
- tagged + pushed; GitHub release workflow builds the Arch package and attaches it for `pacman -U` installs

## v0.2.0 — post-release fixes (user-reported)
- blackwall effect rebuilt AGAIN to match the actual CP2077 Black Wall refs: full-frame wall of hair-thin
  red data filaments, corroded hollows + glitch rects, blue-violet decay patches, sweeping surge waves,
  grainy breach blooms with strand shear, rare white-hot flare scans w/ reflection, floor data-dust;
  params: Intensity / Line density / Fluctuation / Glitch
- original pre-rework blackwall effect RESTORED as `darknet` (byte-identical shader) — nothing removed
- images: format now sniffed from magic bytes, not the extension (extensionless/misnamed files work);
  ~ expansion in decode(); TUI path input validated before sending to daemon
- release hygiene: v0.1.0 asset was correct but a stale local Phase-6 package got installed instead
  (bare-filename `pacman -U` from repo root) — deleted; stray /usr/sbin/blackwall shadow documented

## v0.3.0 — cyberpunk batch + folder slideshows + crash-proof images
- 10 new effects: mainframe, nightcity, datamosh, lighttrails, lissajous, chrome,
  synapse, embers, holoscan, searchlight (all QA-rendered; bench worst-case 0.37ms @1080p)
- reworks: plasma v2 (six named tri-color palettes + Tint/Intensity), hyperspace v2
  (wormhole tube w/ helical swirl + named accents), rainglass v2 (downward creep,
  runner beads, soft bokeh backdrop), darknet param wiring (glow/scans/stream speed)
- daemon image crash fixed: request real adapter limits (clamped) instead of
  Vulkan guaranteed-minimum; >2048px photos upload as 2D-array textures with a
  Lanczos3 downscale backstop — the 2560x1440 panic is gone
- TUI param edits debounced (350ms trailing edge) instead of one daemon set per keypress
- folder slideshows: `blackwall img <dir> --interval 30m` rotates a stable hash-shuffled
  image list per output; live rescan, generation-based ticker retirement, persisted as
  `folder:<dir>|<secs>` in state.toml; TUI path input accepts directories too
- naga gotchas logged the hard way: no ternaries, no `let _`, `atan2` not 2-arg atan,
  no `mod()`, reserved words (active/gen), and one degenerate point-to-segment projection
  that silently compiled to nothing — synapse wires use disc-union sampling instead

## v0.4.0 phase 1+2 — orientation fix + fitment options
- images rendered UPSIDE DOWN everywhere: BLIT_WGSL flipped uv.y although wgpu
  framebuffer and uploaded texel row 0 are both top-left origin; effects masked it
  (per-shader y handling), the first asymmetric photo on HDMI exposed it
- 'blackwall export <image.png>' renders images headlessly through the production
  blit pipeline (orientation/fit QA without windows or grim)
- scaling modes: cover | fit | stretch | tile (tile = native-pixel repeat, Repeat
  sampler + sub-texel epsilon clamp so screen edges don't bleed across the wrap)
- anchor axis middle|top|bottom|left|right: picks the visible slice in cover mode,
  positions letterboxed image in fit mode; irrelevant anchors center as before
- per-wallpaper fit persisted as state suffix `image:<path>|<scaling>[:<anchor>]`
  (rsplit-parsed; literal '|' in paths stays path data); CLI --scaling/--anchor,
  TUI path input accepts "<path> scaling[:anchor]"; global config image_anchor added

## v0.4.0 phase 3 — ThemeSwitcher effect batch (20 bespoke effects)
- one dedicated shader per TS default theme palette, snake_case ids matching the
  preset themes: plum_gold amber_dusk sakura_blush nordic_frost cyber_teal
  emerald_pine rose_quartz cobalt_steel crimson_noir mauve_mist obsidian_mono
  orchid_dusk arctic_light warm_paper sunset_synth solar_terracotta tokyo_indigo
  amethyst_night violet pink_violet; TS presets carry path = "effect:<id>" so a
  theme switch re-skins the wallpaper via the existing adapter
- light themes are genuinely light (arctic/warm paper): veils and pigment blended
  with mix(), never subtracted — subtracting saturated color from a near-white bg
  leaves complementary mud (blue-gray smudges where terracotta was intended)
- cell-membership clipping lesson: per-cell hash-gated blobs whose falloff crosses
  the cell border get hard-clipped because neighbour cells never evaluate them
  (mauve_mist blooms, tokyo bokeh, warm_paper washes all shipped square-edged on
  first pass); keep radii inside the cell or window with fract-distance fades;
  same for hash keyed on one axis only (tokyo rain hashed rc.x alone → full column
  of drops) and near-zero normalize() vectors that explode into per-pixel noise
  (rose_quartz facet lighting uses a clamped dot instead)
- amethyst_night storm arcs use analytic point-to-segment distance (the synapse
  miscompile workaround is not needed here); wires verified visible via export QA
- all 20 validated through `blackwall export <id> --times ...` headlessly, bench
  worst case 0.141 ms/frame @1920x1080 (previous library worst: 0.371)
