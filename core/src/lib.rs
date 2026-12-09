//! blackwall-core: rendering engine, effect registry and output sinks for the
//! Blackwall live-wallpaper project.

/// Re-exported wgpu so downstream crates don't need their own (matching) version.
pub use wgpu;

pub mod config;
pub mod effects;
pub mod engine;
#[cfg(target_os = "linux")]
pub mod images;
pub mod occlusion;
pub mod sinks;

#[cfg(target_os = "linux")]
pub mod daemon;