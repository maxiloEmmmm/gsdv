//! 网格上传与离屏渲染（headless 测试、GPU / CPU 对照、截图）：[`GpuMesh`]、[`VizGpu::render_offscreen`]、[`clear_pass`]。

use crate::context::VizGpu;
use crate::pipeline::PipelineKind;
use crate::view::ViewUniform;
use egui::epaint::Mesh;
use wgpu::util::DeviceExt;

/// 上传到 GPU 的一块网格。
pub struct GpuMesh {
    /// 顶点 buffer（egui `Vertex`，20 B / 顶点）。
    pub vertices: wgpu::Buffer,
    /// 索引 buffer（u32）。
    pub indices: wgpu::Buffer,
    /// 索引个数。
    pub index_count: u32,
}

impl GpuMesh {
    /// 上传的字节数。
    pub fn bytes(&self) -> u64 {
        self.vertices.size() + self.indices.size()
    }
}

impl VizGpu {
    /// 上传一块网格（后台线程可调用）。
    pub fn upload_mesh(&self, mesh: &Mesh) -> GpuMesh {
        let vertices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vizgpu vertices"),
                contents: bytemuck::cast_slice(&mesh.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let indices = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("vizgpu indices"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        GpuMesh {
            vertices,
            indices,
            index_count: mesh.indices.len() as u32,
        }
    }

    /// 离屏画网格并读回 RGBA8（headless 测试、GPU / CPU 对照）。`size_points` × `ppp` 是像素尺寸；
    /// `clear` 是底色（不预乘的 sRGB）。
    pub fn render_meshes(
        &self,
        meshes: &[Mesh],
        size_points: [f32; 2],
        ppp: f32,
        clear: [u8; 4],
    ) -> Result<(u32, u32, Vec<u8>), String> {
        let (w, h) = (
            (size_points[0] * ppp).round().max(1.0) as u32,
            (size_points[1] * ppp).round().max(1.0) as u32,
        );
        let pipeline = self.pipeline(PipelineKind::Mesh);
        let (_uniform, bind_group) = self.view_bind_group(ViewUniform::identity(size_points, ppp));
        let paint = self.empty_paint_bind_group();
        let null_state = crate::state::null_bind_group(self);
        let uploaded: Vec<GpuMesh> = meshes
            .iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| self.upload_mesh(m))
            .collect();
        let rgba = self.render_offscreen([w, h], clear, |encoder, view| {
            let mut pass = clear_pass(encoder, view, clear);
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_bind_group(1, &paint, &[]);
            pass.set_bind_group(2, &null_state, &[]);
            for m in &uploaded {
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.index_count, 0, 0..1);
            }
            Vec::new()
        })?;
        Ok((w, h, rgba))
    }

    /// 离屏画一帧并读回 RGBA8：`record` 往 encoder 里录制（目标纹理是 `view`，格式 [`VizGpu::target_format`]），
    /// 返回需要先提交的命令（egui-wgpu `update_buffers` 的结果）。
    pub fn render_offscreen(
        &self,
        [w, h]: [u32; 2],
        _clear: [u8; 4],
        record: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView) -> Vec<wgpu::CommandBuffer>,
    ) -> Result<Vec<u8>, String> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vizgpu offscreen"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let row = (w * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vizgpu readback"),
            size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vizgpu offscreen"),
            });
        let before = record(&mut encoder, &view);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue
            .submit(before.into_iter().chain([encoder.finish()]));
        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("poll: {e}"))?;
        rx.recv()
            .map_err(|e| format!("map_async: {e}"))?
            .map_err(|e| format!("map_async: {e}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("get_mapped_range: {e}"))?;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let start = (y * row) as usize;
            out.extend_from_slice(&data[start..start + (w * 4) as usize]);
        }
        drop(data);
        readback.unmap();
        if matches!(
            self.target_format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for px in out.chunks_exact_mut(4) {
                px.swap(0, 2);
            }
        }
        Ok(out)
    }
}

/// 开一个清成 `clear`（不预乘的 sRGB）的渲染 pass。
pub fn clear_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    clear: [u8; 4],
) -> wgpu::RenderPass<'e> {
    let c = clear.map(|v| f64::from(v) / 255.0);
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("vizgpu offscreen"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: c[0] * c[3],
                    g: c[1] * c[3],
                    b: c[2] * c[3],
                    a: c[3],
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}
