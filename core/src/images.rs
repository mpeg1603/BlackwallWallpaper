//! Image wallpaper sources: decode jpeg/png/webp/gif (static + animated) into
//! an RGBA frame stack, upload once as a single 3D texture (frame = Z slice),
//! and blit full-screen with cover/fit/stretch scaling.
//!
//! Zero per-frame allocations: the run loop only updates uniform slots
//! (current frame index + source aspect) each tick; the GPU picks the slice.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use crate::engine::{EngineError, GpuContext};

/// One decoded image: N frames of identical dimensions, RGBA8.
pub struct ImageFrames {
    pub width: u32,
    pub height: u32,
    /// `frame_count * width * height * 4` bytes, row-major top-down.
    pub rgba: Vec<u8>,
    pub frame_count: usize,
    /// Display duration per frame in milliseconds (still image: `[0]`).
    pub durations_ms: Vec<u32>,
}

/// Maximum number of frames to load for animated wallpapers (prevents OOM on large GIF/WebP).
/// If an animation has more than this many frames, we sample evenly across the duration.
const MAX_ANIMATED_FRAMES: usize = 64;

/// Decode any supported wallpaper image from disk. The format is detected from the
/// file *content* (magic bytes), not its name — extensionless or misnamed files
/// still work; `~`-prefixed paths are expanded so daemon/subprocess callers behave.
pub fn decode(path: &Path) -> Result<ImageFrames, EngineError> {
    let path = std::path::PathBuf::from(crate::config::expand_tilde(&path.to_string_lossy()));

    use std::io::Read;
    let mut magic = [0u8; 12];
    let n = File::open(&path)
        .map_err(|e| EngineError(format!("cannot open '{}': {e}", path.display())))?
        .read(&mut magic)
        .unwrap_or(0);

    #[derive(PartialEq)]
    enum Fmt { Png, Jpeg, Gif, Webp }
    let fmt = if n >= 4 && magic.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        Some(Fmt::Png) // \x89PNG
    } else if n >= 3 && magic.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Fmt::Jpeg)
    } else if n >= 4 && magic.starts_with(b"GIF8") {
        Some(Fmt::Gif) // GIF87a / GIF89a
    } else if n >= 12 && magic.starts_with(b"RIFF") && magic[8..12] == *b"WEBP" {
        Some(Fmt::Webp)
    } else {
        None
    };

    match fmt {
        Some(Fmt::Gif) => decode_gif_bounded(&path),
        Some(Fmt::Webp) => decode_webp_bounded(&path),
        Some(Fmt::Png) | Some(Fmt::Jpeg) => decode_still(&path),
        None => Err(EngineError(format!(
            "unsupported image '{}': not a png/jpeg/gif/webp file",
            path.display()
        ))),
    }
}

/// Decode ONLY the first frame of an image (lightweight for TUI previews).
/// For animated formats this returns just frame 0; for stills it's identical to full decode.
/// This prevents UI freezes when browsing folders with large animations.
pub fn decode_first_frame_only(path: &Path) -> Result<ImageFrames, EngineError> {
    let path = std::path::PathBuf::from(crate::config::expand_tilde(&path.to_string_lossy()));

    use std::io::Read;
    let mut magic = [0u8; 12];
    let n = File::open(&path)
        .map_err(|e| EngineError(format!("cannot open '{}': {e}", path.display())))?
        .read(&mut magic)
        .unwrap_or(0);

    #[derive(PartialEq)]
    enum Fmt { Png, Jpeg, Gif, Webp }
    let fmt = if n >= 4 && magic.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        Some(Fmt::Png) // \x89PNG
    } else if n >= 3 && magic.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Fmt::Jpeg)
    } else if n >= 4 && magic.starts_with(b"GIF8") {
        Some(Fmt::Gif) // GIF87a / GIF89a
    } else if n >= 12 && magic.starts_with(b"RIFF") && magic[8..12] == *b"WEBP" {
        Some(Fmt::Webp)
    } else {
        None
    };

    match fmt {
        Some(Fmt::Gif) => decode_gif_first_frame(&path),
        Some(Fmt::Webp) => decode_webp_first_frame(&path),
        Some(Fmt::Png) | Some(Fmt::Jpeg) => decode_still(&path), // stills are always single-frame anyway
        None => Err(EngineError(format!(
            "unsupported image '{}': not a png/jpeg/gif/webp file",
            path.display()
        ))),
    }
}

fn decode_still(path: &Path) -> Result<ImageFrames, EngineError> {
    let img = image::open(path).map_err(|e| EngineError(format!("image decode failed: {e}")))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Ok(ImageFrames {
        width: w,
        height: h,
        rgba: rgba.into_raw(),
        frame_count: 1,
        durations_ms: vec![0],
    })
}

/// Decode only the first frame of an animated GIF (for TUI previews).
/// For stills or single-frame GIFs this is identical to full decode.
fn decode_gif_first_frame(path: &Path) -> Result<ImageFrames, EngineError> {
    let file = File::open(path).map_err(|e| EngineError(format!("gif open failed: {e}")))?;
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts
        .read_info(BufReader::new(file))
        .map_err(|e| EngineError(format!("gif init: {e}")))?;

    let cw = u32::from(dec.width());
    let ch = u32::from(dec.height());
    if cw == 0 || ch == 0 {
        return Err(EngineError("gif has zero canvas size".into()));
    }

    // Read just one frame and composite it onto a blank canvas.
    let mut canvas = vec![0u8; (cw as usize) * (ch as usize) * 4];
    
    if let Some(frame) = dec.read_next_frame().map_err(|e| EngineError(format!("gif frame: {e}")))? {
        if !frame.needs_user_input {
            // Blit the frame onto the canvas, honouring alpha.
            let fw = u32::from(frame.width).min(cw);
            let fh = u32::from(frame.height).min(ch);
            let ox = u32::from(frame.left);
            let oy = u32::from(frame.top);
            let src = &frame.buffer;
            
            for y in 0..fh {
                let sy = (oy + y) as usize;
                if sy >= ch as usize { break; }
                for x in 0..fw {
                    let sx = (ox + x) as usize;
                    if sx >= cw as usize { continue; }
                    let s_off = (y * fw as u32 + x) as usize * 4;
                    if s_off + 4 > src.len() { continue; }
                    if src[s_off + 3] == 0 { continue; } // transparent: keep below
                    let d_off = (sy * cw as usize + sx) * 4;
                    canvas[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
                }
            }
        }
    }

    Ok(ImageFrames { width: cw, height: ch, rgba: canvas, frame_count: 1, durations_ms: vec![0] })
}

fn decode_gif_unbounded(path: &Path) -> Result<ImageFrames, EngineError> {
    let file = File::open(path).map_err(|e| EngineError(format!("gif open failed: {e}")))?;
    // Full-canvas RGBA per frame (transparency baked into the alpha channel);
    // disposal/offset compositing happens below.
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts
        .read_info(BufReader::new(file))
        .map_err(|e| EngineError(format!("gif init: {e}")))?;

    let cw = u32::from(dec.width());
    let ch = u32::from(dec.height());
    if cw == 0 || ch == 0 {
        return Err(EngineError("gif has zero canvas size".into()));
    }
    let layer = (cw as usize) * (ch as usize) * 4;

    // Compositing state: running canvas + pre-frame snapshot for disposals.
    let mut canvas = vec![0u8; layer];
    let mut frames: Vec<Vec<u8>> = Vec::new();
    let mut durations = Vec::new();

    while let Some(frame) = dec.read_next_frame().map_err(|e| EngineError(format!("gif frame: {e}")))? {
        if frame.needs_user_input {
            continue; // Netscape-style junk frames
        }
        let backup = canvas.clone();

        // Blit the (sub-rect) frame onto the canvas, honouring alpha.
        let fw = u32::from(frame.width).min(cw);
        let fh = u32::from(frame.height).min(ch);
        let ox = u32::from(frame.left);
        let oy = u32::from(frame.top);
        let src = &frame.buffer; // RGBA, frame-width rows
        for y in 0..fh {
            let sy = (oy + y) as usize;
            if sy >= ch as usize {
                break;
            }
            for x in 0..fw {
                let sx = (ox + x) as usize;
                if sx >= cw as usize {
                    continue;
                }
                let s_off = (y * fw as u32 + x) as usize * 4;
                if s_off + 4 > src.len() {
                    continue;
                }
                if src[s_off + 3] == 0 {
                    continue; // transparent pixel: keep whatever is below
                }
                let d_off = (sy * cw as usize + sx) * 4;
                canvas[d_off..d_off + 4].copy_from_slice(&src[s_off..s_off + 4]);
            }
        }

        frames.push(std::mem::take(&mut canvas));
        durations.push(((frame.delay as u32) * 10).max(20)); // delay units = 10ms; clamp silly-fast

        match frame.dispose {
            gif::DisposalMethod::Keep => {
                canvas = frames.last().unwrap().clone();
            }
            // Background/Previous: the area reverts for the next frame — restoring
            // the full pre-frame snapshot is equivalent for display purposes.
            _ => canvas = backup,
        }
    }

    if frames.is_empty() {
        return Err(EngineError("gif has no frames".into()));
    }
    let rgba: Vec<u8> = frames.into_iter().flatten().collect();

    Ok(ImageFrames { width: cw, height: ch, rgba, frame_count: durations.len(), durations_ms: durations })
}

/// Bounded GIF decoder: if animation exceeds MAX_ANIMATED_FRAMES, sample evenly.
fn decode_gif_bounded(path: &Path) -> Result<ImageFrames, EngineError> {
    let all = decode_gif_unbounded(path)?;
    if all.frame_count <= MAX_ANIMATED_FRAMES { return Ok(all); }

    // Sample evenly across duration: pick indices 0, stride/2, stride... until done.
    let mut frames_out: Vec<u8> = vec![];
    let mut durations_sampled: Vec<u32> = vec![];
    let stride = all.frame_count as f64 / MAX_ANIMATED_FRAMES as f64;

    for i in 0..MAX_ANIMATED_FRAMES {
        let src_idx = (i as f64 * stride).floor() as usize;
        if src_idx >= all.frame_count { break; } // safety clamp

        let off = src_idx * (all.width as usize) * (all.height as usize) * 4;
        frames_out.extend_from_slice(&all.rgba[off..]);
        durations_sampled.push(all.durations_ms[src_idx].max(20));
    }

    Ok(ImageFrames { width: all.width, height: all.height, rgba: frames_out, frame_count: durations_sampled.len(), durations_ms: durations_sampled })
}


/// Normalize one webp frame (RGB or RGBA) to RGBA8.
fn webp_normalize(raw: &[u8], bpp: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() / bpp * 4);
    for px in raw.chunks_exact(bpp) {
        if bpp >= 4 {
            out.extend_from_slice(&px[..4]);
        } else {
            out.extend_from_slice(&px[..3]);
            out.push(255);
        }
    }
    out
}

fn decode_webp_unbounded(path: &Path) -> Result<ImageFrames, EngineError> {
    let file = BufReader::new(
        File::open(path).map_err(|e| EngineError(format!("webp open failed: {e}")))?,
    );
    let mut dec = image_webp::WebPDecoder::new(file)
        .map_err(|e| EngineError(format!("webp decode failed: {e:?}")))?;

    let (w, h) = dec.dimensions();
    if w == 0 || h == 0 {
        return Err(EngineError("webp has zero size".into()));
    }
    let bpp = if dec.has_alpha() { 4 } else { 3 };

    if !dec.is_animated() {
        let mut raw = vec![0u8; dec.output_buffer_size().ok_or_else(|| EngineError("webp buffer overflow".into()))?];
        dec.read_image(&mut raw).map_err(|e| EngineError(format!("webp frame: {e:?}")))?;
        return Ok(ImageFrames {
            width: w,
            height: h,
            rgba: webp_normalize(&raw, bpp),
            frame_count: 1,
            durations_ms: vec![0],
        });
    }

    // Animated webp: first frame via read_image, the rest via read_frame.
    let mut frames = Vec::new();
    let mut durations = Vec::new();

    let mut raw = vec![0u8; dec.output_buffer_size().ok_or_else(|| EngineError("webp buffer overflow".into()))?];
    dec.read_image(&mut raw).map_err(|e| EngineError(format!("webp frame: {e:?}")))?;
    frames.push(webp_normalize(&raw, bpp));
    durations.push(100); // default for the first frame (ANMF often omits its duration)

    loop {
        let mut raw = vec![0u8; dec.output_buffer_size().unwrap_or((w as usize) * (h as usize) * bpp)];
        match dec.read_frame(&mut raw) {
            Ok(dur_ms) => {
                frames.push(webp_normalize(&raw, bpp));
                durations.push((dur_ms as u32).max(20));
            }
            Err(image_webp::DecodingError::NoMoreFrames) => break,
            Err(e) => return Err(EngineError(format!("webp animation: {e:?}"))),
        }
    }

    Ok(ImageFrames { width: w, height: h, rgba: frames.concat(), frame_count: frames.len(), durations_ms: durations })
}

/// Bounded WebP decoder: if animation exceeds MAX_ANIMATED_FRAMES, sample evenly.
fn decode_webp_bounded(path: &Path) -> Result<ImageFrames, EngineError> {
    let all = decode_webp_unbounded(path)?;
    if all.frame_count <= MAX_ANIMATED_FRAMES { return Ok(all); }

    // Sample evenly across duration.
    let mut frames_out: Vec<u8> = vec![];
    let mut durations_sampled: Vec<u32> = vec![];
    let stride = all.frame_count as f64 / MAX_ANIMATED_FRAMES as f64;

    for i in 0..MAX_ANIMATED_FRAMES {
        let src_idx = (i as f64 * stride).floor() as usize;
        if src_idx >= all.frame_count { break; }

        let off = src_idx * (all.width as usize) * (all.height as usize) * 4;
        frames_out.extend_from_slice(&all.rgba[off..]);
        durations_sampled.push(all.durations_ms[src_idx].max(20));
    }

    Ok(ImageFrames { width: all.width, height: all.height, rgba: frames_out, frame_count: durations_sampled.len(), durations_ms: durations_sampled })
}


/// Decode only the first frame of an animated WebP (for TUI previews).
fn decode_webp_first_frame(path: &Path) -> Result<ImageFrames, EngineError> {
    let file = BufReader::new(
        File::open(path).map_err(|e| EngineError(format!("webp open failed: {e}")))?,
    );
    let mut dec = image_webp::WebPDecoder::new(file)
        .map_err(|e| EngineError(format!("webp decode failed: {e:?}")))?;

    let (w, h) = dec.dimensions();
    if w == 0 || h == 0 {
        return Err(EngineError("webp has zero size".into()));
    }
    let bpp = if dec.has_alpha() { 4 } else { 3 };

    // Read just the first frame.
    let mut raw = vec![0u8; dec.output_buffer_size().ok_or_else(|| EngineError("webp buffer overflow".into()))?];
    dec.read_image(&mut raw).map_err(|e| EngineError(format!("webp frame: {e:?}")))?;

    Ok(ImageFrames {
        width: w,
        height: h,
        rgba: webp_normalize(&raw, bpp),
        frame_count: 1,
        durations_ms: vec![0],
    })
}


/// Dev diagnostic: dump each decoded frame as a PNG into /tmp/opencode/frames-dump.
#[test]
fn debug_dump_frames() {
    let dir = std::path::Path::new("/tmp/opencode/imgtest");
    if !dir.join("anim.webp").exists() {
        return; // fixture optional in CI
    }
    for name in ["anim.webp", "anim.gif"] {
        let frames = decode(&dir.join(name)).expect("decode failed");
        println!("{name}: {}x{} x{} durations={:?}", frames.width, frames.height, frames.frame_count, frames.durations_ms);
        let out = std::path::Path::new("/tmp/opencode/frames-dump");
        std::fs::create_dir_all(out).ok();
        for i in 0..frames.frame_count.min(4) {
            let off = i * (frames.width as usize) * (frames.height as usize) * 4;
            let img = image::RgbaImage::from_raw(frames.width, frames.height, frames.rgba[off..].to_vec()).unwrap();
            // sample center pixel
            let cx = (frames.width / 2) as u32;
            let cy = (frames.height / 2) as u32;
            println!("  frame {i} center = {:?}", img.get_pixel(cx, cy));
            img.save(out.join(format!("{name}.{i}.png"))).ok();
        }
    }
}

/// Scaling modes selectable per assignment (CLI/config `image_scaling`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scaling {
    Cover = 0,
    Fit = 1,
    Stretch = 2,
    /// Repeat the image at its native pixel size across the screen.
    Tile = 3,
}

impl Scaling {
    pub const NAMES: [&'static str; 4] = ["cover", "fit", "stretch", "tile"];

    /// Parse a mode name; unknown input falls back to Cover (config-safe).
    pub fn from_name(s: &str) -> Scaling {
        match s.to_ascii_lowercase().as_str() {
            "fit" => Scaling::Fit,
            "stretch" => Scaling::Stretch,
            "tile" => Scaling::Tile,
            _ => Scaling::Cover,
        }
    }
    pub fn as_slot(&self) -> f32 {
        *self as u32 as f32
    }
}

/// Which part of the image stays visible / where it sits: applies to cover
/// (crop window into a larger image) and fit (position between letterbox bars).
/// Irrelevant anchors for a given aspect relationship are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Middle = 0,
    Top = 1,
    Bottom = 2,
    Left = 3,
    Right = 4,
}

impl Anchor {
    pub const NAMES: [&'static str; 5] = ["middle", "top", "bottom", "left", "right"];

    /// Parse an anchor name; unknown input falls back to Middle.
    pub fn from_name(s: &str) -> Anchor {
        match s.to_ascii_lowercase().as_str() {
            "top" => Anchor::Top,
            "bottom" => Anchor::Bottom,
            "left" => Anchor::Left,
            "right" => Anchor::Right,
            _ => Anchor::Middle,
        }
    }
    pub fn as_slot(&self) -> f32 {
        *self as u32 as f32
    }
}

/// GPU-side uploaded image: one 2D array texture (layer = frame), linear sampler.
pub struct GpuImage {
    #[allow(dead_code)]
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    /// Source aspect ratio (width / height).
    pub src_aspect: f32,
    /// Uploaded pixel dimensions (after any GPU-limit downscale) — the tile
    /// mode displays each repetition at exactly this size.
    pub width: u32,
    pub height: u32,
    pub frame_count: usize,
    /// Array layer count = number of frames.
    pub depth: u32,
    /// Cumulative display time per frame prefix-summed, in seconds.
    pub timeline: Vec<f64>,
    /// Total loop duration in seconds (0 for stills => render frame 0 only).
    pub total_s: f64,
}

/// Fit `(w, h)` inside the device's texture limits, preserving aspect ratio.
/// Returns None when no downscale is needed. Uses a simple box-average-free
/// nearest-stride resize upstream — here we only compute the target size; the
/// caller resamples with `image::imageops::resize`.
fn fit_within(limits: &wgpu::Limits, w: u32, h: u32) -> Option<(u32, u32)> {
    let mw = limits.max_texture_dimension_2d;
    let mh = limits.max_texture_dimension_2d; // square limit applies to both axes
    if w <= mw && h <= mh {
        return None;
    }
    let scale = (mw as f64 / w as f64).min(mh as f64 / h as f64);
    Some((((w as f64 * scale).floor() as u32).max(1), ((h as f64 * scale).floor() as u32).max(1)))
}

/// Error unless `rgba_len` bytes cover `layers` full RGBA layers of a
/// `(w, h)` frame. Corrupt/truncated animated decodes can report more frames
/// than they have pixel data for; the GPU upload slices per layer, so this
/// must fail cleanly instead of letting an out-of-bounds slice panic abort
/// the daemon (panic = "abort" in release).
fn ensure_layers_fit(w: u32, h: u32, layers: usize, rgba_len: usize) -> Result<(), EngineError> {
    let layer_bytes = (w as usize) * (h as usize) * 4;
    if rgba_len < layers.saturating_mul(layer_bytes) {
        return Err(EngineError(format!(
            "decoded frame data incomplete: need {} bytes for {} {}x{} layer(s), have {}",
            layers.saturating_mul(layer_bytes), layers, w, h, rgba_len
        )));
    }
    Ok(())
}

impl GpuImage {
    /// Upload decoded frames to the GPU as a single 2D array texture. Frames
    /// larger than the device's texture limits are downscaled (with a warning)
    /// instead of panicking; frame counts beyond the array-layer limit keep
    /// only the first fit.
    pub fn upload(ctx: &GpuContext, frames: &ImageFrames) -> Result<Self, EngineError> {
        let limits = ctx.device.limits();
        let (w, h) = (frames.width.max(1), frames.height.max(1));

        // Downscale oversized stills/frames to fit the 2D texture limit.
        if let Some((nw, nh)) = fit_within(&limits, w, h) {
            crate::logln!(
                "[blackwall] image too large for GPU limits ({}x{} > {}): downscaling to {}x{}",
                w, h, limits.max_texture_dimension_2d, nw, nh
            );
            let src = image::RgbaImage::from_raw(w, h, frames.rgba.clone())
                .ok_or_else(|| EngineError("frame buffer size mismatch".into()))?;
            let resized = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Lanczos3);
            let out = ImageFrames {
                width: nw,
                height: nh,
                rgba: resized.into_raw(),
                frame_count: frames.frame_count,
                durations_ms: frames.durations_ms.clone(),
            };
            return GpuImage::upload_inner(ctx, &out);
        }

        GpuImage::upload_inner(ctx, frames)
    }

    fn upload_inner(ctx: &GpuContext, frames: &ImageFrames) -> Result<Self, EngineError> {
        let (w, h) = (frames.width.max(1), frames.height.max(1));
        // Clamp frame count to what the device can bind as array layers.
        let max_layers = ctx.device.limits().max_texture_array_layers;
        let n = (frames.frame_count.max(1) as u32).min(max_layers);
        if (n as usize) < frames.frame_count {
            crate::logln!(
                "[blackwall] image has {} frames but GPU limits arrays to {}; using first {}",
                frames.frame_count, max_layers, n
            );
        }

        // Guard the per-layer slice below: a decoder that produced fewer bytes
        // than `frame_count * w * h * 4` (truncated/corrupt animated file) must
        // yield an error, never an out-of-bounds panic — with panic=abort that
        // would take the whole daemon down.
        let layer_bytes = (w as usize) * (h as usize) * 4;
        ensure_layers_fit(w, h, n as usize, frames.rgba.len())?;

        // wgpu routes uncaptured device errors (e.g. OutOfMemory while
        // allocating this texture) to its default handler, which PANICS — and
        // with panic=abort that kills the daemon on a merely oversized image
        // under VRAM pressure. Push scopes so allocation/validation failures
        // surface as Err instead: the caller then logs and keeps the current
        // wallpaper. (create_texture is wgpu's one infallible-looking entry
        // point here; it swallows errors into that handler.)
        let oom_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let val_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = Self::upload_inner_scoped(ctx, frames, w, h, n, layer_bytes);
        // Pop innermost-first; report whichever scope caught something.
        if let Some(err) = pollster::block_on(val_scope.pop()) {
            return Err(EngineError(format!("GPU rejected image upload: {err}")));
        }
        if let Some(err) = pollster::block_on(oom_scope.pop()) {
            return Err(EngineError(format!("GPU out of memory uploading image: {err}")));
        }
        result
    }

    fn upload_inner_scoped(
        ctx: &GpuContext,
        frames: &ImageFrames,
        w: u32,
        h: u32,
        n: u32,
        layer_bytes: usize,
    ) -> Result<Self, EngineError> {

        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wallpaper-image"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: n },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            // Force a proper 2D-array binding even for single-frame uploads.
            texture_binding_view_dimension: Some(wgpu::TextureViewDimension::D2Array),
        });

        for i in 0..n as usize {
            let start = i * layer_bytes;
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &frames.rgba[start..start + layer_bytes],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }

        // Explicit 2D-array view (all layers) so the bind layout always matches.
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wallpaper-image-sampler"),
            // Repeat lets tile mode wrap seamlessly; the blit shader epsilon-
            // clamps non-tile sampling so no wrap bleed reaches screen edges.
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // Timeline for animation pacing (seconds).
        let mut timeline = Vec::with_capacity(frames.durations_ms.len());
        let mut acc = 0.0f64;
        for d in &frames.durations_ms {
            acc += *d as f64 / 1000.0;
            timeline.push(acc);
        }
        let total_s = if frames.durations_ms.iter().any(|d| *d > 0) { acc } else { 0.0 };

        Ok(GpuImage {
            texture,
            view,
            sampler,
            src_aspect: w as f32 / h as f32,
            width: w,
            height: h,
            frame_count: frames.frame_count,
            depth: n, // number of slices = frames.frame_count (already set to 1 for stills)
            timeline,
            total_s,
        })
    }

    /// Frame index to display at time `t` seconds since load.
    pub fn frame_at(&self, t: f64) -> usize {
        if self.frame_count <= 1 || self.total_s <= 0.0 {
            return 0;
        }
        let tt = t % self.total_s;
        // timeline is prefix sums; first cumulative >= tt selects the frame.
        match self.timeline.binary_search_by(|v| v.partial_cmp(&tt).unwrap_or(std::cmp::Ordering::Equal)) {
            Ok(i) | Err(i) => i.min(self.frame_count - 1),
        }
    }
}

/// Fragment shader for image blitting: samples the frame stack with cover /
/// fit / stretch / tile scaling plus an anchor window. Uniform slots (image-
/// mode meanings): p0.y = source aspect, p0.z = scaling mode, p0.w = anchor,
/// p1.x = current frame index (raw), p1.y/p1.z = uploaded texel dimensions
/// (tile mode only).
pub const BLIT_WGSL: &str = r#"
struct Uniforms {
    time: f32,
    _pad0: f32,
    resolution: vec2<f32>,
    aspect: f32,
    _pad1: f32,
    p0: vec4<f32>,
    p1: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var img_tex: texture_2d_array<f32>;
@group(0) @binding(2) var img_smp: sampler;

// Offset of a sub-window within [0,1] for an anchor code: `start_code` pins to
// 0, `end_code` pins to (1 - f), anything else centers the window. Used both
// for cover crop windows (f < 1) and fit letterbox placement.
fn win_off(anchor: i32, f: f32, start_code: i32, end_code: i32) -> f32 {
    if (anchor == start_code) { return 0.0; }
    if (anchor == end_code) { return 1.0 - f; }
    return (1.0 - f) * 0.5; // middle / anchor not applicable to this axis
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // wgpu framebuffer + uploaded texel row 0 are both top-left origin, so the
    // mapping is direct (the old `1.0 -` flip rendered every image upside down).
    var uv = vec2<f32>(frag.x / u.resolution.x, frag.y / u.resolution.y);

    let src_a = max(u.p0.y, 1e-4);
    let dst_a = max(u.aspect, 1e-4);
    let mode = i32(u.p0.z);
    let anchor = i32(u.p0.w); // 0 middle, 1 top, 2 bottom, 3 left, 4 right

    if (mode == 3) {
        // Tile: each repetition shown at the image's native pixel size; the
        // Repeat sampler wraps seamlessly across tile borders.
        let tw = max(u.p1.y, 1.0);
        let th = max(u.p1.z, 1.0);
        uv = vec2<f32>(frag.x / tw, frag.y / th);
    } else {
        if (mode == 0) {
            // Cover: fill the screen; anchor picks which slice stays visible.
            if (dst_a > src_a) {
                // Screen relatively wider -> crop top/bottom, keep full width.
                let f = src_a / dst_a; // visible row fraction (< 1)
                uv.y = win_off(anchor, f, 1, 2) + uv.y * f;
            } else {
                // Screen relatively narrower -> crop left/right.
                let f = dst_a / src_a; // visible column fraction (< 1)
                uv.x = win_off(anchor, f, 3, 4) + uv.x * f;
            }
        } else if (mode == 1) {
            // Fit: whole image visible; the surplus screen axis becomes black
            // bars. Expanded mapping e*(u - off): off places the image band,
            // out-of-range samples turn black below.
            if (dst_a > src_a) {
                // Bars left/right; anchors left|right apply, else centered.
                let e = dst_a / src_a; // expansion factor (> 1)
                uv.x = e * (uv.x - win_off(anchor, 1.0 / e, 3, 4));
            } else {
                // Bars top/bottom; anchors top|bottom apply, else centered.
                let e = src_a / dst_a; // expansion factor (> 1)
                uv.y = e * (uv.y - win_off(anchor, 1.0 / e, 1, 2));
            }
            if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
                return vec4<f32>(0.0, 0.0, 0.0, 1.0);
            }
        }
        // mode == 2: stretch — identity mapping.

        // The Repeat sampler would blend across the wrap at exactly uv == 1;
        // nudge inward by a sub-texel (invisible) so screen edges stay clean.
        uv = min(uv, vec2<f32>(1.0 - 1e-5));
    }

    // Frame index arrives in p1.x (raw layer index), clamped to the uploaded range.
    let layer = i32(clamp(u.p1.x, 0.0, f32(textureNumLayers(img_tex)) - 1.0));
    let c = textureSample(img_tex, img_smp, uv, layer);
    return vec4<f32>(c.rgb * c.a, 1.0); // composite over black (opaque surface)
}
"#;

#[test]
fn debug_frame_at_webp() {
    let dir = std::path::Path::new("/tmp/opencode/imgtest");
    if !dir.join("anim.webp").exists() { return; }
    let frames = decode(&dir.join("anim.webp")).unwrap();
    // Replicate GpuImage timeline construction without a GPU.
    let mut timeline = Vec::new();
    let mut acc = 0.0f64;
    for d in &frames.durations_ms { acc += *d as f64 / 1000.0; timeline.push(acc); }
    let total = acc;
    println!("timeline={:?} total={total}", timeline);
    for i in 0..32 {
        let t = i as f64 * 0.1;
        let tt = t % total;
        let idx = match timeline.binary_search_by(|v| v.partial_cmp(&tt).unwrap()) {
            Ok(j) | Err(j) => j.min(frames.frame_count - 1),
        };
        print!("{idx} ");
    }
    println!();
}

// ------------------------------ crash-regression tests ------------------------

/// A frame buffer that cannot cover all announced layers must be reported as
/// an error (never panic): this used to be an out-of-bounds slice in the GPU
/// upload path, fatal under `panic = "abort"`.
#[test]
fn test_incomplete_frame_data_is_an_error_not_a_panic() {
    // Exact fit: 2 layers of 2x2 RGBA = 32 bytes.
    assert!(ensure_layers_fit(2, 2, 2, 32).is_ok());
    // One byte short: must Err, not panic.
    let e = ensure_layers_fit(2, 2, 2, 31).unwrap_err();
    assert!(e.to_string().contains("incomplete"), "{e}");
    // Absurd layer count (corrupt header) must also Err cleanly.
    assert!(ensure_layers_fit(4096, 4096, usize::MAX, 1_000_000).is_err());
    // Zero layers always fine.
    assert!(ensure_layers_fit(8, 8, 0, 0).is_ok());
}

/// Garbage / truncated files must come back as Err from `decode`, never panic.
#[test]
fn test_decode_bad_files_return_errors() {
    let dir = std::env::temp_dir().join("blackwall-badimg-test");
    std::fs::create_dir_all(&dir).unwrap();

    let cases: [(&str, &[u8]); 4] = [
        ("empty.png", b""),
        ("garbage.jpg", b"this is not an image at all".as_slice()),
        // Valid PNG signature then truncated mid-header.
        ("trunc.png", &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x12]),
        // RIFF/WEBP container without any VP8 payload.
        ("trunc.webp", b"RIFFxxxxWEBPVP8 x"),
    ];
    for (name, bytes) in cases {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let r = decode(&p);
        assert!(r.is_err(), "{name}: expected Err, got Ok({:?}x{:?})", r.as_ref().map(|f| f.width), r.as_ref().map(|f| f.height));
    }
    // Missing file: Err, not panic.
    assert!(decode(&dir.join("does-not-exist.png")).is_err());
    std::fs::remove_dir_all(&dir).ok();
}
