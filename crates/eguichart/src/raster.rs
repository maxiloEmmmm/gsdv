//! CPU 路径的超大图光栅（[`CpuRaster`]：网格超过 [`crate::build::CPU_MESH_BUDGET_BYTES`] 时，后台把稠密图元画进
//! 一张图片，文字仍是矢量）。三角形光栅本身是 `egui_kit::soft_raster::raster_triangle`（离屏 PNG 与 eguidiagram
//! 共用同一份）。

use egui::epaint::Mesh;
use egui::{Color32, ColorImage, Rect, TextureId, pos2};
use egui_kit::soft_raster::raster_triangle;

/// 超大图的 CPU 光栅：图表范围（局部逻辑像素）上的物理像素缓冲。
pub(crate) struct CpuRaster {
    buf: Vec<[f32; 4]>,
    w: usize,
    h: usize,
    ppp: f32,
    /// 覆盖范围（局部逻辑像素，物理像素对齐）。
    pub(crate) area: Rect,
    /// 图片在输出里的位置（第一个被光栅化的网格原来的位置）。
    pub(crate) slot: usize,
}

impl CpuRaster {
    /// `area`（局部逻辑像素）按 `ppp` 的物理像素缓冲，透明底。
    pub(crate) fn new(area: Rect, ppp: f32, slot: usize) -> CpuRaster {
        let g = crate::field::grid(area, ppp);
        let (w, h) = (g[2].max(1) as usize, g[3].max(1) as usize);
        CpuRaster {
            buf: vec![[0.0; 4]; w * h],
            w,
            h,
            ppp,
            area: Rect::from_min_size(
                pos2(g[0] as f32 / ppp, g[1] as f32 / ppp),
                egui::vec2(w as f32 / ppp, h as f32 / ppp),
            ),
            slot,
        }
    }

    /// 画一块无纹理网格（`clip` 是它的裁剪区域，局部逻辑像素）。
    pub(crate) fn draw(&mut self, mesh: &Mesh, clip: Rect) {
        let origin = self.area.min;
        let clip = clip.intersect(self.area);
        if !clip.is_positive() {
            return;
        }
        let clip = Rect::from_min_max(
            pos2(
                (clip.min.x - origin.x) * self.ppp,
                (clip.min.y - origin.y) * self.ppp,
            ),
            pos2(
                (clip.max.x - origin.x) * self.ppp,
                (clip.max.y - origin.y) * self.ppp,
            ),
        );
        let shift = |v: &egui::epaint::Vertex| egui::epaint::Vertex {
            pos: pos2(v.pos.x - origin.x, v.pos.y - origin.y),
            ..*v
        };
        for tri in mesh.indices.chunks_exact(3) {
            let get = |i: u32| mesh.vertices.get(i as usize).map(shift);
            let (Some(a), Some(b), Some(c)) = (get(tri[0]), get(tri[1]), get(tri[2])) else {
                continue;
            };
            raster_triangle(
                &mut self.buf,
                self.w,
                self.h,
                clip,
                [&a, &b, &c],
                None,
                self.ppp,
            );
        }
    }

    /// 结束：预乘图像。
    pub(crate) fn finish(self) -> ColorImage {
        let pixels = self
            .buf
            .iter()
            .map(|p| {
                let q = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                Color32::from_rgba_premultiplied(q[0], q[1], q[2], q[3])
            })
            .collect();
        ColorImage::new([self.w, self.h], pixels)
    }
}

/// 网格是否可以光栅化（无纹理：egui 默认纹理上只用白色 UV 的几何）。
pub(crate) fn plain_mesh(mesh: &Mesh) -> bool {
    mesh.texture_id == TextureId::default()
}
