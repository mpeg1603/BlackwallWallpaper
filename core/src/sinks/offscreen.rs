//! Offscreen rendering to PNG files: the effect-iteration and visual-check tool.
//! No compositor required — render arbitrary (effect, time, size) combinations
//! headlessly and inspect the results.

use std::path::{Path, PathBuf};

use crate::effects;
use crate::engine::{
    renderer::{OffscreenRenderer, SharedUniformBuffer},
    EngineError, GpuContext, Uniforms,
};

/// What to render: a registered effect or an image wallpaper file.
pub enum ExportTarget<'a> {
    Effect(&'a str),
    Image(PathBuf),
}

/// One export job: render `effect_id` at a list of timestamps into PNG files.
pub struct ExportJob<'a> {
    pub target: ExportTarget<'a>,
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
    /// Image-mode fit options (ignored for effects): scaling + anchor window.
    pub scaling: crate::images::Scaling,
    pub anchor: crate::images::Anchor,
}

/// Run an export job end-to-end. Returns the list of written PNG paths.
pub fn run(job: &ExportJob<'_>) -> Result<Vec<PathBuf>, EngineError> {
    if job.width == 0 || job.height == 0 || job.width > 16384 || job.height > 16384 {
        return Err(EngineError("invalid export dimensions".into()));
    }

    let ctx = GpuContext::new()?;
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;

    // Effect and image modes have different pipelines + bind layouts; the image
    // path mirrors sinks/wayland.rs `load_image_content` so QA matches production.
    // The UBO is shared by both: binding 0 in either layout.
    let ubo = SharedUniformBuffer::new(&ctx);

    let pipeline: wgpu::RenderPipeline;
    // Declared before bind_group so the baked resources outlive it (drop order is
    // reverse declaration order); harmless either way — wgpu tracks usage.
    let _effect_res: Option<crate::engine::EffectRes>;
    let bind_group: wgpu::BindGroup;
    let effect_ref: Option<&effects::Effect>;
    let img_ref: Option<crate::images::GpuImage>;

    match &job.target {
        ExportTarget::Effect(id) => {
            let effect = effects::get(id).ok_or_else(|| EngineError(format!("unknown effect '{id}'")))?;
            let (p, layout, res) = crate::engine::build_effect_pipeline(&ctx, effect, format)?;
            pipeline = p;
            bind_group =
                crate::engine::create_effect_bind_group(&ctx, &ubo, "export-bg", &layout, res.as_ref());
            _effect_res = res;
            effect_ref = Some(effect);
            img_ref = None;
        }
        ExportTarget::Image(path) => {
            let frames = crate::images::decode(path)?;
            let img = crate::images::GpuImage::upload(&ctx, &frames)?;
            let (p, layout) =
                crate::engine::build_image_pipeline(&ctx, "image-blit", crate::images::BLIT_WGSL, format)?;
            pipeline = p;
            bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("export-img-bg"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ubo.buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&img.view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&img.sampler) },
                ],
            });
            effect_ref = None;
            img_ref = Some(img);
            _effect_res = None;
        }
    }

    std::fs::create_dir_all(&job.out_dir)?;

    let aspect = job.width as f32 / job.height as f32;
    let mut written = Vec::with_capacity(job.times.len());

    for (i, t) in job.times.iter().enumerate() {
        let mut u = Uniforms::default();
        u.time = *t;
        u.resolution = [job.width as f32, job.height as f32];
        u.aspect = aspect;
        if let Some(effect) = effect_ref {
            effects::seed_params(effect, &mut u);
            // Caller-provided overrides replace the seeded defaults slot-by-slot.
            for (k, v) in job.params.iter().enumerate().take(16) {
                u.params[k] = *v;
            }
        }
        if let Some(img) = &img_ref {
            // Same param slots as the live wayland render loop (wayland.rs).
            u.params[0] = 0.0;
            u.params[1] = img.src_aspect;
            u.params[2] = job.scaling.as_slot();
            u.params[3] = job.anchor.as_slot();
            u.params[4] = img.frame_at(*t as f64) as f32;
            u.params[5] = img.width as f32;
            u.params[6] = img.height as f32;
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
        target: ExportTarget::Effect(effect_id),
        width: 1280,
        height: 720,
        times: &times,
        out_dir: out_dir.as_ref().to_path_buf(),
        pattern: "{i}_t{t}.png".into(),
        params: &[],
        scaling: crate::images::Scaling::Cover,
        anchor: crate::images::Anchor::Middle,
    })
}