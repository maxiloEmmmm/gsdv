//! 像素场：密度（过绘严重的散点，每个点计入计数）与 G2 heatmap（点 → 径向模糊 → 色带）。
//!
//! 两者都是"先在物理像素上累积，再逐像素着色"：GPU 后端用加法混合累积进浮点纹理、resolve 着色进层缓存
//! （`gpu::scene`，docs/eguichart-gpu-design.md §2.15）；CPU 路径（没有 GPU 时）在后台线程用这里的
//! [`rasterize`] 算出同样的图像，交给 egui 纹理贴上去。[`rasterize`] 也是 GPU 结果的参照（`gpu_parity`）。
//!
//! **密度**（[`Density`]）：每个点向它圆心所在的物理像素加 1（多类别时同时加类别颜色），着色时取
//! 以像素为中心、半径 [`Density::kernel`] + 0.5 个物理像素的圆盘和（点的覆盖范围，最多 [`MAX_KERNEL`]；归一化分母是
//! 同样半边的方框和的最大值），
//! 按 log（默认）或线性传递函数映射到 [`MIN_ALPHA`]..1 的不透明度；颜色是类别颜色按计数加权的平均。
//! **heatmap**（[`Heat`]）：G2 `HeatmapRenderer` 的移植——每个点画一个径向渐变圆（内半径 `r × (1 − blur)`
//! 处不透明度 1，到 `r` 线性降到 0），乘上点的强度，按 `a + b(1 − a)` 叠加；再按 256 色色带着色，
//! 不透明度取 `opacity`（默认 0.6），`opacity` 为 0 时取强度并夹在 `minOpacity..maxOpacity`。

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, ColorImage, Pos2, Rect, Shape, TextureId, pos2};
use std::sync::Arc;

/// 密度方框核的最大半边（物理像素）：点再大，着色时也只取 (2·4+1)² 个像素的和，GPU resolve 的取样数有界。
pub const MAX_KERNEL: i32 = 4;

/// 计数为 1 的像素的不透明度（log 传递函数下最稀疏处也看得见）。
pub const MIN_ALPHA: f32 = 0.25;

/// 自动切到密度模式的过绘倍数：点的总面积（π (r + 0.5)²，逻辑像素）≥ 绘图区面积的这么多倍。
pub const AUTO_OVERDRAW: f32 = 4.0;

/// 自动切到密度模式的最少点数（少于它时逐点画，保持 G2 外观；GPU 逐点画也不慢）。
pub const AUTO_MIN_POINTS: usize = 100_000;

/// 计数 → 不透明度的传递函数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    /// `ln(1 + c) / ln(1 + max)`（默认：稀疏处与密集处都分得清）。
    Log,
    /// `c / max`。
    Linear,
}

/// 密度场的输入：绘图区里的点（按类别排好序）。
#[derive(Clone, Debug, PartialEq)]
pub struct Density {
    /// 点在 [`Field::rect`] 里的位置（unorm16：`u / 65535` 是相对位置），按类别分段。
    pub pos: Vec<[u16; 2]>,
    /// 每个类别：（这一段的结束下标，颜色（不透明、未预乘））。
    pub classes: Vec<(u32, Color32)>,
    /// 点的半径（逻辑像素；决定着色时方框核的大小）。
    pub radius: f32,
    /// 传递函数。
    pub transfer: Transfer,
    /// 整体不透明度（mark 的 `opacity`、动画）。
    pub opacity: f32,
}

impl Density {
    /// 方框核的半边（物理像素）。
    pub fn kernel(&self, ppp: f32) -> i32 {
        ((self.radius * ppp).round() as i32).clamp(0, MAX_KERNEL)
    }

    /// 只有一个类别（只累积计数）。
    pub fn single(&self) -> bool {
        self.classes.len() <= 1
    }
}

/// G2 heatmap 的输入。
#[derive(Clone, Debug, PartialEq)]
pub struct Heat {
    /// 点的位置（图表局部逻辑像素）。
    pub pts: Vec<[f32; 2]>,
    /// 每个点的强度（0..1，`(v − min) / (max − min)`，至少 0.001）。
    pub alpha: Vec<f32>,
    /// 每个点的半径（逻辑像素）。
    pub radius: Vec<f32>,
    /// 内半径比例（`1 − blur`）。
    pub inner: f32,
    /// 256 色色带（未预乘 RGBA）。
    pub palette: Vec<[u8; 4]>,
    /// 固定不透明度（G2 默认 0.6）；0 时按强度。
    pub opacity: f32,
    /// 按强度时的下限。
    pub min_opacity: f32,
    /// 按强度时的上限。
    pub max_opacity: f32,
    /// 不透明度取色带的 alpha（G2 `useGradientOpacity`）。
    pub gradient_opacity: bool,
}

/// 场的种类。
#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// 密度。
    Density(Density),
    /// heatmap。
    Heat(Heat),
}

/// 一个像素场（[`crate::scene::Sink::field`]）。
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// 场的范围（图表局部逻辑像素；也是裁剪）。
    pub rect: Rect,
    /// 种类与数据。
    pub kind: FieldKind,
}

impl Field {
    /// 点数。
    pub fn len(&self) -> usize {
        match &self.kind {
            FieldKind::Density(d) => d.pos.len(),
            FieldKind::Heat(h) => h.pts.len(),
        }
    }

    /// 没有点。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 场在物理像素上的范围 `[x0, y0, w, h]`（`rect × ppp` 向外取整）。
pub fn grid(rect: Rect, ppp: f32) -> [i32; 4] {
    let x0 = (rect.min.x * ppp).floor() as i32;
    let y0 = (rect.min.y * ppp).floor() as i32;
    let x1 = (rect.max.x * ppp).ceil() as i32;
    let y1 = (rect.max.y * ppp).ceil() as i32;
    [x0, y0, (x1 - x0).max(0), (y1 - y0).max(0)]
}

/// unorm16 相对位置 → 局部逻辑像素（与 GPU 顶点着色器同一个公式）。
pub fn unorm_point(rect: Rect, p: [u16; 2]) -> Pos2 {
    let u = f32::from(p[0]) / 65535.0;
    let v = f32::from(p[1]) / 65535.0;
    pos2(
        rect.min.x + u * rect.width(),
        rect.min.y + v * rect.height(),
    )
}

/// 局部逻辑像素 → unorm16 相对位置；在 `rect` 外（或不是有限数）时 `None`。
pub fn to_unorm(rect: Rect, p: Pos2) -> Option<[u16; 2]> {
    let u = (p.x - rect.min.x) / rect.width();
    let v = (p.y - rect.min.y) / rect.height();
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
        .then(|| [(u * 65535.0).round() as u16, (v * 65535.0).round() as u16])
}

/// 密度累积：每个像素（`grid` 内）的 [r, g, b, 计数]（单类别时只有计数，其余为 0）。
fn density_counts(d: &Density, rect: Rect, ppp: f32, g: [i32; 4]) -> Vec<[f32; 4]> {
    let (w, h) = (g[2] as usize, g[3] as usize);
    let mut acc = vec![[0.0f32; 4]; w * h];
    let single = d.single();
    let mut start = 0usize;
    for &(end, color) in &d.classes {
        let c = [
            f32::from(color.r()) / 255.0,
            f32::from(color.g()) / 255.0,
            f32::from(color.b()) / 255.0,
        ];
        for &p in &d.pos[start..end as usize] {
            let q = unorm_point(rect, p);
            let x = (q.x * ppp).floor() as i32 - g[0];
            let y = (q.y * ppp).floor() as i32 - g[1];
            if x < 0 || y < 0 || x >= g[2] || y >= g[3] {
                continue;
            }
            let a = &mut acc[y as usize * w + x as usize];
            if !single {
                a[0] += c[0];
                a[1] += c[1];
                a[2] += c[2];
            }
            a[3] += 1.0;
        }
        start = end as usize;
    }
    acc
}

/// 方框和（半边 `k`）：先横向、再纵向的滑动和，O(像素)。
fn box_sum(acc: &mut [[f32; 4]], w: usize, h: usize, k: i32) {
    if k <= 0 || w == 0 || h == 0 {
        return;
    }
    let k = k as usize;
    let mut line = vec![[0.0f32; 4]; w.max(h) + 1];
    for y in 0..h {
        let row = &mut acc[y * w..(y + 1) * w];
        for x in 0..w {
            for c in 0..4 {
                line[x + 1][c] = line[x][c] + row[x][c];
            }
        }
        for x in 0..w {
            let (a, b) = (x.saturating_sub(k), (x + k).min(w - 1) + 1);
            for c in 0..4 {
                row[x][c] = line[b][c] - line[a][c];
            }
        }
    }
    for x in 0..w {
        for y in 0..h {
            for c in 0..4 {
                line[y + 1][c] = line[y][c] + acc[y * w + x][c];
            }
        }
        for y in 0..h {
            let (a, b) = (y.saturating_sub(k), (y + k).min(h - 1) + 1);
            for c in 0..4 {
                acc[y * w + x][c] = line[b][c] - line[a][c];
            }
        }
    }
}

/// 圆盘核求和（dx² + dy² ≤ (k + 0.5)²；着色用，孤立的点是圆点）。与 `field.wgsl` 的 `fs_resolve` 相同。
fn disc_sum(acc: &[[f32; 4]], w: usize, h: usize, k: i32) -> Vec<[f32; 4]> {
    if k <= 0 {
        return acc.to_vec();
    }
    let rr = (k as f32 + 0.5) * (k as f32 + 0.5);
    let offsets: Vec<(i32, i32)> = (-k..=k)
        .flat_map(|dy| (-k..=k).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| (dx * dx + dy * dy) as f32 <= rr)
        .collect();
    let mut out = vec![[0.0f32; 4]; w * h];
    for (i, a) in acc.iter().enumerate() {
        if a[3] == 0.0 {
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        // 散射：把这个像素的计数加到核覆盖的像素（与收集等价，只走有计数的像素）。
        for &(dx, dy) in &offsets {
            let (tx, ty) = (x + dx, y + dy);
            if tx >= 0 && ty >= 0 && (tx as usize) < w && (ty as usize) < h {
                let o = &mut out[ty as usize * w + tx as usize];
                for c in 0..4 {
                    o[c] += a[c];
                }
            }
        }
    }
    out
}

/// 归一化分母：最大方框计数（方框和 ≥ 圆盘和，着色后不超过 1；GPU 上由 `cs_max` 算）。
pub fn density_max(d: &Density, rect: Rect, ppp: f32) -> f32 {
    let g = grid(rect, ppp);
    let mut acc = density_counts(d, rect, ppp, g);
    box_sum(&mut acc, g[2] as usize, g[3] as usize, d.kernel(ppp));
    acc.iter().map(|a| a[3]).fold(0.0, f32::max)
}

/// 计数 → 不透明度（[`MIN_ALPHA`]..1，乘 `opacity`）；计数 < 0.5 时 0。与 `density.wgsl` 相同。
pub fn density_alpha(count: f32, max: f32, transfer: Transfer, opacity: f32) -> f32 {
    if count < 0.5 {
        return 0.0;
    }
    let t = if max <= 1.0 {
        1.0
    } else {
        match transfer {
            Transfer::Log => (1.0 + count).ln() / (1.0 + max).ln(),
            Transfer::Linear => count / max,
        }
    };
    (MIN_ALPHA + (1.0 - MIN_ALPHA) * t.clamp(0.0, 1.0)) * opacity.clamp(0.0, 1.0)
}

/// heatmap 的强度累积（每个像素 `a + b(1 − a)`）。
fn heat_alpha(h: &Heat, ppp: f32, g: [i32; 4]) -> Vec<f32> {
    let (w, hh) = (g[2] as usize, g[3] as usize);
    let mut acc = vec![0.0f32; w * hh];
    for ((p, &a0), &r) in h.pts.iter().zip(&h.alpha).zip(&h.radius) {
        let r = r * ppp;
        if r <= 0.0 || !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        let (cx, cy) = (p[0] * ppp - g[0] as f32, p[1] * ppp - g[1] as f32);
        let xa = ((cx - r).floor().max(0.0)) as usize;
        let xb = ((cx + r).ceil().max(0.0) as usize).min(w);
        let ya = ((cy - r).floor().max(0.0)) as usize;
        let yb = ((cy + r).ceil().max(0.0) as usize).min(hh);
        for y in ya..yb {
            for x in xa..xb {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let a = heat_template((dx * dx + dy * dy).sqrt() / r, h.inner) * a0;
                if a > 0.0 {
                    let s = &mut acc[y * w + x];
                    *s = a + *s * (1.0 - a);
                }
            }
        }
    }
    acc
}

/// heatmap 点模板：相对距离 `d`（1 = 半径）处的不透明度。与 `heat.wgsl` 相同。
pub fn heat_template(d: f32, inner: f32) -> f32 {
    if d >= 1.0 {
        0.0
    } else if d <= inner {
        1.0
    } else {
        (1.0 - d) / (1.0 - inner).max(1e-6)
    }
}

/// heatmap 着色：强度 → 预乘颜色。与 `heat.wgsl` 相同。
pub fn heat_color(h: &Heat, a: f32) -> Color32 {
    let idx = (a.clamp(0.0, 1.0) * 255.0).round() as usize;
    if idx == 0 {
        return Color32::TRANSPARENT;
    }
    let c = h.palette.get(idx).copied().unwrap_or([0, 0, 0, 255]);
    let fa = if h.gradient_opacity {
        f32::from(c[3]) / 255.0
    } else if h.opacity > 0.0 {
        h.opacity
    } else {
        (idx as f32 / 255.0).clamp(h.min_opacity, h.max_opacity)
    };
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (fa.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// CPU 光栅化的结果：预乘图像与它覆盖的局部逻辑矩形。
pub struct Raster {
    /// 预乘 RGBA 图像（物理像素）。
    pub image: ColorImage,
    /// 覆盖的矩形（图表局部逻辑像素）。
    pub rect: Rect,
}

/// 在 CPU 上把场算成图像（没有 GPU 时的绘制；GPU 结果的参照）。场为空或范围为空时 `None`。
pub fn rasterize(field: &Field, ppp: f32) -> Option<Raster> {
    let g = grid(field.rect, ppp);
    if g[2] == 0 || g[3] == 0 || field.is_empty() {
        return None;
    }
    let (w, h) = (g[2] as usize, g[3] as usize);
    let pixels: Vec<Color32> = match &field.kind {
        FieldKind::Density(d) => {
            let raw = density_counts(d, field.rect, ppp, g);
            let mut boxed = raw.clone();
            box_sum(&mut boxed, w, h, d.kernel(ppp));
            let max = boxed.iter().map(|a| a[3]).fold(0.0, f32::max);
            drop(boxed);
            let acc = disc_sum(&raw, w, h, d.kernel(ppp));
            let single = d
                .single()
                .then(|| d.classes.first().map_or(Color32::GRAY, |c| c.1));
            acc.iter()
                .map(|a| {
                    let alpha = density_alpha(a[3], max, d.transfer, d.opacity);
                    if alpha <= 0.0 {
                        return Color32::TRANSPARENT;
                    }
                    let rgb = match single {
                        Some(c) => [c.r(), c.g(), c.b()],
                        None => [0, 1, 2].map(|i| ((a[i] / a[3]) * 255.0).round() as u8),
                    };
                    Color32::from_rgba_unmultiplied(
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        (alpha * 255.0).round() as u8,
                    )
                })
                .collect()
        }
        FieldKind::Heat(hm) => heat_alpha(hm, ppp, g)
            .into_iter()
            .map(|a| heat_color(hm, a))
            .collect(),
    };
    let rect = Rect::from_min_max(
        pos2(g[0] as f32 / ppp, g[1] as f32 / ppp),
        pos2((g[0] + g[2]) as f32 / ppp, (g[1] + g[3]) as f32 / ppp),
    );
    Some(Raster {
        image: ColorImage::new([w, h], pixels),
        rect,
    })
}

/// 贴一张纹理到矩形的网格（白色调色，纹理是预乘的）。
pub fn image_shape(texture: TextureId, rect: Rect, tint: Color32) -> Shape {
    let mut mesh = Mesh::with_texture(texture);
    let uv = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for (pos, uv) in corners.into_iter().zip(uv) {
        mesh.vertices.push(Vertex {
            pos,
            uv,
            color: tint,
        });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    Shape::Mesh(Arc::new(mesh))
}

/// 点 mark 的密度模式（`style.density`：`true` 总用、`false` 不用、缺省 / `"auto"` 自动）。
pub fn density_option(opts: &termchart::opts::Opt) -> Option<bool> {
    match opts.get("style").get("density") {
        termchart::opts::Opt::Bool(b) => Some(*b),
        _ => None,
    }
}

/// 传递函数（`style.densityScale`：`"linear"`，缺省 log）。
pub fn transfer_option(opts: &termchart::opts::Opt) -> Transfer {
    match opts.get("style").get("densityScale").str() {
        Some("linear") => Transfer::Linear,
        _ => Transfer::Log,
    }
}

/// 自动阈值：至少 [`AUTO_MIN_POINTS`] 个点，且点的总面积 `n · π (r + 0.5)²` ≥ 绘图区面积的
/// [`AUTO_OVERDRAW`] 倍（逻辑像素；与 ppp 无关）。
pub fn auto_density(n: usize, mean_radius: f32, plot: Rect) -> bool {
    let r = mean_radius.max(0.0) + 0.5;
    n >= AUTO_MIN_POINTS
        && n as f32 * std::f32::consts::PI * r * r >= AUTO_OVERDRAW * plot.area().max(1.0)
}

/// 由 `n` 个点（`item(i)` = 圆心、类别）建密度场：按类别计数排序（O(n)），`rect` 外的点不计。
pub fn density_field(
    rect: Rect,
    n: usize,
    item: impl Fn(usize) -> (Pos2, usize),
    colors: &[Color32],
    radius: f32,
    transfer: Transfer,
    opacity: f32,
) -> Field {
    let k = colors.len().max(1);
    let mut count = vec![0u32; k];
    for i in 0..n {
        let (p, c) = item(i);
        if to_unorm(rect, p).is_some() {
            count[c.min(k - 1)] += 1;
        }
    }
    let mut next: Vec<u32> = count
        .iter()
        .scan(0u32, |acc, &c| {
            let start = *acc;
            *acc += c;
            Some(start)
        })
        .collect();
    let total: u32 = count.iter().sum();
    let mut pos = vec![[0u16; 2]; total as usize];
    for i in 0..n {
        let (p, c) = item(i);
        if let Some(u) = to_unorm(rect, p) {
            let slot = &mut next[c.min(k - 1)];
            pos[*slot as usize] = u;
            *slot += 1;
        }
    }
    let classes = next
        .iter()
        .zip(&count)
        .enumerate()
        .filter(|(_, (_, c))| **c > 0)
        .map(|(i, (&end, _))| {
            let [r, g, b, _] = colors
                .get(i)
                .copied()
                .unwrap_or(Color32::GRAY)
                .to_srgba_unmultiplied();
            (end, Color32::from_rgb(r, g, b))
        })
        .collect();
    Field {
        rect,
        kind: FieldKind::Density(Density {
            pos,
            classes,
            radius,
            transfer,
            opacity,
        }),
    }
}

/// G2 heatmap 的场（[`crate::shape`] 的 `heatmap`）：`el.norm` 后半是每点的（强度，半径 / 1000）。
pub fn heatmap_field(
    el: &termchart::model::Element,
    opts: &termchart::opts::Opt,
    plot: Rect,
) -> Option<Field> {
    let n = el.norm.len() / 2;
    if n == 0 || el.points.len() < n {
        return None;
    }
    let style = opts.get("style");
    let num = |k: &str| style.get(k).num();
    let stops = termchart::mark::heatmap_gradient(style.get("gradient"));
    let palette = (0..256)
        .map(|i| {
            let c = termchart::mark::heatmap_gradient_at(&stops, (i as f64 + 0.5) / 256.0);
            [c.0, c.1, c.2, 255]
        })
        .collect();
    let blur = num("blur").unwrap_or(0.85).clamp(0.0, 1.0) as f32;
    let mut heat = Heat {
        pts: Vec::with_capacity(n),
        alpha: Vec::with_capacity(n),
        radius: Vec::with_capacity(n),
        inner: 1.0 - blur,
        palette,
        opacity: num("opacity").unwrap_or(0.6).clamp(0.0, 1.0) as f32,
        min_opacity: num("minOpacity").unwrap_or(0.0).clamp(0.0, 1.0) as f32,
        max_opacity: num("maxOpacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
        gradient_opacity: matches!(
            style.get("useGradientOpacity"),
            termchart::opts::Opt::Bool(true)
        ),
    };
    for k in 0..n {
        let (x, y) = el.points[k];
        let (t, r) = el.norm[n + k];
        // termchart 的 heatmap 几何把半径 / 1000 存进归一化点（`RADIUS_SCALE`）。
        let r = (r * 1000.0) as f32;
        if !x.is_finite() || !y.is_finite() || r.is_nan() || r <= 0.0 {
            continue;
        }
        heat.pts.push([x as f32, y as f32]);
        heat.alpha.push((t as f32).max(0.001));
        heat.radius.push(r);
    }
    Some(Field {
        rect: plot,
        kind: FieldKind::Heat(heat),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn density(points: &[(f32, f32)], classes: Vec<(u32, Color32)>) -> Field {
        let rect = Rect::from_min_max(pos2(10.0, 10.0), pos2(110.0, 60.0));
        Field {
            rect,
            kind: FieldKind::Density(Density {
                pos: points
                    .iter()
                    .filter_map(|&(x, y)| to_unorm(rect, pos2(x, y)))
                    .collect(),
                classes,
                radius: 1.0,
                transfer: Transfer::Log,
                opacity: 1.0,
            }),
        }
    }

    #[test]
    fn density_counts_every_point_and_spreads_by_the_kernel() {
        let pts: Vec<(f32, f32)> = (0..100).map(|_| (50.25, 30.25)).collect();
        let f = density(&pts, vec![(100, Color32::from_rgb(20, 40, 200))]);
        let FieldKind::Density(d) = &f.kind else {
            unreachable!()
        };
        // ppp 2：核半边 2 px，最大方框计数就是全部 100 个点。
        assert_eq!(density_max(d, f.rect, 2.0), 100.0);
        let r = rasterize(&f, 2.0).unwrap();
        assert_eq!(r.image.size, [200, 100]);
        // 点在 (100.5, 60.5) 物理像素 → 网格 (80, 40)；核内都不透明（单点 = 最大），核外透明。
        let at = |x: usize, y: usize| r.image.pixels[y * 200 + x];
        assert_eq!(at(80, 40).a(), 255);
        assert_eq!(at(82, 40).a(), 255);
        assert_eq!(at(81, 41).a(), 255);
        // 圆盘核：角上（2, 2）在半径 2.5 之外。
        assert_eq!(at(82, 42).a(), 0);
        assert_eq!(at(83, 40).a(), 0);
        assert_eq!(at(80, 37).a(), 0);
    }

    #[test]
    fn density_mixes_class_colors_by_count() {
        let mut pts: Vec<(f32, f32)> = (0..30).map(|_| (20.25, 20.25)).collect();
        pts.extend((0..10).map(|_| (20.25, 20.25)));
        let f = density(
            &pts,
            vec![
                (30, Color32::from_rgb(255, 0, 0)),
                (40, Color32::from_rgb(0, 0, 255)),
            ],
        );
        let r = rasterize(&f, 1.0).unwrap();
        let c = r.image.pixels[10 * 100 + 10];
        assert_eq!(c.a(), 255);
        // 预乘、不透明：红 3/4、蓝 1/4。
        assert_eq!((c.r(), c.g(), c.b()), (191, 0, 64));
    }

    #[test]
    fn log_transfer_keeps_single_points_visible() {
        let a1 = density_alpha(1.0, 10_000.0, Transfer::Log, 1.0);
        let lin = density_alpha(1.0, 10_000.0, Transfer::Linear, 1.0);
        assert!(a1 > MIN_ALPHA + 0.05 && a1 < 0.4, "{a1}");
        assert!((lin - MIN_ALPHA).abs() < 1e-3);
        assert_eq!(density_alpha(10_000.0, 10_000.0, Transfer::Log, 1.0), 1.0);
        assert_eq!(density_alpha(0.0, 10.0, Transfer::Log, 1.0), 0.0);
    }

    #[test]
    fn heat_template_matches_g2_radial_gradient() {
        assert_eq!(heat_template(0.1, 0.15), 1.0);
        assert!((heat_template(0.575, 0.15) - 0.5).abs() < 1e-6);
        assert_eq!(heat_template(1.0, 0.15), 0.0);
    }
}
