# BlackwallWallpaper — pending notes

- [ ] **Ask user about themeswitcher integration** (user asked to be consulted AFTER TUI + retrowave rework are done; they will explain what to do). Likely something like: react to hyprlandGTK/waybar theme changes, or sync wallpaper palette with system accent colors. User has a `ThemeSwitcher` project in ~/Data/Documents/Projects.
- [ ] Milestone 6: X11 sink (fallback) — not started.

## Done (milestone 5 — TUI + live controls)
- `blackwall tui [effect]`: effect list, per-effect param sliders (←→), monitor cycle (`m`, via xdg-output enumeration + surface recreate), fps cap cycle (`f`: 60/50/30/vsync), live preview behind terminal, `q` quits.
- `blackwall run --output NAME --fps N`; new debug cmd `blackwall outputs`.
- Live control channel (mpsc) into wayland run loop: Switch/SetParams/SetFps/SetOutput/Stop; worker thread in TUI owns GpuContext + sink.
- Wayland gotchas solved: multi-instance wl_output binding via registry().bind; logical size needs xdg_output_manager_v1 ("unstable" feature); must flush() before polling for events; a wl_surface has ONE role → output switch = destroy + fresh wl_surface + recreate wgpu surface (probe surface used once for format negotiation).

