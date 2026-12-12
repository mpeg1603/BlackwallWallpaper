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
/// If an animation has more than this many frames, we reservoir-sample a subset with even
/// temporal coverage. This is a hard bound: decoders stream frame-by-frame and never retain
/// more than `frame_retention_cap` full-canvas snapshots.
const MAX_ANIMATED_FRAMES: usize = 64;

/// Total RGBA bytes the animated decode may RETAIN across all kept frames (512 MiB default).
/// The frame cap alone is not enough: a handful of 4K frames (~33 MB each composited) would
/// still blow past sane daemon memory, so the retention count also shrinks with frame size.
const ANIM_MEMORY_BUDGET_BYTES: usize = 512 * 1024 * 1024;

/// How many full-canvas RGBA frames (`layer_bytes` each) an animated decode may retain for a
/// source of that per-frame size: capped by both `MAX_ANIMATED_FRAMES` and the memory budget,
/// which reserves three transient layers on top (GIF composite canvas + disposal backup, or the
/// WebP raw frame buffer). At 4K (3840x2160) this yields ~13 frames (~430 MB retained); at
/// 1080p and below the flat 64-frame cap dominates. Frames larger than a quarter of the budget
/// still keep one frame — refusing outright would be worse; `GpuImage::upload` downscales to
/// GPU limits afterwards anyway.
fn frame_retention_cap(layer_bytes: usize) -> usize {
    if layer_bytes == 0 {
        return MAX_ANIMATED_FRAMES;
    }
    let avail = ANIM_MEMORY_BUDGET_BYTES.saturating_sub(3 * layer_bytes);
    (avail / layer_bytes).clamp(1, MAX_ANIMATED_FRAMES)
}

/// Deterministic splitmix64 PRNG — reservoir sampling must be reproducible run-to-run so
/// regression tests and frame dumps are stable. Not cryptographic; only samples frames.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Single-pass frame sampler for animated wallpapers (Algorithm R reservoir sampling).
///
/// The total frame count of a GIF/WebP is unknown up front and counting it would require a
/// full re-decode of huge files, so we keep the first `cap` frames seen and then replace a
/// uniformly-chosen slot with probability `cap/seen` for each subsequent frame. Every source
/// frame ends up retained with (approximately) equal probability => even temporal coverage in
/// expectation, strict memory bound `cap * layer_bytes`, ONE decode pass. Skipped frames cost
/// nothing retained; compositing callers still process every frame so GIF disposal modes stay
/// correct.
///
/// Frames live as fixed-size slices of ONE preallocated block (no per-frame Vec allocation, no
/// final concatenation copy — the old two-stack assembly transiently doubled peak RSS). At
/// finish the blocks are permuted into source order IN PLACE via cycle rotation with a single
/// frame's worth of staging memory.
struct FrameReservoir {
    cap: usize,
    /// Bytes per full-canvas RGBA frame; block holds `cap * layer` bytes.
    layer: usize,
    /// Eligible frames observed so far (including kept ones); drives the replace probability.
    seen: u64,
    rng: SplitMix64,
    meta: Vec<(u64, u64)>, // per slot: (source_index, cumulative_ms_before_frame)
    block: Vec<u8>,
}

impl FrameReservoir {
    fn new(cap: usize, layer: usize, seed: u64) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            layer,
            seen: 0,
            rng: SplitMix64(seed),
            meta: Vec::new(),
            // One zeroed allocation; committed frames overwrite their slice in place.
            block: vec![0u8; cap * layer],
        }
    }

    /// Call once per decoded frame (in stream order). Returns `Some((slot, source_index))`
    /// when the caller must retain this frame; pixels go in via [`FrameReservoir::commit`].
    /// Slot 0 is PINNED to the first eligible frame (wallpapers should always start where the
    /// source animation starts, and it gives `finish` an exact loop-total invariant); replaces
    /// only ever target slots 1..cap.
    fn poll(&mut self) -> Option<(usize, u64)> {
        let idx = self.seen;
        self.seen += 1;
        if (idx as usize) < self.cap && self.meta.len() < self.cap {
            return Some((self.meta.len(), idx)); // filling phase: keep everything seen so far
        }
        if self.cap <= 1 {
            return None; // pinned frame only
        }
        let r = (self.rng.next_u64() % self.seen) as usize; // uniform in [0, seen)
        if (1..self.cap).contains(&r) {
            Some((r, idx))
        } else {
            None
        }
    }

    /// Store this frame's pixels into `slot` (from [`FrameReservoir::poll`]). `pixels` is a
    /// full-canvas frame of `src_bpp` bytes/pixel (3 = RGB expanded to opaque RGBA, 4 = RGBA);
    /// GIF callers pass the already-composited canvas with src_bpp=4. `t0_ms` is the cumulative
    /// display time BEFORE this frame appears; used to stretch kept-frame durations so the
    /// sampled loop keeps the source animation's pacing.
    fn commit(&mut self, slot: usize, idx: u64, t0_ms: u64, pixels: &[u8], src_bpp: usize) {
        let dst = &mut self.block[slot * self.layer..][..self.layer];
        if slot < self.meta.len() {
            self.meta[slot] = (idx, t0_ms);
        } else {
            self.meta.push((idx, t0_ms));
        }
        match src_bpp {
            4 => {
                let n = self.layer.min(pixels.len());
                dst[..n].copy_from_slice(&pixels[..n]);
            }
            _ => {
                for (d, px) in dst.chunks_exact_mut(4).zip(pixels.chunks_exact(src_bpp)) {
                    d[..src_bpp.min(3)].copy_from_slice(&px[..3]);
                    if src_bpp == 3 {
                        d[3] = 255;
                    } else {
                        d[3] = px[3];
                    }
                }
            }
        }
    }

    /// Sort kept frames into source order and build the output stack + durations IN PLACE.
    /// Duration of a kept frame spans the gap to the next kept frame (its own delay when every
    /// frame was kept), so `sum(durations) ~= total_ms`: loop timing matches the source
    /// animation instead of collapsing to N/cap of it. `total_ms` = cumulative time through the
    /// LAST decoded frame; the final kept slot's tail extends to there. Returns the reordered
    /// block truncated to exactly the kept frames.
    fn finish(mut self, total_ms: u64) -> (Vec<u8>, Vec<u32>) {
        let n = self.meta.len();
        // Durations from the cumulative timeline, in SOURCE order.
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&s| self.meta[s].0);
        let meta_sorted: Vec<(u64, u64)> = order.iter().map(|&s| self.meta[s]).collect();
        let mut durations: Vec<u64> = Vec::with_capacity(n);
        for i in 0..n {
            let t0 = meta_sorted[i].1;
            let end = if i + 1 < n { meta_sorted[i + 1].1 } else { total_ms };
            durations.push(end.saturating_sub(t0).clamp(20, u32::MAX as u64));
        }

        // Permute block slices into source order in place (see the cycle-walk comment below):
        // output position j must end up holding the frame of slot `order[j]`.
        let mut needs_move = false;
        for (j, &s) in order.iter().enumerate() {
            if s != j {
                needs_move = true;
                break;
            }
        }
        if needs_move {
            let layer = self.layer;
            let block = &mut self.block[..n * layer]; // tail slots are unused; shrink view
            // Two single-frame staging buffers (one holds the cycle head, one stages copies —
            // the borrow checker can't prove disjoint slices of `block`; an extra memcpy per
            // move is negligible next to decoding a frame).
            let mut hold = vec![0u8; layer];
            let mut tmp = vec![0u8; layer];
            let mut done = vec![false; n];
            for start in 0..n {
                if done[start] || order[start] == start {
                    continue;
                }
                // Cycle walk: c_{k+1} = order[c_k]. Since order[j] is the slot destined for
                // position j, this means content(c_{k+1}) belongs at position c_k and the head
                // wraps around: content(c_0) -> position c_{last}. I.e. rotate-left along cyc.
                let mut cyc = vec![start];
                done[start] = true;
                let mut c = order[start];
                while c != start {
                    cyc.push(c);
                    done[c] = true;
                    c = order[c];
                }
                hold.copy_from_slice(&block[cyc[0] * layer..][..layer]);
                for k in 1..cyc.len() {
                    tmp.copy_from_slice(&block[cyc[k] * layer..][..layer]);
                    block[cyc[k - 1] * layer..][..layer].copy_from_slice(&tmp);
                }
                block[cyc[cyc.len() - 1] * layer..][..layer].copy_from_slice(&hold);
            }
        }

        self.block.truncate(n * self.layer);
        let durations = durations.into_iter().map(|d| d as u32).collect();
        (self.block, durations)
    }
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
        Some(Fmt::Gif) => decode_gif_streaming(&path),
        Some(Fmt::Webp) => decode_webp_streaming(&path),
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

/// Streaming GIF decode: ONE pass, bounded memory.
/// Every frame is composited onto a running canvas exactly as before (disposal modes,
/// sub-rect offsets and transparency all stay correct even for frames we do NOT keep), but at
/// most `frame_retention_cap` full-canvas snapshots are retained via reservoir sampling —
/// the old "decode everything into a Vec<Vec<u8>>, then sample" approach materialized hundreds
/// of 4K frames (~33 MB each) and got the daemon OOM-killed before any cap applied.
fn decode_gif_streaming(path: &Path) -> Result<ImageFrames, EngineError> {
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
    let mut res = FrameReservoir::new(frame_retention_cap(layer), layer, 0x6B1FF0_0DDA7A5C11);

    // Compositing state: running canvas + pre-frame snapshot for disposals. Both are reused
    // across frames (no per-frame allocation churn like the old `canvas.clone()` did).
    let mut canvas = vec![0u8; layer];
    let mut backup: Vec<u8> = Vec::new();

    let mut cum_ms: u64 = 0;

    while let Some(frame) = dec.read_next_frame().map_err(|e| EngineError(format!("gif frame: {e}")))? {
        if frame.needs_user_input {
            continue; // Netscape-style junk frames
        }
        // Retention depends only on stream position, so decide BEFORE compositing.
        let slot = res.poll();

        // Background/Previous disposal: the area reverts for the next frame — restoring the
        // full pre-frame snapshot is equivalent for display purposes (and correct even when
        // intermediate frames were skipped). Only needed unless this frame disposes Keep.
        let needs_backup = !matches!(frame.dispose, gif::DisposalMethod::Keep);
        if needs_backup {
            backup.resize(layer, 0);
            backup.copy_from_slice(&canvas);
        }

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

        if let Some((slot, idx)) = slot {
            res.commit(slot, idx, cum_ms, &canvas, 4);
        }
        // delay units = 10ms; clamp silly-fast (same effective durations the old code used)
        let eff = ((frame.delay as u64) * 10).max(20);

        if needs_backup {
            canvas.copy_from_slice(&backup);
        }
        cum_ms += eff;
    }

    if res.seen == 0 {
        return Err(EngineError("gif has no frames".into()));
    }
    let (rgba, durations) = res.finish(cum_ms);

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

/// Streaming animated-WebP decode: ONE pass, bounded memory (see [`decode_gif_streaming`] for
/// why). `image_webp` composites each ANMF onto its internal canvas and hands back a full-frame
/// buffer on every `read_frame` call, so skipping retention never breaks correctness — we still
/// decode every frame, we just don't KEEP more than `frame_retention_cap` of them. One raw
/// buffer is reused for the whole animation (the old loop allocated + normalized a fresh
/// full-canvas copy per frame: hundreds of 4K allocations that fueled the OOM kill).
fn decode_webp_streaming(path: &Path) -> Result<ImageFrames, EngineError> {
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

    // Animated webp: first frame via read_image, the rest via read_frame — both write into the
    // SAME reused buffer (read_frame asserts its length equals output_buffer_size exactly).
    let raw_size = dec.output_buffer_size().ok_or_else(|| EngineError("webp buffer overflow".into()))?;
    let mut res = FrameReservoir::new(frame_retention_cap((w as usize) * (h as usize) * 4), (w as usize) * (h as usize) * 4, 0xC7FE_8BAD_E15E_D00D);

    // Cumulative display time before the current frame; drives sampled-loop pacing.
    let mut cum_ms: u64 = 0;

    let mut raw = vec![0u8; raw_size];
    dec.read_image(&mut raw).map_err(|e| EngineError(format!("webp frame: {e:?}")))?;
    if let Some((slot, idx)) = res.poll() {
        res.commit(slot, idx, cum_ms, &raw, bpp); // normalizes RGB->RGBA in place into the block
    }
    cum_ms += 100; // default for the first frame (ANMF often omits its duration)

    loop {
        match dec.read_frame(&mut raw) {
            Ok(dur_ms) => {
                if let Some((slot, idx)) = res.poll() {
                    res.commit(slot, idx, cum_ms, &raw, bpp);
                }
                cum_ms += (dur_ms as u64).max(20); // clamp silly-fast, same as before
            }
            Err(image_webp::DecodingError::NoMoreFrames) => break,
            Err(e) => return Err(EngineError(format!("webp animation: {e:?}"))),
        }
    }

    if res.seen == 0 {
        return Err(EngineError("webp has no frames".into()));
    }
    let (rgba, durations) = res.finish(cum_ms);

    Ok(ImageFrames { width: w, height: h, rgba, frame_count: durations.len(), durations_ms: durations })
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
                    origin: wgpu::Origin3d { x: 0, y: 0, z: i as u32 }, // Propagate loop index to array layer coordinate (fix black frames at t>0)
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

// ------------------- animated-memory-bound regression tests --------------------

#[cfg(test)]
mod memory_bounds {
    use super::*;

    /// Peak RSS (VmHWM) of this process in kB — memory evidence for the OOM fixes.
    fn vmhwm_kb() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmHWM:"))
                    .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
            })
            .unwrap_or(0)
    }

    /// The retention cap must shrink with frame size so the TOTAL retained bytes stay under
    /// ANIM_MEMORY_BUDGET_BYTES even when 64 frames would be fine count-wise (this is what
    /// OOM-killed the daemon on 4K animated WebP: hundreds of ~33 MB full-canvas frames).
    #[test]
    fn retention_cap_respects_frame_count_and_byte_budget() {
        // Small frames: flat frame cap dominates.
        assert_eq!(frame_retention_cap(64 * 64 * 4), MAX_ANIMATED_FRAMES);
        // 1080p (~8.3 MB/frame): budget allows ~61, under the 64 cap.
        let fhd = 1920usize * 1080 * 4;
        assert_eq!(frame_retention_cap(fhd), ANIM_MEMORY_BUDGET_BYTES / fhd - 3);
        // 4K (~33 MB/frame): ~13 frames — NOT 64 (that would be 2.1 GB retained).
        let uhd = 3840usize * 2160 * 4;
        let cap4k = frame_retention_cap(uhd);
        assert!(cap4k < MAX_ANIMATED_FRAMES, "4K must sample below the flat cap");
        assert!(cap4k * uhd <= ANIM_MEMORY_BUDGET_BYTES, "retained bytes over budget");
        // Even a frame larger than the whole budget keeps exactly one (GPU upload downscales).
        assert_eq!(frame_retention_cap(usize::MAX / 2), 1);
    }

    /// Reservoir invariants: fills to cap, never exceeds it, deterministic for a fixed seed,
    /// covers the stream temporally, permutation into source order is correct, and duration
    /// spans telescope back to the source total.
    #[test]
    fn reservoir_samples_evenly_and_keeps_timing() {
        let n = 10_000u64;
        let mut r1 = FrameReservoir::new(8, 4, 42);
        // Second instance with the same seed must select the exact same frames.
        let mut sel1: Vec<(usize, u64)> = Vec::new();
        let mut sel2: Vec<(usize, u64)> = Vec::new();
        for i in 0..n {
            if let Some(p) = r1.poll() {
                // Distinct byte pattern per source frame so we can verify ordering post-finish.
                r1.commit(p.0, p.1, i * 50, &[i as u8; 4], 4);
                sel1.push(p);
            }
        }
        let mut r2 = FrameReservoir::new(8, 4, 42);
        for i in 0..n {
            if let Some(p) = r2.poll() {
                r2.commit(p.0, p.1, i * 50, &[i as u8; 4], 4);
                sel2.push(p);
            }
        }
        assert_eq!(r1.meta.len(), 8);
        assert_eq!(sel1, sel2, "reservoir must be reproducible for a fixed seed");
        // Slot 0 is pinned to the very first frame (loop always starts at the source start).
        assert_eq!(sel1[0], (0, 0));
        let r1_want: Vec<(u64, u64)> = r1.meta.clone(); // final kept set BEFORE finish consumes it

        let (rgba, durs) = r1.finish(n * 50);
        // Spans >= one frame delay each; total == source duration exactly (telescoping sum).
        assert_eq!(durs.len(), 8);
        assert!(durs.iter().all(|d| *d >= 20));
        let total: u64 = durs.iter().map(|d| *d as u64).sum();
        assert_eq!(total, n * 50, "sampled loop must keep the source animation's pacing");
        // In-place permutation correctness: build the expected final set from meta (the poll
        // HISTORY in sel1 includes entries later overwritten by replacements) and check that
        // output blocks appear in SOURCE order. Each frame's pixels were `idx as u8` x4 — but
        // idx >= 256 aliases mod 256, so also require the source indices to be increasing.
        assert_eq!(rgba.len(), 8 * 4);
        let mut final_meta: Vec<(u64, u64)> = r1_want.clone();
        final_meta.sort_by_key(|k| k.0);
        for (out_i, (idx, _)) in final_meta.iter().enumerate() {
            assert_eq!(
                &rgba[out_i * 4..][..4],
                &[*idx as u8; 4],
                "frame order wrong after permutation at output {out_i}"
            );
        }
        // Temporal coverage: kept frames spread across the whole stream, not bunched at front.
        let idxs: Vec<u64> = final_meta.iter().map(|k| k.0).collect();
        assert!(idxs.windows(2).all(|w| w[1] > w[0]), "indices must be unique+sorted");
        assert!(*idxs.last().unwrap() > n / 2, "coverage must reach late frames: {idxs:?}");

        // Shorter-than-cap animation: everything kept in order, durations are exact per-frame delays.
        let mut r = FrameReservoir::new(64, 8, 7); // layer = 8 => two RGBA pixels per frame
        for i in 0..3 {
            if let Some((slot, idx)) = r.poll() {
                r.commit(slot, idx, i * 100, &[i as u8; 4], 4);
            }
        }
        let (rgba, durs) = r.finish(300);
        assert_eq!(durs, vec![100, 100, 100]);
        assert_eq!(&rgba[..4], &[0, 0, 0, 0]); // frame 0's pixels intact after no-op permutation
        assert_eq!(&rgba[8..12], &[1, 1, 1, 1]); // (frames are i-as-u8 x4 + zero padding to layer)
        assert_eq!(&rgba[16..20], &[2, 2, 2, 2]);

        // RGB (3-byte source) expansion to opaque RGBA.
        let mut r = FrameReservoir::new(4, 8, 9); // output layer 8 bytes; src has 2 RGB pixels (6) + padding
        if let Some((slot, idx)) = r.poll() {
            r.commit(slot, idx, 0, &[10, 20, 30, 40, 50, 60], 3);
        }
        let (rgba, _) = r.finish(100);
        assert_eq!(&rgba[..8], &[10, 20, 30, 255, 40, 50, 60, 255]);
    }

    /// End-to-end OOM regression: synthesize an animated GIF with more frames than
    /// MAX_ANIMATED_FRAMES on a large canvas, decode via the PUBLIC path, and assert the
    /// retained stack is bounded (count AND bytes), timings stay sane, and frame content is
    /// intact (right palette color, opaque — not garbage/black from skipped compositing).
    #[test]
    fn synthetic_large_gif_is_bounded_and_intact() {
        const W: u16 = 1920;
        const H: u16 = 1080;
        const N: usize = 96; // > MAX_ANIMATED_FRAMES => exercises the sampling path
        const DELAY_CS: u16 = 3; // 30 ms per frame

        // 16 solid colors, index i identifies source frames (i mod 16) so we can verify that
        // kept frames carry real content and come from all over the animation.
        let color_of = |i: usize| -> [u8; 3] { [((i * 37 + 11) % 256) as u8, ((i * 83 + 29) % 256) as u8, ((i * 17 + 200) % 256) as u8] };
        let palette: Vec<u8> = (0..16usize).flat_map(|i| color_of(i)).collect();

        let dir = std::env::temp_dir().join("blackwall-gifmem-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("biganim.gif");
        {
            let mut enc = gif::Encoder::new(std::fs::File::create(&path).unwrap(), W, H, &palette).unwrap();
            for i in 0..N {
                // Alternate disposal methods: skipped frames must still composite correctly.
                enc.write_frame(&gif::Frame {
                    delay: DELAY_CS,
                    dispose: if i % 2 == 0 { gif::DisposalMethod::Keep } else { gif::DisposalMethod::Background },
                    width: W,
                    height: H,
                    buffer: vec![(i % 16) as u8; usize::from(W) * usize::from(H)].into(),
                    ..Default::default()
                }).unwrap();
            }
        }

        let before = vmhwm_kb();
        let f = decode(&path).expect("synthetic gif must decode");
        let hwm_delta_mb = (vmhwm_kb().saturating_sub(before)) / 1024;
        crate::logln!("[test] synthetic {}x{}x{N} gif: kept {} frames, VmHWM +{} MB", W, H, f.frame_count, hwm_delta_mb);

        let layer = usize::from(W) * usize::from(H) * 4;
        let expect_cap = frame_retention_cap(layer).min(N);
        assert_eq!(f.width, u32::from(W));
        assert_eq!(f.height, u32::from(H));
        // Hard bounds: never more frames than allowed, never more bytes than the stack implies.
        assert!(f.frame_count <= MAX_ANIMATED_FRAMES, "frame cap violated: {}", f.frame_count);
        assert_eq!(f.frame_count, expect_cap.min(MAX_ANIMATED_FRAMES), "reservoir must fill to cap for N > cap");
        assert_eq!(f.rgba.len(), f.frame_count * layer);

        // Timings: one entry per kept frame, all clamped >= 20 ms, loop total == source total.
        assert_eq!(f.durations_ms.len(), f.frame_count);
        assert!(f.durations_ms.iter().all(|d| *d >= 20));
        let src_total = N as u64 * (DELAY_CS as u64 * 10);
        let loop_total: u64 = f.durations_ms.iter().map(|d| *d as u64).sum();
        assert_eq!(loop_total, src_total, "loop pacing must match the source animation");

        // Content intact: every kept frame is one of our 16 solid palette colors, fully opaque.
        let pal_rgb: std::collections::HashSet<[u8; 3]> = (0..16usize).map(color_of).collect();
        let mut seen_colors = std::collections::HashSet::new();
        for i in 0..f.frame_count {
            let off = i * layer + layer / 2; // center pixel of each frame
            let px = [f.rgba[off], f.rgba[off + 1], f.rgba[off + 2]];
            assert_eq!(f.rgba[off + 3], 255, "frame {i}: alpha lost");
            assert!(pal_rgb.contains(&px), "frame {i}: garbage pixel {px:?} (compositing broken?)");
            seen_colors.insert(px);
        }
        // With a fixed seed and 96 sources over 16 colors, sampling must not collapse to one color.
        assert!(seen_colors.len() >= 8, "temporal coverage collapsed: {seen_colors:?}");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Real user media that OOM-killed the daemon (Dec 12 journal): opt-in via
    /// BLACKWALL_REAL_MEDIA=1 AND file presence, so CI/no-file machines no-op. Prints VmHWM as
    /// memory evidence and asserts the same hard bounds as the synthetic test.
    #[test]
    fn real_user_media_memory_regression() {
        if std::env::var("BLACKWALL_REAL_MEDIA").ok().as_deref() != Some("1") {
            return; // opt-in: decodes multi-GB-source animations, slow
        }
        let dir = std::path::Path::new("/home/null/Pictures/Wallpapers");
        for name in [
            "citadel-district-in-cyberpunk-city.3840x2160.webp", // 900 frames @ 4K
            "abstract-purple-topo.3840x2160.webp",               // 300 frames @ 4K
            "ruins_live.gif",                                    // small GIF: must still work
        ] {
            let p = dir.join(name);
            if !p.exists() {
                continue; // no-op where the user's media isn't present
            }
            let before = vmhwm_kb();
            let t0 = std::time::Instant::now();
            let f = decode(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
            crate::logln!(
                "[test] {name}: {}x{} kept {} frames, {:.1}s decode, VmHWM +{} MB",
                f.width, f.height, f.frame_count, t0.elapsed().as_secs_f64(),
                (vmhwm_kb().saturating_sub(before)) / 1024
            );
            assert!(f.frame_count <= MAX_ANIMATED_FRAMES, "{name}: frame cap violated");
            let layer = f.width as usize * f.height as usize * 4;
            assert_eq!(f.rgba.len(), f.frame_count * layer, "{name}: stack size mismatch");
            assert!(f.durations_ms.len() == f.frame_count && f.durations_ms.iter().all(|d| *d >= 20));
        }
    }
}
