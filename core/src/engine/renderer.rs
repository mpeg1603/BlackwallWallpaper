//! Offscreen rendering: draw an effect into a texture and read it back.
//! Used for `blackwall export` (effect iteration) and as the headless sink.

use super::{EngineError, GpuContext, Uniforms};

/// Persistent uniform buffer shared by all pipelines of one context.
pub struct SharedUniformBuffer {
    pub buffer: wgpu::Buffer,
}

impl SharedUniformBuffer {
    pub fn new(ctx: &GpuContext) -> Self {
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { buffer }
    }

    /// Write the uniform block. No allocation; happens once per frame off the hot path.
    pub fn write(&self, ctx: &GpuContext, uniforms: &Uniforms) {
        ctx.queue.write_buffer(&self.buffer, 0, bytemuck_slice(uniforms));
    }

    /// Create a bind group referencing this buffer for the given layout.
    pub fn create_bind_group(
        &self,
        ctx: &GpuContext,
        label: &str,
        layout: &wgpu::BindGroupLayout,
    ) -> wgpu::BindGroup {
        ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.buffer.as_entire_binding(),
            }],
        })
    }
}

/// Draw one frame of `pipeline` into an arbitrary render target view.
/// Shared by the offscreen export path and the live sink paths — this is the
/// only place a draw call happens.
pub fn render_to_view(
    ctx: &GpuContext,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    view: &wgpu::TextureView,
) {
    render_to_view_timed(ctx, pipeline, bind_group, view, None)
}

/// Variant of [`render_to_view`] that records GPU timestamp queries. The caller
/// supplies a pair of query indices (begin/end) written by the render pass; they
/// must belong to a `QueryType::Timestamp` query set created with
/// `wgpu::Features::TIMESTAMP_QUERY`. Passing `None` is identical to
/// [`render_to_view`]. Diagnostic-only: never use on hot paths without telemetry.
#[allow(dead_code)] // referenced only from the wayland sink when BLACKWALL_GPU_STATS=1
pub fn render_to_view_timed(
    ctx: &GpuContext,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    view: &wgpu::TextureView,
    timestamps: Option<(wgpu::QuerySet, u32, u32)>,
) {
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timestamps.as_ref().map(|(set, b, e)| wgpu::RenderPassTimestampWrites {
                query_set: set,
                beginning_of_pass_write_index: Some(*b),
                end_of_pass_write_index: Some(*e),
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    ctx.queue.submit(Some(encoder.finish()));
}

/// Benchmark one pipeline: `frames` renders at (width, height) with the GPU
/// synchronized every frame, returning average ms/frame. The sync makes each
/// measurement reflect true shader cost (no pipelining), which is exactly what
/// a comparative bench wants; overhead is identical across effects.
pub fn bench_pipeline(
    ctx: &GpuContext,
    ubo: &SharedUniformBuffer,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
    width: u32,
    height: u32,
    frames: u32,
    uniforms: &mut Uniforms,
) -> f64 {
    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let color = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench-target"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = color.create_view(&wgpu::TextureViewDescriptor::default());

    uniforms.resolution = [width as f32, height as f32];
    uniforms.aspect = width as f32 / height as f32;

    // Warmup: compile/pipeline state settled outside the measured region.
    for i in 0..5 {
        uniforms.time = i as f32 * 0.016;
        ubo.write(ctx, uniforms);
        render_to_view(ctx, pipeline, bind_group, &view);
    }
    let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());

    let start = std::time::Instant::now();
    for i in 0..frames {
        uniforms.time = 5.0 + i as f32 * (1.0 / 60.0);
        ubo.write(ctx, uniforms);
        render_to_view(ctx, pipeline, bind_group, &view);
        let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
    }
    start.elapsed().as_secs_f64() * 1000.0 / frames as f64
}

/// Render an effect offscreen and return raw BGRA pixels (straight readback).
pub struct OffscreenRenderer;

impl OffscreenRenderer {
    /// Render one frame of `pipeline` at (width, height) with the given uniforms.
    pub fn render_frame(
        ctx: &GpuContext,
        pipeline: &wgpu::RenderPipeline,
        bind_group: &wgpu::BindGroup,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, EngineError> {
        let format = wgpu::TextureFormat::Bgra8UnormSrgb;

        let color = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen-color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = color.create_view(&wgpu::TextureViewDescriptor::default());

        // copy_*_to_buffer requires bytes_per_row aligned to 256 — pad each row.
        let raw_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u32;
        let bytes_per_row = raw_row.div_ceil(align) * align;
        let buf_size = u64::from(bytes_per_row) * u64::from(height);
        let readback = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen-readback"),
            size: buf_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen-enc"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("offscreen-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &color,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        ctx.queue.submit(Some(encoder.finish()));

        // Synchronous readback (export path only — never used by the live sink).
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| EngineError(format!("readback channel: {e}")))?
            .map_err(|e| EngineError(format!("map_async failed: {e:?}")))?;

        let view = slice
            .get_mapped_range()
            .map_err(|e| EngineError(format!("mapped range: {e:?}")))?;
        // Strip the per-row padding back off.
        if bytes_per_row == raw_row {
            return Ok(view.to_vec());
        }
        let mut out = Vec::with_capacity(raw_row as usize * height as usize);
        for row in view.chunks(bytes_per_row as usize) {
            out.extend_from_slice(&row[..raw_row as usize]);
        }
        Ok(out)
    }
}

/// Zero-copy reinterpretation of a Uniforms struct for queue writes.
fn bytemuck_slice(u: &Uniforms) -> &[u8] {
    // Safe because Uniforms is #[repr(C)], Copy and contains only plain floats.
    unsafe {
        std::slice::from_raw_parts(
            (u as *const Uniforms) as *const u8,
            std::mem::size_of::<Uniforms>(),
        )
    }
}