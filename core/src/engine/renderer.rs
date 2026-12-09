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
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    ctx.queue.submit(Some(encoder.finish()));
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

        let bytes_per_row = width * 4;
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
        Ok(view.to_vec())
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