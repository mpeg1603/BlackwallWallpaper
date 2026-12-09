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
        Some(Fmt::Gif) => decode_gif(&path),
        Some(Fmt::Webp) => decode_webp(&path),
        Some(Fmt::Png) | Some(Fmt::Jpeg) => decode_still(&path),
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

fn decode_gif(path: &Path) -> Result<ImageFrames, EngineError> {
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

fn decode_webp(path: &Path) -> Result<ImageFrames, EngineError> {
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

/// Scaling modes selectable per assignment (config `image_scaling`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scaling {
    Cover = 0,
    Fit = 1,
    Stretch = 2,
}

impl Scaling {
    pub fn from_name(s: &str) -> Scaling {
        match s.to_ascii_lowercase().as_str() {
            "fit" => Scaling::Fit,
            "stretch" => Scaling::Stretch,
            _ => Scaling::Cover,
        }
    }
    pub fn as_slot(&self) -> f32 {
        *self as u32 as f32
    }
}

/// GPU-side uploaded image: one 3D texture (Z = frame), linear sampler.
pub struct GpuImage {
    #[allow(dead_code)]
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    /// Source aspect ratio (width / height).
    pub src_aspect: f32,
    pub frame_count: usize,
    /// Depth dimension of the 3D texture = number of frames.
    pub depth: u32,
    /// Cumulative display time per frame prefix-summed, in seconds.
    pub timeline: Vec<f64>,
    /// Total loop duration in seconds (0 for stills => render frame 0 only).
    pub total_s: f64,
}

impl GpuImage {
    /// Upload decoded frames to the GPU as a single 3D texture.
    pub fn upload(ctx: &GpuContext, frames: &ImageFrames) -> Result<Self, EngineError> {
        let (w, h) = (frames.width.max(1), frames.height.max(1));
        let n = frames.frame_count.max(1) as u32;

        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("wallpaper-image"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: n },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None, // infer D3 from dimension
        });

        let layer_bytes = (w as usize) * (h as usize) * 4;
        for i in 0..n as usize {
            let start = i * layer_bytes;
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: i as u32 },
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

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("wallpaper-image-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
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
/// fit / stretch scaling. Uniform slots (image-mode meanings):
///   p0.x = current frame index, p0.y = source aspect, p0.z = scaling mode.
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
@group(0) @binding(1) var img_tex: texture_3d<f32>;
@group(0) @binding(2) var img_smp: sampler;

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    // Clip coords [-1,1]; y flipped so image top is at screen top.
    var uv = vec2<f32>(frag.x / u.resolution.x, 1.0 - frag.y / u.resolution.y);

    let src_a = max(u.p0.y, 1e-4);
    let dst_a = max(u.aspect, 1e-4);
    let mode = i32(u.p0.z);

    if (mode == 0) {
        // Cover: fill the screen, cropping the overflow axis around center.
        // Screen wider than image -> crop top/bottom (compress uv.y sampling).
        if (dst_a > src_a) {
            uv.y = (uv.y - 0.5) * (src_a / dst_a) + 0.5;
        } else {
            uv.x = (uv.x - 0.5) * (dst_a / src_a) + 0.5;
        }
    } else if (mode == 1) {
        // Fit: whole image visible, letterbox the surplus screen axis in black.
        if (dst_a > src_a) {
            uv.x = (uv.x - 0.5) * (dst_a / src_a) + 0.5;
        } else {
            uv.y = (uv.y - 0.5) * (src_a / dst_a) + 0.5;
        }
        if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
            return vec4<f32>(0.0, 0.0, 0.0, 1.0);
        }
    }
    // mode == 2: stretch — use uv as-is.

    // Normalize Z coordinate to [0..depth], land exactly at slice center for each frame index
    let z_norm = u.p0.x; // this is already normalized from run loop: (frame_idx + 0.5) / depth
    let c = textureSample(img_tex, img_smp, vec3<f32>(uv, z_norm));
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
