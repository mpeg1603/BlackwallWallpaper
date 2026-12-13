# Changelog

Notable changes per release, derived from `git log` between tags; dates come from the git
tags themselves. Format loosely follows [Keep a Changelog](https://keepachangelog.com/).

## Unreleased

## v0.9.3 — 2026-12-13

### Added

- Single-instance guard: `blackwall daemon` takes an exclusive flock on
  `$XDG_RUNTIME_DIR/blackwall/daemon.lock`; a second start exits with a hint instead of
  fighting over the socket, so `exec-once` + systemd unit can coexist safely (first wins).
  The refusal exits with dedicated code 3, declared via `SuccessExitStatus=3` in the shipped
  unit — a losing systemd instance stops cleanly instead of retrying into "failed".
- Session-env auto-discovery: when unset/unusable, `WAYLAND_DISPLAY` and
  `HYPRLAND_INSTANCE_SIGNATURE` are discovered by scanning `$XDG_RUNTIME_DIR`; explicit env
  vars always win. A bare `systemctl --user` start needs zero `Environment=` lines on Hyprland.
- Refresh-rate reporting: daemon worker-started log lines and `blackwall outputs` show the
  compositor's current-mode refresh (e.g. `~99.94Hz`) when known — informational only, no
  pacing changes.
- Optional systemd user unit `packaging/blackwall.service` (installed to
  `/usr/lib/systemd/user/`): opt in via `systemctl --user enable --now blackwall`;
  `Restart=on-failure` (3 s delay) burst-capped at 5 starts/60 s, wanted by
  graphical-session.target.

## [v0.9.2] — 2026-12-13

### Added

- `blackwall pause | play | toggle [OUTPUT]`: freeze wallpaper effects on the
  compositor-retained last frame at ~0% GPU; state is ephemeral, content changes auto-resume,
  and it composes with occlusion pausing. `query --json` reports per-output manual-pause state
  under `"paused"`.

## [v0.9.1] — 2026-12-13

### Added

- Occlusion pausing as user-facing policy: `[occlusion] enabled/keep_for` config section and
  working `blackwall daemon --keep-for a,b,c / --no-pause` flags (precedence: CLI > config >
  built-in terminal allowlist).

### Changed / Fixed

- Per-monitor pausing — fullscreen on one output no longer freezes the other outputs.
- Geometric full-coverage rule — borderless-maximized windows count even without the
  fullscreen flag; real-payload monitor ids fixed.
- Accept Hyprland 0.57's renamed `fullscreen` IPC event (older `fullscreenstate` still works).

## [v0.9.0] — 2026-12-13

### Added

- Opt-in per-output GPU telemetry behind `BLACKWALL_GPU_STATS=1` (gpu-ms/fps/duty journaled
  every 5 s; default off = unchanged behavior).

### Changed

- GPU optimization program, all pixel-gated and user-approved: baked terrain heightfields +
  occlusion thresholds for retrowave/datamosh (~4.1× / ~2.15× faster @1080p), bit-exact passes
  (rainglass, sakura_blush), a pixel-safe pass across cobalt_steel/emerald_pine/tokyo_indigo/
  blackwall, and bounded halo culls for embers — via new `EffectRes` per-effect baked GPU
  resources.
