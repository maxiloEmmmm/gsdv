//! 离屏效果的纹理原语：可分离高斯模糊的两张目标纹理（[`BlurTargets`]：内容画进 A，横向 A → B，纵向 B → A，
//! 合成从 A 取样；`blur.wgsl` / `composite.wgsl`）、画进它们的 pass（[`target_pass`]）、块的装箱（[`shelf_pack`]）。
//! 解析式阴影（`shadows.wgsl`，[`crate::instance::ShadowInstance`]）不需要离屏，直接画。
//!
//! 哪些元素要离屏、块怎么分、共用哪些块由画家决定（eguichart 的效果图集按 G2 的阴影 / 透明组分组，
//! `eguichart::gpu::scene` 的 `effects.rs`）。目标纹理可以登记进共用预算（[`crate::cache::Evictable`]）。

#[cfg(test)]
#[path = "effects_test.rs"]
mod tests;

/// 模糊目标：纹理 A、B 与它们的 bind group。画家可在预算回收时整个丢掉，下次要画之前按同样的尺寸重新分配、重画。
#[derive(Clone)]
pub struct BlurTargets {
    /// 纹理 A（内容、纵向模糊的目标；合成从它取样）。
    pub a: wgpu::Texture,
    /// A 的视图。
    pub a_view: wgpu::TextureView,
    /// B 的视图（横向模糊的目标）。
    pub b_view: wgpu::TextureView,
    /// 纹理 A 的 bind group（合成、纵向模糊取样）。
    pub a_bind: wgpu::BindGroup,
    /// 纹理 B 的 bind group（纵向模糊取样）。
    pub b_bind: wgpu::BindGroup,
    /// 纹理 B（只为持有）。
    pub _b: wgpu::Texture,
}

impl BlurTargets {
    /// 分配 `size` 大小的 A、B 两张纹理与它们的 bind group。
    ///
    /// 例：`BlurTargets::new(device, [512, 256], Bgra8Unorm, layout, sampler)` → 两张 512×256 的纹理（共 1 MiB）。
    pub fn new(
        device: &wgpu::Device,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> BlurTargets {
        let texture = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let a = texture("vizgpu fx atlas A");
        let b = texture("vizgpu fx atlas B");
        let a_view = a.create_view(&Default::default());
        let b_view = b.create_view(&Default::default());
        let bind = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vizgpu fx atlas"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        BlurTargets {
            a_bind: bind(&a_view),
            b_bind: bind(&b_view),
            a,
            a_view,
            b_view,
            _b: b,
        }
    }

    /// 录两遍可分离高斯模糊：横向 A → B（清空 B），纵向 B → A（保留 A 里模糊块以外的内容）。`pipeline` 是
    /// [`crate::PipelineKind::Blur`]，`view` 是目标尺寸的视图 bind group，`h` / `v` 是两个方向的
    /// [`crate::instance::BlurInstance`] buffer（各 `count` 个）。
    ///
    /// 例：`t.blur(encoder, &gpu.pipeline(Blur), &view, Some(&h), Some(&v), 3)` → 3 个块的阴影模糊好留在 A 里。
    pub fn blur(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        view: &wgpu::BindGroup,
        h: Option<&wgpu::Buffer>,
        v: Option<&wgpu::Buffer>,
        count: u32,
    ) {
        {
            let mut pass = target_pass(encoder, "vizgpu blur h", &self.b_view, true);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &self.a_bind, &[]);
            if let Some(b) = h {
                pass.set_vertex_buffer(0, b.slice(..));
            }
            pass.draw(0..6, 0..count);
        }
        {
            let mut pass = target_pass(encoder, "vizgpu blur v", &self.a_view, false);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &self.b_bind, &[]);
            if let Some(b) = v {
                pass.set_vertex_buffer(0, b.slice(..));
            }
            pass.draw(0..6, 0..count);
        }
    }
}

/// 开一个画进目标纹理的 pass（`clear`：先清成透明，否则保留原内容）。
///
/// 例：`target_pass(encoder, "content", &t.a_view, true)` → 清空 A 后画内容的 pass。
pub fn target_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    clear: bool,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if clear {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// 架子装箱（行高取该行最高的块，块四周各留 1 像素）；超出 `max` 边长、或让图集面积超过 `max_area` 像素的块
/// 放不下（`None`）。返回每块的左上角与用到的尺寸。
///
/// 例：`shelf_pack(&[[10, 10], [10, 10]], 8192, u64::MAX)` → `([Some([1, 1]), Some([1, 13])], [12, 24])`（宽取面积的平方根 17）。
pub fn shelf_pack(
    sizes: &[[u32; 2]],
    max: u32,
    max_area: u64,
) -> (Vec<Option<[u32; 2]>>, [u32; 2]) {
    let area: u64 = sizes
        .iter()
        .map(|s| u64::from(s[0] + 2) * u64::from(s[1] + 2))
        .sum();
    let width = sizes
        .iter()
        .map(|s| s[0] + 2)
        .max()
        .unwrap_or(1)
        .max((area as f64).sqrt().ceil() as u32)
        .min(max);
    let (mut x, mut y, mut row) = (0u32, 0u32, 0u32);
    let mut used = [1u32, 1u32];
    let mut out = Vec::with_capacity(sizes.len());
    for s in sizes {
        let (w, h) = (s[0] + 2, s[1] + 2);
        if w > width {
            out.push(None);
            continue;
        }
        let (mut cx, mut cy, mut crow) = (x, y, row);
        if cx + w > width {
            cx = 0;
            cy += crow;
            crow = 0;
        }
        if cy + h > max {
            out.push(None);
            continue;
        }
        let next = [used[0].max(cx + w), used[1].max(cy + crow.max(h))];
        if u64::from(next[0]) * u64::from(next[1]) > max_area {
            out.push(None);
            continue;
        }
        out.push(Some([cx + 1, cy + 1]));
        (x, y, row) = (cx + w, cy, crow.max(h));
        used = next;
    }
    (out, used)
}
