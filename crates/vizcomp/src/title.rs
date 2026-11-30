//! 视图标题（G2 `title`：主标题 + 副标题、`align`）的布局：对齐方式、每行起点、副标题位置。

use super::Scalar;

/// 标题对齐（G2 `align`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    /// 左对齐（默认）。
    #[default]
    Left,
    /// 居中（`center` / `middle`）。
    Center,
    /// 右对齐（`right` / `end`）。
    Right,
}

impl Align {
    /// 解析 G2 的 `align`；未知值按左对齐。例：`Some("middle") -> Center`，`None -> Left`
    pub fn parse(s: Option<&str>) -> Align {
        match s {
            Some("center" | "middle") => Align::Center,
            Some("right" | "end") => Align::Right,
            _ => Align::Left,
        }
    }

    /// 规范名（`left` / `center` / `right`）。例：`Align::Right.name() -> "right"`
    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        }
    }

    /// 从规范名还原；其他按左对齐。例：`Align::from_name("center") -> Center`
    pub fn from_name(s: &str) -> Align {
        Align::parse(Some(s))
    }

    /// 文字锚点在水平方向的比例（0 左、0.5 中、1 右），给按锚点排版的后端（egui）。
    /// 例：`Align::Center.fraction() -> 0.5`
    pub fn fraction(self) -> f32 {
        match self {
            Align::Left => 0.0,
            Align::Center => 0.5,
            Align::Right => 1.0,
        }
    }
}

/// 宽 `text_w` 的一行在 `[x, x + w)` 里按 `align` 排时的起点（左边）。
/// 例：`line_start(Align::Center, 10, 20, 6) -> 17`，`line_start(Align::Right, 10, 20, 6) -> 24`
pub fn line_start<S: Scalar>(align: Align, x: S, w: S, text_w: S) -> S {
    match align {
        Align::Left => x,
        Align::Center => x + (w - text_w).half(),
        Align::Right => x + w - text_w,
    }
}

/// 副标题的顶边：主标题顶边 + 主标题高度 + 间距（G2 `spacing`）。
/// 例：`subtitle_top(0.0, 19.0, 8.0) -> 27.0`
pub fn subtitle_top<S: Scalar>(top: S, title_h: S, spacing: S) -> S {
    top + title_h + spacing
}
