//! 主流程之外的坐标轴与图例：
//!
//! - 组件 mark（`axisX` / `axisY` 带独立比例尺时）的右侧、上方坐标轴；
//! - 平行坐标（`coordinate: {type: 'parallel'}`）每个维度一条轴；
//! - `legends` 组件的连续大小图例（G2 `legendContinuousSize`）。
//!
//! 对应 AntV G2（MIT）`src/component/{axisX,axisY,legends}.ts` 与 `src/runtime/component.ts` 里
//! 平行坐标的 `inferAxisPositionComponent`。布局在 `layout.rs` 里调用 [`reserve`] 与 [`axes`]，
//! 绘制在 `render.rs` 里调用 [`draw_axis`] 与 [`draw_size_legend`]。

use crate::coord::{CoordKind, Coordinate};
use crate::data::Value;
use crate::layout::truncate;
use crate::model::{AxisPlan, LegendPlan, Tick, ViewPlan, ViewPrep};
use crate::opts::Opt;
use crate::raster::{Raster, attr};
use crate::scale::{Scale, is_position};
use crate::theme::Theme;
use unicode_width::UnicodeWidthStr;

/// 图例项的表达式作用域（`itemMarker`、`itemLabelText`）：`d` 是项的值，`d.label` / `d.value` / `d.color` /
/// `d.id`，`i` 是序号。
pub(crate) struct LegendScope {
    pub label: String,
    pub value: crate::data::Value,
    pub color: crate::color::Rgb,
    pub index: usize,
}

impl crate::expr::Scope for LegendScope {
    fn field(&self, name: &str) -> crate::data::Value {
        use crate::data::Value;
        match name {
            "label" => Value::from(self.label.as_str()),
            "value" | "id" => self.value.clone(),
            "color" => Value::from(self.color.to_string().as_str()),
            "index" => Value::Num(self.index as f64),
            _ => Value::Null,
        }
    }

    fn var(&self, name: &str) -> Option<crate::data::Value> {
        match name {
            "d" | "datum" => Some(self.value.clone()),
            "i" | "index" => Some(crate::data::Value::Num(self.index as f64)),
            "label" => Some(crate::data::Value::from(self.label.as_str())),
            _ => None,
        }
    }
}

fn width(s: &str) -> i32 {
    UnicodeWidthStr::width(s) as i32
}

/// 布局需要额外留出的边（格）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reserve {
    /// 右侧副坐标轴从左到右依次占的宽度（比例尺下标，宽度）。
    pub right_axes: Vec<(usize, i32)>,
    /// 右侧副坐标轴有标题：绘图区上方要留一行。
    pub title_row: bool,
    /// 左。
    pub left: i32,
    /// 右。
    pub right: i32,
    /// 上（绘图区内，图例之外）。
    pub top: i32,
    /// 下。
    pub bottom: i32,
    /// 图例占用的顶部行（加到布局的 `top` 上）。
    pub legend_rows: i32,
}

/// 平行坐标的维度序号：`position` → 0，`position3` → 3。
fn dimension(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("position")?;
    if rest.is_empty() {
        Some(0)
    } else {
        rest.parse().ok()
    }
}

/// 副坐标轴：组件 mark 产生的独立位置比例尺（key 形如 `y@right`），以及独立比例尺
/// （`scale.y.independent`、`scale.y.key`）——它们的 key 不是 `x` / `y`。
fn component_axis(view: &ViewPrep, si: usize) -> Option<(&'static str, Opt)> {
    let desc = &view.scales[si];
    let Some((dim, pos)) = desc.key.split_once('@') else {
        return secondary_axis(view, si);
    };
    if !is_position(dim) {
        return None;
    }
    let o = view.opts.get("axis").get(&desc.key);
    if view.opts.get("axis").is_false() || o.is_false() {
        return None;
    }
    let position = match (o.get("position").str().unwrap_or(pos), dim) {
        ("left", _) => "left2",
        ("bottom", _) => "bottom2",
        ("top", _) => "top",
        (_, "x") => "top",
        _ => "right",
    };
    Some((position, o.clone()))
}

/// 主比例尺（key `x` / `y`）的坐标轴选项列表：`axis.y` 可以是数组（G2 一个比例尺多条坐标轴）。
/// 空列表表示关闭。
pub(crate) fn main_guides(view: &ViewPrep, key: &str) -> Vec<Opt> {
    let axis = view.opts.get("axis");
    if axis.is_false() {
        return Vec::new();
    }
    let off = view
        .scales
        .iter()
        .find(|s| &*s.key == key)
        .is_some_and(|s| s.opts.get("guide").is_false() || s.opts.get("axis").is_false());
    if off {
        return Vec::new();
    }
    match axis.get(key) {
        Opt::Bool(false) => Vec::new(),
        Opt::Arr(items) => items
            .iter()
            .filter(|g| !g.is_false())
            .map(|g| {
                if g.as_obj().is_some() {
                    g.clone()
                } else {
                    Opt::obj()
                }
            })
            .collect(),
        Opt::Obj(_) => vec![axis.get(key).clone()],
        _ => vec![Opt::Null],
    }
}

/// 主坐标轴里画在默认一侧（竖轴在左、横轴在下）的那条的下标；其余的由本模块画在对侧。
pub(crate) fn primary_guide(guides: &[Opt], vertical: bool) -> Option<usize> {
    guides.iter().position(|g| match g.get("position").str() {
        None => true,
        Some(p) => p == if vertical { "left" } else { "bottom" },
    })
}

/// 本模块负责的坐标轴：（比例尺下标，选项，是否主比例尺）。
fn side_axes(view: &ViewPrep, kind: CoordKind) -> Vec<(usize, Opt, bool)> {
    let mut out = Vec::new();
    for (si, desc) in view.scales.iter().enumerate() {
        if matches!(&*desc.key, "x" | "y") {
            let vertical = (&*desc.key == "x") == kind.transposed;
            let guides = main_guides(view, &desc.key);
            let primary = primary_guide(&guides, vertical);
            for (i, g) in guides.into_iter().enumerate() {
                if Some(i) != primary {
                    out.push((si, g, true));
                }
            }
        } else if let Some((_, o)) = component_axis(view, si) {
            out.push((si, o, false));
        }
    }
    out
}

/// 独立比例尺的副坐标轴：选项取比例尺自己的 guide（成员 mark 的 `axis.y`），
/// 位置取 `position`，默认 y 在右侧、x 在上方（G2 默认都在左 / 下，与主轴叠在一起；
/// 终端里分到对侧更清楚）。
fn secondary_axis(view: &ViewPrep, si: usize) -> Option<(&'static str, Opt)> {
    let desc = &view.scales[si];
    let dim = desc.name.trim_end_matches(|c: char| c.is_ascii_digit());
    if !matches!(dim, "x" | "y") || &*desc.key == dim || desc.key.contains('#') {
        return None;
    }
    if view.opts.get("axis").is_false()
        || desc.guide.is_false()
        || desc.opts.get("guide").is_false()
        || desc.opts.get("axis").is_false()
    {
        return None;
    }
    let o = if desc.guide.as_obj().is_some() {
        desc.guide.clone()
    } else {
        Opt::obj()
    };
    let position = match (o.get("position").str(), dim) {
        (Some("top"), _) => "top",
        (Some("bottom"), _) => "bottom2",
        (Some("left"), _) => "left2",
        (_, "x") => "top",
        _ => "right",
    };
    Some((position, o))
}

fn parallel_dims(view: &ViewPrep) -> Vec<(usize, usize)> {
    let mut dims: Vec<(usize, usize)> = view
        .scales
        .iter()
        .enumerate()
        .filter_map(|(si, d)| dimension(&d.name).map(|k| (k, si)))
        .collect();
    dims.sort();
    dims
}

fn axis_title(view: &ViewPrep, si: usize, o: &Opt) -> Option<String> {
    match o.get("title") {
        Opt::Bool(false) => None,
        Opt::Str(s) => Some(s.to_string()),
        _ => view.scales[si].fields.first().map(|f| f.to_string()),
    }
}

fn label_width(view: &ViewPrep, si: usize, target: usize) -> i32 {
    let s = view.scales[si].instantiate(&[], Some(target));
    s.ticks()
        .iter()
        .map(|t| width(&truncate(&s.format(t), 12)))
        .max()
        .unwrap_or(0)
}

/// 测量额外的边，并加入 `legends` 组件的连续大小图例。`rect` 是去掉标题和图例之后的区域。
pub(crate) fn reserve(
    view: &ViewPrep,
    kind: CoordKind,
    rect: (i32, i32, i32, i32),
    legends: &mut Vec<LegendPlan>,
) -> Reserve {
    let (vx, vy, vw, vh) = rect;
    let mut r = Reserve::default();
    // legends 组件：连续大小图例。
    let has_legends = view
        .marks
        .iter()
        .any(|m| m.state.opts.get("__component").str() == Some("legends"));
    if has_legends && !view.opts.get("legend").is_false() {
        for (si, desc) in view.scales.iter().enumerate() {
            if &*desc.name != "size" || !desc.kind.is_continuous() {
                continue;
            }
            let lo = view.opts.get("legend").get(&desc.key);
            if lo.is_false() {
                continue;
            }
            legends.push(LegendPlan {
                scale: si,
                channel: desc.name.clone(),
                title: lo
                    .get("title")
                    .str()
                    .map(str::to_string)
                    .or_else(|| desc.fields.first().map(|f| f.to_string())),
                continuous: true,
                items: Vec::new(),
                rect: (vx, vy + r.legend_rows, vw, 1),
                opts: lo.clone(),
            });
            r.legend_rows += 1;
        }
    }
    // 组件的独立坐标轴。
    if !kind.polar {
        for (si, o, _) in side_axes(view, kind) {
            // 与 `axes` 一致：竖向的副坐标轴都画在右侧，横向的画在上方。
            let vertical = view.scales[si].name.starts_with('x') == kind.transposed;
            if vertical {
                // 多条右侧坐标轴并排：每条占 轴线 + 空格 + 标签宽 + 1 格间隔。
                let target = ((vh / 3).clamp(2, 10)) as usize;
                let w = label_width(view, si, target) + 3;
                r.right_axes.push((si, w));
                r.right += w;
                r.title_row |= axis_title(view, si, &o).is_some();
            } else {
                r.top = r.top.max(2 + i32::from(axis_title(view, si, &o).is_some()));
            }
        }
    }
    // 平行坐标：竖排时标题在上、标签在轴线右侧；转置时标题在左、标签在轴线下方。
    if kind.parallel && !kind.polar {
        let dims = parallel_dims(view);
        let n = dims.len().max(2) as i32;
        let titles: Vec<String> = dims
            .iter()
            .map(|&(_, si)| {
                axis_title(view, si, view.opts.get("axis").get(&view.scales[si].key))
                    .unwrap_or_default()
            })
            .collect();
        let max_title = titles.iter().map(|t| width(t)).max().unwrap_or(0);
        if kind.transposed {
            r.left = (max_title.min(vw / 4) + 1).max(r.left);
            // 最后一个维度的轴线落在绘图区下边界的下一行，标签再下一行。
            r.bottom = r.bottom.max(2);
        } else {
            let spacing = (vw - 8) / (n - 1);
            r.top = r.top.max(if max_title < spacing { 1 } else { 2 });
            let labels = dims
                .iter()
                .map(|&(_, si)| label_width(view, si, 5))
                .max()
                .unwrap_or(0);
            r.right = r.right.max(labels + 1);
        }
    }
    let _ = vy;
    r
}

/// 一条轴的刻度（`tickFilter`、`labelFormatter` 与主坐标轴相同）：`along` 把归一化值映射成
/// 沿轴位置（格）。
fn ticks(s: &Scale, o: &Opt, along: impl Fn(f64) -> f64, vertical: bool) -> Vec<Tick> {
    let mut out: Vec<Tick> = crate::layout::tick_labels(s, o, 12)
        .into_iter()
        .map(|(value, p, label)| {
            let (fill, stroke) = crate::layout::tick_colors(o, &value, &label);
            Tick {
                label,
                pos: along(p),
                value,
                show: true,
                fill,
                stroke,
            }
        })
        .collect();
    if vertical {
        let mut last = i64::MIN;
        for t in &mut out {
            let row = t.pos.floor() as i64;
            t.show = row != last;
            if t.show {
                last = row;
            }
        }
    } else {
        let mut end = f64::NEG_INFINITY;
        for t in &mut out {
            let w = f64::from(width(&t.label));
            let start = t.pos - w / 2.0;
            t.show = start >= end + 1.0;
            if t.show {
                end = start + w;
            }
        }
    }
    out
}

/// 额外的坐标轴（在主坐标轴之后调用）。
pub(crate) fn axes(
    view: &ViewPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    plot: (f64, f64, f64, f64),
    extra: &Reserve,
) -> Vec<AxisPlan> {
    let (px, py, pw, ph) = plot;
    let mut out = Vec::new();
    if !kind.polar {
        for (si, o, main) in side_axes(view, kind) {
            let s = &scales[si];
            let is_x = s.name.starts_with('x');
            let vertical = is_x == kind.transposed;
            let t = ticks(
                s,
                &o,
                |p| {
                    let (cx, cy) = coord.map(if is_x { (p, 0.0) } else { (0.0, p) });
                    if vertical { cy } else { cx }
                },
                vertical,
            );
            // 右侧坐标轴按 reserve 里的顺序并排。
            let offset: i32 = extra
                .right_axes
                .iter()
                .take_while(|(i, _)| *i != si)
                .map(|(_, w)| *w)
                .sum();
            let (position, rect) = if vertical {
                (
                    "right",
                    ((px + pw) as i32 + offset, py as i32, 1, ph as i32),
                )
            } else {
                ("top", (px as i32, py as i32 - 1, pw as i32, 1))
            };
            // 主比例尺移到对侧的坐标轴保留网格线（与左侧 / 下方时的默认一致）。
            let grid = main
                && o.get("grid")
                    .bool()
                    .unwrap_or(!s.is_discrete() && vertical != kind.transposed);
            out.push(AxisPlan {
                position,
                scale: si,
                ticks: t,
                title: axis_title(view, si, &o),
                grid,
                line: o.get("line").bool().unwrap_or(true),
                colors: crate::model::AxisColors::of(&o),
                rect,
            });
        }
    }
    if kind.parallel && !kind.polar {
        let dims = parallel_dims(view);
        let n = dims.len();
        for (i, &(_, si)) in dims.iter().enumerate() {
            let o = view.opts.get("axis").get(&view.scales[si].key);
            if view.opts.get("axis").is_false() || o.is_false() {
                continue;
            }
            let s = &scales[si];
            let u = if n > 1 {
                i as f64 / (n - 1) as f64
            } else {
                0.5
            };
            let (ax, ay) = coord.map((u, 0.0));
            let t = ticks(
                s,
                o,
                |p| {
                    let (cx, cy) = coord.map((u, p));
                    if kind.transposed { cx } else { cy }
                },
                !kind.transposed,
            );
            let (position, rect) = if kind.transposed {
                ("parallelH", (px as i32, ay.floor() as i32, pw as i32, 1))
            } else {
                ("parallel", (ax.floor() as i32, py as i32, 1, ph as i32))
            };
            out.push(AxisPlan {
                position,
                scale: si,
                ticks: t,
                title: axis_title(view, si, o),
                grid: false,
                line: o.get("line").bool().unwrap_or(true),
                colors: crate::model::AxisColors::of(o),
                rect,
            });
        }
    }
    out
}

/// 雷达坐标系（parallel + polar）每个维度一条径向轴（G2 `axisRadar`）：刻度位置为归一化值，
/// 第一条轴带多边形网格（`gridConnect: 'line'`）。由 `render` 按维度角度绘制。
pub(crate) fn radar_axes(view: &ViewPrep, scales: &[Scale], kind: CoordKind) -> Vec<AxisPlan> {
    if !(kind.parallel && kind.polar) || view.opts.get("axis").is_false() {
        return Vec::new();
    }
    let dims = parallel_dims(view);
    let mut out = Vec::new();
    for (i, &(_, si)) in dims.iter().enumerate() {
        let o = view.opts.get("axis").get(&view.scales[si].key);
        if o.is_false() {
            continue;
        }
        let s = &scales[si];
        let mut t = ticks(s, o, |p| p, false);
        for tick in &mut t {
            tick.show = true;
        }
        out.push(AxisPlan {
            position: "radar",
            scale: si,
            ticks: t,
            title: axis_title(view, si, o),
            grid: i == 0 && o.get("grid").bool() != Some(false),
            line: o.get("line").bool().unwrap_or(true),
            // 维度序号与总数（render 由此算角度）。
            colors: crate::model::AxisColors::of(o),
            rect: (i as i32, dims.len() as i32, 0, 0),
        });
    }
    out
}

/// 绘制额外的坐标轴（`render::draw_axis` 不认识的位置）。
pub(crate) fn draw_axis(
    position: &str,
    axis: &AxisPlan,
    view: &ViewPlan,
    theme: &Theme,
    raster: &mut Raster,
) {
    let (vx, vy, vw, _) = view.rect;
    let right = vx + vw;
    let line_style = crate::render::tick_style(theme.axis, axis.colors.line, theme);
    let title_style = crate::render::tick_style(theme.muted, axis.colors.title, theme);
    let title_bold =
        crate::render::tick_style(theme.text, axis.colors.title, theme).with(attr::BOLD);
    let (x, y, w, h) = axis.rect;
    match position {
        "right" => {
            if axis.line {
                for yy in y..y + h {
                    raster.put(x, yy, '│', line_style);
                }
            }
            for t in &axis.ticks {
                let row = (t.pos.floor() as i32).clamp(y, y + h - 1);
                if axis.line {
                    raster.put(x, row, '├', line_style);
                }
                if t.show {
                    raster.text(x + 2, row, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                // 多条右侧坐标轴的标题在同一行从右往左排：最右的轴贴着视图右边，
                // 其余的结束在下一条轴标题开始之前。
                let rights: Vec<&AxisPlan> = view
                    .axes
                    .iter()
                    .filter(|a| a.position == "right" && a.title.is_some())
                    .collect();
                let index = rights
                    .iter()
                    .position(|a| std::ptr::eq(*a, axis))
                    .unwrap_or(0);
                let mut end = right;
                for later in rights.iter().skip(index + 1).rev() {
                    let t = later.title.as_deref().unwrap_or("");
                    end -= width(t).min(vw) + 2;
                }
                let room = (end - vx).max(1);
                let text = truncate(title, room);
                let tw = width(&text);
                raster.text((end - tw).max(vx), y - 1, &text, title_style, end);
            }
        }
        "top" => {
            if axis.line {
                for xx in x..x + w {
                    raster.put(xx, y, '─', line_style);
                }
            }
            for t in &axis.ticks {
                let col = t.pos.floor() as i32;
                if axis.line && col >= x && col < x + w {
                    raster.put(col, y, '┴', line_style);
                }
                if t.show {
                    let lw = width(&t.label);
                    let start = (col - lw / 2).clamp(vx, (right - lw).max(vx));
                    raster.text(start, y - 1, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                raster.text(x, (y - 2).max(vy), title, title_style, right);
            }
        }
        "parallel" => {
            let siblings: Vec<&AxisPlan> = view
                .axes
                .iter()
                .filter(|a| a.position == "parallel")
                .collect();
            let index = siblings
                .iter()
                .position(|a| std::ptr::eq(*a, axis))
                .unwrap_or(0);
            let spacing = if siblings.len() > 1 {
                (siblings[1].rect.0 - siblings[0].rect.0).max(1)
            } else {
                vw
            };
            if axis.line {
                for yy in y..y + h {
                    raster.put(x, yy, '│', line_style);
                }
            }
            for t in &axis.ticks {
                let row = (t.pos.floor() as i32).clamp(y, y + h - 1);
                if axis.line {
                    raster.put(x, row, '├', line_style);
                }
                if t.show {
                    raster.text(x + 1, row, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                // 标题放不下时两行错开，宽度可用两个间距。
                let stagger = siblings
                    .iter()
                    .filter_map(|a| a.title.as_ref())
                    .any(|t| width(t) >= spacing);
                let room = if stagger {
                    spacing * 2 - 1
                } else {
                    spacing - 1
                }
                .max(3);
                let text = truncate(title, room);
                let tw = width(&text);
                let row = if stagger && index % 2 == 0 {
                    y - 2
                } else {
                    y - 1
                };
                let start = (x - tw / 2).clamp(vx, (right - tw).max(vx));
                raster.text(start, row.max(vy), &text, title_bold, right);
            }
        }
        "parallelH" => {
            if axis.line {
                for xx in x..x + w {
                    raster.put(xx, y, '─', line_style);
                }
            }
            for t in &axis.ticks {
                let col = t.pos.floor() as i32;
                if axis.line && col >= x && col < x + w {
                    raster.put(col, y, '┬', line_style);
                }
                if t.show {
                    let lw = width(&t.label);
                    let start = (col - lw / 2).clamp(x, (right - lw).max(x));
                    raster.text(start, y + 1, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                let room = (x - vx - 1).max(3);
                raster.text(vx, y, &truncate(title, room), title_bold, x - 1);
            }
        }
        _ => {}
    }
}

/// 连续大小图例：`标题  最小值 ▁▂▃▄▅▆▇█ 最大值`。
pub(crate) fn draw_size_legend(
    l: &LegendPlan,
    view: &ViewPlan,
    theme: &Theme,
    raster: &mut Raster,
) {
    const RAMP: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let s = &view.scales[l.scale];
    let (x, y, w, _) = l.rect;
    let lo = s.format(&Value::Num(s.d0));
    let hi = s.format(&Value::Num(s.d1));
    let title = l.title.clone().unwrap_or_default();
    let ramp_w = 16.min((w - width(&lo) - width(&hi) - width(&title) - 4).max(4));
    let total =
        width(&title) + i32::from(!title.is_empty()) * 2 + width(&lo) + ramp_w + width(&hi) + 2;
    let mut cx = x + ((w - total) / 2).max(0);
    if !title.is_empty() {
        cx += raster.text(cx, y, &title, theme.text.with(attr::BOLD), x + w) + 2;
    }
    cx += raster.text(cx, y, &lo, theme.muted, x + w) + 1;
    for i in 0..ramp_w {
        let t = f64::from(i) / f64::from((ramp_w - 1).max(1));
        let ch = RAMP[((t * 7.0).round() as usize).min(7)];
        raster.put(cx + i, y, ch, crate::raster::Style::fg(theme.color));
    }
    raster.text(cx + ramp_w + 1, y, &hi, theme.muted, x + w);
}

#[cfg(test)]
#[path = "guide_test.rs"]
mod tests;
