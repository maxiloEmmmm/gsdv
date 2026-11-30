//! tooltip：内容结构（[`Content`]：标题 + 每行「色块 项名 值」）、取最近点的规则（[`nearest`]），
//! 以及盒子的布局——由标题与各行内容的宽度算出盒子尺寸，按放置策略避开边界，给出标题与每一行的
//! 顶边。命中哪些图元由各后端给出（依赖图表布局）；文字宽度由后端量好传进来（终端按格、egui 按像素）。

use super::Scalar;
use std::cmp::Ordering;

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

/// tooltip 的一行：色块标记 + 项名 + 值（G2 tooltip item 的 `color` / `name` / `value`）。
/// 标记的类型由后端决定：终端 `Option<Rgb>`（没有颜色就不画色块），egui `Color32`（总有色点）。
#[derive(Debug, Clone, PartialEq)]
pub struct Row<M> {
    /// 项名（可以为空：只显示值）。
    pub name: String,
    /// 值（已格式化）。
    pub value: String,
    /// 色块标记。
    pub color: M,
}

/// tooltip 的内容：标题 + 若干行。命中哪些图元由各后端决定（依赖图表的布局结果），
/// 两个后端都把结果收进这个结构，再交给 [`layout`] 量盒子、各自绘制。
#[derive(Debug, Clone, PartialEq)]
pub struct Content<M> {
    /// 标题（空串表示没有标题行）。
    pub title: String,
    /// 各行。
    pub items: Vec<Row<M>>,
}

impl<M> Default for Content<M> {
    fn default() -> Self {
        Self {
            title: String::new(),
            items: Vec::new(),
        }
    }
}

impl<M> Content<M> {
    /// 由标题与各行构造。例：`Content::new("一月".into(), rows) -> Content { title: "一月", items: rows }`
    pub fn new(title: String, items: Vec<Row<M>>) -> Self {
        Self { title, items }
    }

    /// 共享 tooltip 汇总多个图元时，标题取第一个给出非空标题的图元：标题仍为空时才求值 `title`。
    /// 用闭包是为了只在需要时查标题（与迁移前 `if title.is_empty() { title = … }` 的求值一致）。
    ///
    /// 例：标题 `""` 时 `offer_title(|| "一月".into())` -> 标题 `"一月"`；再 `offer_title(|| "二月".into())` 不变。
    pub fn offer_title(&mut self, title: impl FnOnce() -> String) {
        if self.title.is_empty() {
            self.title = title();
        }
    }

    /// 既没有标题也没有行（这时不显示 tooltip）。例：`Content::<()>::default().is_empty() -> true`
    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.items.is_empty()
    }
}

/// 距离最小的一项：`dists` 是（序号，距离），返回第一个最小者（距离相同取先出现的；
/// 比较用 [`Scalar::total_cmp_of`]，与迁移前的 `min_by(total_cmp)` 一致）。极坐标按角度
/// 取最近的点时用它：距离的定义（直线、环形）由调用方给。
///
/// 例：`nearest_by([(0, 3.0), (1, 1.0), (2, 1.0)]) -> Some((1, 1.0))`；空输入 -> `None`
pub fn nearest_by<S: Scalar>(dists: impl IntoIterator<Item = (usize, S)>) -> Option<(usize, S)> {
    let mut best: Option<(usize, S)> = None;
    for (i, d) in dists {
        if best.is_none_or(|(_, b)| d.total_cmp_of(&b) == Ordering::Less) {
            best = Some((i, d));
        }
    }
    best
}

/// 系列 tooltip 沿轴离 `target` 最近的位置：`values` 是（序号，沿轴位置），返回（序号，该位置）。
/// 距离是 `|v − target|`，规则同 [`nearest_by`]。无效点由调用方先过滤：终端只排除 x 为 NaN
/// 的点，egui 排除不是有限值的位置（两个后端原来的规则，不统一）。
///
/// 例：`nearest([(0, 10.0), (1, 14.0), (2, 20.0)], 13.0) -> Some((1, 14.0))`
pub fn nearest<S: Scalar>(
    values: impl IntoIterator<Item = (usize, S)>,
    target: S,
) -> Option<(usize, S)> {
    let mut best: Option<(usize, S, S)> = None;
    for (i, v) in values {
        let d = (v - target).abs_of();
        if best.is_none_or(|(_, _, b)| d.total_cmp_of(&b) == Ordering::Less) {
            best = Some((i, v, d));
        }
    }
    best.map(|(i, v, _)| (i, v))
}
