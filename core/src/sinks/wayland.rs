//! Wayland sink: present wallpaper frames on a `zwlr_layer_shell_v1` surface
//! at the *background* layer — an actual desktop wallpaper behind every window.
//! Requires a wlroots-family compositor (Hyprland, Sway, river...).
//!
//! Single-threaded event loop: wayland events and GPU presentation share one
//! thread; frame pacing is FIFO vsync plus an optional software FPS cap.
//! A control channel (mpsc) lets another thread — e.g. the TUI — switch
//! effects or tune parameters live.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_compositor::WlCompositor, wl_output, wl_registry::WlRegistry, wl_surface::WlSurface},
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1::ZxdgOutputV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use crate::effects;
use crate::engine::{renderer, EngineError, GpuContext, Uniforms};

/// Per-image fit options sent with a wallpaper change. `None` fields fall back
/// to the global config (`image_scaling` / `image_anchor`).
#[derive(Debug, Clone, Default)]
pub struct ImageFit {
    /// Scaling mode override: cover | fit | stretch | tile.
    pub scaling: Option<String>,
    /// Anchor override: middle | top | bottom | left | right.
    pub anchor: Option<String>,
}

/// Control messages the run loop accepts (sent by the daemon or the TUI).
pub enum LiveCmd {
    /// Switch to another effect; its default params are re-seeded.
    Switch(String),
    /// Show an image wallpaper from a file path (png/jpg/gif/webp, static or animated).
    SetImage(SetImageData),
    /// Override uniform param slots from index 0 (max 16).
    SetParams(Vec<f32>),
    /// Change the software FPS cap (0 = vsync only).
    SetFps(u32),
    /// Move the wallpaper surface to another output by name.
    SetOutput(String),
    /// Freeze rendering; last frame stays on screen (the compositor keeps
    /// displaying it — no GPU work until a Resume or new content arrives).
    Pause,
    /// Undo a [`LiveCmd::Pause`]; animation continues from where it froze.
    Resume,
    Stop,
}

/// An image wallpaper request: file + optional per-assignment fit overrides.
#[derive(Debug, Clone)]
pub struct SetImageData {
    pub path: String,
    pub fit: ImageFit,
}

impl SetImageData {
    /// Convenience for callers without fit preferences (slideshow ticks etc.).
    pub fn plain(path: impl Into<String>) -> Self {
        SetImageData { path: path.into(), fit: ImageFit::default() }
    }
}

/// What content a run starts with.
pub enum StartContent {
    /// Procedural effect by id (+ optional param overrides in RunConfig).
    Effect(String),
    /// Image wallpaper (png/jpg/jpeg/gif/webp; gif/animated webp supported).
    Image(SetImageData),
}

/// How to start a live run.
pub struct RunConfig {
    /// Initial content.
    pub content: StartContent,
    /// Target output name (`HDMI-A-1`, ...); None = compositor's choice.
    pub output: Option<String>,
    /// Software FPS cap on top of vsync pacing; 0 = uncapped (vsync only).
    pub fps: u32,
    /// Initial param overrides applied after the effect's defaults are seeded
    /// (effects only; ignored for images).
    pub params: Vec<f32>,
}

/// Connect to the compositor's Wayland socket. Env first (the standard
/// `WAYLAND_SOCKET`/`WAYLAND_DISPLAY` path via [`Connection::connect_to_env`]);
/// if that fails — e.g. a systemd user unit inherits neither var — fall back to
/// scanning `$XDG_RUNTIME_DIR` for a live `wayland-<n>` socket and connect by
/// path directly (value passed through, no global env mutation). The fallback
/// logs once per process, tersely.
fn connect_wayland() -> Result<Connection, EngineError> {
    if let Ok(conn) = Connection::connect_to_env() {
        return Ok(conn);
    }

    static FALLBACK_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    let Some(rt) = runtime else {
        return Err(EngineError("wayland connect failed: no WAYLAND_DISPLAY and no XDG_RUNTIME_DIR".into()));
    };
    let display = crate::sessionenv::discover_wayland_display(&rt).ok_or_else(|| {
        EngineError(format!("wayland connect failed (no live wayland-* socket under {})", rt.display()))
    })?;
    if !FALLBACK_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::logln!("[blackwall] connecting to '{display}' via auto-discovery (WAYLAND_DISPLAY not usable)");
    }
    let stream = std::os::unix::net::UnixStream::connect(rt.join(&display))
        .map_err(|e| EngineError(format!("wayland connect failed ({display}): {e}")))?;
    Connection::from_socket(stream).map_err(|e| EngineError(format!("wayland connect failed: {e}")))
}

/// One discovered display output.
struct OutputInfo {
    name: String,
    width: u32,
    height: u32,
    /// Refresh of the compositor's CURRENT wl_output mode in millihertz (99_940 =
    /// 99.94 Hz), when reported during enumeration. Purely informational — no
    /// pacing reads this; None simply omits it from logs/listings.
    refresh_mhz: Option<u32>,
    #[allow(dead_code)]
    proxy: wayland_client::protocol::wl_output::WlOutput,
}

/// State shared by all wayland event dispatches.
#[derive(Default)]
struct AppState {
    /// Latest configure from the compositor (size in surface pixels).
    configured: Option<(u32, u32)>,
    /// Serial of the last un-acked configure.
    pending_ack: Option<u32>,
    /// Outputs discovered during registry enumeration.
    outputs: Vec<OutputInfo>,
}

impl Dispatch<WlRegistry, GlobalListContents> for AppState {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlCompositor, ()> for AppState {
    fn event(_: &mut Self, _: &WlCompositor, _: <WlCompositor as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrLayerShellV1, ()> for AppState {
    fn event(_: &mut Self, _: &ZwlrLayerShellV1, _: <ZwlrLayerShellV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<WlSurface, ()> for AppState {
    fn event(_: &mut Self, _: &WlSurface, _: <WlSurface as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ZwlrLayerSurfaceV1, ()> for AppState {
    fn event(
        state: &mut Self,
        _: &ZwlrLayerSurfaceV1,
        event: <ZwlrLayerSurfaceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Event;
        if let Event::Configure { serial, width, height, .. } = event {
            state.configured = Some((width, height));
            state.pending_ack = Some(serial);
        }
    }
}
impl Dispatch<wl_output::WlOutput, usize> for AppState {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: <wl_output::WlOutput as Proxy>::Event,
        idx: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_output::Event;
        match event {
            Event::Name { name, .. } => {
                if let Some(o) = state.outputs.get_mut(*idx) {
                    o.name = name;
                }
            }
            // Record the refresh rate when the compositor marks a mode CURRENT (bit 0).
            // Logging-only input: whatever we miss stays None and is simply omitted.
            // (`flags` arrives as WEnum<Mode> — bitflags-typed; `.into()` unwraps it to
            // raw bits, Unknown values included.)
            Event::Mode { flags, refresh, .. } => {
                if let (Some(o), Some(mhz)) = (state.outputs.get_mut(*idx), current_mode_refresh(flags.into(), refresh)) {
                    o.refresh_mhz = Some(mhz);
                }
            }
            _ => {}
        }
    }
}

/// PURE extraction of a wl_output `mode` event's refresh rate: only the CURRENT
/// mode (flags bit 0) with a sane positive rate counts; everything else None.
fn current_mode_refresh(flags: u32, refresh: i32) -> Option<u32> {
    if flags & 1 != 0 && refresh > 0 {
        Some(refresh as u32)
    } else {
        None
    }
}

impl Dispatch<ZxdgOutputV1, usize> for AppState {
    fn event(
        state: &mut Self,
        _: &ZxdgOutputV1,
        event: <ZxdgOutputV1 as Proxy>::Event,
        idx: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::Event;
        if let Event::LogicalSize { width, height } = event {
            if let Some(o) = state.outputs.get_mut(*idx) {
                o.width = (width as u32).max(1);
                o.height = (height as u32).max(1);
            }
        }
    }
}

impl Dispatch<ZxdgOutputManagerV1, ()> for AppState {
    fn event(_: &mut Self, _: &ZxdgOutputManagerV1, _: <ZxdgOutputManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

/// Drain wayland events for up to `timeout` (non-blocking read + dispatch);
/// used only during sink construction. Returns true if events were processed.
fn drain_events(queue: &mut EventQueue<AppState>, state: &mut AppState, timeout_ms: i32) -> bool {
    use std::os::fd::AsRawFd;
    // Flush first: pending requests only reach the server once written.
    let _ = queue.flush();
    let mut ready = false;
    if let Some(g) = queue.prepare_read() {
        let fd = g.connection_fd().as_raw_fd();
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: single-threaded use of a valid pollfd for one entry.
        let r = unsafe { libc::poll(&mut pfd as *mut libc::pollfd, 1, timeout_ms) };
        ready = r > 0;
        if ready {
            let _ = g.read();
        }
    } else {
        std::thread::sleep(Duration::from_millis(timeout_ms.max(0) as u64));
    }
    let n = queue.dispatch_pending(state).unwrap_or(0);
    ready || n > 0
}

/// Bind every wl_output global (multi-instance: `Globals::bind` would only ever
/// return the first one, so go through each registry entry directly), attach an
/// xdg_output for logical size/name, and pump events until everything
/// identified (bounded ~1s). Results land in `state.outputs`, indexed like the
/// wl_output globals appeared.
fn enumerate_outputs(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut EventQueue<AppState>,
    state: &mut AppState,
) {
    let qh = queue.handle();

    // 1) Bind all wl_outputs; user data = slot index for event routing.
    globals.contents().with_list(|list| {
        let mut n_wl = 0;
        for g in list {
            if g.interface == "wl_output" {
                n_wl += 1;
                let idx = state.outputs.len();
                let proxy: wl_output::WlOutput = globals.registry().bind(g.name, g.version, &qh, idx);
                state.outputs.push(OutputInfo { name: String::new(), width: 0, height: 0, refresh_mhz: None, proxy });
            }
        }
        if std::env::var("BLACKWALL_DEBUG").is_ok() {
            crate::logln!("[blackwall:dbg] bound {n_wl} wl_output(s)");
        }
    });

    // 2) Attach an xdg_output per wl_output (carries Name + LogicalSize).
    //    Compositors without the manager degrade to no size info.
    if let Ok(manager) = globals.bind::<ZxdgOutputManagerV1, AppState, _>(&qh, 1..=3, ()) {
        for idx in 0..state.outputs.len() {
            let proxy = state.outputs[idx].proxy.clone();
            manager.get_xdg_output(&proxy, &qh, idx);
        }
    }

    // 3) Pump events (bounded): wait until every output is named + sized.
    let deadline = Instant::now() + Duration::from_millis(1000);
    while Instant::now() < deadline && !state.outputs.is_empty() {
        let complete = state.outputs.iter().all(|o| !o.name.is_empty() && o.width > 0);
        if complete {
            break;
        }
        drain_events(queue, state, 5);
    }
    if std::env::var("BLACKWALL_DEBUG").is_ok() {
        for o in &state.outputs {
            crate::logln!("[blackwall:dbg] out {:?} {}x{}", o.name, o.width, o.height);
        }
    }
}

/// One discovered display output with optional refresh detail (see
/// [`list_outputs_detailed`]). The tuple shape of [`list_outputs`] stays as-is
/// for existing callers.
#[derive(Debug, Clone)]
pub struct OutputDesc {
    /// Output name as the compositor reports it (`DP-3`, `HDMI-A-1`, ...).
    pub name: String,
    /// Logical width in surface pixels.
    pub width: u32,
    /// Logical height in surface pixels.
    pub height: u32,
    /// Refresh of the current mode in millihertz (99_940 = 99.94 Hz) when the
    /// compositor reported one during enumeration; None = unknown/omitted.
    /// Informational only — nothing paces on it.
    pub refresh_mhz: Option<u32>,
}

/// Format a millihertz refresh as plain Hz without trailing zeros ("59.94", "60").
pub fn format_refresh_hz(mhz: u32) -> String {
    format!("{}", mhz as f64 / 1000.0) // Display for f64 is shortest-roundtrip
}

/// Like [`list_outputs`] but also carries each output's current-mode refresh
/// when known (see [`OutputDesc::refresh_mhz`]). Used by the daemon startup log
/// and `blackwall outputs`.
pub fn list_outputs_detailed() -> Result<Vec<OutputDesc>, EngineError> {
    let conn = connect_wayland()?;
    let (globals, mut queue) = registry_queue_init::<AppState>(&conn)
        .map_err(|e| EngineError(format!("registry init failed: {e}")))?;
    let mut state = AppState::default();
    enumerate_outputs(&globals, &mut queue, &mut state);
    Ok(state
        .outputs
        .iter()
        .filter(|o| !o.name.is_empty())
        .map(|o| OutputDesc { name: o.name.clone(), width: o.width, height: o.height, refresh_mhz: o.refresh_mhz })
        .collect())
}

/// Quick standalone connection that lists the display's outputs. Used by the
/// TUI to populate its monitor picker without disturbing a running wallpaper.
pub fn list_outputs() -> Result<Vec<(String, u32, u32)>, EngineError> {
    Ok(list_outputs_detailed()?.into_iter().map(|o| (o.name, o.width, o.height)).collect())
}

/// Wrapper giving wgpu raw C handles to our wl_surface / wl_display.
pub(crate) struct WlWindow {
    surface_ptr: std::ptr::NonNull<std::ffi::c_void>,
    display_ptr: std::ptr::NonNull<std::ffi::c_void>,
    /// Keep proxies alive while wgpu may still read the pointers.
    _surface: WlSurface,
}

// SAFETY (all three impls): the C pointers are only consumed by wgpu inside
// `create_surface`, on this thread, while the owning proxies are provably
// alive (kept in `self`). Nothing retains or dereferences them afterwards.
unsafe impl Send for WlWindow {}
unsafe impl Sync for WlWindow {}

impl HasWindowHandle for WlWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = WaylandWindowHandle::new(self.surface_ptr);
        // SAFETY: pointer remains valid — `_surface` keeps the proxy alive.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for WlWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        let handle = WaylandDisplayHandle::new(self.display_ptr);
        // SAFETY: pointer remains valid — connection owns the display.
        Ok(unsafe { raw_window_handle::DisplayHandle::borrow_raw(handle.into()) })
    }
}

/// Debug/compat: BLACKWALL_LAYER can force a different wlr-layer-shell level
/// (e.g. "overlay" for diagnosis when another wallpaper daemon competes at
/// the background level). Defaults to background.
fn layer_level() -> Layer {
    match std::env::var("BLACKWALL_LAYER").ok().as_deref() {
        Some("bottom") => Layer::Bottom,
        Some("top") => Layer::Top,
        Some("overlay") => Layer::Overlay,
        _ => Layer::Background,
    }
}

/// Live Wayland wallpaper sink (layer-shell background surface).
pub struct WaylandSink {
    conn: Connection,
    queue: EventQueue<AppState>,
    state: AppState,
    #[allow(dead_code)]
    compositor: WlCompositor,
    layer_shell: ZwlrLayerShellV1,
    /// None until the first attach() (a fresh surface per output).
    wl_surface: Option<WlSurface>,
    layer_surface: Option<ZwlrLayerSurfaceV1>,
    width: u32,
    height: u32,
}

impl WaylandSink {
    /// Connect, enumerate outputs, bind globals and attach the first
    /// layer surface on `output_name` (None = compositor's choice).
    pub fn new(output_name: Option<&str>) -> Result<Self, EngineError> {
        let conn = connect_wayland()?;

        let (globals, mut queue) = registry_queue_init::<AppState>(&conn)
            .map_err(|e| EngineError(format!("registry init failed: {e}")))?;
        let qh: QueueHandle<AppState> = queue.handle();

        // ---- Enumerate outputs (multi-instance global). ----
        let mut state = AppState::default();
        enumerate_outputs(&globals, &mut queue, &mut state);

        let compositor: WlCompositor = globals
            .bind(&qh, 1..=5, ())
            .map_err(|_| EngineError("compositor lacks wl_compositor".into()))?;
        let layer_shell: ZwlrLayerShellV1 = globals
            .bind(&qh, 1..=5, ())
            .map_err(|_| {
                EngineError(
                    "compositor does not support zwlr_layer_shell_v1 \
                     (wlroots-family required: Hyprland/Sway/river...)"
                        .into(),
                )
            })?;

        // Resolve the requested output by name.
        let target = match output_name {
            Some(name) => {
                let o = state
                    .outputs
                    .iter()
                    .find(|o| o.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| {
                        EngineError(format!(
                            "unknown output '{name}' (seen: {})",
                            state.outputs.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ")
                        ))
                    })?;
                Some(o.proxy.clone())
            }
            None => None,
        };

        let mut sink = Self {
            conn,
            queue,
            state,
            compositor,
            layer_shell,
            wl_surface: None,
            layer_surface: None,
            width: 0,
            height: 0,
        };
        sink.attach(target.as_ref())?;
        Ok(sink)
    }

    /// Create a fresh wl_surface + background layer surface on `output` and
    /// wait for its first configure. A wl_surface carries exactly one role in
    /// Wayland, so every (re)attach starts from a brand-new surface — the old
    /// one is destroyed here.
    fn attach(&mut self, output: Option<&wl_output::WlOutput>) -> Result<(), EngineError> {
        let qh = self.queue.handle();

        // Tear down any previous attachment first (destroy order: role, then surface).
        if let Some(old_ls) = self.layer_surface.take() {
            old_ls.destroy();
        }
        if let Some(old_s) = self.wl_surface.take() {
            old_s.destroy();
        }

        let wl_surface = self.compositor.create_surface(&qh, ());
        self.state.configured = None;
        self.state.pending_ack = None;

        let layer_surface = self.layer_shell.get_layer_surface(
            &wl_surface,
            output, // None: compositor picks the output
            layer_level(),
            "blackwall".to_string(),
            &qh,
            (),
        );
        layer_surface.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Claim exclusive zone: also nudges compositors (Hyprland/NVIDIA) to keep the
        // fullscreen background in the GPU-composited path instead of a direct-scanout
        // plane, which screen-capture tools cannot see.
        layer_surface.set_exclusive_zone(-1);
        wl_surface.commit();

        self.wl_surface = Some(wl_surface);
        self.layer_surface = Some(layer_surface);

        // Wait (bounded) for the first configure so we know our size.
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.state.configured.is_none() {
            if Instant::now() > deadline {
                return Err(EngineError("timed out waiting for layer surface configure".into()));
            }
            drain_events(&mut self.queue, &mut self.state, 5);
        }

        // Ack the first configure (Hyprland expects this).
        if let Some(serial) = self.state.pending_ack.take() {
            if let (Some(ls), Some(ws)) = (&self.layer_surface, &self.wl_surface) {
                ls.ack_configure(serial);
                ws.commit();
            }
        }
        let _ = self.conn.flush();

        let (w, h) = self.state.configured.unwrap_or((0, 0));
        if w == 0 || h == 0 {
            return Err(EngineError("compositor configured a zero-sized surface".into()));
        }
        self.width = w;
        self.height = h;
        Ok(())
    }

    /// Move the wallpaper to another output: replaces the whole surface (see
    /// `attach`). The caller must drop and recreate its wgpu surface, since a
    /// new wl_surface object backs the attachment now. Returns the new size.
    pub fn switch_output(&mut self, name: &str) -> Result<(u32, u32), EngineError> {
        let target = self
            .state
            .outputs
            .iter()
            .find(|o| o.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| EngineError(format!("unknown output '{name}'")))?;
        if target.width == 0 || target.height == 0 {
            return Err(EngineError(format!("output '{name}' reported no mode")));
        }
        let proxy = target.proxy.clone(); // detach borrow from self.state
        self.attach(Some(&proxy))?;
        Ok((self.width, self.height))
    }

    /// Current render size in surface pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Raw C pointers for creating a wgpu surface (requires wayland-client's
    /// `system` feature; we pass it explicitly to keep intent obvious).
    pub(crate) fn window_handle(&self) -> Result<WlWindow, EngineError> {
        let ws = self
            .wl_surface
            .as_ref()
            .ok_or_else(|| EngineError("no wl_surface attached".into()))?;
        let surface_ptr = ws.id().as_ptr();
        if surface_ptr.is_null() {
            return Err(EngineError("wl_surface proxy is gone".into()));
        }
        let display_ptr = self.conn.display().id().as_ptr();
        if display_ptr.is_null() {
            return Err(EngineError(
                "wl_display pointer unavailable (need wayland-client/system)".into(),
            ));
        }

        Ok(WlWindow {
            surface_ptr: std::ptr::NonNull::new(surface_ptr.cast()).unwrap(),
            display_ptr: std::ptr::NonNull::new(display_ptr.cast()).unwrap(),
            _surface: ws.clone(),
        })
    }

    /// Drain pending wayland events (non-blocking read, then dispatch); ack
    /// configures. Returns the new size when the compositor resized us.
    pub fn pump_events(&mut self) -> Option<(u32, u32)> {
        let before = self.state.configured;

        // Non-blocking: only read if the socket already has data ready.
        if let Some(g) = self.queue.prepare_read() {
            use std::os::fd::AsRawFd;
            let fd = g.connection_fd();
            let mut pfd = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: single-threaded use of a valid pollfd; zero timeout.
            let ready = unsafe { libc::poll(&mut pfd, 1, 0) };
            if ready > 0 {
                let _ = g.read();
            }
        }
        let _ = self.queue.dispatch_pending(&mut self.state);

        // Ack any configure the dispatch just recorded.
        if let Some(serial) = self.state.pending_ack.take() {
            if let (Some(ls), Some(ws)) = (&self.layer_surface, &self.wl_surface) {
                ls.ack_configure(serial);
                ws.commit();
            }
        }
        let _ = self.conn.flush();

        match self.state.configured {
            Some(size) if Some(size) != before => {
                self.width = size.0;
                self.height = size.1;
                Some(size)
            }
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        format!(
            "wayland layer-shell background ({}x{})",
            self.width, self.height
        )
    }
}

fn surface_config(
    format: wgpu::TextureFormat,
    w: u32,
    h: u32,
    present_mode: wgpu::PresentMode,
) -> wgpu::SurfaceConfiguration {
    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: w.max(1),
        height: h.max(1),
        present_mode,
        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
        desired_maximum_frame_latency: 2,
        view_formats: vec![],
        color_space: Default::default(),
    }
}

/// Everything the render loop owns (pipeline rebuilt on effect switch).
struct RunState {
    pipeline: wgpu::RenderPipeline,
    #[allow(dead_code)]
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
    /// Baked companion resources for effects that need them (kept alive with the
    /// group; None for pure-shader effects).
    #[allow(dead_code)]
    res: Option<crate::engine::EffectRes>,
}

fn build_run_state(
    ctx: &GpuContext,
    ubo: &renderer::SharedUniformBuffer,
    format: wgpu::TextureFormat,
    effect: &effects::Effect,
) -> Result<RunState, EngineError> {
    let (pipeline, layout, res) = crate::engine::build_effect_pipeline(ctx, effect, format)?;
    let bind_group =
        crate::engine::create_effect_bind_group(ctx, ubo, "run-bg", &layout, res.as_ref());
    Ok(RunState { pipeline, layout, bind_group, res })
}

/// Live wallpaper content on one output: an effect pipeline or an image stack.
enum Content {
    Effect(RunState),
    Image(ImageContent),
}

struct ImageContent {
    img: crate::images::GpuImage,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    /// Animation clock base (uniforms.time seconds at load).
    load_time: f32,
    scaling: crate::images::Scaling,
    anchor: crate::images::Anchor,
}

/// Resolve fit overrides against the global config (None fields = config).
fn resolve_fit(fit: &ImageFit) -> (crate::images::Scaling, crate::images::Anchor) {
    let cfg = crate::config::Config::load();
    let scaling = match &fit.scaling {
        Some(s) => crate::images::Scaling::from_name(s),
        None => crate::images::Scaling::from_name(&cfg.image_scaling),
    };
    let anchor_cfg = fit.anchor.as_deref().unwrap_or(cfg.image_anchor.as_str());
    (scaling, crate::images::Anchor::from_name(anchor_cfg))
}

// ------------------------ opt-in GPU telemetry (BLACKWALL_GPU_STATS) -------------------------
// Diagnostic instrumentation for the GPU-optimization pass; compiled in but completely dormant
// unless BLACKWALL_GPU_STATS is set to something other than "0" (then GpuContext also requests
// wgpu::Features::TIMESTAMP_QUERY). Enabled behavior: every presented frame's render pass writes
// a begin/end GPU timestamp pair; the PREVIOUS frame's query set is resolved with a one-frame lag
// into a ring of staging buffers, and each buffer's map_async callback (drained by the loop's
// existing ctx.tick()) folds its delta into an atomic accumulator. Nothing ever waits on the GPU:
// resolves are submitted as ordinary commands and reads happen only once their mapping is ready.
// If timestamp queries are unsupported, falls back to timing the CPU-side record+submit call —
// clearly labeled PROXY in every log line because it excludes async GPU execution.

/// Outstanding query-set resolves kept in flight before a staging buffer may be reused.
const STATS_RING: usize = 8;
/// Query-set slot count (we use [0]=pass begin, [1]=pass end; slack keeps validation happy).
const STATS_SET_SLOTS: u32 = 4;
/// Journal interval for `[stats]` lines.
const STATS_WINDOW_SECS: f64 = 5.0;

/// True when GPU telemetry was requested via the environment.
fn stats_enabled() -> bool {
    std::env::var_os("BLACKWALL_GPU_STATS").is_some_and(|v| v != "0")
}

/// Atomic accumulator fed from map_async callbacks (which run on this thread, inside ctx.tick()).
#[derive(Default)]
struct StatsAccum {
    gpu_ns_sum: AtomicU64,
    resolved_frames: AtomicU64,
}

struct StatsSlot {
    buf: wgpu::Buffer,
    pending: AtomicBool,
}

/// Timestamp-query state for one output's render loop (None => CPU proxy fallback).
struct TsState {
    sets: [wgpu::QuerySet; 2],
    next_set: usize,
    /// True when `sets[1 - next_set]` holds an unresolved frame awaiting its resolve.
    prev_pending: bool,
    ring: Vec<Arc<StatsSlot>>,
    period_ns: f32,
    accum: Arc<StatsAccum>,
    dropped: AtomicU64,
}

impl TsState {
    /// Resolve the previous frame's query set into a free staging slot. Best effort: if every
    /// ring slot is still awaiting its callback (GPU far behind), this frame's stats are dropped
    /// rather than stalling the pipeline.
    fn resolve_prev(&mut self, ctx: &GpuContext) {
        let slot = match self.ring.iter().find(|s| !s.pending.load(Ordering::Acquire)) {
            Some(s) => Arc::clone(s),
            None => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        slot.pending.store(true, Ordering::Release);

        let mut enc = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("stats-resolve") });
        enc.resolve_query_set(&self.sets[1 - self.next_set], 0..2, &slot.buf, 0);
        ctx.queue.submit(Some(enc.finish()));

        let accum = Arc::clone(&self.accum);
        let period = self.period_ns as f64;
        let slot_cb = Arc::clone(&slot);
        slot.buf.slice(..).map_async(wgpu::MapMode::Read, move |res| {
            if res.is_err() {
                slot_cb.pending.store(false, Ordering::Release);
                return;
            }
            // Mapping is guaranteed valid inside the callback (read mode, resolved above).
            // The view must be dropped before unmap() — the match scope handles that.
            if let Ok(m) = slot_cb.buf.slice(..).get_mapped_range() {
                if m.len() >= 16 {
                    let begin = u64::from_le_bytes(m[0..8].try_into().unwrap());
                    let end = u64::from_le_bytes(m[8..16].try_into().unwrap());
                    accum.resolved_frames.fetch_add(1, Ordering::Relaxed);
                    if end >= begin {
                        // Timestamps may occasionally wrap; skip those deltas instead of going negative.
                        accum.gpu_ns_sum.fetch_add(((end - begin) as f64 * period) as u64, Ordering::Relaxed);
                    }
                }
            }
            slot_cb.buf.unmap();
            slot_cb.pending.store(false, Ordering::Release);
        });
    }
}

/// Per-output frame telemetry owned by one `run()` invocation.
struct GpuTelemetry {
    output: String,
    ts: Option<TsState>,
    window_start: Instant,
    frames_drawn: u64,
    cpu_ns_sum: u64,
}

impl GpuTelemetry {
    /// Build telemetry for one output; None when BLACKWALL_GPU_STATS is unset (the normal case).
    fn new(ctx: &GpuContext, output: String) -> Option<Self> {
        if !stats_enabled() {
            return None;
        }
        let has_feature = ctx.adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        // Staging buffers carry QUERY_RESOLVE + MAP_READ together; that combination is only
        // permitted when the device was created with MAPPABLE_PRIMARY_BUFFERS (requested by
        // GpuContext::new under the same env var). Require it here or fall back to the proxy.
        let mappable = ctx.adapter.features().contains(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS);
        let period = ctx.queue.get_timestamp_period();
        if !has_feature || !mappable || period <= 0.0 {
            crate::logln!(
                "[stats] {output}: timestamp queries unavailable (timestamp_query={has_feature} \
                 mappable_primary_buffers={mappable} period={period}) — falling back to CPU submit-time proxy; \
                 cpu= values are NOT GPU time"
            );
            return Some(Self { output, ts: None, window_start: Instant::now(), frames_drawn: 0, cpu_ns_sum: 0 });
        }

        let mk = |label: &str| {
            ctx.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some(label),
                ty: wgpu::QueryType::Timestamp,
                count: STATS_SET_SLOTS,
            })
        };
        let mut ring = Vec::with_capacity(STATS_RING);
        for _ in 0..STATS_RING {
            let buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stats-staging"),
                size: 16,
                // wgpu validation: mappable (MAP_READ) buffers must carry a copy-direction flag;
                // resolve destinations require QUERY_RESOLVE.
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            ring.push(Arc::new(StatsSlot { buf, pending: AtomicBool::new(false) }));
        }
        crate::logln!("[stats] {output}: timestamp-query telemetry active (period={period} ns/tick)");
        Some(Self {
            output,
            ts: Some(TsState {
                sets: [mk("stats-ts-a"), mk("stats-ts-b")],
                next_set: 0,
                prev_pending: false,
                ring,
                period_ns: period,
                accum: Arc::new(StatsAccum::default()),
                dropped: AtomicU64::new(0),
            }),
            window_start: Instant::now(),
            frames_drawn: 0,
            cpu_ns_sum: 0,
        })
    }

    /// Called right before rendering a frame that will actually be presented: resolves the
    /// previous frame's queries (one-frame lag) and returns this frame's timestamp tuple for
    /// [`renderer::render_to_view_timed`]. None in proxy mode.
    fn pre_frame(&mut self, ctx: &GpuContext) -> Option<(wgpu::QuerySet, u32, u32)> {
        let ts = self.ts.as_mut()?;
        if ts.prev_pending {
            ts.resolve_prev(ctx);
            ts.prev_pending = false;
        }
        let set = ts.sets[ts.next_set].clone();
        ts.next_set ^= 1;
        ts.prev_pending = true;
        Some((set, 0, 1))
    }

    /// Journal a `[stats]` line once a full window elapsed with at least one frame drawn.
    /// Must be called AFTER ctx.tick() so pending map_async callbacks have fed the accumulators.
    fn maybe_journal(&mut self) {
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if elapsed < STATS_WINDOW_SECS || self.frames_drawn == 0 {
            return;
        }
        let frames = std::mem::take(&mut self.frames_drawn);
        let cpu_avg_ms = self.cpu_ns_sum as f64 / 1e6 / frames as f64;
        self.cpu_ns_sum = 0;
        self.window_start = Instant::now();
        let fps = frames as f64 / elapsed;

        match self.ts.as_mut() {
            None => crate::logln!(
                "[stats] {} cpu={:.2}ms fps={:.1} (PROXY: timestamp queries unsupported — cpu= is CPU \
                 submit time, excludes async GPU execution)",
                self.output, cpu_avg_ms, fps
            ),
            Some(ts) => {
                let ns = ts.accum.gpu_ns_sum.swap(0, Ordering::Relaxed);
                let resolved = ts.accum.resolved_frames.swap(0, Ordering::Relaxed);
                let dropped = ts.dropped.swap(0, Ordering::Relaxed);
                if resolved == 0 {
                    crate::logln!("[stats] {} no resolved frames this window (fps={:.1})", self.output, fps);
                    return;
                }
                let gpu_ms = ns as f64 / 1e6 / resolved as f64;
                // nvidia-smi-style duty cycle: share of wall time spent rendering this output.
                let duty = gpu_ms * fps / 10.0;
                crate::logln!(
                    "[stats] {} gpu={gpu_ms:.2}ms duty=~{duty:.1}% fps={fps:.1} res={resolved}/{frames}{}",
                    self.output,
                    if dropped > 0 { format!(" dropped={dropped}") } else { String::new() },
                );
            }
        }
    }
}

/// Decode + upload an image wallpaper and build its pipeline/bind group.
fn load_image_content(
    ctx: &GpuContext,
    ubo: &renderer::SharedUniformBuffer,
    format: wgpu::TextureFormat,
    req: &SetImageData,
    now_t: f32,
) -> Result<ImageContent, EngineError> {
    let path = crate::config::expand_tilde(&req.path);
    let t0 = Instant::now();
    let frames = crate::images::decode(&path)?;
    let decode_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let img = crate::images::GpuImage::upload(ctx, &frames)?;
    let (pipeline, layout) =
        crate::engine::build_image_pipeline(ctx, "image-blit", crate::images::BLIT_WGSL, format)?;

    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("image-blit-bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: ubo.buffer.as_entire_binding() },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&img.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&img.sampler),
            },
        ],
    });

    let (scaling, anchor) = resolve_fit(&req.fit);
    crate::logln!(
        "[blackwall] image '{}': {}x{} x{} frame(s){} decoded in {:.0}ms (scaling={} anchor={})",
        path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string()),
        frames.width,
        frames.height,
        frames.frame_count,
        if img.total_s > 0.0 { format!(", {:.1}s loop", img.total_s) } else { String::new() },
        decode_ms,
        match scaling {
            crate::images::Scaling::Cover => "cover",
            crate::images::Scaling::Fit => "fit",
            crate::images::Scaling::Stretch => "stretch",
            crate::images::Scaling::Tile => "tile",
        },
        match anchor {
            crate::images::Anchor::Middle => "middle",
            crate::images::Anchor::Top => "top",
            crate::images::Anchor::Bottom => "bottom",
            crate::images::Anchor::Left => "left",
            crate::images::Anchor::Right => "right",
        },
    );

    Ok(ImageContent { img, pipeline, bind_group, load_time: now_t, scaling, anchor })
}

/// Run the live wallpaper loop on a fresh layer-shell surface.
pub fn run(
    ctx: &GpuContext,
    cfg: &RunConfig,
    uniforms: &mut Uniforms,
    mut detector: Box<dyn crate::occlusion::OcclusionDetector>,
    ctrl_rx: Receiver<LiveCmd>,
) -> Result<(), EngineError> {
    let mut sink = WaylandSink::new(cfg.output.as_deref())?;
    crate::logln!("[blackwall] {}", sink.describe());
    crate::logln!("[blackwall] {}", detector.describe());

    // Occlusion is consulted PER OUTPUT: this worker only ever asks about the
    // monitor it currently renders on. None (compositor picked) => unknown
    // output, which fails open to Running forever. Updated on SetOutput.
    let mut occlusion_output = cfg.output.clone();

    // Probe once on the initial surface to negotiate formats/present modes;
    // they are stable across surfaces of one connection, and the probe is
    // replaced by the live surface right after (output switches recreate it).
    let win0 = sink.window_handle()?;
    let probe = ctx
        .instance
        .create_surface(win0)
        .map_err(|e| EngineError(format!("wgpu surface creation failed: {e}")))?;
    let caps = probe.get_capabilities(&ctx.adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8UnormSrgb | wgpu::TextureFormat::Rgba8UnormSrgb))
        .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb);

    // Pick a supported present mode (vsync-paced when possible).
    let present_mode = [
        wgpu::PresentMode::AutoVsync,
        wgpu::PresentMode::Fifo,
        wgpu::PresentMode::AutoNoVsync,
        caps.present_modes[0],
    ]
    .into_iter()
    .find(|m| caps.present_modes.contains(m))
    .unwrap_or(wgpu::PresentMode::Fifo);

    // Build a wgpu surface for the sink's current wl_surface.
    let make_wgpu_surface = |sk: &WaylandSink| -> Result<wgpu::Surface, EngineError> {
        let win = sk.window_handle()?;
        ctx.instance
            .create_surface(win)
            .map_err(|e| EngineError(format!("wgpu surface creation failed: {e}")))
    };

    // The probe surface did the format negotiation; the live one replaces it.
    drop(probe);
    let mut surface = make_wgpu_surface(&sink)?;

    let mut frame_budget = if cfg.fps > 0 {
        Duration::from_secs_f64(1.0 / cfg.fps as f64)
    } else {
        Duration::ZERO
    };

    let ubo = renderer::SharedUniformBuffer::new(ctx);

    // Initial content (image loads need the negotiated format + ubo, so here).
    let mut content: Content = match &cfg.content {
        StartContent::Effect(id) => {
            let effect = effects::get(id)
                .ok_or_else(|| EngineError(format!("unknown effect '{id}'")))?;
            // Seed this effect's default tunable parameters, then apply overrides.
            effects::seed_params(effect, uniforms);
            for (k, v) in cfg.params.iter().enumerate().take(16) {
                uniforms.params[k] = *v;
            }
            Content::Effect(build_run_state(ctx, &ubo, format, effect)?)
        }
        StartContent::Image(req) => {
            Content::Image(load_image_content(ctx, &ubo, format, req, 0.0)?)
        }
    };

    let (mut w, mut h) = sink.size();
    surface.configure(&ctx.device, &surface_config(format, w, h, present_mode));

    // Telemetry prefix: prefer the requested output name (DP-3, HDMI-A-1, ...) for readable logs.
    let mut tel = GpuTelemetry::new(ctx, cfg.output.clone().unwrap_or_else(|| sink.describe()));

    let start = Instant::now();
    let mut next_frame = start;
    // Manual pause flag (`blackwall pause`): stops rendering entirely, like the
    // occlusion gate below. Cleared by Resume and by any content change.
    let mut manual_paused = false;
    crate::logln!(
        "[blackwall] presenting format={:?} mode={} {}",
        format,
        if frame_budget == Duration::ZERO { "vsync".to_string() } else { format!("{}fps cap", cfg.fps) },
        sink.describe()
    );
    // Diagnostics when telemetry is on: what the compositor actually negotiated + can do.
    if stats_enabled() {
        crate::logln!(
            "[stats] {} present_mode={:?} supported_modes={:?} pacing={} adapter={}",
            cfg.output.clone().unwrap_or_else(|| "?".into()),
            present_mode,
            caps.present_modes,
            if frame_budget == Duration::ZERO { "vsync-only (fps=0)".to_string() } else { format!("{} fps cap over vsync", cfg.fps) },
            ctx.adapter.get_info().name,
        );
    }

    loop {
        // 1) Wayland bookkeeping (resizes, acks). Cheap; no allocation.
        if let Some((nw, nh)) = sink.pump_events() {
            w = nw.max(1);
            h = nh.max(1);
            surface.configure(&ctx.device, &surface_config(format, w, h, present_mode));
        }

        // 2) Control channel: effect switches / param tweaks / stop.
        match ctrl_rx.recv_timeout(Duration::from_millis(2)) {
            Ok(LiveCmd::Switch(id)) => {
                if let Some(eff) = effects::get(&id) {
                    content = Content::Effect(build_run_state(ctx, &ubo, format, eff)?);
                    effects::seed_params(eff, uniforms);
                    // Any new content resumes playback (a frozen frame is stale by definition).
                    manual_paused = false;
                    crate::logln!("[blackwall] switched to '{}'", eff.id);
                } else {
                    crate::logln!("[blackwall] unknown effect '{id}' (ignored)");
                }
            }
            Ok(LiveCmd::SetImage(req)) => {
                match load_image_content(ctx, &ubo, format, &req, uniforms.time) {
                    Ok(ic) => {
                        content = Content::Image(ic);
                        manual_paused = false; // new wallpaper resumes playback
                    }
                    Err(e) => crate::logln!("[blackwall] image load failed ({e}) — keeping current"),
                }
            }
            Ok(LiveCmd::SetParams(vals)) => {
                for (k, v) in vals.iter().enumerate().take(16) {
                    uniforms.params[k] = *v;
                }
            }
            Ok(LiveCmd::SetFps(fps)) => {
                frame_budget = if fps > 0 {
                    Duration::from_secs_f64(1.0 / fps as f64)
                } else {
                    Duration::ZERO
                };
                next_frame = Instant::now(); // resync pacing after a cap change
                crate::logln!("[blackwall] fps cap: {}", if fps == 0 { "vsync".to_string() } else { format!("{fps}") });
            }
            Ok(LiveCmd::SetOutput(name)) => match sink.switch_output(&name) {
                Ok((nw, nh)) => {
                    // New wl_surface underneath: swap in a fresh wgpu surface
                    // (create first so `surface` is never left moved-out).
                    match make_wgpu_surface(&sink) {
                        Ok(ns) => {
                            drop(std::mem::replace(&mut surface, ns));
                            w = nw.max(1);
                            h = nh.max(1);
                            surface.configure(&ctx.device, &surface_config(format, w, h, present_mode));
                            occlusion_output = Some(name.clone()); // follow the wallpaper's occlusion verdicts
                            crate::logln!("[blackwall] moved to output '{name}' ({}x{})", w, h);
                        }
                        Err(e) => crate::logln!("[blackwall] wgpu surface recreation failed: {e}"),
                    }
                }
                Err(e) => crate::logln!("[blackwall] {e}"),
            },
            Ok(LiveCmd::Pause) => {
                if !manual_paused {
                    manual_paused = true;
                    crate::logln!("[blackwall] paused (frame frozen on screen)");
                }
            }
            Ok(LiveCmd::Resume) => {
                if manual_paused {
                    manual_paused = false;
                    next_frame = Instant::now(); // resync pacing so we don't burst-catch-up
                    crate::logln!("[blackwall] resumed");
                }
            }
            Ok(LiveCmd::Stop) => break,
            Err(RecvTimeoutError::Disconnected) => break, // TUI gone: exit cleanly
            Err(RecvTimeoutError::Timeout) => {}
        }

        // 3) Occlusion gate (per output): an opaque fullscreen window covering
        // THIS monitor => stop rendering; other monitors are unaffected. Manual
        // pause composes with it: Resume clears only the MANUAL flag, so outputs
        // still covered by a fullscreen window stay paused until uncovered again.
        if manual_paused || detector.state_for(occlusion_output.as_deref().unwrap_or("")) == crate::occlusion::RenderState::Paused {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }

        // 4) FPS cap pacing (FIFO vsync already paces us at the refresh rate).
        if frame_budget != Duration::ZERO {
            next_frame += frame_budget;
            let now = Instant::now();
            if next_frame <= now {
                next_frame = now; // behind schedule: resync instead of burst-catching up
            } else {
                std::thread::sleep(next_frame - now);
            }
        }

        // 5) Render + present.
        uniforms.time = start.elapsed().as_secs_f32();
        uniforms.resolution = [w as f32, h as f32];
        uniforms.aspect = w as f32 / h as f32;

        // Image mode drives its own param slots: p0.y = src aspect, p0.z = scaling,
        // p0.w = anchor, p1.x (= params[4]) = current array layer (frame index),
        // p1.y/z (= params[5]/[6]) = uploaded texel dims for tile mode.
        if let Content::Image(im) = &content {
            let idx = im.img.frame_at(uniforms.time as f64 - im.load_time as f64);
            uniforms.params[0] = 0.0; // p0.x unused in image mode
            uniforms.params[1] = im.img.src_aspect;
            uniforms.params[2] = im.scaling.as_slot();
            uniforms.params[3] = im.anchor.as_slot();
            uniforms.params[4] = idx as f32;
            uniforms.params[5] = im.img.width as f32;
            uniforms.params[6] = im.img.height as f32;
        }

        ubo.write(ctx, &uniforms); // upload to GPU — easy to forget!

        let (pipeline, bind_group) = match &content {
            Content::Effect(e) => (&e.pipeline, &e.bind_group),
            Content::Image(im) => (&im.pipeline, &im.bind_group),
        };

        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                let t_submit = Instant::now();
                // When telemetry enabled, capture timestamp-query slots for this frame. The query set is
                // cloned into render_to_view_timed which writes begin/end timestamps via the pass descriptor;
                // previous frame's queries get resolved asynchronously on next call (one-frame lag).
                let ts_args = tel.as_mut().and_then(|t| t.pre_frame(ctx));

                renderer::render_to_view_timed(
                    ctx, pipeline, bind_group,
                    &frame.texture.create_view(&Default::default()),
                    ts_args,
                );
                ctx.queue.present(frame);

                if let Some(t) = tel.as_mut() {
                    t.frames_drawn += 1;
                    t.cpu_ns_sum += t_submit.elapsed().as_nanos() as u64;
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                std::thread::sleep(Duration::from_millis(4));
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Validation => {
                surface.configure(&ctx.device, &surface_config(format, sink.size().0.max(1), sink.size().1.max(1), present_mode));
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err(EngineError("surface lost (compositor hangup?)".into()));
            }
        }

        ctx.tick();

        // Telemetry journal: emit [stats] once per ~5s window (no-op when telemetry disabled).
        if let Some(t) = tel.as_mut() {
            t.maybe_journal();
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the CURRENT-flagged mode with a positive rate yields a refresh.
    #[test]
    fn current_mode_refresh_extracts_only_current_positive() {
        // bit 0 = current (wl_output "mode" flags): set + sane => Some.
        assert_eq!(current_mode_refresh(0b11, 99_940), Some(99_940)); // current|preferred
        assert_eq!(current_mode_refresh(0b01, 60_000), Some(60_000));
        // Not current (preferred-only / legacy modes): ignored.
        assert_eq!(current_mode_refresh(0b10, 59_940), None);
        assert_eq!(current_mode_refresh(0b00, 59_940), None);
        // Current but nonsensical rate: ignored (negative/zero mHz is not a mode).
        assert_eq!(current_mode_refresh(0b01, 0), None);
        assert_eq!(current_mode_refresh(0b01, -1), None);
    }

    /// Startup-log/listing formatting: no trailing zeros, plain Hz.
    #[test]
    fn refresh_formats_without_trailing_zeros() {
        assert_eq!(format_refresh_hz(99_940), "99.94");
        assert_eq!(format_refresh_hz(59_940), "59.94");
        assert_eq!(format_refresh_hz(60_000), "60");
        assert_eq!(format_refresh_hz(143_986), "143.986");
    }

    /// The session-env fallback must never panic on a bogus runtime dir (missing
    /// path, unreadable): discovery returns None and the connect error stays an
    /// EngineError — exercised here without any compositor by pointing at a
    /// non-existent runtime tree via a pure helper call.
    #[test]
    fn discovery_on_missing_runtime_dir_is_none() {
        let bogus = std::path::Path::new("/nonexistent-blackwall-test-runtime");
        assert!(crate::sessionenv::discover_wayland_display(bogus).is_none());
        assert!(crate::sessionenv::discover_hyprland_signature(bogus).is_none());
    }
}
