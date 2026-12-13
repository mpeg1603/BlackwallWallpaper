# BlackwallWallpaper — working notes

Concise doc for ongoing work. The old phase-by-phase WIP logs were pruned in the
2026-12-13 docs pass; git history (`git log --oneline`) is the record and release
summaries live in CHANGELOG.md. User-facing behavior belongs in README.md /
`blackwall help`, not here — verify against code before trusting any note.

## Roadmap

The original locked roadmap (phases 1–9, agreed 2026-12-09) is fully shipped: daemon +
socket protocol + persistence, image wallpapers, ratatui TUI as a pure socket client with
kitty/sixel/iTerm2 previews, GitHub repo/PKGBUILD/release workflow, the ThemeSwitcher
companion-effect contract (`path = "effect:<id>"` presets), the 40+ effect library and
bench-driven optimization passes. No open items — every `TODO`/phase checkbox that was
ever here has landed; add new work items below as they come up.

## Gotchas (verified against current code)

- **Hyprland occlusion events**: 0.57 renamed the fullscreen event to `fullscreen`; older
  builds emit `fullscreenstate`. `core/src/occlusion.rs` accepts both — don't "fix" one away.
- **Occlusion fails open**: unknown monitor or unreachable IPC → keep rendering; non-Hyprland
  compositors get the no-op detector (wallpapers work, never pause).
- **naga/WGSL limits** (learned the hard way): no ternaries, no `let _`, two-arg `atan2(y,x)`,
  no builtin `mod()`, reserved words include `active`/`gen`; one degenerate point-to-segment
  projection silently compiled to nothing. Cell-hash effects must keep radii inside the cell
  (crossing borders hard-clips — neighbours never evaluate them).
- **Wayland client quirks** (`core/src/sinks/wayland.rs`): bind wl_output per instance via
  registry(); logical sizes need xdg-output-manager; flush() before polling for events; a
  wl_surface has ONE role — switching outputs means destroy + recreate.
- **Param layout migrations** are automatic since v0.6.1 (layout stamp in state.toml drops
  stale params only for fully-replaced effects). PARAM_MIGRATION.md is historical reference.
- **`Config.image_sort_mode` is vestigial**: an image-sort TUI feature was added and removed
  again within one dev window (never shipped — absent at v0.7.0); the field is never parsed
  from or written to config.toml. Don't document it as a key; remove it with the next refactor.

## Test assets — `/tmp/opencode/imgtest/` (scratch; regenerate if lost)

Optional fixture dir used by `debug_dump_frames` / `debug_frame_at_webp` in
`core/src/images.rs` and manual wallpaper QA. Tests skip cleanly when it's absent:

```
anim.gif        64x64, 3-frame pink/yellow/cyan cycle (~1.2 s loop)
anim.webp       64x64 x4 frames, durations [0.1s, 0.5s, 0.5s, 0.5s]
still.png       640x360 gradient          still.jpg / wrong_ext.jpeg / no_extension_file
               → format-sniffing tests (magic bytes win over extension)
f0.png f1.png f2.png   single-frame references for anim.gif content
```

Visual QA loop: `grim -o <OUTPUT> shot.png` then sample/compare pixels with ImageMagick;
headless effect/image renders via `blackwall export ... --times ...` need no compositor.

## History (milestones — one line each)

| Version | Date | What shipped |
| --- | --- | --- |
| v0.1.0 | 2026-12-09 | First release: daemon + control socket, state persistence, TUI, `bench`; original effect set (incl. the eponymous `blackwall` effect) |
| v0.2.0 | 2026-12-09 | Black Wall effect rebuilt to CP2077 refs; old one preserved as `darknet`; image format sniffed from magic bytes |
| v0.3.0 | 2026-12-09 | +10 effects (mainframe, nightcity, datamosh …); folder slideshows; crash-proof huge-photo upload (2D-array textures) |
| v0.4.x | 2026-12-10 | Image orientation fix; cover/fit/stretch/tile + anchor fitment; 20 ThemeSwitcher companion shaders; full help manual (v0.4.1) |
| v0.5.0 | 2026-12-11 | Reference-aligned remake wave (Arasaka mainframe, CP2077 nightcity, rain-on-glass rainglass, gas giant …); TUI wallpaper source folders |
| v0.6.x | 2026-12-11 | 18-effect remakes/fixes incl. 3D-wireframe retrowave/datamosh + PARAM_MIGRATION.md; automatic stale-param migration (v0.6.1); animated-preview freeze fix in TUI |
| v0.7.0 | 2026-12-12 | Daemon stability (SIGABRT panic fixes); bounded animated GIF/WebP decode (OOM-proofing) |
| v0.8.0 | 2026-12-12 | True streaming animated decode (<600 MB memory bound on multi-GB sources); wireframe polish; texture-array layer-index fix |
| v0.9.x | 2026-12-13 | GPU optimization program, occlusion pausing policy, pause/play/toggle CLI — see CHANGELOG.md |
