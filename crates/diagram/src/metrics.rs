//! 布局度量：后端的文字度量（[`Metrics`]，来自 vizshape）加上间距与形状尺寸（[`LayoutMetrics`]）。
//! 布局只通过它知道"一段文字多宽、一个形状要多大、间距多少"，所以同一份布局代码既能按字符格
//! （终端，[`CellLayout`]）也能按像素（GUI，[`PixelMetrics`] / [`Measured`]）排。

use crate::geom::{Font, Symbol};
use crate::text::{Label, display_width};
use vizshape::style::FontRoles;

pub use vizshape::metrics::{Metrics, Size};

/// 节点的外框尺寸与文字区域（相对外框左上角）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NodeBox {
    /// 外框尺寸。
    pub size: Size,
    /// 文字区域左上角相对外框的偏移。
    pub text_dx: f64,
    /// 同上，纵向。
    pub text_dy: f64,
    /// 文字区域尺寸。
    pub text: Size,
}

/// 间距参数（单位同 [`Metrics`]）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// 坐标是否对齐到整数格（字符格后端）。
    pub grid: bool,
    /// 上下方向（TB/BT）同层相邻节点的最小横向间距。
    pub node_sep_tb: f64,
    /// 左右方向（LR/RL）同层相邻节点的最小纵向间距。
    pub node_sep_lr: f64,
    /// 同层里涉及长边虚拟节点的最小间距（TB/BT）。
    pub dummy_sep_tb: f64,
    /// 同上（LR/RL）。
    pub dummy_sep_lr: f64,
    /// 上下方向相邻两层之间的最小间隔。
    pub rank_gap_tb: f64,
    /// 左右方向相邻两层之间的最小间隔。
    pub rank_gap_lr: f64,
    /// 通道里相邻两条横向（TB）走线的间隔。
    pub track_sep_tb: f64,
    /// 同上，左右方向的竖向走线。
    pub track_sep_lr: f64,
    /// 箭头前预留的长度（TB）。
    pub arrow_tb: f64,
    /// 同上（LR）。
    pub arrow_lr: f64,
    /// 同一条边框上相邻两个连接点的最小距离。
    pub port_sep: f64,
    /// 边标签四周留白（横向）。
    pub edge_label_pad_x: f64,
    /// 边标签四周留白（纵向）。
    pub edge_label_pad_y: f64,
    /// 子图左右与底部的内边距（含边框）。
    pub cluster_pad: f64,
    /// 子图顶部内边距（含边框与标题）。
    pub cluster_pad_top: f64,
    /// 子图标题画在上边框上（终端）而不是框内（GUI）。
    pub cluster_title_on_border: bool,
    /// 自环在节点旁边占的宽度。
    pub self_loop: f64,
    /// 序列图：相邻参与者框之间的最小间隔。
    pub actor_gap: f64,
    /// 序列图：参与者框的左右内边距（含边框）。
    pub actor_pad_x: f64,
    /// 序列图：参与者框的上下内边距（含边框）。
    pub actor_pad_y: f64,
    /// 序列图：两个相邻事件之间的纵向间隔。
    pub msg_gap: f64,
    /// 序列图：消息箭头线本身占的高度。
    pub msg_line: f64,
    /// 序列图：自消息的环宽。
    pub self_msg_w: f64,
    /// 序列图：自消息的环高。
    pub self_msg_h: f64,
    /// 序列图：激活条宽度。
    pub activation_w: f64,
    /// 序列图：便签内边距（含边框）。
    pub note_pad_x: f64,
    /// 同上，纵向。
    pub note_pad_y: f64,
    /// 序列图：片段框相对内容的内边距。
    pub frag_pad: f64,
    /// 序列图：片段标题行高度（含上边框）。
    pub frag_header: f64,
    /// 序列图：生命线超出最后一个事件的长度。
    pub lifeline_tail: f64,
    /// 标题与图之间的间隔。
    pub title_gap: f64,
    /// 序列图参与者框的最小宽度（mermaid `sequence.width`，0 表示按文字）。
    pub actor_min_w: f64,
    /// 序列图参与者框的最小高度（mermaid `sequence.height`）。
    pub actor_min_h: f64,
}

/// 布局用的度量：后端的文字度量（[`Metrics`]）加上这一种单位下的间距与形状内边距。
pub trait LayoutMetrics: Metrics {
    /// 间距参数。
    fn spacing(&self) -> &Spacing;
    /// 节点外框：给定文字尺寸，返回外框尺寸与文字区域。
    fn node_box(&self, shape: Symbol, text: Size) -> NodeBox;
    /// 这一种单位下正文、小字、标题的字号（主题的字号角色）。布局按角色取字号写进几何。
    ///
    /// 示例：`PixelMetrics::new(16.0).fonts()` -> 16 / 13.76 / 20.8 px；字符格 -> 1 / 0.86 / 1.3（格里字号不影响宽度）。
    fn fonts(&self) -> FontRoles;
}

/// 字符格布局：1 单位 = 1 列 / 1 行，文字由 `text`（终端后端的字符格度量）量，框按字符格画法留边。
#[derive(Clone)]
pub struct CellLayout<'a> {
    /// 量文字（终端：Unicode 显示宽度，行高 1）。
    text: &'a dyn Metrics,
    /// 间距参数。
    spacing: Spacing,
    /// 节点内文字左右留白（不含边框）。
    pad_x: f64,
}

impl<'a> CellLayout<'a> {
    /// 舒展的间距。
    ///
    /// 示例：`comfortable(&termdiagram::CellMetrics)` -> 4 个字符宽的标签放进 8 × 3 的框。
    pub fn comfortable(text: &'a dyn Metrics) -> CellLayout<'a> {
        CellLayout {
            text,
            spacing: Spacing {
                grid: true,
                node_sep_tb: 4.0,
                node_sep_lr: 1.0,
                dummy_sep_tb: 2.0,
                dummy_sep_lr: 1.0,
                rank_gap_tb: 3.0,
                rank_gap_lr: 6.0,
                track_sep_tb: 1.0,
                track_sep_lr: 1.0,
                arrow_tb: 1.0,
                arrow_lr: 1.0,
                port_sep: 2.0,
                edge_label_pad_x: 1.0,
                edge_label_pad_y: 0.0,
                cluster_pad: 2.0,
                cluster_pad_top: 2.0,
                cluster_title_on_border: true,
                self_loop: 3.0,
                actor_gap: 4.0,
                actor_pad_x: 2.0,
                actor_pad_y: 1.0,
                msg_gap: 1.0,
                msg_line: 1.0,
                self_msg_w: 4.0,
                self_msg_h: 2.0,
                activation_w: 1.0,
                note_pad_x: 2.0,
                note_pad_y: 1.0,
                frag_pad: 2.0,
                frag_header: 1.0,
                lifeline_tail: 1.0,
                title_gap: 1.0,
                actor_min_w: 0.0,
                actor_min_h: 0.0,
            },
            pad_x: 1.0,
        }
    }

    /// 紧凑的间距（终端放不下时用）。
    ///
    /// 示例：`compact(&CellMetrics)` -> 同层节点间距 2 列（舒展时 4 列）。
    pub fn compact(text: &'a dyn Metrics) -> CellLayout<'a> {
        let mut m = CellLayout::comfortable(text);
        let s = &mut m.spacing;
        s.node_sep_tb = 2.0;
        s.dummy_sep_tb = 1.0;
        s.rank_gap_tb = 2.0;
        s.rank_gap_lr = 4.0;
        s.cluster_pad = 1.0;
        s.actor_gap = 2.0;
        s.actor_pad_x = 1.0;
        s.note_pad_x = 1.0;
        s.frag_pad = 1.0;
        s.self_msg_w = 3.0;
        s.msg_gap = 0.0;
        m
    }

    /// 改间距。
    pub fn spacing_mut(&mut self) -> &mut Spacing {
        &mut self.spacing
    }
}

impl Metrics for CellLayout<'_> {
    fn text_width(&self, text: &str, font: Font) -> f64 {
        self.text.text_width(text, font)
    }

    fn line_height(&self, font: Font) -> f64 {
        self.text.line_height(font)
    }

    fn grid(&self) -> bool {
        self.spacing.grid
    }
}

impl LayoutMetrics for CellLayout<'_> {
    /// 字符格：正文一格（字号只是标记，格里的字宽与行高与字号无关）。
    ///
    /// 示例：-> 正文 1、小字 0.86、标题 1.3。
    fn fonts(&self) -> FontRoles {
        FontRoles::scaled(1.0)
    }

    fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    fn node_box(&self, shape: Symbol, text: Size) -> NodeBox {
        use Symbol::*;
        let (tw, th) = (text.w.ceil(), text.h.max(1.0).ceil());
        let px = self.pad_x;
        let rows = th + 2.0;
        let boxed = |extra_w: f64, extra_h: f64, dx: f64, dy: f64| NodeBox {
            size: Size::new(tw + 2.0 * px + 2.0 + extra_w, rows + extra_h),
            text_dx: 1.0 + px + dx,
            text_dy: 1.0 + dy,
            text: Size::new(tw, th),
        };
        match shape {
            Text => NodeBox {
                size: Size::new(tw.max(1.0), th),
                text_dx: 0.0,
                text_dy: 0.0,
                text: Size::new(tw, th),
            },
            SmallCircle | FilledCircle | FramedCircle | CrossCircle if text.w <= 0.0 => NodeBox {
                size: Size::new(1.0, 1.0),
                text_dx: 0.0,
                text_dy: 0.0,
                text: Size::new(0.0, 0.0),
            },
            Fork => NodeBox {
                size: Size::new((tw + 2.0).max(7.0), 1.0),
                text_dx: 0.0,
                text_dy: 0.0,
                text: Size::new(0.0, 0.0),
            },
            Subroutine => boxed(2.0, 0.0, 1.0, 0.0),
            LinedRect | HorizontalCylinder => boxed(1.0, 0.0, 1.0, 0.0),
            Cylinder | LinedCylinder => boxed(0.0, 1.0, 0.0, 1.0),
            Documents | StackedRect => boxed(1.0, 1.0, 0.0, 1.0),
            Circle | SmallCircle | FilledCircle | FramedCircle | CrossCircle | Stadium => {
                boxed(2.0, 0.0, 1.0, 0.0)
            }
            DoubleCircle => boxed(4.0, 0.0, 2.0, 0.0),
            Asymmetric => boxed(1.0, 0.0, 1.0, 0.0),
            Hexagon | Braces => boxed(2.0, 0.0, 1.0, 0.0),
            Diamond => {
                let half = ((rows - 1.0) / 2.0).floor();
                let w = tw + 2.0 * (half + px);
                NodeBox {
                    size: Size::new(w, rows),
                    text_dx: half + px,
                    text_dy: 1.0,
                    text: Size::new(tw, th),
                }
            }
            LeanRight | LeanLeft | Trapezoid | TrapezoidTop | Triangle | FlippedTriangle => {
                let slant = rows - 1.0;
                NodeBox {
                    size: Size::new(tw + 2.0 * px + 2.0 * slant, rows),
                    text_dx: slant + px,
                    text_dy: 1.0,
                    text: Size::new(tw, th),
                }
            }
            _ => boxed(0.0, 0.0, 0.0, 0.0),
        }
    }
}

/// 换掉间距的度量（配置里的 `nodeSpacing` / `rankSpacing` 等），其余转发给 `inner`。
pub struct WithSpacing<'a> {
    /// 原度量。
    pub inner: &'a dyn LayoutMetrics,
    /// 新间距。
    pub spacing: Spacing,
}

impl Metrics for WithSpacing<'_> {
    fn text_width(&self, text: &str, font: Font) -> f64 {
        self.inner.text_width(text, font)
    }

    fn line_height(&self, font: Font) -> f64 {
        self.inner.line_height(font)
    }

    fn grid(&self) -> bool {
        self.spacing.grid
    }

    fn label_size(&self, label: &Label, font: Font) -> Size {
        self.inner.label_size(label, font)
    }
}

impl LayoutMetrics for WithSpacing<'_> {
    /// 示例：沿用 `inner` 的字号。
    fn fonts(&self) -> FontRoles {
        self.inner.fonts()
    }

    fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    fn node_box(&self, shape: Symbol, text: Size) -> NodeBox {
        self.inner.node_box(shape, text)
    }
}

/// 文字度量换成 `text`（例如 GUI 的真实字形测量），间距与形状内边距沿用 `base`。
///
/// 示例：`Measured { text: &egui_metrics, base: &PixelMetrics::new(16.0), fonts: style.fonts() }` -> 字宽来自 egui，
/// 节点框与间距与 `PixelMetrics` 相同。
pub struct Measured<'a> {
    /// 量文字（字宽、行高）。
    pub text: &'a dyn Metrics,
    /// 间距、形状内边距与是否取整。
    pub base: &'a dyn LayoutMetrics,
    /// 字号角色：取自量文字的一方（egui 外观按 `f32` 换算），不取 `base`。
    /// 为什么不用 `base.fonts()`：`base` 按 `f64` 算 `em × 0.86`，与 egui 绘制、测量用的 `f32` 字号差一个 ulp，
    /// 几何里的字号就与绘制不一致。
    pub fonts: FontRoles,
}

impl Metrics for Measured<'_> {
    fn text_width(&self, text: &str, font: Font) -> f64 {
        self.text.text_width(text, font)
    }

    fn line_height(&self, font: Font) -> f64 {
        self.text.line_height(font)
    }

    fn grid(&self) -> bool {
        self.base.spacing().grid
    }
}

impl LayoutMetrics for Measured<'_> {
    /// 示例：`Measured { fonts: style.fonts(), .. }` -> 量文字那一方（egui 外观）的字号。
    fn fonts(&self) -> FontRoles {
        self.fonts
    }

    fn spacing(&self) -> &Spacing {
        self.base.spacing()
    }

    fn node_box(&self, shape: Symbol, text: Size) -> NodeBox {
        self.base.node_box(shape, text)
    }
}

/// 近似的像素度量：字宽按字号估算（拉丁字母 0.6 em，CJK 1 em）。GUI 后端应换成真实的字形测量，
/// 这里用于测试与没有字体时的预览。
#[derive(Debug, Clone)]
pub struct PixelMetrics {
    /// 正文字号（px）。
    pub font_px: f64,
    spacing: Spacing,
}

impl PixelMetrics {
    /// 按正文字号构造。间距与形状内边距是 mermaid 的默认配置（`flowchart.nodeSpacing` / `rankSpacing` 50、
    /// `padding` 15、`sequence.width` 150 × `height` 65、`actorMargin` 50 ……），按 16px 字号随字号缩放。
    pub fn new(font_px: f64) -> PixelMetrics {
        let k = font_px / 16.0;
        PixelMetrics {
            font_px,
            spacing: Spacing {
                grid: false,
                node_sep_tb: 50.0 * k,
                node_sep_lr: 50.0 * k,
                dummy_sep_tb: 20.0 * k,
                dummy_sep_lr: 20.0 * k,
                rank_gap_tb: 50.0 * k,
                rank_gap_lr: 50.0 * k,
                track_sep_tb: 10.0 * k,
                track_sep_lr: 10.0 * k,
                arrow_tb: 10.0 * k,
                arrow_lr: 10.0 * k,
                port_sep: 12.0 * k,
                edge_label_pad_x: 4.0 * k,
                edge_label_pad_y: 2.0 * k,
                cluster_pad: 30.0 * k,
                cluster_pad_top: 48.0 * k,
                cluster_title_on_border: false,
                self_loop: 24.0 * k,
                actor_gap: 50.0 * k,
                actor_pad_x: 16.0 * k,
                actor_pad_y: 12.0 * k,
                msg_gap: 20.0 * k,
                msg_line: 10.0 * k,
                self_msg_w: 30.0 * k,
                self_msg_h: 24.0 * k,
                activation_w: 10.0 * k,
                note_pad_x: 10.0 * k,
                note_pad_y: 10.0 * k,
                frag_pad: 10.0 * k,
                frag_header: 24.0 * k,
                lifeline_tail: 20.0 * k,
                title_gap: 16.0 * k,
                actor_min_w: 150.0 * k,
                actor_min_h: 65.0 * k,
            },
        }
    }

    /// 改间距。
    pub fn spacing_mut(&mut self) -> &mut Spacing {
        &mut self.spacing
    }

    /// 字号（px）：几何里的字号就是像素，档位已在 [`LayoutMetrics::fonts`] 换算过。
    ///
    /// 示例：`Font::regular(FontSize::px(13.76))` -> 13.76。
    fn em(&self, font: Font) -> f64 {
        font.size.get()
    }
}

impl Metrics for PixelMetrics {
    fn text_width(&self, text: &str, font: Font) -> f64 {
        let em = self.em(font);
        let cells = display_width(text) as f64;
        cells * em * if font.bold { 0.62 } else { 0.56 }
    }

    fn line_height(&self, font: Font) -> f64 {
        (self.em(font) * 1.5).round()
    }

    fn grid(&self) -> bool {
        self.spacing.grid
    }
}

impl LayoutMetrics for PixelMetrics {
    /// 示例：`PixelMetrics::new(16.0).fonts()` -> 16 / 13.76 / 20.8（`f64` 换算，与迁移前的档位一致）。
    fn fonts(&self) -> FontRoles {
        FontRoles::scaled(self.font_px)
    }

    fn spacing(&self) -> &Spacing {
        &self.spacing
    }

    fn node_box(&self, shape: Symbol, text: Size) -> NodeBox {
        use Symbol::*;
        // mermaid（classic look）各形状的尺寸：p 是 `flowchart.padding`（15px）。
        let k = self.font_px / 16.0;
        let p = 15.0 * k;
        let (tw, th) = (
            text.w,
            text.h
                .max(self.line_height(Font::regular(self.fonts().normal))),
        );
        let plain = |w: f64, h: f64| NodeBox {
            size: Size::new(w, h),
            text_dx: (w - tw) / 2.0,
            text_dy: (h - th) / 2.0,
            text: Size::new(tw, th),
        };
        // 矮形状（体育场、六边形、平行四边形……）只加一份 p 的高度。
        let short = th + p;
        match shape {
            Text => plain(tw, th),
            SmallCircle | FilledCircle | FramedCircle | CrossCircle if text.w <= 0.0 => {
                plain(14.0 * k, 14.0 * k)
            }
            Fork => plain((tw + 2.0 * p).max(70.0 * k), 10.0 * k),
            Circle | SmallCircle | FilledCircle | FramedCircle | CrossCircle => {
                let d = tw.max(th) + p;
                plain(d, d)
            }
            DoubleCircle => {
                let d = tw.max(th) + 2.0 * p;
                plain(d, d)
            }
            Diamond => {
                let s = tw + th + 2.0 * p;
                plain(s, s)
            }
            Hexagon => plain(tw + short / 2.0 + p, short),
            LeanRight | LeanLeft | Trapezoid | TrapezoidTop => plain(tw + short + p, short),
            Asymmetric | Stadium => plain(tw + short / 4.0 + p, short),
            Subroutine => plain(tw + p + 16.0 * k, short),
            Triangle | FlippedTriangle => plain((tw + 2.0 * p) * 1.6, (th + 2.0 * p) * 1.4),
            Cylinder | LinedCylinder => {
                let w = tw + p;
                let ry = (w / 2.0) / (2.5 + w / 50.0);
                plain(w, th + p + 2.0 * ry)
            }
            HorizontalCylinder => plain(tw + 2.0 * p + 12.0 * k, th + 2.0 * p),
            Round => plain(tw + 2.0 * p, th + 2.0 * p),
            Documents | StackedRect => plain(tw + 4.0 * p + 8.0 * k, th + 2.0 * p + 8.0 * k),
            Document | LinedDocument | TaggedDocument => {
                plain(tw + 4.0 * p, th + 2.0 * p + 8.0 * k)
            }
            _ => plain(tw + 4.0 * p, th + 2.0 * p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use termdiagram::CellMetrics;

    #[test]
    fn cell_boxes_leave_room_for_text_inside_borders() {
        let m = CellLayout::comfortable(&CellMetrics);
        let b = m.node_box(Symbol::Rect, Size::new(4.0, 1.0));
        assert_eq!(b.size, Size::new(8.0, 3.0));
        assert_eq!((b.text_dx, b.text_dy), (2.0, 1.0));
        let d = m.node_box(Symbol::Diamond, Size::new(4.0, 1.0));
        assert_eq!(d.size, Size::new(8.0, 3.0));
        let c = m.node_box(Symbol::Cylinder, Size::new(4.0, 1.0));
        assert_eq!(c.size.h, 4.0);
        assert_eq!(c.text_dy, 2.0);
    }

    #[test]
    fn cjk_counts_two_columns() {
        let m = CellLayout::comfortable(&CellMetrics);
        assert_eq!(m.text_width("你好a", Font::regular(m.fonts().normal)), 5.0);
    }
}
