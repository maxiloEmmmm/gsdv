//! 分类图例的布局：横排流式换行（分页）、竖排分列（分页）、行内对齐（`layout.justifyContent`），
//! 以及图例项的命中（[`hit`]）。图例项的内容（值、标签、颜色、标记）由图表给出；项宽（标记 + 间距 +
//! 标签宽）由调用方经文字度量算好。
//!
//! 数值按后端原生类型计算（[`Scalar`]）：终端 `i32` 格，egui `f32` 像素，与迁移前逐位相同。

use crate::Scalar;

/// 图例项命中的规则（两个后端的手感不同，作为参数保留）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRule<S> {
    /// 项框向外扩的距离（终端 0；egui 2px，小项也好点中）。
    pub pad: S,
    /// 右边、下边是否算在框内：egui `Rect::contains` 是闭区间；终端的项占 `[x, x + w)` 格、一行，
    /// 是半开区间。
    pub inclusive: bool,
}

impl HitRule<i32> {
    /// 终端：项占一行 `[x, x + w)` 格，不外扩。例：项 `(4, 2, 4 + 6, 2 + 1)` 命中 `(9, 2)`，不命中 `(10, 2)`
    pub const CELL: Self = Self {
        pad: 0,
        inclusive: false,
    };
}

impl HitRule<f32> {
    /// egui：项矩形外扩 2px，边上的点也算（`rect.expand(2.0).contains(p)`）。
    /// 例：项 `(10, 10, 30, 20)` 命中 `(32, 22)`，不命中 `(32.5, 15)`
    pub const PX: Self = Self {
        pad: 2.0,
        inclusive: true,
    };
}

/// 指针 `(x, y)` 命中的第一个图例项。`boxes` 是各项的框 `(min_x, min_y, max_x, max_y)`（只给当前页的项）。
///
/// 例：`hit([(0, 0, 5, 1), (7, 0, 12, 1)], (8, 0), HitRule::CELL) -> Some(1)`；`(5, 0) -> None`
pub fn hit<S: Scalar>(
    boxes: impl IntoIterator<Item = (S, S, S, S)>,
    (x, y): (S, S),
    rule: HitRule<S>,
) -> Option<usize> {
    let within = |v: S, lo: S, hi: S| {
        let (lo, hi) = (lo - rule.pad, hi + rule.pad);
        lo <= v && if rule.inclusive { v <= hi } else { v < hi }
    };
    boxes
        .into_iter()
        .position(|(x0, y0, x1, y1)| within(x, x0, x1) && within(y, y0, y1))
}

/// 一个图例项的位置（相对图例区域的起点）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot<S> {
    /// 横向偏移。
    pub x: S,
    /// 纵向偏移（所在页内）。
    pub y: S,
    /// 所在行（横排：跨页累计；竖排：页内列序号不计）。
    pub row: usize,
    /// 所在页。
    pub page: usize,
}

/// 横排流式布局的参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow<S> {
    /// 可用宽度。
    pub avail: S,
    /// 换行判定的容差（egui `1e-3`，终端 0）：`x + w > avail + eps` 才换行。
    pub eps: S,
    /// 同一行相邻两项之间的间隔。
    pub gap: S,
    /// 换行时 y 增加多少（项高 + 行间距；终端 1）。
    pub line: S,
    /// 每页最多几行，满了换页、y 回到 0（终端不分页：`usize::MAX`）。
    pub max_rows: usize,
}

/// 横排：从左到右排，放不下（且不是行首）就换行。y 逐行累加（与迁移前同样的加法顺序）。
///
/// 例：宽 `[4, 4, 4]`、`avail 10, gap 2, line 1, eps 0, max_rows MAX` -> x `[0, 6, 0]`，行 `[0, 0, 1]`
pub fn flow<S: Scalar + PartialOrd>(widths: &[S], f: &Flow<S>) -> Vec<Slot<S>> {
    let (mut x, mut y, mut row, mut page, mut in_page) =
        (S::zero(), S::zero(), 0usize, 0usize, 0usize);
    let mut out = Vec::with_capacity(widths.len());
    for &w in widths {
        if x > S::zero() && x + w > f.avail + f.eps {
            x = S::zero();
            y = y + f.line;
            row += 1;
            in_page += 1;
            if in_page >= f.max_rows {
                in_page = 0;
                y = S::zero();
                page += 1;
            }
        }
        out.push(Slot { x, y, row, page });
        x = x + (w + f.gap);
    }
    out
}

/// 竖排分列的参数（egui 左右两侧的图例）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Columns<S> {
    /// 可用宽度（放几列）。
    pub avail_w: S,
    /// 可用高度（一列放几项）。
    pub avail_h: S,
    /// 列宽（最宽一项 + 列间距）。
    pub col_w: S,
    /// 项高。
    pub item_h: S,
    /// 项间距（纵向）。
    pub row_padding: S,
    /// 换列判定的容差（`y + item_h > avail_h + eps` 才换列）。
    pub eps: S,
}

/// 竖排：从上到下排，一列放不下就换列，列超出可用宽度（超过半列）就换页。
///
/// 例：4 项、`avail_h 20, item_h 8, row_padding 4, col_w 50, avail_w 60` -> 第 3 项起换到第二列；
/// 第二列 `50 + 50 > 60 + 25`，换页
pub fn columns<S: Scalar + PartialOrd>(n: usize, c: &Columns<S>) -> Vec<Slot<S>> {
    let (mut x, mut y, mut page) = (S::zero(), S::zero(), 0usize);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        if y > S::zero() && y + c.item_h > c.avail_h + c.eps {
            y = S::zero();
            x = x + c.col_w;
            if x + c.col_w > c.avail_w + c.col_w.half() {
                page += 1;
                x = S::zero();
            }
        }
        out.push(Slot { x, y, row: 0, page });
        y = y + (c.item_h + c.row_padding);
    }
    out
}

/// 行内对齐（G2 flex `justifyContent`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justify {
    /// 靠左（`flex-start` / `start` / `left`）。
    Start,
    /// 居中（`center`）。
    Center,
    /// 靠右（`flex-end` / `end` / `right`）。
    End,
}

impl Justify {
    /// 解析 `layout.justifyContent`；`None` 或不认识的值返回 `default`。
    ///
    /// 例：`Justify::parse(Some("flex-end"), Justify::Center) -> End`；`parse(Some("x"), Center) -> Center`
    pub fn parse(s: Option<&str>, default: Justify) -> Justify {
        match s {
            Some("flex-start" | "start" | "left") => Justify::Start,
            Some("center") => Justify::Center,
            Some("flex-end" | "end" | "right") => Justify::End,
            _ => default,
        }
    }

    /// 一行占 `used`、区域宽 `avail` 时整行右移多少（不小于 0）。居中用 [`Scalar::half`]（终端整数除法）。
    ///
    /// 例：`Justify::Center.shift(10, 5) -> 2`；`Justify::End.shift(10.0, 4.0) -> 6.0`；`Start -> 0`
    pub fn shift<S: Scalar>(self, avail: S, used: S) -> S {
        match self {
            Justify::Start => S::zero(),
            Justify::Center => (avail - used).half().max_of(S::zero()),
            Justify::End => (avail - used).max_of(S::zero()),
        }
    }

    /// 解析组件组（G2 groupComponents 的单元）的 `layout.justifyContent`：`flex-start` / `start` /
    /// `left` / `top` 靠前，`center` 居中，其他值（包括 `flex-end`、`space-between`）都靠后。
    /// 与 [`Justify::parse`] 不同（多认 `top`、不认识的值靠后而不是取默认）：这是 egui 组件排布原来的规则。
    ///
    /// 例：`Justify::parse_group("top") -> Start`；`parse_group("space-between") -> End`
    pub fn parse_group(s: &str) -> Justify {
        match s {
            "center" => Justify::Center,
            "flex-start" | "start" | "left" | "top" => Justify::Start,
            _ => Justify::End,
        }
    }

    /// 剩余空间 `diff`（可以为负）时整组的偏移，不夹到 0（组件组放不下时可以向前伸出）。
    /// 居中用 [`Scalar::half`]。
    ///
    /// 例：`Justify::Center.offset(10.0) -> 5.0`；`Justify::End.offset(-4.0) -> -4.0`；`Start -> 0`
    pub fn offset<S: Scalar>(self, diff: S) -> S {
        match self {
            Justify::Start => S::zero(),
            Justify::Center => diff.half(),
            Justify::End => diff,
        }
    }
}

/// G2 computeComponentSize 估计横排分类图例占几行、多长：项依次排开，`pos + w > cross` 时换行。
/// `widths` 是每项占的宽度（标记 + 标签 + 间距 + 列间距）。返回（行数，长度）。
/// 长度沿用 G2 的规则：只有一行时是这一行的长度；换过行时是各次换行前那一行长度的最大值
/// （最后一行不计入）。第一项就放不下时也算换一次行（G2 同样如此）。
///
/// 例：`wrap_extent([40.0, 40.0, 40.0], 100.0) -> (2, 80.0)`；`wrap_extent([40.0, 40.0], 100.0) -> (1, 80.0)`
pub fn wrap_extent<S: Scalar>(widths: impl IntoIterator<Item = S>, cross: S) -> (usize, S) {
    let (mut rows, mut pos, mut max_pos) = (1usize, S::zero(), S::zero());
    for w in widths {
        if pos + w > cross {
            max_pos = max_pos.max_of(pos);
            pos = w;
            rows += 1;
        } else {
            pos = pos + w;
        }
    }
    if rows == 1 {
        max_pos = pos;
    }
    (rows, max_pos)
}

/// G2 computeComponentSize 估计竖排分类图例分几列、多高：`n` 项、每项高 `height`，一列放到超过 `max_h`
/// 就换列。返回（列数，长度）；长度规则同 [`wrap_extent`]（只有一列时是这一列的高度，否则是换列前各列
/// 高度的最大值）。
///
/// 例：`column_extent(5, 20.0, 50.0) -> (3, 40.0)`；`column_extent(2, 20.0, 50.0) -> (1, 40.0)`
pub fn column_extent<S: Scalar>(n: usize, height: S, max_h: S) -> (usize, S) {
    let (mut pos, mut cols, mut max_pos) = (S::zero(), 1usize, S::zero());
    for _ in 0..n {
        if pos + height > max_h {
            cols += 1;
            max_pos = max_pos.max_of(pos);
            pos = height;
        } else {
            pos = pos + height;
        }
    }
    if cols <= 1 {
        max_pos = pos;
    }
    (cols, max_pos)
}
