//! slider / scrollbar 轨道：窗口在轨道上占的区间（绘制滑块 / 选区用），以及轨道上的按下 / 拖动 /
//! 滚轮怎样改窗口（状态迁移，纯函数）。窗口本身的运算（缩放、拖动、翻转）在 [`crate::viewport`]。
//!
//! 命中（指针在不在轨道上、在轨道的哪个位置）由图表算：终端按格（`(at + 0.5) / len`），egui 按像素。
//!
//! 轨道放在哪：终端按格依次排开（[`first_column`]、[`Cells`]）；egui 的轨道是普通组件，
//! 由 [`crate::place`] 与其他组件一起排布。

use crate::Scalar;

/// 终端竖向轨道的第一列：紧跟在绘图区右边、右侧坐标轴（至少空一列）和最右边的数据标签之后，
/// 但要给 `vertical` 个竖向轨道各留两列（最后一个只要一列），不超出视图右边 `view_right`（不含）。
///
/// 例：`first_column(60, 8, 0, 80, 1) -> 68`；`first_column(75, 8, 0, 80, 2) -> 77`
pub fn first_column(
    plot_right: i32,
    right_axes: i32,
    labels_right: i32,
    view_right: i32,
    vertical: i32,
) -> i32 {
    (plot_right + right_axes.max(1))
        .max(labels_right)
        .min(view_right - 1 - 2 * (vertical - 1).max(0))
}

/// 终端轨道依次占的格：横向轨道从 `row` 行起每个一行、与绘图区同宽；竖向轨道从 `col` 列起每个
/// 占两列（轨道 + 空列）、与绘图区同高。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cells {
    /// 下一个横向轨道的行。
    pub row: i32,
    /// 下一个竖向轨道的列。
    pub col: i32,
}

impl Cells {
    /// 下一个轨道的矩形 `(x, y, w, h)`；`plot` 是绘图区 `(x, y, w, h)`（格）。
    ///
    /// 例：`Cells { row: 25, col: 70 }.next(false, (5, 2, 60, 20)) -> (5, 25, 60, 1)`，之后 `row == 26`；
    /// `next(true, …) -> (70, 2, 1, 20)`，之后 `col == 72`
    pub fn next(
        &mut self,
        vertical: bool,
        (px, py, pw, ph): (i32, i32, i32, i32),
    ) -> (i32, i32, i32, i32) {
        if vertical {
            let r = (self.col, py, 1, ph);
            self.col += 2;
            r
        } else {
            let r = (px, self.row, pw, 1);
            self.row += 1;
            r
        }
    }
}
use crate::viewport::{self, Grab, Window};

/// 窗口 `(a, b)`（已换成后端数值类型的归一化区间）在轨道上的区间。
/// 正向（横向控件）：`origin` 是轨道起点，返回 `(origin + a·len, origin + b·len)`；
/// 反向（竖向控件，数据从下往上）：`origin` 是轨道终点（底边），返回 `(origin − b·len, origin − a·len)`。
/// 反向时传终点而不是"起点 + 长度"：浮点下两者不一定相等，用原值才与绘制的边界一致。
///
/// 例：`window_span((0.25, 0.5), 100.0, 200.0, false) -> (150.0, 200.0)`；
/// `window_span((0.25, 0.5), 300.0, 200.0, true) -> (200.0, 250.0)`
pub fn window_span<S: Scalar>((a, b): (S, S), origin: S, len: S, reversed: bool) -> (S, S) {
    if reversed {
        (origin - b * len, origin - a * len)
    } else {
        (origin + a * len, origin + b * len)
    }
}

/// 字符格轨道上窗口占的格区间 `[start, end)`：起点向下取整、终点向上取整，至少一格。
///
/// 例：`cell_span((0.25, 0.5), 10) -> (2, 5)`，`cell_span((0.99, 1.0), 10) -> (9, 10)`
pub fn cell_span((a, b): (f64, f64), len: i32) -> (i32, i32) {
    let start = ((a * f64::from(len)).floor() as i32).clamp(0, len - 1);
    let end = ((b * f64::from(len)).ceil() as i32).clamp(start + 1, len);
    (start, end)
}

/// 轨道上的输入（位置已换成沿轨道的归一化位置 `t`，数据方向）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackInput {
    /// 按下 / 拖动到 `t`；`grab` 是按在哪里（手柄或窗口，由后端按自己的单位判定）。
    Press {
        /// 归一化位置。
        t: f64,
        /// 抓住的部位。
        grab: Grab,
    },
    /// 滚轮：正数放大。
    Wheel(i32),
}

/// 轨道的迁移参数（两个后端各自的手感）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackFeel {
    /// 拖动后窗口的最小宽度（终端 0.02，egui 0.01）。
    pub min_span: f64,
    /// 滚轮缩放后的最小半宽。
    pub min_half: f64,
    /// 竖向控件从上往下画、y 通道的值从下往上：命中位置与结果都要翻转（终端竖向控件）。
    pub reversed: bool,
}

/// 轨道状态迁移：当前窗口 + 输入 -> 新窗口（覆盖全部时为 `None`，即清除视口）。
///
/// 例：`on((0.2, 0.6), Press { t: 0.1, grab: Start }, feel{min_span 0.02, ..}) -> Some((0.1, 0.6))`；
/// `on((0.0, 1.0), Wheel(-1), ..) -> None`（缩小到全部）
pub fn on(window: Window, input: TrackInput, feel: &TrackFeel) -> Option<Window> {
    let next = match input {
        TrackInput::Wheel(delta) => viewport::zoom_center(
            window,
            viewport::zoom_factor(delta > 0),
            feel.min_half,
            f64::INFINITY,
        ),
        TrackInput::Press { t, grab } => viewport::drag_track(window, t, grab, feel.min_span),
    };
    let next = if feel.reversed {
        viewport::flip(next)
    } else {
        next
    };
    viewport::visible(next, 1e-9)
}

/// 字符格轨道按下的部位：slider 的手柄各占一格，按下处与手柄所在格相差不到一格就算抓住手柄。
///
/// 例：窗口 `(0.2, 0.6)`、长 10 格、按在第 2 格 -> `Grab::Start`；第 5 格 -> `Grab::End`；scrollbar -> `Grab::Window`
pub fn grab_cell(window: Window, at: i32, len: f64, slider: bool) -> Grab {
    let (a, b) = window;
    let cell = |v: f64| (v * len).floor();
    let here = f64::from(at);
    if slider && (here - cell(a)).abs() <= 1.0 {
        Grab::Start
    } else if slider && (here - cell(b) + 1.0).abs() <= 1.0 {
        Grab::End
    } else {
        Grab::Window
    }
}

/// 像素轨道按下的部位：slider 的手柄 `tol` 像素内按下算抓住。
///
/// 例：窗口 `(0.2, 0.6)`、轨道 400px、`t = 0.21`、`tol 8` -> `Grab::Start`（4px）；`t = 0.4` -> `Grab::Window`
pub fn grab_px(window: Window, t: f64, len: f32, tol: f64, slider: bool) -> Grab {
    let (a, b) = window;
    let near = |v: f64| (v - t).abs() * f64::from(len) <= tol;
    if slider && near(a) {
        Grab::Start
    } else if slider && near(b) {
        Grab::End
    } else {
        Grab::Window
    }
}
