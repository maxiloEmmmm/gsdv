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
use crate::scale::{Scale, is_position, parse_formatter};
use crate::theme::Theme;
use unicode_width::UnicodeWidthStr;

fn width(s: &str) -> i32 {
    UnicodeWidthStr::width(s) as i32
}

/// 布局需要额外留出的边（格）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Reserve {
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

/// 组件 mark 产生的独立位置比例尺（key 形如 `y@right`）。
fn component_axis(view: &ViewPrep, si: usize) -> Option<(&'static str, Opt)> {
    let desc = &view.scales[si];
    let (dim, pos) = desc.key.split_once('@')?;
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
            });
            r.legend_rows += 1;
        }
    }
    // 组件的独立坐标轴。
    if !kind.polar {
        for si in 0..view.scales.len() {
            let Some((position, o)) = component_axis(view, si) else {
                continue;
            };
            match position {
                "right" => {
                    let target = ((vh / 3).clamp(2, 10)) as usize;
                    r.right = r.right.max(label_width(view, si, target) + 2);
                }
                "top" => r.top = r.top.max(2 + i32::from(axis_title(view, si, &o).is_some())),
                _ => {}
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
            r.bottom = r.bottom.max(1);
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

fn format_with(s: &Scale, o: &Opt, v: &Value) -> String {
    match parse_formatter(o.get("labelFormatter")) {
        Some(crate::scale::Formatter::Number(f)) => {
            v.as_f64().map_or_else(|| v.to_string(), |x| f.format(x))
        }
        _ => s.format(v),
    }
}

/// 一条轴的刻度：`along` 把归一化值映射成沿轴位置（格）。
fn ticks(s: &Scale, o: &Opt, along: impl Fn(f64) -> f64, vertical: bool) -> Vec<Tick> {
    let mut out: Vec<Tick> = Vec::new();
    for v in s.ticks() {
        let p = s.map(&v);
        if p.is_nan() || !(-1e-9..=1.0 + 1e-9).contains(&p) {
            continue;
        }
        out.push(Tick {
            label: truncate(&format_with(s, o, &v), 12),
            pos: along(p + s.bandwidth() / 2.0),
            value: v,
            show: true,
        });
    }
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
) -> Vec<AxisPlan> {
    let (px, py, pw, ph) = plot;
    let mut out = Vec::new();
    if !kind.polar {
        for (si, s) in scales.iter().enumerate().take(view.scales.len()) {
            let Some((position, o)) = component_axis(view, si) else {
                continue;
            };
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
            let (position, rect) = match (position, vertical) {
                ("right" | "left2", true) => ("right", ((px + pw) as i32, py as i32, 1, ph as i32)),
                (_, true) => ("right", ((px + pw) as i32, py as i32, 1, ph as i32)),
                _ => ("top", (px as i32, py as i32 - 1, pw as i32, 1)),
            };
            out.push(AxisPlan {
                position,
                scale: si,
                ticks: t,
                title: axis_title(view, si, &o),
                grid: false,
                line: o.get("line").bool().unwrap_or(true),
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
    let (x, y, w, h) = axis.rect;
    match position {
        "right" => {
            if axis.line {
                for yy in y..y + h {
                    raster.put(x, yy, '│', theme.axis);
                }
            }
            for t in &axis.ticks {
                let row = (t.pos.floor() as i32).clamp(y, y + h - 1);
                if axis.line {
                    raster.put(x, row, '├', theme.axis);
                }
                if t.show {
                    raster.text(x + 2, row, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                let tw = width(title).min(vw);
                raster.text(
                    (right - tw).max(vx),
                    y - 1,
                    &truncate(title, vw),
                    theme.muted,
                    right,
                );
            }
        }
        "top" => {
            if axis.line {
                for xx in x..x + w {
                    raster.put(xx, y, '─', theme.axis);
                }
            }
            for t in &axis.ticks {
                let col = t.pos.floor() as i32;
                if axis.line && col >= x && col < x + w {
                    raster.put(col, y, '┴', theme.axis);
                }
                if t.show {
                    let lw = width(&t.label);
                    let start = (col - lw / 2).clamp(vx, (right - lw).max(vx));
                    raster.text(start, y - 1, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                raster.text(x, (y - 2).max(vy), title, theme.muted, right);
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
                    raster.put(x, yy, '│', theme.axis);
                }
            }
            for t in &axis.ticks {
                let row = (t.pos.floor() as i32).clamp(y, y + h - 1);
                if axis.line {
                    raster.put(x, row, '├', theme.axis);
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
                raster.text(
                    start,
                    row.max(vy),
                    &text,
                    theme.text.with(attr::BOLD),
                    right,
                );
            }
        }
        "parallelH" => {
            if axis.line {
                for xx in x..x + w {
                    raster.put(xx, y, '─', theme.axis);
                }
            }
            for t in &axis.ticks {
                let col = t.pos.floor() as i32;
                if axis.line && col >= x && col < x + w {
                    raster.put(col, y, '┬', theme.axis);
                }
                if t.show {
                    let lw = width(&t.label);
                    let start = (col - lw / 2).clamp(x, (right - lw).max(x));
                    raster.text(start, y + 1, &t.label, theme.muted, right);
                }
            }
            if let Some(title) = &axis.title {
                let room = (x - vx - 1).max(3);
                raster.text(
                    vx,
                    y,
                    &truncate(title, room),
                    theme.text.with(attr::BOLD),
                    x - 1,
                );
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
