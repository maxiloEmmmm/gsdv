//! 图示浏览：平移 / 缩放的视图状态与它的状态迁移（流程图、时序图这类比视口大的图）。
//!
//! 模型与其他组件一样（见 `docs/vizcomp-design.md`）：状态 [`View`] 归宿主所有；[`handle`] 是纯函数
//! （当前视图 + 这一帧的 [`Frame`] + 抽象操作 [`Nav`] -> [`Action`]），宿主 [`View::apply`] 后重画。
//! 输入映射（egui 指针 / 滚轮 / 按键、终端按键 / 鼠标 -> [`Nav`]）与绘制留在各后端的画家里。
//!
//! 单位：内容坐标是布局单位（egui 是 px，终端是格）；屏幕坐标是视口内的偏移（同样的单位乘缩放）。
//! 终端没有缩放：`Frame { min_scale: 1, max_scale: 1, .. }`，缩放类操作自然失效。
//!
//! 示例：内容 1200×800，视口 600×400，`readable = 0.625`：`View::initial` -> `scale 0.625`（适应宽度要
//! 0.5，比可读下限小，于是按可读尺寸显示并可平移）；`handle(.., Nav::Scroll { dx: 0, dy: 100 })`
//! -> `y` 增加 `100 / 0.625 = 160` 个内容单位。

use crate::viewport::zoom_factor;

/// 缩放模式：视口尺寸变化时（窗口改宽、终端改列数）按模式重新取缩放。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// 适应宽度（不放大超过 1，不缩小到可读下限以下）。
    #[default]
    Fit,
    /// 原尺寸（缩放 1）。
    Actual,
    /// 用户缩放过：保持当前缩放。
    Free,
}

/// 浏览状态（宿主持有）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// 缩放：屏幕单位 / 内容单位。
    pub scale: f64,
    /// 视口左上角对着的内容 x（内容比视口窄时为负，图居中）。
    pub x: f64,
    /// 视口左上角对着的内容 y。
    pub y: f64,
    /// 缩放模式。
    pub mode: Mode,
}

impl Default for View {
    /// 默认：缩放 1、左上角、适应宽度模式。示例：`View::default().scale` -> `1.0`。
    fn default() -> Self {
        View {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
            mode: Mode::Fit,
        }
    }
}

/// 这一帧的几何与缩放范围。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// 内容尺寸 `(宽, 高)`（内容单位）。
    pub content: (f64, f64),
    /// 视口尺寸 `(宽, 高)`（屏幕单位）。
    pub viewport: (f64, f64),
    /// 最小缩放（手动缩小的下限）。
    pub min_scale: f64,
    /// 最大缩放。
    pub max_scale: f64,
    /// 适应宽度时的最小缩放：再小正文就低于可读字号（egui：`10pt / 正文字号`；终端 1）。
    pub readable: f64,
    /// A view of its own (full screen): start with the whole content in it, enlarged when it is
    /// small, instead of with its width.
    pub whole: bool,
}

impl Frame {
    /// 适应宽度的缩放：`视口宽 / 内容宽`，不放大超过 1、不低于可读下限，再夹进缩放范围。
    ///
    /// 示例：内容宽 1200、视口宽 600、`readable 0.625` -> `0.625`；内容宽 400 -> `1.0`。
    pub fn fit_scale(&self) -> f64 {
        let (cw, ch) = self.content;
        if self.whole && cw > 0.0 && ch > 0.0 {
            return (self.viewport.0 / cw)
                .min(self.viewport.1 / ch)
                .max(self.readable)
                .clamp(self.min_scale, self.max_scale);
        }
        let raw = if cw > 0.0 { self.viewport.0 / cw } else { 1.0 };
        raw.min(1.0)
            .max(self.readable)
            .clamp(self.min_scale, self.max_scale)
    }

    /// 某个缩放下，内容是否比视口大（需要浏览：平移、小地图）。
    ///
    /// 示例：内容 1200×800、视口 600×400、缩放 0.5 -> `false`（正好放下）；缩放 1 -> `true`。
    pub fn overflows(&self, scale: f64) -> bool {
        self.content.0 * scale > self.viewport.0 + 0.5
            || self.content.1 * scale > self.viewport.1 + 0.5
    }
}

/// 抽象的浏览操作（后端把指针 / 滚轮 / 按键映射成它）。屏幕单位。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Nav {
    /// 拖动：内容跟着指针移动 `(dx, dy)`。
    Drag {
        /// 横向位移。
        dx: f64,
        /// 纵向位移。
        dy: f64,
    },
    /// 滚动 / 方向键：视口移动 `(dx, dy)`（向下滚 = 看下面的内容）。
    Scroll {
        /// 横向位移。
        dx: f64,
        /// 纵向位移。
        dy: f64,
    },
    /// 以视口内一点为不动点缩放 `factor` 倍（Ctrl/Cmd + 滚轮、触控板捏合）。
    Zoom {
        /// 倍数（> 1 放大）。
        factor: f64,
        /// 不动点（视口内屏幕坐标）。
        at: (f64, f64),
    },
    /// 按键缩放一档（`+` / `-`），以视口中心为不动点。
    ZoomStep {
        /// 是否放大。
        zoom_in: bool,
    },
    /// 适应宽度（`0`）。
    FitWidth,
    /// 原尺寸（`1`），保持视口中心对着的内容不动。
    Actual,
    /// 双击：适应宽度与原尺寸之间切换；原尺寸时 `at`（视口内）对着的内容保持不动。
    Toggle {
        /// 双击位置。
        at: (f64, f64),
    },
    /// 把内容坐标 `(x, y)` 移到视口中心（小地图点击 / 拖动）。
    Center {
        /// 内容 x。
        x: f64,
        /// 内容 y。
        y: f64,
    },
    /// 视口或内容尺寸变了：按模式重新取缩放并夹住位置。
    Resize,
}

/// 迁移结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// 不处理（宿主照常处理这个输入，比如滚动外层页面）。
    Ignore,
    /// 新视图。
    Set(View),
}

impl View {
    /// 初始视图：适应宽度（放不下时按可读尺寸），左上角对齐。
    ///
    /// 示例：内容 400×300、视口 600×400 -> `scale 1`、`x = -100`（居中）、`y = 0`。
    pub fn initial(frame: &Frame) -> View {
        clamp(
            View {
                scale: frame.fit_scale(),
                x: 0.0,
                y: 0.0,
                mode: Mode::Fit,
            },
            frame,
        )
    }

    /// 初始视图，但保证 `focus`（内容坐标，通常是图的第一个节点 / 参与者，见 [`start_point`]）在横向
    /// 可见：它在默认的左上视口之外时，横向以它为中心。
    ///
    /// 为什么需要：很宽的自上而下的树，根节点在画布正中，左上角的视口是一片空白，看不出这是什么图。
    ///
    /// 示例：内容 4000×300、视口 800×400、缩放 1、`focus (2000, 20)` -> `x = 1600`。
    pub fn initial_at(frame: &Frame, focus: Option<(f64, f64)>) -> View {
        let v = View::initial(frame);
        match focus {
            Some((fx, _)) => {
                let (vx, _, vw, _) = v.visible(frame);
                if fx < vx || fx > vx + vw {
                    clamp(
                        View {
                            x: fx - vw / 2.0,
                            ..v
                        },
                        frame,
                    )
                } else {
                    v
                }
            }
            None => v,
        }
    }

    /// 应用迁移结果，返回是否变了（变了才需要重画）。
    ///
    /// 示例：`Action::Ignore` -> `false`；`Action::Set(同一个视图)` -> `false`。
    pub fn apply(&mut self, action: Action) -> bool {
        match action {
            Action::Set(v) if v != *self => {
                *self = v;
                true
            }
            _ => false,
        }
    }

    /// 视口里看到的内容矩形 `(x, y, 宽, 高)`（内容单位）。
    ///
    /// 示例：`scale 0.5, x 100, y 0`、视口 600×400 -> `(100, 0, 1200, 800)`。
    pub fn visible(&self, frame: &Frame) -> (f64, f64, f64, f64) {
        (
            self.x,
            self.y,
            frame.viewport.0 / self.scale,
            frame.viewport.1 / self.scale,
        )
    }

    /// 内容坐标 -> 视口内屏幕坐标。
    ///
    /// 示例：`scale 2, x 10, y 0`：`(15, 5)` -> `(10, 10)`。
    pub fn to_screen(&self, p: (f64, f64)) -> (f64, f64) {
        ((p.0 - self.x) * self.scale, (p.1 - self.y) * self.scale)
    }

    /// 视口内屏幕坐标 -> 内容坐标。
    ///
    /// 示例：`scale 2, x 10, y 0`：`(10, 10)` -> `(15, 5)`。
    pub fn to_content(&self, p: (f64, f64)) -> (f64, f64) {
        (p.0 / self.scale + self.x, p.1 / self.scale + self.y)
    }
}

/// 把位置夹在内容范围里：内容比视口窄（矮）时横向居中（纵向顶对齐），否则不露出内容外的空白。
///
/// 示例：内容 1200×800、视口 600×400、`scale 1`、`x = -50` -> `x = 0`；`x = 900` -> `x = 600`。
pub fn clamp(mut v: View, frame: &Frame) -> View {
    let (cw, ch) = frame.content;
    let (vw, vh) = (frame.viewport.0 / v.scale, frame.viewport.1 / v.scale);
    v.x = if cw <= vw {
        -(vw - cw) / 2.0
    } else {
        v.x.clamp(0.0, cw - vw)
    };
    v.y = if ch <= vh {
        // A figure with a view of its own stands in its middle.
        if frame.whole { -(vh - ch) / 2.0 } else { 0.0 }
    } else {
        v.y.clamp(0.0, ch - vh)
    };
    v
}

/// 以视口内一点为不动点换到新缩放（夹进范围），模式变成 `mode`。
///
/// 示例：`scale 1, x 0`、不动点屏幕 `(100, 0)`、新缩放 2 -> `x = 50`（内容点 100 仍在屏幕 100）。
fn rescale(v: &View, frame: &Frame, scale: f64, at: (f64, f64), mode: Mode) -> View {
    let scale = scale.clamp(frame.min_scale, frame.max_scale);
    let (px, py) = v.to_content(at);
    clamp(
        View {
            scale,
            x: px - at.0 / scale,
            y: py - at.1 / scale,
            mode,
        },
        frame,
    )
}

/// 状态迁移：当前视图 + 帧 + 操作 -> 新视图或 `Ignore`。
///
/// 为什么滚动在放得下时返回 `Ignore`：图完全在视口里时滚轮应当滚外层页面（Markdown 预览），
/// 吃掉它会让页面"卡住"。拖动同理。
///
/// 示例：内容 1200×800、视口 600×400、`scale 1, x 0, y 0`：
/// `Scroll { dx: 0, dy: 50 }` -> `y 50`；`ZoomStep { zoom_in: true }` -> `scale 1.25`（中心不动）；
/// 内容 300×200 时 `Scroll { .. }` -> `Ignore`。
pub fn handle(v: &View, frame: &Frame, nav: Nav) -> Action {
    let center = (frame.viewport.0 / 2.0, frame.viewport.1 / 2.0);
    let next = match nav {
        Nav::Drag { dx, dy } | Nav::Scroll { dx, dy } => {
            if !frame.overflows(v.scale) {
                return Action::Ignore;
            }
            let sign = if matches!(nav, Nav::Drag { .. }) {
                -1.0
            } else {
                1.0
            };
            clamp(
                View {
                    x: v.x + sign * dx / v.scale,
                    y: v.y + sign * dy / v.scale,
                    ..*v
                },
                frame,
            )
        }
        Nav::Zoom { factor, at } => rescale(v, frame, v.scale * factor, at, Mode::Free),
        Nav::ZoomStep { zoom_in } => {
            rescale(v, frame, v.scale / zoom_factor(zoom_in), center, Mode::Free)
        }
        // 适应宽度：视口顶部对着的内容行不动（读到哪里还在哪里）。
        Nav::FitWidth => rescale(v, frame, frame.fit_scale(), (0.0, 0.0), Mode::Fit),
        Nav::Actual => rescale(v, frame, 1.0, center, Mode::Actual),
        Nav::Toggle { at } => {
            if v.mode == Mode::Fit {
                rescale(v, frame, 1.0, at, Mode::Actual)
            } else {
                rescale(v, frame, frame.fit_scale(), at, Mode::Fit)
            }
        }
        Nav::Center { x, y } => clamp(
            View {
                x: x - center.0 / v.scale,
                y: y - center.1 / v.scale,
                ..*v
            },
            frame,
        ),
        Nav::Resize => {
            let scale = match v.mode {
                Mode::Fit => frame.fit_scale(),
                Mode::Actual => 1.0f64.clamp(frame.min_scale, frame.max_scale),
                Mode::Free => v.scale.clamp(frame.min_scale, frame.max_scale),
            };
            clamp(View { scale, ..*v }, frame)
        }
    };
    Action::Set(next)
}

/// 图的起点：第一个 flowchart 节点或第一个参与者（按下标）的中心，给 [`View::initial_at`] 用。
///
/// 示例：节点 0 的框 `(1990, 10, 20, 20)` -> `Some((2000, 20))`；空图 -> `None`。
pub fn start_point(geom: &vizshape::geom::Geometry) -> Option<(f64, f64)> {
    use vizshape::geom::{Prim, Role};
    geom.prims
        .iter()
        .filter_map(|p| match p {
            Prim::Shape {
                rect,
                role:
                    Role::Node(i)
                    | Role::Participant {
                        index: i,
                        top: true,
                    },
                ..
            } => Some((*i, rect.center())),
            _ => None,
        })
        .min_by_key(|(i, _)| *i)
        .map(|(_, c)| (c.x, c.y))
}

/// 冻结表头：表头（内容 y 区间 `header`）滚出视口顶部时，把它画在视口顶部要下移的内容距离。
/// 还看得见表头的原位置时返回 `None`（照常画）。
///
/// 为什么需要：时序图很长时，往下滚就看不到参与者名字，不知道每条生命线是谁；像表格的冻结
/// 表头一样把参与者行钉在顶部。
///
/// 示例：表头 `(0, 40)`、`view.y = 100` -> `Some(100)`（表头整体下移 100 个内容单位，贴在视口顶）；
/// `view.y = 0` -> `None`。
pub fn frozen_offset(v: &View, header: (f64, f64)) -> Option<f64> {
    (v.y > header.0 + 1e-9).then_some(v.y - header.0)
}
