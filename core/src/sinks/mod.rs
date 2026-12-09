//! Output sinks: where rendered frames go.

pub mod offscreen;

#[cfg(target_os = "linux")]
pub mod wayland;

use crate::engine::{EngineError, GpuContext, Uniforms};

/// Where a frame render ended up after presentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    /// Presented to the compositor.
    Presented,
    /// Compositor asked us to stop (e.g. output destroyed) — shut down cleanly.
    Ended,
}

/// A wallpaper output target. Implementations: layer-shell surface (Wayland),
/// X11 desktop window. Offscreen export lives in [`offscreen`] as a plain
/// function-based job rather than a live sink.
pub trait Sink {
    /// Current render size in physical pixels.
    fn size(&self) -> (u32, u32);

    /// Present one already-rendered frame; returns whether to keep running.
    fn present(&mut self, ctx: &GpuContext, uniforms: &Uniforms) -> Result<FrameOutcome, EngineError>;

    /// Human-readable sink description for logs/TUI.
    fn describe(&self) -> String;
}