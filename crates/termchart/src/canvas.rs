//! 子像素画布：图元先画到比格子更细的像素网格上，再按格合成为字形和颜色。
//!
//! 每个像素记录一个"颜料"（颜色、优先级、图元）。合成时每格只能有一个前景色和一个背景色，
//! 冲突按优先级解决，同优先级取像素多的、再取后画的（参考 tui-chart 的优先级规则与
//! chafa 的两色量化）。

use crate::color::Rgb;
use crate::raster::{NO_ELEMENT, Raster, Style, attr};

/// 子像素分辨率。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Resolution {
    /// 每格 1 个像素，用背景色填充（热力图、整格色块）。
    Cell,
    /// 每格上下 2 像素，可两色（`▀▄`）。
    HalfBlock,
    /// 每格 2×2，两色（`▘▝▖▗` 等）。
    Quadrant,
    /// 每格 2×3，两色（Unicode 13，需要字体支持）。
    Sextant,
    /// 每格 2×4 点，一个前景色（`⠁`…`⣿`）。
    #[default]
    Braille,
    /// 每格纵向 8 级（`▁`…`█`），柱的端部。
    EighthsV,
    /// 每格横向 8 级（`▏`…`█`），条的端部。
    EighthsH,
}

impl Resolution {
    /// 每格的子像素列数、行数。
    pub fn sub(self) -> (u32, u32) {
        match self {
            Resolution::Cell => (1, 1),
            Resolution::HalfBlock => (1, 2),
            Resolution::Quadrant => (2, 2),
            Resolution::Sextant => (2, 3),
            Resolution::Braille => (2, 4),
            Resolution::EighthsV => (1, 8),
            Resolution::EighthsH => (8, 1),
        }
    }

    /// 由名字解析（spec 里的 `terminal.resolution`）。
    pub fn parse(name: &str) -> Option<Resolution> {
        Some(match name {
            "cell" => Resolution::Cell,
            "halfblock" | "half" => Resolution::HalfBlock,
            "quadrant" => Resolution::Quadrant,
            "sextant" => Resolution::Sextant,
            "braille" => Resolution::Braille,
            "eighths" | "eighthsV" => Resolution::EighthsV,
            "eighthsH" => Resolution::EighthsH,
            _ => return None,
        })
    }
}

/// 一种颜料。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    /// 颜色。
    pub color: Rgb,
    /// 优先级：越大越在上层。
    pub priority: u16,
    /// 图元 id（命中测试用），没有时为 [`NO_ELEMENT`]。
    pub element: u32,
}

/// 子像素画布，覆盖一块整格矩形。
#[derive(Debug, Clone, Default)]
pub struct Canvas {
    resolution: Resolution,
    cols: u32,
    rows: u32,
    sx: u32,
    sy: u32,
    /// 每像素的颜料下标 + 1，0 表示空。
    pixels: Vec<u32>,
    paints: Vec<Paint>,
    /// 当前颜料（画图元前设置）。
    current: u32,
}

impl Canvas {
    /// 覆盖 `cols × rows` 格。
    pub fn new(resolution: Resolution, cols: u32, rows: u32) -> Canvas {
        let mut canvas = Canvas::default();
        canvas.reset(resolution, cols, rows);
        canvas
    }

    /// 重置，复用内存。
    pub fn reset(&mut self, resolution: Resolution, cols: u32, rows: u32) {
        let (sx, sy) = resolution.sub();
        self.resolution = resolution;
        self.cols = cols;
        self.rows = rows;
        self.sx = sx;
        self.sy = sy;
        self.pixels.clear();
        self.pixels.resize((cols * sx * rows * sy) as usize, 0);
        self.paints.clear();
        self.current = 0;
    }

    /// 分辨率。
    pub fn resolution(&self) -> Resolution {
        self.resolution
    }

    /// 像素宽、高。
    pub fn pixel_size(&self) -> (u32, u32) {
        (self.cols * self.sx, self.rows * self.sy)
    }

    /// 每格子像素数。
    pub fn sub(&self) -> (u32, u32) {
        (self.sx, self.sy)
    }

    /// 设置后续绘制用的颜料。
    pub fn set_paint(&mut self, paint: Paint) {
        if self.paints.last() != Some(&paint) {
            self.paints.push(paint);
        }
        self.current = self.paints.len() as u32;
    }

    /// 画一个像素（像素坐标）。
    pub fn plot(&mut self, x: i64, y: i64) {
        let (w, h) = self.pixel_size();
        if self.current == 0 || x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) {
            return;
        }
        let i = y as usize * w as usize + x as usize;
        let old = self.pixels[i];
        if old == 0
            || self.paints[old as usize - 1].priority
                <= self.paints[self.current as usize - 1].priority
        {
            self.pixels[i] = self.current;
        }
    }

    /// 格坐标（浮点）→ 像素坐标。
    pub fn to_pixel(&self, x: f64, y: f64) -> (f64, f64) {
        (x * f64::from(self.sx), y * f64::from(self.sy))
    }

    /// 画线段（格坐标）。
    pub fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ax, ay) = self.to_pixel(x0, y0);
        let (bx, by) = self.to_pixel(x1, y1);
        if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
            return;
        }
        // 像素中心在 +0.5：取 floor。
        let (mut x, mut y) = (ax.floor() as i64, ay.floor() as i64);
        let (ex, ey) = (bx.floor() as i64, by.floor() as i64);
        let dx = (ex - x).abs();
        let dy = -(ey - y).abs();
        let (stx, sty) = (if x < ex { 1 } else { -1 }, if y < ey { 1 } else { -1 });
        let mut err = dx + dy;
        let limit = (dx - dy + 2) as usize;
        for _ in 0..limit.min(1 << 20) {
            self.plot(x, y);
            if x == ex && y == ey {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += stx;
            }
            if e2 <= dx {
                err += dx;
                y += sty;
            }
        }
    }

    /// 画折线（格坐标）。
    pub fn polyline(&mut self, points: &[(f64, f64)]) {
        if points.len() == 1 {
            let (x, y) = self.to_pixel(points[0].0, points[0].1);
            self.plot(x.floor() as i64, y.floor() as i64);
        }
        for pair in points.windows(2) {
            self.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    }

    /// 填充轴对齐矩形（格坐标，半开区间按像素中心判定）。
    pub fn fill_rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let (ax, ay) = self.to_pixel(x0.min(x1), y0.min(y1));
        let (bx, by) = self.to_pixel(x0.max(x1), y0.max(y1));
        // 每条边各自取整（x.5 一律进位，容差吸收浮点误差）：相邻矩形共用的边两侧取到同一个像素，
        // 既不重叠也不留缝。
        let edge = |v: f64| (v + 0.5 + 1e-7).floor() as i64;
        let (px0, px1) = (edge(ax), edge(bx));
        let (py0, py1) = (edge(ay), edge(by));
        for y in py0..py1 {
            for x in px0..px1 {
                self.plot(x, y);
            }
        }
    }

    /// 填充多边形（格坐标），偶奇规则，按像素中心判定。
    pub fn fill_polygon(&mut self, points: &[(f64, f64)]) {
        if points.len() < 3 {
            self.polyline(points);
            return;
        }
        let pts: Vec<(f64, f64)> = points.iter().map(|&(x, y)| self.to_pixel(x, y)).collect();
        let (h, w) = (self.pixel_size().1 as i64, self.pixel_size().0 as i64);
        let min_y = pts
            .iter()
            .map(|p| p.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as i64;
        let max_y = (pts
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i64)
            .min(h);
        let mut xs: Vec<f64> = Vec::new();
        for y in min_y..max_y {
            let cy = y as f64 + 0.5;
            xs.clear();
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                if (a.1 <= cy && b.1 > cy) || (b.1 <= cy && a.1 > cy) {
                    xs.push(a.0 + (cy - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks(2) {
                if let [l, r] = pair {
                    let start = (l - 0.5).ceil().max(0.0) as i64;
                    let end = ((r - 0.5).floor() as i64).min(w - 1);
                    for x in start..=end {
                        self.plot(x, y);
                    }
                }
            }
        }
    }

    /// 合成到画布：`(x, y)` 是本画布左上角在 `raster` 中的格坐标。
    pub fn composite(&self, raster: &mut Raster, x: i32, y: i32) {
        self.composite_clip(raster, x, y, (0, 0, self.cols as i32, self.rows as i32));
    }

    /// 合成，只写入 `clip`（本画布格坐标：x0, y0, x1, y1，半开）范围内的格。
    pub fn composite_clip(&self, raster: &mut Raster, x: i32, y: i32, clip: (i32, i32, i32, i32)) {
        let mut slots: Vec<u32> = Vec::with_capacity((self.sx * self.sy) as usize);
        let (cx0, cy0) = (clip.0.max(0) as u32, clip.1.max(0) as u32);
        let (cx1, cy1) = (
            clip.2.clamp(0, self.cols as i32) as u32,
            clip.3.clamp(0, self.rows as i32) as u32,
        );
        for row in cy0..cy1 {
            for col in cx0..cx1 {
                slots.clear();
                let mut any = false;
                for sy in 0..self.sy {
                    for sx in 0..self.sx {
                        let px = col * self.sx + sx;
                        let py = row * self.sy + sy;
                        let p = self.pixels[(py * self.cols * self.sx + px) as usize];
                        any |= p != 0;
                        slots.push(p);
                    }
                }
                if !any {
                    continue;
                }
                let (cx, cy) = (x + col as i32, y + row as i32);
                let under = raster.cell_mut(cx, cy).map(|c| c.bg).unwrap_or(None);
                let Some(out) = compose(self.resolution, &slots, &self.paints, under) else {
                    continue;
                };
                raster.put(cx, cy, out.ch, out.style);
                if out.element != NO_ELEMENT {
                    raster.set_hit(cx, cy, out.element);
                }
            }
        }
    }
}

/// 一格的合成结果。
struct Composed {
    ch: char,
    style: Style,
    element: u32,
}

/// 统计格内颜料：按（优先级，像素数，绘制顺序）排序，返回颜料下标 + 1 与像素数。
fn ranked(slots: &[u32], paints: &[Paint]) -> Vec<(u32, u32)> {
    let mut counts: Vec<(u32, u32)> = Vec::with_capacity(4);
    for &p in slots.iter().filter(|&&p| p != 0) {
        let color = paints[p as usize - 1].color;
        match counts
            .iter_mut()
            .find(|(q, _)| paints[*q as usize - 1].color == color)
        {
            Some(entry) => {
                entry.1 += 1;
                // 同色取后画的颜料（命中测试取最上层）。
                entry.0 = entry.0.max(p);
            }
            None => counts.push((p, 1)),
        }
    }
    counts.sort_by(|a, b| {
        let (pa, pb) = (&paints[a.0 as usize - 1], &paints[b.0 as usize - 1]);
        pb.priority
            .cmp(&pa.priority)
            .then(b.1.cmp(&a.1))
            .then(b.0.cmp(&a.0))
    });
    counts
}

fn compose(
    resolution: Resolution,
    slots: &[u32],
    paints: &[Paint],
    under: Option<Rgb>,
) -> Option<Composed> {
    let ranks = ranked(slots, paints);
    let &(top, _) = ranks.first()?;
    let top_paint = paints[top as usize - 1];
    let color_of = |p: u32| (p != 0).then(|| paints[p as usize - 1].color);
    let element = top_paint.element;
    let fg = |ch: char, bg: Option<Rgb>| Composed {
        ch,
        style: Style {
            fg: Some(top_paint.color),
            bg,
            attrs: 0,
        },
        element,
    };
    Some(match resolution {
        // 整格：前景、背景都设成该色。彩色终端里是实心色块，纯文本 / 单色下仍能看到 `█`；
        // 叠在上面的文字保留这个背景色。
        Resolution::Cell => Composed {
            ch: '█',
            style: Style {
                fg: Some(top_paint.color),
                bg: Some(top_paint.color),
                attrs: 0,
            },
            element,
        },
        Resolution::Braille => {
            const BITS: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
            let mut mask = 0u8;
            for (i, &p) in slots.iter().enumerate() {
                if p != 0 {
                    mask |= BITS[i / 2][i % 2];
                }
            }
            fg(char::from_u32(0x2800 + u32::from(mask))?, under)
        }
        Resolution::HalfBlock => {
            let (t, b) = (color_of(slots[0]), color_of(slots[1]));
            match (t, b) {
                (Some(t), Some(b)) if t == b => Composed {
                    ch: '█',
                    style: Style {
                        fg: Some(t),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (Some(t), Some(b)) => Composed {
                    ch: '▀',
                    style: Style {
                        fg: Some(t),
                        bg: Some(b),
                        attrs: 0,
                    },
                    element,
                },
                (Some(t), None) => Composed {
                    ch: '▀',
                    style: Style {
                        fg: Some(t),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (None, Some(b)) => Composed {
                    ch: '▄',
                    style: Style {
                        fg: Some(b),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                },
                (None, None) => return None,
            }
        }
        Resolution::Quadrant | Resolution::Sextant => {
            let (a_color, b_color) = two_colors(&ranks, slots, paints);
            let mut mask = 0u32;
            for (i, &p) in slots.iter().enumerate() {
                if color_of(p) == Some(a_color) {
                    mask |= 1 << i;
                }
            }
            let full = (1u32 << slots.len()) - 1;
            let ch = if resolution == Resolution::Quadrant {
                quadrant_char(mask)
            } else {
                sextant_char(mask)
            };
            if mask == full {
                Composed {
                    ch: '█',
                    style: Style {
                        fg: Some(a_color),
                        bg: under,
                        attrs: 0,
                    },
                    element,
                }
            } else {
                Composed {
                    ch,
                    style: Style {
                        fg: Some(a_color),
                        bg: b_color.or(under),
                        attrs: 0,
                    },
                    element,
                }
            }
        }
        Resolution::EighthsV | Resolution::EighthsH => {
            eighths(resolution, slots, paints, under, element)?
        }
    })
}

/// 两色量化：返回主色和副色（副色为 `None` 表示空像素多于其他颜色）。
fn two_colors(ranks: &[(u32, u32)], slots: &[u32], paints: &[Paint]) -> (Rgb, Option<Rgb>) {
    let a = paints[ranks[0].0 as usize - 1].color;
    let empty = slots.iter().filter(|&&p| p == 0).count() as u32;
    let second = ranks
        .get(1)
        .filter(|r| r.1 >= empty)
        .map(|r| paints[r.0 as usize - 1].color);
    (a, second)
}

fn quadrant_char(mask: u32) -> char {
    // 位：0 左上、1 右上、2 左下、3 右下。
    const CHARS: [char; 16] = [
        ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
    ];
    CHARS[(mask & 15) as usize]
}

fn sextant_char(mask: u32) -> char {
    // 位：0 (0,0) 1 (1,0) 2 (0,1) 3 (1,1) 4 (0,2) 5 (1,2)。U+1FB00 起按掩码 1..=62 排列，跳过 21（▌）和 42（▐）。
    match mask & 63 {
        0 => ' ',
        21 => '▌',
        42 => '▐',
        63 => '█',
        m => {
            let skip = u32::from(m > 21) + u32::from(m > 42);
            char::from_u32(0x1FB00 + m - 1 - skip).unwrap_or('?')
        }
    }
}

/// 八分块：一端连续的一段颜色 + 另一侧颜色。
fn eighths(
    resolution: Resolution,
    slots: &[u32],
    paints: &[Paint],
    under: Option<Rgb>,
    element: u32,
) -> Option<Composed> {
    const LOWER: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    const LEFT: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
    let color_of = |p: u32| (p != 0).then(|| paints[p as usize - 1].color);
    // 统一成"从起始端数"的序列：纵向起始端是底部，横向起始端是左侧。
    let seq: Vec<Option<Rgb>> = match resolution {
        Resolution::EighthsV => slots.iter().rev().map(|&p| color_of(p)).collect(),
        _ => slots.iter().map(|&p| color_of(p)).collect(),
    };
    let glyphs = if resolution == Resolution::EighthsV {
        &LOWER
    } else {
        &LEFT
    };
    let start = seq[0];
    let run = seq.iter().take_while(|&&c| c == start).count();
    let rest = seq[run..].iter().flatten().copied().next();
    let n = seq.len();
    let style = |fg: Option<Rgb>, bg: Option<Rgb>, attrs: u8| Style { fg, bg, attrs };
    Some(match (start, rest) {
        (Some(a), None) if run == n => Composed {
            ch: '█',
            style: style(Some(a), under, 0),
            element,
        },
        (Some(a), rest) => Composed {
            ch: glyphs[run],
            style: style(Some(a), rest.or(under), 0),
            element,
        },
        (None, Some(b)) => {
            // 起始端空，另一端有颜色：用"起始端字形 + 反显"让另一端显示颜色。
            let tail = seq.iter().rev().take_while(|&&c| c == Some(b)).count();
            let head = n - tail;
            match under {
                Some(bg) => Composed {
                    ch: glyphs[head],
                    style: style(Some(bg), Some(b), 0),
                    element,
                },
                None => Composed {
                    ch: glyphs[head],
                    style: style(Some(b), None, attr::REVERSE),
                    element,
                },
            }
        }
        (None, None) => return None,
    })
}

#[cfg(test)]
#[path = "canvas_test.rs"]
mod tests;
