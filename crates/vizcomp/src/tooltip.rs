//! tooltip 盒子的布局：由标题与各行内容的宽度算出盒子尺寸，按放置策略避开边界，
//! 给出标题与每一行的顶边。内容（取哪些图元、项名与值）由各后端的命中逻辑给出；
//! 文字宽度由后端量好传进来（终端按格、egui 按像素）。

use super::Scalar;

/// 盒子的度量（后端单位）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxStyle<S> {
    /// 左右内边距。
    pub pad_x: S,
    /// 上下内边距。
    pub pad_y: S,
    /// 行高（标题与每一项）。
    pub line_h: S,
    /// 标题与第一项之间的额外间距。
    pub title_gap: S,
    /// 内容宽度上限（终端：画布宽度减边框）；`None` 不限。
    pub max_inner: Option<S>,
}

/// 盒子相对锚点（指针或图元）的放置策略。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement<S> {
    /// 放在锚点右侧（间距 `right`），右边放不下时放到左侧（间距 `left`）；竖直方向以锚点
    /// 为中心。最后整体夹在边界内。终端后端用它：盒子按行对齐锚点行最易读。
    Side {
        /// 放右侧时与锚点的间距。
        right: S,
        /// 放左侧时与锚点的间距。
        left: S,
    },
    /// G2 DOM tooltip：盒子左上角在锚点右下 `offset` 处；右边放不下时翻到锚点左侧，
    /// 底部放不下时上移贴住底边；最后不越过左边界。
    Corner {
        /// 与锚点在 x、y 上的偏移。
        offset: S,
    },
}

/// 可放置的区域。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds<S> {
    /// 左边界。
    pub min_x: S,
    /// 上边界。
    pub min_y: S,
    /// 右边界。
    pub max_x: S,
    /// 下边界。
    pub max_y: S,
}

/// 布局结果（后端单位）。
#[derive(Debug, Clone, PartialEq)]
pub struct TooltipLayout<S> {
    /// 盒子左边。
    pub x: S,
    /// 盒子顶边。
    pub y: S,
    /// 盒子宽。
    pub w: S,
    /// 盒子高。
    pub h: S,
    /// 标题行顶边（没有标题时 `None`）。
    pub title_top: Option<S>,
    /// 每一项的行顶边。
    pub row_tops: Vec<S>,
}

impl<S: Scalar> TooltipLayout<S> {
    /// 盒子的 vizshape 矩形（无损转成 `f64`）。
    /// 例：`{ x: 52, y: 8, w: 12, h: 5, .. }.rect() -> Rect { x: 52.0, y: 8.0, w: 12.0, h: 5.0 }`
    pub fn rect(&self) -> vizshape::geom::Rect {
        vizshape::geom::Rect {
            x: self.x.to_f64(),
            y: self.y.to_f64(),
            w: self.w.to_f64(),
            h: self.h.to_f64(),
        }
    }
}

/// 布局 tooltip 盒子。`title` 是标题宽度（没有标题时 `None`），`rows` 是每一项内容的宽度
/// （含色块等前缀），`anchor` 是锚点。
/// 例（终端）：`layout(Some(5), &[8, 6], (50, 10), 100×30, pad 2/1, line 1, Side{2,1})
/// -> { x: 52, y: 8, w: 12, h: 5, title_top: Some(9), row_tops: [10, 11] }`
pub fn layout<S: Scalar>(
    title: Option<S>,
    rows: &[S],
    anchor: (S, S),
    bounds: Bounds<S>,
    style: &BoxStyle<S>,
    placement: Placement<S>,
) -> TooltipLayout<S> {
    let rows_w = rows.iter().fold(S::zero(), |m, &w| m.max_of(w));
    let inner = title.map_or(rows_w, |t| t.max_of(rows_w));
    let inner = style.max_inner.map_or(inner, |cap| inner.min_of(cap));
    let two = S::from_count(2);
    let w = inner + style.pad_x * two;
    let title_h = if title.is_some() {
        style.line_h + style.title_gap
    } else {
        S::zero()
    };
    let h = style.pad_y * two + title_h + S::from_count(rows.len()) * style.line_h;
    let (x, y) = place(anchor, (w, h), bounds, placement);
    // 行顶边逐行累加（与绘制时的游标一致，浮点下逐步舍入的结果也相同）。
    let mut cursor = y + style.pad_y;
    let title_top = title.map(|_| {
        let top = cursor;
        cursor = cursor + (style.line_h + style.title_gap);
        top
    });
    let row_tops = rows
        .iter()
        .map(|_| {
            let top = cursor;
            cursor = cursor + style.line_h;
            top
        })
        .collect();
    TooltipLayout {
        x,
        y,
        w,
        h,
        title_top,
        row_tops,
    }
}

/// 按策略放置尺寸为 `size` 的盒子，返回左上角。
/// 例：`place((90, 10), (12, 5), 100×30, Side{2,1}) -> (77, 8)`（右侧放不下，翻到左侧）
pub fn place<S: Scalar>(
    anchor: (S, S),
    (w, h): (S, S),
    b: Bounds<S>,
    placement: Placement<S>,
) -> (S, S) {
    let (ax, ay) = anchor;
    match placement {
        Placement::Side { right, left } => {
            let mut x = ax + right;
            if x + w > b.max_x {
                x = ax - w - left;
            }
            let x = x.clamp_to(b.min_x, (b.max_x - w).max_of(b.min_x));
            let y = (ay - h.half()).clamp_to(b.min_y, (b.max_y - h).max_of(b.min_y));
            (x, y)
        }
        Placement::Corner { offset } => {
            let (mut x, mut y) = (ax + offset, ay + offset);
            if x + w > b.max_x {
                x = ax - offset - w;
            }
            if y + h > b.max_y {
                y = (b.max_y - h).max_of(b.min_y);
            }
            (x.max_of(b.min_x), y)
        }
    }
}
