//! Offscreen rendering to PNG files: the effect-iteration and visual-check tool.
//! No compositor required — render arbitrary (effect, time, size) combinations
//! headlessly and inspect the results.

use std::path::{Path, PathBuf};

use crate::effects;
use crate::engine::{
    renderer::{OffscreenRenderer, SharedUniformBuffer},
    EngineError, GpuContext, Uniforms,
};

/// One export job: render `effect_id` at a list of timestamps into PNG files.
pub struct ExportJob<'a> {
    pub effect_id: &'a str,
    pub width: u32,
    pub height: u32,
    /// Timestamps (seconds) to render; file names get `{i}` and `{t}` placeholders.
    pub times: &'a [f32],
    pub out_dir: PathBuf,
    /// File-name pattern; supports `{i}` (index) and `{t}` (time with 1 decimal).
    pub pattern: String,
    /// Per-effect parameter overrides (uniform `params` slots). Empty slice =
    /// the effect's declared defaults are seeded instead.
    pub params: &'a [f32],
}

/// Run an export job end-to-end. Returns the list of written PNG paths.
pub fn run(job: &ExportJob<'_>) -> Result<Vec<PathBuf>, EngineError> {
    let effect = effects::get(job.effect_id)
        .ok_or_else(|| EngineError(format!("unknown effect '{}'", job.effect_id)))?;

    if job.width == 0 || job.height == 0 || job.width > 16384 || job.height > 16384 {
        return Err(EngineError("invalid export dimensions".into()));
    }

    let ctx = GpuContext::new()?;
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let (pipeline, layout) = crate::engine::build_pipeline(&ctx, effect.id, effect.wgsl, format)?;

    let ubo = SharedUniformBuffer::new(&ctx);
    let bind_group = ubo.create_bind_group(&ctx, "export-bg", &layout);

    std::fs::create_dir_all(&job.out_dir)?;

    let aspect = job.width as f32 / job.height as f32;
    let mut written = Vec::with_capacity(job.times.len());

    for (i, t) in job.times.iter().enumerate() {
        let mut u = Uniforms::default();
        u.time = *t;
        u.resolution = [job.width as f32, job.height as f32];
        u.aspect = aspect;
        effects::seed_params(effect, &mut u);
        // Caller-provided overrides replace the seeded defaults slot-by-slot.
        for (k, v) in job.params.iter().enumerate().take(8) {
            u.params[k] = *v;
        }
        ubo.write(&ctx, &u);

        let bgra = OffscreenRenderer::render_frame(&ctx, &pipeline, &bind_group, job.width, job.height)?;

        let rgba: Vec<u8> = bgra
            .chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect();
        let img = image::RgbaImage::from_raw(job.width, job.height, rgba)
            .ok_or_else(|| EngineError("failed to build RGBA image".into()))?;

        let name = job
            .pattern
            .replace("{i}", &i.to_string())
            .replace("{t}", &format!("{t:.1}"));
        let path: PathBuf = job.out_dir.join(name);
        img.save_with_format(&path, image::ImageFormat::Png)
            .map_err(|e| EngineError(format!("png save failed: {e}")))?;
        written.push(path);
    }

    Ok(written)
}

/// Convenience: render a "contact sheet" of default timestamps at 1280x720.
pub fn quick_preview(effect_id: &str, out_dir: impl AsRef<Path>) -> Result<Vec<PathBuf>, EngineError> {
    let times = [0.0f32, 1.5, 4.0, 9.7];
    run(&ExportJob {
        effect_id,
        width: 1280,
        height: 720,
        times: &times,
        out_dir: out_dir.as_ref().to_path_buf(),
        pattern: "{i}_t{t}.png".into(),
        params: &[],
    })
}