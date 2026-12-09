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
