# blackwall

A Wayland live-wallpaper utility for Hyprland (and any layer-shell compositor):
GPU-rendered animated effects plus image wallpapers — stills, GIFs and animated
WebP — with per-monitor control, a daemon that persists your setup across
restarts, and an interactive TUI with inline terminal previews.

Built in Rust on [`wgpu`](https://wgpu.rs) + raw `layer-shell` via
[smithay-client-toolkit-free](https://crates.io/crates/wayland-client) bindings:
one fullscreen triangle, zero allocations in the render loop, vsync-paced
presentation as a background layer (wallpapers stay *under* everything).

## Features

- **Effects engine** — WGSL fragment shaders running on any Vulkan device
  (NVIDIA included), tunable per-effect parameters pushed live.
- **Image wallpapers** — PNG / JPEG / GIF / animated WebP (including huge
  photos — uploaded as 2D-array textures with automatic downscaling), decoded
  once into GPU memory; animations are timed per-frame with zero CPU redraws.
  Scaling modes `cover` / `fit` / `stretch` / `tile`, each cover/fit placement
  steerable with an anchor (top/bottom/middle/left/right) — set globally in
  config, per wallpaper via CLI/TUI, and persisted with the assignment.
- **ThemeSwitcher companion effects** — twenty bespoke shaders, one per
  ThemeSwitcher default theme palette (`plum_gold` … `pink_violet`, plus light
  themes `arctic_light` / `warm_paper`). TS presets ship with their matching
  wallpaper as `path = "effect:<id>"`, so switching a theme swaps the desktop
  backdrop to match automatically.
- **Folder slideshows** — point any output at a directory and it rotates
  through the images in stable shuffled order (`--interval 30m`), picking up
  added/removed files live; survives daemon restarts via persisted state.
- **Per-monitor daemon** — one worker thread per output, JSON-lines control
  socket, automatic state persistence (`state.toml` restores your wallpapers on
  login). Pauses rendering when an opaque fullscreen window covers the screen
  (Hyprland IPC), resumes automatically.
- **TUI with terminal previews** — browse effects and image files, tweak effect
  parameters with live feedback, pick target monitors; renders actual image
  previews inline in terminals speaking the kitty graphics protocol, sixel or
  iTerm2 (graceful text fallback elsewhere).
- **Export CLI** — render any effect at any time offset to a PNG sequence for
  wallpapers-for-wallpapers workflows.

## Install

Arch Linux — download the release package, verify it, then install **the local file**:

```bash
VERSION=v0.4.1   # check https://github.com/mpeg1603/BlackwallWallpaper/releases for newer
curl -LO https://github.com/mpeg1603/BlackwallWallpaper/releases/download/${VERSION}/blackwall-0.4.1-1-x86_64.pkg.tar.zst
curl -LO https://github.com/mpeg1603/BlackwallWallpaper/releases/download/${VERSION}/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS        # expect: blackwall-...pkg.tar.zst: OK

sudo pacman -U ./blackwall-0.4.1-1-x86_64.pkg.tar.zst
```

> **Why not `pacman -U <url>` directly?** With a URL, pacman also tries to fetch the
> package's detached GPG signature (`*.pkg.tar.zst.sig`), which GitHub releases don't
> serve — you'll get a 404. Downloading first and installing the local file skips that
> lookup (our `pacman.conf` uses `LocalFileSigLevel = Optional`, so unsigned local
> packages install normally; integrity is covered by the SHA256 check above).

Or build from source:

```bash
cargo build --release        # requires rust + a Vulkan driver
./target/release/blackwall list
```

## Quick start (Hyprland)

`~/.config/hypr/hyprland.conf`:

```ini
exec-once = blackwall daemon
```

Then control it:

```bash
blackwall effect retrowave --output DP-3   # procedural wallpaper on one monitor
blackwall img ~/Pictures/wall.gif          # animated image everywhere
blackwall img ~/Pictures/Wallpapers/trip --interval 20m   # folder slideshow
blackwall query                            # what's running where
blackwall tui                              # interactive panel (previews in kitty)
blackwall stop                             # shut the daemon down cleanly
```

Your last setup is saved automatically and restored when the daemon starts.

## Optional: systemd service

Prefer supervision over `exec-once`? The package ships a user unit (installed to
`/usr/lib/systemd/user/blackwall.service`, started on the graphical session):

```bash
systemctl --user enable --now blackwall    # opt in
systemctl --user disable --now blackwall   # revert to exec-once (or neither)
```

You can keep BOTH `exec-once = blackwall daemon` and the unit enabled: the daemon
takes an exclusive lock on `$XDG_RUNTIME_DIR/blackwall/daemon.lock`, so whichever
starts first keeps serving while the second exits cleanly — no socket fights.

Environment under a user unit (all handled automatically, listed for completeness):

| Variable | Status under `systemctl --user` |
| --- | --- |
| `XDG_RUNTIME_DIR` | set by systemd — always available |
| `DBUS_SESSION_BUS_ADDRESS` | set by systemd — always available |
| `WAYLAND_DISPLAY` | auto-discovered from `$XDG_RUNTIME_DIR/wayland-*` if unset |
| `HYPRLAND_INSTANCE_SIGNATURE` | auto-discovered from `$XDG_RUNTIME_DIR/hypr/*` if unset |

To override discovery (rare), add an `Environment=` line to the unit or use
`systemctl --user edit blackwall` / environment.d. The daemon restarts itself on
failure (`Restart=on-failure`, capped at 5 starts per 60s).

## CLI

Full manual: `blackwall help` — every command, flag and combination with examples.
Single-command page: `blackwall <cmd> --help`.

| Command | Purpose |
| --- | --- |
| `blackwall list` | List available effects |
| `blackwall outputs` | List compositor outputs |
| `blackwall daemon [--no-pause]` | Start the wallpaper daemon (run once, e.g. via exec-once) |
| `blackwall effect <id> [--output NAME] [--params v0,...] [--fps N]` | Apply a procedural effect |
| `blackwall img <path\|folder> [--output NAME] [--interval 30m] [--scaling cover\|fit\|stretch\|tile] [--anchor middle\|top\|bottom\|left\|right]` | Apply an image/GIF/WebP wallpaper (with fit options), or a folder slideshow |
| `blackwall query [--json]` | Show current per-output assignments |
| `blackwall pause [OUTPUT]` / `play [OUTPUT]` / `toggle [OUTPUT]` | Freeze wallpaper effects on the current frame (~0% GPU) or resume; targets one output or all |
| `blackwall stop` | Shut the daemon down cleanly |
| `blackwall run <effect> ...` | One-off render without the daemon (preview/testing) |
| `blackwall tui [effect]` | Interactive control panel talking to the daemon |
| `blackwall export <effect\|image> [--width N] [--height N] [--times a,b,c] [--out DIR] [--pattern FMT]` | Render frames to PNG (effects or image fitment QA) |
| `blackwall bench [effects...] [--frames N]` | Per-effect GPU cost table (ms/frame) |

### Pause / play — freeze effects on screen

```bash
blackwall pause DP-3    # freeze one output's animation where it is
blackwall toggle        # flip every output between playing and frozen
blackwall play          # resume everything
```

`pause` stops the workers from rendering or presenting entirely, so GPU usage for a
frozen wallpaper drops to ~0% while the compositor keeps showing (the last committed
frame). Pause state is ephemeral — restarting `blackwall daemon` plays again — and any
content change (`effect`, `img`) auto-resumes that output. It composes with occlusion
pausing: resuming an output still covered by a fullscreen window leaves it frozen until
uncovered. Pass no `[OUTPUT]` to act on all outputs; `query --json` reports the manual
pause state per output under `"paused"`.

## TUI keys

```
Tab / ⇧Tab  cycle sections+panels: effects list → params sliders → images → settings → outputs
1 .. 4      jump to a section              ↑ ↓ / j k  move within panel
← → / h l   adjust focused param (live)    Enter apply selection to target output
o           cycle target output            f fps cap cycle     r refresh state
-           Images: add wallpaper source folder (remembered; scanned recursively)
Del         Images: remove selected source from the list (files on disk stay)
i           Images: apply an arbitrary path (<path> [scaling[:anchor]])
q / Esc     quit
```

## Configuration

`~/.config/blackwall/config.toml` (user defaults, created on first run):

```toml
image_dirs = ["~/Pictures/wallpapers"]  # TUI image sources; scanned recursively
fps = 0                                  # 0 = compositor vsync; or a cap like 60
default_effect = "aurora"                # used when no state exists yet
image_scaling = "cover"                  # cover | fit | stretch | tile
image_anchor = "middle"                  # middle | top | bottom | left | right — which slice cover keeps / where fit puts the image
```

The legacy single-folder key `wallpapers_dir` still parses: if a config has it
without `image_dirs`, it seeds the source list once (then you manage sources in
the TUI Images section, persisted as `image_dirs`).

`~/.config/blackwall/state.toml` is written by the daemon — don't edit it while
running.

## Requirements

- A Wayland compositor with `wlr-layer-shell` (Hyprland, sway, river, …)
- A working Vulkan driver (`vulkan-radeon`, `nvidia-utils`, etc.)
- For TUI image previews: a terminal with the kitty graphics protocol, sixel
  or iTerm2 image support (optional — everything else works without one)

## Development

```
core/   engine (wgpu context, uniform layout), effects library, Wayland sink,
        daemon + socket protocol, config/state persistence, image decoding
app/    CLI front-end and the ratatui TUI client
```

```bash
cargo build --release
cargo test          # fixture-gated diagnostics; safe without a GPU
```

## License

MIT — see [LICENSE](LICENSE).