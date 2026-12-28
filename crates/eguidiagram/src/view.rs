//! 浏览组件：把一张图放进视口，拖动 / 滚轮 / 缩放 / 按键浏览，可选小地图与时序图的冻结表头。
//!
//! 小地图（`vizcomp::minimap`）半透明，且自动隐藏：只在指针靠近它、或刚浏览过（`minimap_hide_after`
//! 秒内）时显示，随后淡出。极端长宽比时是细滚动条，画在视口右 / 下边留出的边槽里（[`bar_gutters`]），
//! 不压在内容上。这样放大浏览时它不会盖住内容。
//!
//! G6 的 `minimap` 插件（[`Options::g6_minimap`]，`vizcomp::minimap_plugin`）换掉上面的浏览小地图：常显、固定尺寸，
//! 画元素的主图形（[`Content::minimap_shapes`]），遮罩是主视图的可见区域。容器与遮罩是盖在图上的两个独立 egui
//! 区域（像 G6 盖在画布上的 DOM）：指针在容器上时图收不到指针事件（不悬停、不点选、不缩放）；拖遮罩平移主视图，
//! 点容器其余地方什么也不做。
//!
//! 分工（见 `docs/vizcomp-design.md`）：状态机在 `vizcomp::pan_zoom`（[`View`] 归宿主所有，`handle` 纯函数），
//! 小地图布局在 `vizcomp::minimap`；这里只做 egui 输入映射（[`input`]）与绘制（[`paint_view_with`]），
//! [`show`] 把两者串成一个控件。
//!
//! 输入（[`input`]）：
//!
//! | 操作 | 条件 | 效果 |
//! |---|---|---|
//! | 拖动 | 指针在图上 | 平移；在小地图上拖动 = 跳到那里 |
//! | 滚轮 / 触控板 | 图有焦点（未聚焦时交给外层页面滚动） | 平移 |
//! | Ctrl/Cmd + 滚轮、捏合 | 指针在图上 | 以指针为中心缩放 |
//! | ← → ↑ ↓ | 有焦点 | 平移 `key_step` |
//! | `+` / `-` | 有焦点 | 以中心缩放一档 |
//! | `0` / `1` | 有焦点 | 适应宽度 / 原尺寸 |
//! | 双击 | — | 适应宽度 ↔ 原尺寸 |
//! | 单击 | — | 在小地图上 = 跳到那里（不取得焦点：键盘留给宿主原来的输入目标） |
//! | 点右上角 `keys` 徽标 | 指针在图上或有焦点时显示 | 进入 / 退出键盘模式（取得 / 让出焦点） |
//! | Esc | 有焦点 | 让出焦点（按键被吃掉，宿主与后面画的控件看不到） |
//!
//! 焦点只经徽标（或 egui 的 Tab 焦点切换）取得：点 / 拖图本身不改焦点，免得点一下图，宿主的终端、编辑区就收不到
//! 按键。
//!
//! ```no_run
//! # fn demo(
//! #     ui: &mut egui::Ui,
//! #     geom: &std::sync::Arc<vizshape::geom::Geometry>,
//! #     state: &mut eguidiagram::view::Browse,
//! #     anim: &mut eguidiagram::cpu_anim::CpuAnim,
//! # ) {
//! let style = eguidiagram::Style::mermaid();
//! eguidiagram::view::show(ui, geom, &style, state, anim, &eguidiagram::view::Options::default());
//! # }
//! ```

use crate::cpu_anim::CpuAnim;
use crate::paint::{Transform, shapes};
use crate::style::Style;
use egui::{Color32, Event, Key, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, vec2};
use egui_kit::helper::keys_badge;
use std::sync::Arc;
use std::time::Instant;
use vizcomp::minimap::{self, Minimap};
use vizcomp::minimap_plugin;
use vizcomp::pan_zoom::{self, Action, Frame, Nav, View};
use vizshape::geom::{self as g, Geometry, Prim, Role};

/// 浏览选项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// 适应宽度时正文的最小字号（pt）：再小就不再缩，改为按可读尺寸显示、平移浏览。
    pub readable_pt: f32,
    /// 视口最大高度（px）；图更高时纵向浏览。
    pub max_height: f32,
    /// A figure at most this much (px) over `max_height` is drawn whole: a window for so little is only
    /// in the way. Example: 24 with a `max_height` of 480 -> one of 500 takes 500, one of 510 takes 480.
    pub slack: f32,
    /// Full screen: the viewport is `max_height` high and starts with the whole figure in it.
    pub whole: bool,
    /// 图四周的留白（内容单位）。
    pub pad: f32,
    /// 手动缩放范围。
    pub min_scale: f32,
    /// 手动缩放上限。
    pub max_scale: f32,
    /// 方向键一次平移的距离（px）。
    pub key_step: f32,
    /// 图比视口大时显示小地图。
    pub minimap: bool,
    /// 小地图选项。
    pub minimap_options: minimap::Options,
    /// 最后一次浏览 / 指针靠近后小地图还显示多久（秒），之后淡出；`0` = 一直显示。
    pub minimap_hide_after: f32,
    /// 指针离小地图多近（px）时显示它。
    pub minimap_near: f32,
    /// 小地图的不透明度（指针在它上面时不透明，便于点准）。
    pub minimap_opacity: f32,
    /// 时序图：参与者行滚出顶部时钉在视口顶部。
    pub frozen_header: bool,
    /// G6 `minimap` 插件：设了就代替浏览小地图（`minimap` 不再起作用）。
    pub g6_minimap: Option<minimap_plugin::Plugin>,
    /// 有焦点时 Tab / Shift+Tab 留给内容（图控件用它们在节点间移光标），不让 egui 拿去切换焦点。
    pub lock_tab: bool,
    /// 图看得见（面板展开、窗口有焦点）。`false` 时循环动效（边流动、呼吸、涟漪）不推进、不要求下一帧；
    /// 过渡也不再要求下一帧（再次可见时直接是结束后的样子）。
    pub visible: bool,
}

impl Default for Options {
    /// 默认：10pt 可读下限、最高 480px、留白 8、缩放 0.1..4、方向键 40px、小地图（浏览后 1.2s 淡出、
    /// 指针 32px 内显示、不透明度 0.7）与冻结表头打开。
    /// 示例：`Options::default().readable_pt` -> `10.0`。
    fn default() -> Self {
        Options {
            readable_pt: 10.0,
            max_height: 480.0,
            slack: 0.0,
            whole: false,
            pad: 8.0,
            min_scale: 0.1,
            max_scale: 4.0,
            key_step: 40.0,
            minimap: true,
            // 滚动条离边 12px：图常放在外层 ScrollArea 里，外层的浮动滚动条占着最右约 10px 的点击区，
            // 贴边的竖条会点不到，也会和页面滚动条挤成并排两根。
            minimap_options: minimap::Options {
                bar_margin: 12.0,
                ..minimap::Options::default()
            },
            minimap_hide_after: 1.2,
            minimap_near: 32.0,
            minimap_opacity: 0.7,
            frozen_header: true,
            g6_minimap: None,
            lock_tab: false,
            visible: true,
        }
    }
}

/// 宿主持有的浏览状态：视图 + 上一帧的几何（换图或改尺寸时据此重新适应）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Browse {
    /// 当前视图（`None` = 还没显示过，第一帧按 [`View::initial`]）。
    pub view: Option<View>,
    /// 上一帧的 `(内容, 视口)` 尺寸；变了就发 [`Nav::Resize`]。
    last: Option<((f64, f64), (f64, f64))>,
    /// 这次拖动是从小地图开始的（拖动 = 在小地图上移动可见区域）。
    minimap_drag: bool,
    /// 小地图最后一次被唤醒的时间（`egui::InputState::time`，秒）：视图变了、指针靠近、在小地图上拖动。
    minimap_active_at: Option<f64>,
}

impl Browse {
    /// The sides at which the picture goes on beyond the viewport as last shown. Example: an 800-point
    /// high figure at the top of 480 -> [BOTTOM]; one that fits -> [].
    pub fn cut_sides(&self) -> Vec<egui::Align2> {
        let (Some(view), Some((content, viewport))) = (self.view, self.last) else {
            return Vec::new();
        };
        let end = |at: f64, size: f64, content: f64| (at + size / view.scale) < content - 1.0;
        let sides = [
            (view.x > 1.0, egui::Align2::LEFT_CENTER),
            (
                end(view.x, viewport.0, content.0),
                egui::Align2::RIGHT_CENTER,
            ),
            (view.y > 1.0, egui::Align2::CENTER_TOP),
            (
                end(view.y, viewport.1, content.1),
                egui::Align2::CENTER_BOTTOM,
            ),
        ];
        let cut = sides.into_iter().filter(|(cut, _)| *cut);
        cut.map(|(_, side)| side).collect()
    }
}

/// 这张图在这些选项下的帧几何（内容含留白）。
///
/// 示例：图 1200×800、`pad 8`、视口 600×480、正文 16px、`readable_pt 10` ->
/// `Frame { content: (1216, 816), viewport: (600, 480), readable: 0.625, .. }`。
pub fn frame(geom: &Geometry, style: &Style, opts: &Options, viewport: (f32, f32)) -> Frame {
    let body = style.font_px(style.fonts().normal).max(1.0);
    Frame {
        content: (
            geom.width + 2.0 * f64::from(opts.pad),
            geom.height + 2.0 * f64::from(opts.pad),
        ),
        viewport: (f64::from(viewport.0), f64::from(viewport.1)),
        min_scale: f64::from(opts.min_scale),
        max_scale: f64::from(opts.max_scale),
        readable: f64::from(opts.readable_pt / body).min(1.0),
        whole: opts.whole,
    }
}

/// 滚动条与内容之间的间隙（px）。
const BAR_GAP: f64 = 4.0;

/// 滚动条模式（[`Minimap::Bars`]）下给滚动条留的边槽 `(右, 下)`（px）：哪个方向有滚动条就在
/// 那一边留 `bar_margin + bar_width + 4`；等比缩略图、不显示小地图或放得下时是 `(0, 0)`。
/// 内容只画在扣掉边槽的视口里（[`Frame`] 的视口也扣掉），滚动条画在边槽里。
///
/// 为什么需要：滚动条离边 `bar_margin`（12px，避开外层 ScrollArea 的浮动滚动条），正好压在视口
/// 最下 / 最右那条内容上；浏览时（滚动条显示的 1.2s 里）长时序图最下面那条消息的标签被横条
/// 划掉（r4 探针 seq-long 放大后的 "response 1"）。缩略图在角上、可以点开，不留边槽。
///
/// 示例：内容 1000×6000、视口 720×480、缩放 1（只有竖条，离边 12、粗 4）-> `(20, 0)`。
pub fn bar_gutters(
    geom: &Geometry,
    style: &Style,
    opts: &Options,
    view: &View,
    viewport: (f32, f32),
) -> (f32, f32) {
    if !browse_minimap(opts) {
        return (0.0, 0.0);
    }
    let fr = frame(geom, style, opts, viewport);
    let Some(Minimap::Bars(b)) = minimap::layout(view, &fr, &opts.minimap_options) else {
        return (0.0, 0.0);
    };
    let g = (opts.minimap_options.bar_margin + opts.minimap_options.bar_width + BAR_GAP) as f32;
    (
        if b.vertical.is_some() { g } else { 0.0 },
        if b.horizontal.is_some() { g } else { 0.0 },
    )
}

/// 浏览自带的小地图开着：`minimap` 打开且没有 G6 minimap 插件（插件代替它）。
///
/// 示例：默认选项 -> `true`；设了 `g6_minimap` -> `false`。
fn browse_minimap(opts: &Options) -> bool {
    opts.minimap && opts.g6_minimap.is_none()
}

/// 小地图布局（相对整个视口的左上角）：`fr` 是扣掉边槽 `gutters` 后的帧，滚动条按它算出后
/// 挪进边槽（竖条右移 `gutters.0`、横条下移 `gutters.1`）；缩略图不动。
///
/// 示例：`fr` 视口 700×480、`gutters (20, 0)`、竖条轨道 x = 684 -> 挪到 x = 704（离整个视口右边 12）。
pub fn minimap_layout(
    view: &View,
    fr: &Frame,
    opts: &Options,
    gutters: (f32, f32),
) -> Option<Minimap> {
    if !browse_minimap(opts) {
        return None;
    }
    let (gx, gy) = (f64::from(gutters.0), f64::from(gutters.1));
    Some(match minimap::layout(view, fr, &opts.minimap_options)? {
        Minimap::Bars(mut b) => {
            if let Some(v) = b.vertical.as_mut() {
                v.track.x += gx;
                v.thumb.x += gx;
            }
            if let Some(h) = b.horizontal.as_mut() {
                h.track.y += gy;
                h.thumb.y += gy;
            }
            Minimap::Bars(b)
        }
        m => m,
    })
}

/// G6 `minimap` 插件这一帧的布局（相对视口左上角）：缩略图适应图本身（不含留白）。没开插件或视口太小时 `None`。
///
/// 示例：图 2000×1000、留白 8、视口 800×600、默认插件 -> 容器 `(560, 440, 240, 160)`、`k = 0.11`。
pub fn g6_minimap_layout(
    geom: &Geometry,
    opts: &Options,
    view: &View,
    fr: &Frame,
) -> Option<minimap_plugin::Layout> {
    let plugin = opts.g6_minimap.as_ref()?;
    let pad = f64::from(opts.pad);
    let bounds = g::Rect::new(pad, pad, geom.width, geom.height);
    minimap_plugin::layout(view, fr, bounds, plugin)
}

/// 视口内的矩形 -> 屏幕矩形（视口左上角在 `origin`）。示例：`(10, 20, 30, 40)`、原点 `(100, 0)` -> `[110, 20] - [140, 60]`。
fn screen_rect(origin: Pos2, r: g::Rect) -> Rect {
    Rect::from_min_size(
        origin + vec2(r.x as f32, r.y as f32),
        vec2(r.w as f32, r.h as f32),
    )
}

/// 底色是不是深色（按亮度）。示例：`#141414` -> `true`；白 -> `false`。
pub(crate) fn is_dark(bg: Color32) -> bool {
    0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b()) < 128.0
}

/// 带不透明度的颜色 -> egui。示例：`(黑, 0.1)` -> `rgba(0, 0, 0, 26)`。
fn color32((c, a): minimap_plugin::Color) -> Color32 {
    Color32::from_rgba_unmultiplied(c.0, c.1, c.2, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// 画 G6 minimap：容器底 → 内容的主图形（[`Content::minimap_shapes`]，裁剪到容器）→ 容器边框 → 遮罩。
/// `origin` 是视口左上角在屏幕上的位置，`bg` 是图的底色（深色主题下没写样式时用它），`main_scale` 是主视图的缩放。
///
/// 示例：默认插件、浅色 -> 白底 `#ddd` 边的 240×160 框，遮罩是 10% 黑的半透明框。
fn paint_g6_minimap(
    painter: &Painter,
    origin: Pos2,
    m: &minimap_plugin::Layout,
    (plugin, pad, bg, main_scale): (&minimap_plugin::Plugin, f64, Color32, f32),
    content: &mut dyn Content,
) {
    let dark = is_dark(bg);
    let bg = vizshape::style::Rgb(bg.r(), bg.g(), bg.b());
    let (cs, ms) = (
        plugin.container_style(dark, bg),
        plugin.mask_style(dark, bg),
    );
    let c = screen_rect(origin, m.rect);
    if let Some(f) = cs.background {
        painter.rect_filled(c, 0.0, color32(f));
    }
    let k = m.k as f32;
    let tf = Transform {
        origin: origin
            + vec2(
                (m.origin.0 + pad * m.k) as f32,
                (m.origin.1 + pad * m.k) as f32,
            ),
        scale: k,
    };
    content.minimap_shapes(
        &painter.with_clip_rect(c.intersect(painter.clip_rect())),
        tf,
        main_scale,
    );
    if let Some((w, col)) = cs.border {
        painter.rect_stroke(
            c,
            0.0,
            Stroke::new(w as f32, color32(col)),
            egui::StrokeKind::Inside,
        );
    }
    let mask = screen_rect(origin, m.mask);
    if let Some(f) = ms.background {
        painter.rect_filled(mask, 0.0, color32(f));
    }
    if let Some((w, col)) = ms.border {
        painter.rect_stroke(
            mask,
            0.0,
            Stroke::new(w as f32, color32(col)),
            egui::StrokeKind::Inside,
        );
    }
}

/// egui 输入 -> 浏览操作。`rect` 是视口在屏幕上的位置，`map` 是这一帧的小地图（有的话）。
/// 只读输入；滚轮与按键是否被吃掉由 [`show`] 按迁移结果决定（放得下时滚轮交给外层）。
///
/// 示例：有焦点时按 → -> `[Nav::Scroll { dx: 40, dy: 0 }]`；指针在 `(rect.min + (100, 50))` 处
/// Ctrl + 滚轮放大 1.1 倍 -> `[Nav::Zoom { factor: 1.1, at: (100, 50) }]`。
pub fn input(
    ui: &Ui,
    response: &Response,
    state: &Browse,
    map: Option<&Minimap>,
    opts: &Options,
) -> Vec<Nav> {
    let rect = response.rect;
    let local = |p: Pos2| (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
    let mut out = Vec::new();
    let focused = response.has_focus();
    let hover = response.hover_pos();
    let on_map = |p: Pos2| map.is_some_and(|m| m.contains(local(p)));
    // 指针：小地图优先。
    if let Some(p) = response.interact_pointer_pos()
        && let Some(m) = map
        && (response.clicked() || (response.dragged() && state.minimap_drag))
        && (on_map(p) || state.minimap_drag)
    {
        let (x, y) = m.to_content(local(p));
        out.push(Nav::Center { x, y });
    } else if response.dragged() && !state.minimap_drag {
        let d = response.drag_delta();
        if d != egui::Vec2::ZERO {
            out.push(Nav::Drag {
                dx: f64::from(d.x),
                dy: f64::from(d.y),
            });
        }
    }
    if response.double_clicked()
        && let Some(p) = response.interact_pointer_pos()
        && !on_map(p)
    {
        out.push(Nav::Toggle { at: local(p) });
    }
    ui.input(|i| {
        if let Some(p) = hover {
            let z = i.zoom_delta();
            if (z - 1.0).abs() > 1e-4 {
                out.push(Nav::Zoom {
                    factor: f64::from(z),
                    at: local(p),
                });
            } else if focused {
                let d = i.smooth_scroll_delta;
                if d != egui::Vec2::ZERO {
                    out.push(Nav::Scroll {
                        dx: f64::from(-d.x),
                        dy: f64::from(-d.y),
                    });
                }
            }
        }
        if !focused {
            return;
        }
        let step = f64::from(opts.key_step);
        for e in &i.events {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                continue;
            };
            // Cmd/Ctrl + 键留给宿主（egui 的界面缩放、快捷键）。
            if modifiers.command || modifiers.ctrl || modifiers.alt {
                continue;
            }
            out.push(match key {
                Key::ArrowLeft => Nav::Scroll { dx: -step, dy: 0.0 },
                Key::ArrowRight => Nav::Scroll { dx: step, dy: 0.0 },
                Key::ArrowUp => Nav::Scroll { dx: 0.0, dy: -step },
                Key::ArrowDown => Nav::Scroll { dx: 0.0, dy: step },
                Key::Plus | Key::Equals => Nav::ZoomStep { zoom_in: true },
                Key::Minus => Nav::ZoomStep { zoom_in: false },
                Key::Num0 => Nav::FitWidth,
                Key::Num1 => Nav::Actual,
                _ => continue,
            });
        }
    });
    out
}

/// 时序图顶部参与者行的内容 y 区间（不含留白）；不是时序图返回 `None`。
///
/// 示例：两个参与者框 `y 0..65` -> `Some((0, 65))`。
pub fn header_band(geom: &Geometry) -> Option<(f64, f64)> {
    let mut band: Option<(f64, f64)> = None;
    for p in &geom.prims {
        if let Prim::Shape { rect, role, .. } | Prim::Text { rect, role, .. } = p
            && matches!(role, Role::Participant { top: true, .. })
        {
            band = Some(match band {
                Some((a, b)) => (a.min(rect.y), b.max(rect.bottom())),
                None => (rect.y, rect.bottom()),
            });
        }
    }
    band
}

/// 小地图上画的内容块（内容坐标，含留白偏移）：节点、参与者、便签的框，消息线的外接框。
///
/// 示例：一个节点 `(0, 0, 100, 40)`、`pad 8` -> `[(8, 8, 100, 40)]`。
pub fn minimap_items(geom: &Geometry, pad: f64) -> Vec<g::Rect> {
    let mut out = Vec::new();
    for p in &geom.prims {
        let rect = match p {
            Prim::Shape {
                rect,
                role: Role::Node(_) | Role::Participant { .. } | Role::Note(_),
                ..
            } => *rect,
            Prim::Path {
                points,
                role: Role::Message(_),
                ..
            } => {
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                for q in points {
                    (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
                }
                g::Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
            _ => continue,
        };
        out.push(g::Rect::new(rect.x + pad, rect.y + pad, rect.w, rect.h));
    }
    out
}

/// 浏览控件里"内容"的画法与额外输入：CPU 形状（[`show`] 的 [`CpuAnim`] 帧），或 GPU 回调与图交互（`gpu`
/// feature 的 `gpu::show_response`、`graph_view`）。浏览本身（视图迁移、小地图、焦点、冻结表头）不变。
pub trait Content {
    /// 画主内容（`tf`：内容坐标 → 屏幕；画家已裁剪到视口）。
    fn paint(&mut self, painter: &Painter, tf: Transform);

    /// 小地图缩略图里的内容块：画了返回 `true`（`thumb` 是缩略图在屏幕上的矩形，`k` 是内容单位 → 像素，
    /// `origin` 是内容原点（含留白）在屏幕上的位置，`alpha` 是小地图的不透明度）；默认 `false`（按
    /// [`minimap_items`] 画矩形）。
    fn minimap(
        &mut self,
        painter: &Painter,
        thumb: Rect,
        origin: Pos2,
        k: f32,
        alpha: f32,
    ) -> bool {
        let _ = (painter, thumb, origin, k, alpha);
        false
    }

    /// G6 minimap 插件的缩略图内容：按 `tf`（内容坐标 → 缩略图；画家已裁剪到容器）画元素的主图形，不画标签。
    /// 缩略图是主视图（缩放 `main_scale`）的等比缩小，线宽也一样（`paint::thumbnail_shapes`）。
    /// 默认不画（只有图控件会开这个插件）。
    fn minimap_shapes(&mut self, painter: &Painter, tf: Transform, main_scale: f32) {
        let _ = (painter, tf, main_scale);
    }

    /// 这一帧的浏览操作（默认原样）：图交互在这里拦下按在元素上的拖动、加上画布平移等。
    fn navs(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        view: &View,
        navs: Vec<Nav>,
    ) -> Vec<Nav> {
        let _ = (ui, response, rect, view);
        navs
    }
}

/// CPU 内容：[`CpuAnim`] 推进并画这一帧（过渡、流动、循环动效）。
struct CpuContent<'a> {
    /// 几何（`Arc` 换了 = 换图，带 `motion` 时过渡）。
    geom: &'a Arc<Geometry>,
    /// 外观。
    style: &'a Style,
    /// 动画时间线。
    anim: &'a mut CpuAnim,
    /// 图看得见（循环动效推进、约下一帧）。
    visible: bool,
}

impl Content for CpuContent<'_> {
    /// 示例：`paint(p, tf)` -> `p.extend(这一帧的形状)`；宿主按 [`CpuAnim::next_wake`] 约下一帧。
    fn paint(&mut self, painter: &Painter, tf: Transform) {
        painter.extend(self.anim.paint(
            painter,
            self.geom,
            self.style,
            tf,
            Instant::now(),
            self.visible,
            &mut |_, _, _| {},
        ));
    }
}

/// 按视图画图：内容（由 `content` 画：CPU 形状或 GPU 回调）、冻结表头、G6 minimap 插件、小地图、焦点框。`rect` 是视口，
/// 画家裁剪到它。
///
/// 为什么冻结表头要单独画一遍：参与者框是普通图元，跟着内容滚走；滚过表头后在视口顶部铺一条底色，
/// 把同一批参与者图元下移 `frozen_offset` 再画一次（横向仍跟着平移），生命线就有名字了。
///
/// 小地图按 `minimap_alpha`（0..1，由 [`show`] 按自动隐藏算出）整体半透明地画；`0` 不画。
/// 滚动条模式下内容只画在扣掉边槽（[`bar_gutters`]）的部分，滚动条在边槽里。
///
/// 示例：`view.y = 200`、表头 `0..65` -> 视口顶部出现参与者行（内容下移 200 画）。
pub fn paint_view_with(
    painter: &Painter,
    rect: Rect,
    geom: &Geometry,
    style: &Style,
    view: &View,
    (opts, focused, minimap_alpha): (&Options, bool, f32),
    content: &mut dyn Content,
) {
    let outer = painter.with_clip_rect(rect);
    let pal = style.palette_for(geom);
    outer.rect_filled(rect, 0.0, pal.bg);
    let gutters = bar_gutters(geom, style, opts, view, (rect.width(), rect.height()));
    let full = rect;
    let rect = Rect::from_min_size(rect.min, rect.size() - vec2(gutters.0, gutters.1));
    let painter = painter.with_clip_rect(rect);
    let s = view.scale as f32;
    let pad = f64::from(opts.pad);
    let tf = Transform {
        origin: rect.min + vec2(((pad - view.x) as f32) * s, ((pad - view.y) as f32) * s),
        scale: s,
    };
    content.paint(&painter, tf);
    if opts.frozen_header
        && let Some((y0, y1)) = header_band(geom)
        && let Some(dy) = pan_zoom::frozen_offset(view, (y0 + pad, y1 + pad))
    {
        let band_h = ((y1 - y0 + pad) as f32) * s;
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), band_h));
        painter.rect_filled(band, 0.0, pal.bg);
        painter.line_segment(
            [band.left_bottom(), band.right_bottom()],
            Stroke::new(1.0, pal.node_stroke.gamma_multiply(0.5)),
        );
        let mut head = Geometry {
            width: geom.width,
            height: geom.height,
            curve: geom.curve,
            theme: geom.theme.clone(),
            theme_variables: geom.theme_variables.clone(),
            ..Geometry::default()
        };
        head.prims = geom
            .prims
            .iter()
            .filter(|p| matches!(p.role(), Role::Participant { top: true, .. }))
            .cloned()
            .collect();
        // 表头贴在视口顶部，再留半个留白。
        head.translate(0.0, dy - pad / 2.0);
        painter.extend(shapes(&painter.with_clip_rect(band), &head, tf, style));
    }
    let frame = frame(geom, style, opts, (rect.width(), rect.height()));
    if let Some(m) = g6_minimap_layout(geom, opts, view, &frame)
        && let Some(plugin) = &opts.g6_minimap
    {
        paint_g6_minimap(&painter, rect.min, &m, (plugin, pad, pal.bg, s), content);
    }
    if minimap_alpha > 0.0
        && let Some(m) = minimap_layout(view, &frame, opts, gutters)
    {
        let mut mini = Geometry {
            width: geom.width,
            height: geom.height,
            ..Geometry::default()
        };
        // 整个视口（含边槽）裁剪：滚动条在边槽里。
        let mut painter = outer.clone();
        painter.multiply_opacity(minimap_alpha);
        let mtf = Transform {
            origin: rect.min,
            scale: 1.0,
        };
        // 内容块：内容自己画（GPU 缩略图贴图）时按"底 → 内容 → 可见区域框"三步画。
        let drew = match m {
            Minimap::Thumbnail(t) => {
                mini.prims = m.shapes(&[]);
                let thumb = Rect::from_min_size(
                    rect.min + vec2(t.rect.x as f32, t.rect.y as f32),
                    vec2(t.rect.w as f32, t.rect.h as f32),
                );
                let first = Geometry {
                    prims: mini.prims[..1.min(mini.prims.len())].to_vec(),
                    ..mini.clone()
                };
                let shown = painter.clone();
                let mut bg = Vec::new();
                crate::paint::shapes_into(&shown, &first, mtf, style, &mut bg, &mut |_, _| {});
                let at = painter.add(Shape::Noop);
                if content.minimap(
                    &painter,
                    thumb,
                    thumb.min + vec2(1.0, 1.0) * (pad as f32 * t.kx as f32),
                    t.kx as f32,
                    minimap_alpha,
                ) {
                    painter.set(at, Shape::Vec(bg));
                    mini.prims.remove(0);
                    true
                } else {
                    painter.set(at, Shape::Noop);
                    false
                }
            }
            Minimap::Bars(_) => false,
        };
        if !drew {
            // 滚动条不画内容块，省掉遍历图元。
            let items = match m {
                Minimap::Thumbnail(_) => minimap_items(geom, pad),
                Minimap::Bars(_) => Vec::new(),
            };
            mini.prims = m.shapes(&items);
        }
        painter.extend(shapes(&painter, &mini, mtf, style));
    }
    if focused {
        outer.rect_stroke(
            full.shrink(0.5),
            2.0,
            Stroke::new(1.0, Color32::from_rgb(0x25, 0x63, 0xEB)),
            egui::StrokeKind::Inside,
        );
    }
}

/// 浏览控件：占可用宽度、高度取 `min(图高 × 缩放, max_height)`；处理输入、更新 `state`、画出来。
///
/// 焦点：点右上角 `keys` 徽标取得 / 让出（只在按下那一帧请求，不每帧请求，免得打断输入法）；点 / 拖图本身
/// 不改焦点。有焦点时方向键不再用于 egui 的焦点切换。滚轮只在有焦点且图放不下时被吃掉，否则外层页面照常滚动。
///
/// 内容走 CPU，动画归 `anim`（宿主跨帧保留；几何的 `Arc` 换了且带 `motion` 时过渡，与 GPU 路径一致）。
/// 下一帧的唤醒时间见 [`CpuAnim::next_wake`]。
///
/// 示例：`show(ui, &geom, &style, &mut state, &mut anim, &Options::default())` -> 图的 `Response`（`changed()`
/// 表示视图变了）；`anim.next_wake()` -> 过渡中约 16 ms 后。
pub fn show(
    ui: &mut Ui,
    geom: &Arc<Geometry>,
    style: &Style,
    state: &mut Browse,
    anim: &mut CpuAnim,
    opts: &Options,
) -> Response {
    show_with(
        ui,
        geom,
        style,
        state,
        opts,
        &mut CpuContent {
            geom,
            style,
            anim,
            visible: opts.visible,
        },
    )
}

/// 同 [`show`]，内容与额外输入由 `content` 决定（GPU 回调、图交互）。
///
/// 示例：`show_with(ui, &geom, &style, &mut state, &opts, &mut gpu_content)` -> 浏览同 [`show`]，内容走 GPU。
pub fn show_with(
    ui: &mut Ui,
    geom: &Geometry,
    style: &Style,
    state: &mut Browse,
    opts: &Options,
    content: &mut dyn Content,
) -> Response {
    let width = ui.available_width().max(1.0);
    let (height, gutters) = layout_height(geom, style, state, opts, width);
    let start = pan_zoom::start_point(geom)
        .map(|(x, y)| (x + f64::from(opts.pad), y + f64::from(opts.pad)));
    // 分配前的焦点：按下徽标那一帧 egui 已因"点在别处"让出图的焦点，要按按下前的状态决定进 / 出键盘模式。
    let focus_before = keys_badge::focus_before(ui);
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(width, height),
        Sense::click_and_drag().union(Sense::focusable_noninteractive()),
    );
    let fr = frame(geom, style, opts, (width - gutters.0, height - gutters.1));
    let mut view = match state.view {
        // 第一次显示：起点（第一个节点 / 参与者）横向可见。
        None => View::initial_at(&fr, start),
        Some(v) if state.last != Some((fr.content, fr.viewport)) => {
            match pan_zoom::handle(&v, &fr, Nav::Resize) {
                Action::Set(n) => n,
                Action::Ignore => v,
            }
        }
        Some(v) => v,
    };
    state.last = Some((fr.content, fr.viewport));
    // 键盘模式（徽标进入 / 退出、Esc 退出、焦点锁）与 G2 图表共用 egui-kit 的一份实现。
    let mode = keys_badge::update(
        ui,
        &response,
        focus_before == Some(response.id),
        &vizcomp::keys_badge::LABELS,
        egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            tab: opts.lock_tab,
        },
    );
    let focused = response.has_focus();
    let now = ui.input(|i| i.time);
    let local = |p: Pos2| (f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y));
    let laid = minimap_layout(&view, &fr, opts, gutters);
    // 指针靠近小地图（或正在小地图上拖动）就唤醒它；隐藏着的小地图不接收点击。
    let near = laid.zip(response.hover_pos()).is_some_and(|(m, p)| {
        let b = m.bounds();
        let (x, y) = local(p);
        let dx = (b.x - x).max(x - b.right()).max(0.0);
        let dy = (b.y - y).max(y - b.bottom()).max(0.0);
        dx.hypot(dy) <= f64::from(opts.minimap_near)
    });
    if near || state.minimap_drag {
        state.minimap_active_at = Some(now);
    }
    let map = laid.filter(|_| minimap_reveal(state.minimap_active_at, now, opts) > 0.0);
    if response.drag_started() {
        state.minimap_drag = response
            .interact_pointer_pos()
            .zip(map.as_ref())
            .is_some_and(|(p, m)| {
                m.contains((f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)))
            });
    }
    // G6 minimap：容器与遮罩是图上面的两个区域（后登记的在上面：指针在它们上面时图收不到指针）。遮罩的拖动
    // 直接平移主视图，不经内容的行为过滤（G6 的遮罩不看 behaviors）。
    let mut mask_nav = None;
    if let Some(m) = g6_minimap_layout(geom, opts, &view, &fr) {
        let id = response.id.with("g6-minimap");
        let container = ui.interact(screen_rect(rect.min, m.rect), id, Sense::click_and_drag());
        container.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Figure, true, "minimap"));
        let mask = ui.interact(
            screen_rect(rect.min, m.mask),
            id.with("mask"),
            Sense::drag(),
        );
        mask.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, "minimap viewport"));
        if mask.hovered() || mask.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Move);
        }
        if mask.dragged() {
            let d = mask.drag_delta();
            mask_nav = m.drag((f64::from(d.x), f64::from(d.y)), view.scale);
        }
    }
    let mut changed = false;
    let mut consumed_scroll = false;
    let navs = input(ui, &response, state, map.as_ref(), opts);
    for nav in content.navs(ui, &response, rect, &view, navs) {
        let action = pan_zoom::handle(&view, &fr, nav);
        if matches!(nav, Nav::Scroll { .. } | Nav::Zoom { .. }) && action != Action::Ignore {
            consumed_scroll = true;
        }
        changed |= view.apply(action);
    }
    if let Some(nav) = mask_nav {
        changed |= view.apply(pan_zoom::handle(&view, &fr, nav));
    }
    if response.drag_stopped() {
        state.minimap_drag = false;
    }
    if changed {
        state.minimap_active_at = Some(now);
    }
    if consumed_scroll {
        // 视图用掉了这次滚动：别让外层 ScrollArea 再滚一次。
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    if focused {
        ui.input_mut(|i| {
            for k in [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Num0,
                Key::Num1,
                Key::Minus,
                Key::Plus,
                Key::Equals,
            ] {
                i.consume_key(egui::Modifiers::NONE, k);
            }
        });
    }
    state.view = Some(view);
    if changed {
        response.mark_changed();
    }
    let reveal = minimap_reveal(state.minimap_active_at, now, opts);
    let on_map = response.hover_pos().is_some_and(|p| {
        minimap_layout(&view, &fr, opts, gutters).is_some_and(|m| m.contains(local(p)))
    });
    // 指针在小地图上时不透明（点得准），否则半透明，下面的内容透得出来。
    let alpha = reveal * if on_map { 1.0 } else { opts.minimap_opacity };
    if browse_minimap(opts) && opts.minimap_hide_after > 0.0 && reveal > 0.0 {
        // 自动隐藏要靠时间推进：还没淡完就约下一帧（淡出时约 30fps，保持期约到淡出开始）。
        let since = (now - state.minimap_active_at.unwrap_or(now)) as f32;
        let wait = (opts.minimap_hide_after - since).max(1.0 / 30.0);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(wait));
    }
    paint_view_with(
        ui.painter(),
        rect,
        geom,
        style,
        &view,
        (opts, focused, alpha),
        content,
    );
    if let Some(b) = mode.badge {
        keys_badge::paint(
            ui.painter(),
            b,
            response.has_focus(),
            &vizcomp::keys_badge::LABELS,
        );
    }
    response
}

/// [`show`] 在 `width` 宽时占的高度（px）：`min(图高 × 缩放 + 横条边槽, max_height)`（只超出 `slack` 以内时
/// 画全），至少 24。
/// 只读状态、不处理输入，宿主可以在不画的时候（例如测量整篇文档、图在视口外）用它占位，结果与
/// [`show`] 分配的高度相同。
///
/// 示例：图 400×300、留白 8、宽 600、没显示过 -> 适应宽度缩放 1（不放大）-> `316`。
pub fn height(geom: &Geometry, style: &Style, state: &Browse, opts: &Options, width: f32) -> f32 {
    layout_height(geom, style, state, opts, width.max(1.0)).0
}

/// [`height`] 与这一高度下滚动条的边槽 `(右, 下)`。
///
/// 为什么边槽要估两次：横条的边槽加到高度上（只是横向放不下的宽图不会因为让出横条而纵向也放不下），
/// 而高度又决定有没有竖条；先按不含边槽的高度估一次，再按最终高度估一次。
/// 视图按上一帧（第一次按初始视图）估计。
///
/// 示例：宽 600、图很宽只需横条 -> `(316 + 20, (0, 20))`。
fn layout_height(
    geom: &Geometry,
    style: &Style,
    state: &Browse,
    opts: &Options,
    width: f32,
) -> (f32, (f32, f32)) {
    // 先按宽度算这一帧的缩放，再定高度（高度跟着缩放走）。
    let probe = frame(geom, style, opts, (width, opts.max_height));
    let scale = state.view.map_or_else(|| probe.fit_scale(), |v| v.scale);
    let start = pan_zoom::start_point(geom)
        .map(|(x, y)| (x + f64::from(opts.pad), y + f64::from(opts.pad)));
    let guess = |h: f32| {
        let v = state
            .view
            .unwrap_or_else(|| View::initial_at(&frame(geom, style, opts, (width, h)), start));
        bar_gutters(geom, style, opts, &v, (width, h))
    };
    if opts.whole {
        return (opts.max_height, guess(opts.max_height));
    }
    let natural = (probe.content.1 * scale) as f32;
    let window = |need: f32| match need <= opts.max_height + opts.slack {
        true => need.max(24.0),
        false => opts.max_height.max(24.0),
    };
    let h0 = window(natural);
    let height = window(natural + guess(h0).1);
    (height, guess(height))
}

/// 小地图自动隐藏的可见度 0..1：唤醒后 `minimap_hide_after` 秒内为 1，再用 0.3 秒线性淡出到 0；
/// 从没唤醒过为 0；`minimap_hide_after <= 0` 时恒为 1（不自动隐藏）。
///
/// 示例：`hide_after 1.2`、唤醒于 10.0：`now 10.5` -> `1.0`；`now 1.35 秒后` -> `0.5`；`now 12.0` -> `0.0`。
fn minimap_reveal(active_at: Option<f64>, now: f64, opts: &Options) -> f32 {
    const FADE: f64 = 0.3;
    if opts.minimap_hide_after <= 0.0 {
        return 1.0;
    }
    let Some(t) = active_at else {
        return 0.0;
    };
    let over = now - t - f64::from(opts.minimap_hide_after);
    (1.0 - over.max(0.0) / FADE).clamp(0.0, 1.0) as f32
}
