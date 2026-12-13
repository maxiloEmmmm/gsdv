//! render 阶段：把布局结果光栅化成字符格画布，叠加交互状态（高亮、tooltip、十字线、框选）与动画。

use crate::animate;
use crate::canvas::{Canvas, Paint, Resolution};
use crate::color::Rgb;
use crate::layout::{Plan, truncate};
use crate::mark::DrawCtx;
use crate::metrics::{CellText, width};
use crate::model::{Element, LabelPlan, TooltipItem, ViewPlan};
use crate::opts::Opt;
use crate::raster::{Raster, Style, attr};
use crate::state::ChartState;
use crate::theme::Theme;
use std::collections::HashMap;
use std::sync::Arc;
use vizcomp::tooltip;
use vizcomp::{text, title};

/// 动画中图元相对终点的位移（格），用于移动它的标签。
#[derive(Debug, Clone, Copy)]
struct LabelShift {
    left: f64,
    right: f64,
    y: f64,
    /// 终点包围盒的右边界：标签在它右侧时跟随右端。
    end_x: f64,
}

/// 一帧里要画的图元（含动画中的几何与退场图元）。
struct AnimItem<'a> {
    el: &'a Element,
    animated: Option<Element>,
    res: Resolution,
    /// 绘制批次：0 退场（先画、裁剪到整个视图——绘图区可能已经缩小），1 静止，2 跨行移动（后画，压在上面）。
    order: u8,
}

/// 带方向（转置时纵向）上，动画中的图元离终点是否还有明显距离（超过 1/20 格）。
fn band_moving(animated: &Element, el: &Element, view: &ViewPlan) -> bool {
    if view.kind.polar || animated.norm.is_empty() || el.norm.is_empty() {
        return false;
    }
    let (a, b) = (view.coord.map(animated.norm[0]), view.coord.map(el.norm[0]));
    let d = if view.kind.transposed {
        a.1 - b.1
    } else {
        a.0 - b.0
    };
    d.abs() > 0.05
}

/// 渲染时的动画输入。
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    /// 上一份布局（数据更新时做 morph）。
    pub previous: Option<&'a Plan>,
    /// 动画进度 0..=1；1 表示没有动画。
    pub progress: f64,
    /// 图片（G2 image mark 的 `src` → 图片数据）。
    pub images: Option<&'a crate::image::ImageStore>,
    /// 动画开始后经过的毫秒数（逐图元的延迟、时长按它算）。
    pub elapsed: f64,
    /// 没有单独指定时长的图元所用的基准时长（毫秒）。
    pub base: f64,
}

impl Frame<'_> {
    /// 动画时钟。
    pub fn clock(&self) -> animate::Clock {
        animate::Clock {
            elapsed: self.elapsed,
            progress: self.progress,
            base: self.base,
        }
    }
}

impl Default for Frame<'_> {
    fn default() -> Self {
        Frame {
            previous: None,
            progress: 1.0,
            images: None,
            elapsed: f64::INFINITY,
            base: 0.0,
        }
    }
}

/// tooltip 内容（宿主也可以用它自己画）。
#[derive(Debug, Clone, PartialEq)]
pub struct TooltipContent {
    /// 视图。
    pub view: usize,
    /// 锚点（格）。
    pub x: i32,
    /// 锚点（行）。
    pub y: i32,
    /// 标题与各项（vizcomp 的内容结构，egui 后端用同一个）。
    pub body: vizcomp::tooltip::Content<Option<Rgb>>,
    /// 涉及的图元（共享 tooltip 时每项一个，单个图元命中时只有它自己）。
    pub elements: Vec<u32>,
    /// 十字线 x（共享 tooltip 时）。
    pub crosshair_x: Option<i32>,
}

/// 渲染。
pub fn render(plan: &Plan, state: &ChartState, frame: Frame<'_>, raster: &mut Raster) {
    render_with(plan, state, frame, raster, &mut Canvas::default());
}

/// 渲染，复用调用方保存的画布（[`crate::Chart`] 每帧用同一块：子像素缓冲不重新分配，
/// 每组图元前只清上次画过的范围）。
pub fn render_with(
    plan: &Plan,
    state: &ChartState,
    frame: Frame<'_>,
    raster: &mut Raster,
    canvas: &mut Canvas,
) {
    let background = plan.themes.first().and_then(|t| t.background);
    raster.reset(plan.width, plan.height, background);
    let mut glyphs = Vec::new();
    let previous: HashMap<&Arc<str>, &Element> = frame
        .previous
        .map(|p| p.elements.iter().map(|e| (&e.key, e)).collect())
        .unwrap_or_default();
    for (vi, view) in plan.views.iter().enumerate() {
        let theme = &plan.themes[vi];
        if theme.background.is_some() && theme.background != background {
            let (x, y, w, h) = view.rect;
            raster.fill_bg(x, y, w, h, theme.background);
        }
        let areas = draw_view_areas(view, theme, raster);
        if view.kind.three {
            crate::three::draw_axes(view, theme, raster, canvas);
        } else {
            draw_grid(view, theme, raster, canvas);
        }
        let mut shifts: HashMap<u32, LabelShift> = HashMap::new();
        draw_marks(
            plan,
            vi,
            view,
            theme,
            state,
            frame,
            &previous,
            raster,
            canvas,
            &mut glyphs,
            &mut shifts,
        );
        // 动画中：类别轴的刻度标签跟着图元从旧位置移到新位置（否则名字先跳到新顺序，和条对不上）。
        match frame.previous.and_then(|p| p.views.get(vi)) {
            Some(prev) if frame.progress < 1.0 => {
                let mut moving = view.clone();
                animate::interpolate_axes(
                    &mut moving,
                    prev,
                    animate::view_ease(plan, vi, frame.progress),
                );
                draw_axes(&moving, theme, raster);
            }
            _ => draw_axes(view, theme, raster),
        }
        // 动画中：数值标签从旧值数到新值（同一图元的第 k 个标签对应）。
        let tween = match frame.previous {
            Some(prev) if frame.progress < 1.0 => Some((
                previous_label_texts(prev, vi),
                animate::view_ease(plan, vi, frame.progress),
            )),
            _ => None,
        };
        draw_labels(
            plan,
            view,
            theme,
            state,
            raster,
            canvas,
            &shifts,
            tween.as_ref(),
        );
        draw_breaks(view, theme, raster);
        draw_legends(vi, view, theme, state, raster, frame.images);
        draw_title(view, theme, raster);
        draw_captions(view, theme, raster);
        draw_widgets(view, theme, raster);
        draw_view_frames(view, theme, raster);
        fix_area_contrast(&areas, raster);
    }
    // 覆盖层：框选、tooltip。
    if let Some((a, b)) = state.brush {
        draw_brush(
            plan,
            a,
            b,
            plan.themes.first().cloned().unwrap_or_default(),
            raster,
        );
    }
    crate::pointer::draw_overlay(plan, state, raster);
    if let Some(tip) = tooltip(plan, state, raster) {
        let theme = plan.themes.get(tip.view).cloned().unwrap_or_default();
        draw_tooltip(&tip, &plan.views[tip.view], &theme, raster);
    }
}

fn draw_grid(view: &ViewPlan, theme: &Theme, raster: &mut Raster, canvas: &mut Canvas) {
    if view.kind.polar {
        draw_polar_grid(view, theme, raster, canvas);
        draw_polar_axis_line(view, theme, raster, canvas);
    }
    let (px, py, pw, ph) = view.plot;
    for axis in &view.axes {
        if !axis.grid || axis.colors.grid_line == crate::model::GridLine::Hidden {
            continue;
        }
        let style = tick_style(theme.grid, grid_stroke(axis.colors.grid, theme), theme);
        let (grid_h, grid_v) = axis.colors.grid_line.glyphs(theme.grid_h, theme.grid_v);
        match axis.position {
            "left" | "right" => {
                for t in &axis.ticks {
                    let row = t.pos.floor() as i32;
                    // 落在绘图区外的刻度（定义域端点正好在下边界）不画网格线。
                    if row < py as i32 || row >= (py + ph) as i32 {
                        continue;
                    }
                    if row >= (py + ph) as i32 - 1
                        && view.axes.iter().any(|a| a.position == "bottom" && a.line)
                    {
                        continue;
                    }
                    for x in px as i32..(px + pw) as i32 {
                        raster.put(x, row, grid_h, style);
                    }
                }
            }
            "bottom" | "top" => {
                for t in &axis.ticks {
                    let col = t.pos.floor() as i32;
                    if col < px as i32 || col >= (px + pw) as i32 {
                        continue;
                    }
                    for y in py as i32..(py + ph) as i32 {
                        raster.put(col, y, grid_v, style);
                    }
                }
            }
            _ => {}
        }
    }
}

/// 极坐标同心环之间至少相隔的视觉格（约两行）。
const POLAR_RING_GAP: f64 = 4.0;
/// 半径小于这个视觉格数的环不画。
const POLAR_MIN_RING: f64 = 3.0;
/// 辐射线在外圈上至少相隔的视觉格。
const POLAR_SPOKE_GAP: f64 = 6.0;

/// 极坐标网格：同心圆（或 `gridConnect: 'line'` / 雷达的多边形）与辐射线，弱化颜色的盲文线，
/// 画在图元之下。网格要让位于数据：同心环按屏幕上的间距抽稀（至少约两行一圈），辐射线
/// 在外圈上太密时隔几条画一条、从相邻两条间距约两行的半径开始画，否则在圆心附近挤成一团点阵。
fn draw_polar_grid(view: &ViewPlan, theme: &Theme, raster: &mut Raster, canvas: &mut Canvas) {
    let coord = &view.coord;
    let aspect = coord.aspect;
    let ((cx, cy), _) = coord.center();
    let dist = |p: (f64, f64)| (p.0 - cx).hypot((p.1 - cy) / aspect);
    // 角度方向的位置（归一化 x）：圆弧轴的刻度，或雷达各维度。
    let arc = view.axes.iter().find(|a| a.position == "arc");
    let radar: Vec<&crate::model::AxisPlan> =
        view.axes.iter().filter(|a| a.position == "radar").collect();
    let angles: Vec<f64> = if radar.is_empty() {
        arc.map(|a| a.ticks.iter().map(|t| t.pos).collect())
            .unwrap_or_default()
    } else {
        radar
            .iter()
            .map(|a| f64::from(a.rect.0) / f64::from(a.rect.1.max(1)))
            .collect()
    };
    // 辐射线（圆弧轴的网格、雷达的轴线）。
    let mut spokes: Vec<f64> = Vec::new();
    let shows_grid =
        |a: &crate::model::AxisPlan| a.grid && a.colors.grid_line != crate::model::GridLine::Hidden;
    // radial 的 x 是半径方向的类别：它的网格不是辐射线（按角度画出来是起止角之间的弦）。
    if (!view.kind.radial && arc.is_some_and(shows_grid)) || radar.iter().any(|a| a.line) {
        spokes = angles.clone();
    }
    // 同心环：（归一化半径，是否多边形）。
    let mut rings: Vec<(f64, bool)> = Vec::new();
    let mut ring_color = None;
    for axis in &view.axes {
        match axis.position {
            "radius" | "radius-line" | "radar" if shows_grid(axis) && ring_color.is_none() => {
                ring_color = axis.colors.grid;
            }
            _ => {}
        }
        match axis.position {
            "radius" | "radius-line" if shows_grid(axis) => {
                let polygon = axis.position == "radius-line" && angles.len() >= 3;
                rings.extend(axis.ticks.iter().map(|t| (t.pos, polygon)));
            }
            "radar" if shows_grid(axis) => {
                rings.extend(axis.ticks.iter().map(|t| (t.pos, angles.len() >= 3)));
            }
            _ => {}
        }
    }
    if spokes.is_empty() && rings.is_empty() {
        return;
    }
    canvas.reset(
        Resolution::Braille,
        u32::from(raster.width()),
        u32::from(raster.height()),
    );
    let grid_color = theme
        .grid
        .fg
        .or(theme.background.map(|b| b.lerp(Rgb(128, 128, 128), 0.6)))
        .unwrap_or(Rgb(90, 90, 90));
    // `gridStroke`：按白色页面写的颜色在终端底色上看不清时退回主题色（同 tick_style）。
    let paint = |c: Option<Rgb>| {
        let c = grid_stroke(c, theme).unwrap_or(grid_color);
        Paint::opaque(c, 0, crate::raster::NO_ELEMENT)
    };
    canvas.set_paint(paint(ring_color));
    // 由外向内画（最外圈是边界，总保留）；与上一个保留的环相距不到 RING_GAP 的环跳过：
    // 一行一圈的同心环在终端里只是一片点阵，盖过数据。
    rings.sort_by(|a, b| {
        let r = |pos: f64| dist(coord.map((0.0, pos)));
        r(b.0).total_cmp(&r(a.0))
    });
    let mut last_r = f64::INFINITY;
    for &(pos, polygon) in &rings {
        let pts: Vec<(f64, f64)> = if polygon {
            let mut v: Vec<(f64, f64)> = angles.iter().map(|&u| coord.map((u, pos))).collect();
            v.push(v[0]);
            v
        } else {
            (0..=96)
                .map(|i| coord.map((f64::from(i) / 96.0, pos)))
                .collect()
        };
        // 半径太小的环只是一团点。
        let r = pts.iter().map(|&p| dist(p)).fold(0.0, f64::max);
        if r < POLAR_MIN_RING || last_r - r < POLAR_RING_GAP {
            continue;
        }
        last_r = r;
        canvas.polyline(&pts);
    }
    canvas.set_paint(paint(arc.and_then(|a| a.colors.grid)));
    if spokes.len() >= 2 {
        // 外圈上相邻辐射线的平均间距（视觉格）。
        let ends: Vec<((f64, f64), (f64, f64))> = spokes
            .iter()
            .map(|&u| {
                let (a, b) = (coord.map((u, 1.0)), coord.map((u, 0.0)));
                if dist(a) <= dist(b) { (a, b) } else { (b, a) }
            })
            .collect();
        let gap = ends
            .windows(2)
            .map(|w| (w[0].1.0 - w[1].1.0).hypot((w[0].1.1 - w[1].1.1) / aspect))
            .sum::<f64>()
            / (ends.len() - 1) as f64;
        // 外圈上间距不到 POLAR_SPOKE_GAP 时隔几条画一条。
        let step = if gap > 0.0 && gap < POLAR_SPOKE_GAP {
            (POLAR_SPOKE_GAP / gap).ceil() as usize
        } else {
            1
        };
        let gap = gap * step as f64;
        for &(inner, outer) in ends.iter().step_by(step) {
            let r_out = dist(outer);
            if r_out < 1e-9 {
                continue;
            }
            // 从相邻两条间距约 POLAR_RING_GAP 的半径开始画；起点离圆心很近时直接画到内圈。
            let from = (POLAR_RING_GAP / gap.max(1e-9)).min(1.0);
            let from = if from * r_out < POLAR_MIN_RING {
                0.0
            } else {
                from
            };
            let from = from.max(dist(inner) / r_out);
            let start = (cx + (outer.0 - cx) * from, cy + (outer.1 - cy) * from);
            canvas.line(start.0, start.1, outer.0, outer.1);
        }
    } else if let [u] = spokes[..] {
        let (a, b) = (coord.map((u, 1.0)), coord.map((u, 0.0)));
        canvas.line(a.0, a.1, b.0, b.1);
    }
    let mut tmp = Raster::new(raster.width(), raster.height());
    canvas.composite(&mut tmp, 0, 0);
    for y in 0..raster.height() {
        for x in 0..raster.width() {
            let c = tmp.cell(x, y);
            if c.ch != ' ' {
                raster.put(
                    i32::from(x),
                    i32::from(y),
                    c.ch,
                    Style {
                        fg: c.fg,
                        bg: None,
                        attrs: theme.grid.attrs,
                    },
                );
            }
        }
    }
}

/// 圆弧轴（极坐标的 x）的 `line: true`：沿外圈画一圈轴线（盲文细线，轴线颜色），在图元之下。
/// radial 的 x 是半径方向，没有外圈轴线。
fn draw_polar_axis_line(view: &ViewPlan, theme: &Theme, raster: &mut Raster, canvas: &mut Canvas) {
    let Some(axis) = view
        .axes
        .iter()
        .find(|a| a.position == "arc" && a.line && !view.kind.radial)
    else {
        return;
    };
    canvas.reset(
        Resolution::Braille,
        u32::from(raster.width()),
        u32::from(raster.height()),
    );
    let style = tick_style(theme.axis, axis.colors.line, theme);
    let color = style.fg.unwrap_or(Rgb(150, 150, 150));
    canvas.set_paint(Paint::opaque(color, 0, crate::raster::NO_ELEMENT));
    let coord = &view.coord;
    let pts: Vec<(f64, f64)> = (0..=192)
        .map(|i| coord.map((f64::from(i) / 192.0, 0.0)))
        .collect();
    canvas.polyline(&pts);
    let mut tmp = Raster::new(raster.width(), raster.height());
    canvas.composite(&mut tmp, 0, 0);
    for y in 0..raster.height() {
        for x in 0..raster.width() {
            let c = tmp.cell(x, y);
            if c.ch != ' ' {
                raster.put(
                    i32::from(x),
                    i32::from(y),
                    c.ch,
                    Style {
                        fg: c.fg,
                        bg: None,
                        attrs: style.attrs,
                    },
                );
            }
        }
    }
}

/// 图元在当前交互状态下的颜色（未混合透明度）、属性与优先级。透明度由画布合成时处理
/// （与下层颜色混合），字形与文字用 [`Theme::apply_opacity`]。
fn element_style(
    el: &Element,
    state: &ChartState,
    view_index: usize,
    view: &ViewPlan,
    theme: &Theme,
) -> (Rgb, u8, u16, crate::mark::Tint) {
    let mut color = el.color;
    let mut tint = crate::mark::Tint::default();
    let mut attrs = 0u8;
    let mut priority = 0u16;
    let mut faded = false;
    if !state.active.is_empty() {
        if state.active.contains(&el.key) {
            priority += 2;
            attrs |= attr::BOLD;
        } else {
            faded = true;
        }
    }
    if !state.selected.is_empty() {
        if state.selected.contains(&el.key) {
            priority += 3;
            attrs |= attr::BOLD;
        } else {
            faded = true;
        }
    }
    if let Some(focus) = &state.focus
        && *focus == el.key
    {
        priority += 2;
        attrs |= attr::BOLD;
    }
    for ((v, key), value) in &state.legend_active {
        if *v == view_index
            && view
                .scales
                .iter()
                .any(|s| &s.key == key && &*s.name == "color")
            && el.color_value.to_key() != *value
        {
            faded = true;
        }
    }
    if faded {
        color = theme.fade(color);
        tint.push(
            theme.background.unwrap_or(Rgb(110, 110, 110)),
            theme.inactive_fade,
        );
    }
    let before = color;
    crate::pointer::emphasize(el, state, &mut color, &mut attrs, &mut priority);
    if color != before {
        tint.push(Rgb(255, 255, 255), 0.2);
    }
    (color, attrs, priority, tint)
}

/// 按 mark 顺序光栅化一个视图的图元（含动画、退场图元），text mark 带上视图的文字区。
/// 例：散点 + 文字两个 mark -> 先合成点的盲文 / 字形，再写文字。
#[allow(clippy::too_many_arguments)]
fn draw_marks(
    plan: &Plan,
    vi: usize,
    view: &ViewPlan,
    theme: &Theme,
    state: &ChartState,
    frame: Frame<'_>,
    previous: &HashMap<&Arc<str>, &Element>,
    raster: &mut Raster,
    canvas: &mut Canvas,
    glyphs: &mut Vec<(i32, i32, char, Style, u32)>,
    shifts: &mut HashMap<u32, LabelShift>,
) {
    // 本视图里已经写下字形的格（后面的细线不覆盖它们）。
    let mut protected: Vec<(i32, i32)> = Vec::new();
    let mut placements: Vec<crate::image::ImagePlacement> = Vec::new();
    let current_keys: std::collections::HashSet<&Arc<str>> =
        if frame.previous.is_some() && frame.progress < 1.0 {
            plan.elements.iter().map(|e| &e.key).collect()
        } else {
            Default::default()
        };
    for (mi, range) in view.marks.iter().enumerate() {
        let els = &plan.elements[range.start as usize..range.end as usize];
        let Some((mark, mark_opts, mark_kind)) = plan.marks.get(vi).and_then(|m| m.get(mi)) else {
            continue;
        };
        // 退场：上一份布局里同一 mark 有、这一份没有的图元（例如掉出前 N 名的条）。
        let exiting: Vec<&Element> = match frame.previous {
            Some(prev) if frame.progress < 1.0 => prev
                .views
                .get(vi)
                .and_then(|v| v.marks.get(mi))
                .map(|r| &prev.elements[r.start as usize..r.end as usize])
                .unwrap_or_default()
                .iter()
                .filter(|e| !current_keys.contains(&e.key))
                .collect(),
            _ => Vec::new(),
        };
        if els.is_empty() && exiting.is_empty() {
            continue;
        }
        let mut items: Vec<AnimItem<'_>> = Vec::with_capacity(els.len() + exiting.len());
        let prev_view = frame.previous.and_then(|p| p.views.get(vi));
        for el in els {
            let prev = previous.get(&el.key).copied();
            let rebased = prev.and_then(|p| animate::rebase(p, prev_view?, view));
            let animated = animate::frame(
                el,
                rebased.as_ref().or(prev),
                frame.clock(),
                view,
                mark_kind,
                mark_opts,
                theme,
            );
            let moving = animated
                .as_ref()
                .is_some_and(|a| previous.contains_key(&el.key) && band_moving(a, el, view));
            // 跨行（转置）/ 跨列移动的条：带方向按半格画，位置连续滑动，而不是整格跳。
            let res = match (moving, el.resolution) {
                (true, Resolution::EighthsH) => Resolution::HalfBlock,
                (true, Resolution::EighthsV) => Resolution::Quadrant,
                (_, r) => r,
            };
            items.push(AnimItem {
                el,
                animated,
                res,
                order: 1 + u8::from(moving),
            });
        }
        for el in exiting {
            let rebased = prev_view.and_then(|pv| animate::rebase(el, pv, view));
            let Some(mut a) = animate::exit(
                rebased.as_ref().unwrap_or(el),
                frame.clock(),
                view,
                mark_kind,
                mark_opts,
                theme,
            ) else {
                continue;
            };
            // 退场图元不参与命中（id 不在新布局里）。
            a.id = u32::MAX;
            items.push(AnimItem {
                el,
                animated: Some(a),
                res: el.resolution,
                order: 0,
            });
        }
        // 先画静止的，再画移动中的（移动的条从别的条上方滑过）。
        let mut groups: Vec<(u8, Resolution)> = items.iter().map(|i| (i.order, i.res)).collect();
        groups.sort_by_key(|&(o, r)| (o, r as u8));
        groups.dedup();
        for (order, res) in groups {
            canvas.reset(res, u32::from(raster.width()), u32::from(raster.height()));
            glyphs.clear();
            let mut effects = crate::shape::Effects::default();
            for item in items.iter().filter(|i| i.order == order && i.res == res) {
                let el = item.el;
                let (fill, attrs, priority, tint) = element_style(el, state, vi, view, theme);
                let (color, dim) = theme.apply_opacity(fill, el.opacity);
                let animated = &item.animated;
                if let Some(a) = animated.as_ref().filter(|a| a.id != u32::MAX) {
                    // 动画中的图元：记录包围盒位移，标签跟着走（否则标签先跳到终点、与图元错位）。
                    let bbox = a
                        .norm
                        .iter()
                        .map(|&p| view.coord.map(p))
                        .filter(|p| p.0.is_finite() && p.1.is_finite())
                        .fold(
                            (
                                f64::INFINITY,
                                f64::INFINITY,
                                f64::NEG_INFINITY,
                                f64::NEG_INFINITY,
                            ),
                            |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
                        );
                    if bbox.0.is_finite() && el.bbox.0.is_finite() {
                        shifts.insert(
                            el.id,
                            LabelShift {
                                left: bbox.0 - el.bbox.0,
                                right: bbox.2 - el.bbox.2,
                                y: (bbox.1 + bbox.3 - el.bbox.1 - el.bbox.3) / 2.0,
                                end_x: el.bbox.2,
                            },
                        );
                    }
                }
                let el = animated.as_ref().unwrap_or(el);
                let adjusted = crate::pointer::adjust(el, state, view);
                let el = adjusted.as_ref().unwrap_or(el);
                let mut ctx = DrawCtx {
                    canvas,
                    glyphs,
                    coord: &view.coord,
                    kind: view.kind,
                    theme,
                    color,
                    fill,
                    opacity: el.opacity,
                    attrs: attrs | dim,
                    priority: priority + (mi as u16) * 8,
                    opts: mark_opts,
                    tint,
                    images: frame.images,
                    placements: &mut placements,
                    effects: &mut effects,
                    text_area: view.text_area,
                    row_style: el.style.as_deref(),
                };
                // rough 渲染器（`style.roughness`，或者只有 rough 才有的 `fillStyle`）：手绘抖动的线与轮廓。
                let rough = mark_opts
                    .at("style.roughness")
                    .num()
                    .or_else(|| (!mark_opts.at("style.fillStyle").is_null()).then_some(1.0));
                ctx.canvas
                    .set_rough(rough.map_or(0.0, |r| r.clamp(0.0, 10.0) * 0.6));
                if !custom_element_shape(mark_kind, el, &mut ctx) {
                    mark.draw(el, &mut ctx);
                }
            }
            // 子像素图形裁剪到绘图区（极坐标用整个视图），避免压住坐标轴标签；
            // `clip: false` 关闭。字形与文字不裁剪（标注常放在绘图区外）。
            let clip_off = plan
                .marks
                .get(vi)
                .and_then(|m| m.get(mi))
                .is_some_and(|(_, o, _)| o.get("clip").is_false());
            // 图片常放在绘图区外（logo、图标），与字形一样不裁剪到绘图区。
            let clip = if view.kind.polar || clip_off || order == 0 || &**mark_kind == "image" {
                (
                    view.rect.0,
                    view.rect.1,
                    view.rect.0 + view.rect.2,
                    view.rect.1 + view.rect.3,
                )
            } else {
                let (px, py, pw, ph) = view.plot;
                (
                    px.floor() as i32,
                    py.floor() as i32,
                    (px + pw).ceil() as i32,
                    (py + ph).ceil() as i32,
                )
            };
            // 细线（盲文）合成到已有字形（散点、符号、文字）的格上时，字形优先：
            // 一个盲文格只画得出几个点，盖住 ● 等于把点删掉；G2 里线从点上穿过，点仍然看得见。
            let thin = res == Resolution::Braille;
            let saved: Vec<(i32, i32, crate::raster::Cell, Option<u32>)> = if thin {
                protected
                    .iter()
                    .filter_map(|&(x, y)| {
                        let (cx, cy) = (u16::try_from(x).ok()?, u16::try_from(y).ok()?);
                        Some((x, y, raster.cell(cx, cy), raster.hit(cx, cy)))
                    })
                    .collect()
            } else {
                Vec::new()
            };
            canvas.composite_clip(raster, 0, 0, clip);
            for (x, y, cell, hit) in saved {
                if let Some(c) = raster.cell_mut(x, y) {
                    *c = cell;
                }
                if let Some(id) = hit {
                    raster.set_hit(x, y, id);
                }
            }
            // 数据图元的字形（点、箭头、符号）与子像素图形一样裁剪到绘图区，免得压住坐标轴和刻度标签；
            // 文字类 mark 常故意放在绘图区外（标注），不裁剪。
            let clip_glyphs = !clip_off
                && plan
                    .marks
                    .get(vi)
                    .and_then(|m| m.get(mi))
                    .is_some_and(|(_, _, kind)| {
                        !matches!(&**kind, "text" | "image" | "shape" | "connector")
                    });
            for p in placements.drain(..) {
                raster.push_image(p);
            }
            let text_mark = &**mark_kind == "text";
            for &(x, y, ch, style, id) in glyphs.iter() {
                let inside = (clip.0..clip.2).contains(&x) && (clip.1..clip.3).contains(&y);
                if clip_glyphs && !inside {
                    continue;
                }
                raster.put(x, y, ch, style);
                // 文字压在色块上：底色是色块看起来的颜色（`put` 继承），字色不够清楚时调亮 / 调暗。
                if text_mark && ch != ' ' {
                    ensure_text_contrast(raster, x, y, theme.background);
                }
                raster.set_hit(x, y, id);
                if ch != ' ' {
                    protected.push((x, y));
                }
            }
            apply_effects(&effects, raster, &mut protected);
        }
        if !area_like(mark_kind) && !matches!(&**mark_kind, "text" | "image") {
            legible_strokes(raster, view, theme, els);
        }
        // 阴影（`shadowColor` + `shadowBlur` / `shadowOffsetX` / `Y`）与模糊（`filter: blur(…)`）：
        // 画完这个 mark 之后按它占的格投到旁边的格上（格的背景色与效果色混合）。
        let style = mark_opts.get("style");
        let shadow = crate::shape::Shadow::from_style(style);
        let blur = crate::shape::blur_radius(style);
        if shadow.is_some() || blur.is_some() {
            cast_shadow(raster, range.clone(), view, theme, shadow, blur);
        }
    }
}

/// 区域类 mark（颜色是填充）：对比度回退在布局时按页面底色做（区域 ≥ 2）。
pub(crate) fn area_like(kind: &str) -> bool {
    matches!(
        kind,
        "interval"
            | "area"
            | "rect"
            | "range"
            | "rangeX"
            | "rangeY"
            | "cell"
            | "polygon"
            | "density"
            | "heatmap"
            | "image"
    )
}

/// 线、点类 mark 画完之后：显式写的颜色（没有颜色通道）和黑、灰（几乎没有彩度，多半是按白色页面
/// 写的）画在页面底色（主题背景，未知时假定深色底）上的格调整到对比度 ≥ 3（保持色相，只调亮度）：
/// 深色终端上的黑色影线、连线调亮；压在填充上的格不动（地图上浅灰州上的黑色航线、白色州界）。
fn legible_strokes(raster: &mut Raster, view: &ViewPlan, theme: &Theme, els: &[Element]) {
    let Some(first) = els.first().map(|e| e.id) else {
        return;
    };
    let wanted: Vec<bool> = els
        .iter()
        .map(|e| e.color_value.is_null() || saturation(e.color) < 0.15)
        .collect();
    if !wanted.contains(&true) {
        return;
    }
    let page = theme.background.unwrap_or(crate::raster::ASSUMED_DARK);
    let (x, y, w, h) = view.rect;
    for yy in y.max(0)..(y + h).min(i32::from(raster.height())) {
        for xx in x.max(0)..(x + w).min(i32::from(raster.width())) {
            let Some(id) = raster.hit(xx as u16, yy as u16) else {
                continue;
            };
            let k = id.wrapping_sub(first) as usize;
            if !wanted.get(k).copied().unwrap_or(false) {
                continue;
            }
            let Some(cell) = raster.cell_mut(xx, yy) else {
                continue;
            };
            // 只看画在页面底色上的格：压在填充上的线（地图上的白色州界、浅色州上的黑色航线）是图元
            // 之间的关系，按白色页面设计的配色在填充上照样成立。
            if matches!(cell.ch, ' ' | '█') || cell.bg.is_some_and(|b| Some(b) != theme.background)
            {
                continue;
            }
            let bg = cell.bg.unwrap_or(page);
            if let Some(fg) = cell.fg.filter(|f| f.contrast(bg) < 3.0) {
                cell.fg = Some(fg.legible_on(bg, 3.0));
            }
        }
    }
}

/// HSL 饱和度（0..1）。
fn saturation(c: Rgb) -> f64 {
    let (_, s, _) = c.to_hsl();
    s
}

/// 格级阴影与光晕：`range` 内的图元占的格（命中表）是"本体"；阴影按偏移（px 换算成格）投出去，
/// 模糊半径内的格按距离渐淡；`blur` 用本体自己的颜色向四周晕开。只改本体以外、不是整格色块的格的背景
/// （阴影在图形后面）。
fn cast_shadow(
    raster: &mut Raster,
    range: std::ops::Range<u32>,
    view: &ViewPlan,
    theme: &Theme,
    shadow: Option<crate::shape::Shadow>,
    blur: Option<f64>,
) {
    let (vx, vy, vw, vh) = view.rect;
    let aspect = view.coord.aspect;
    let mut body: HashMap<(i32, i32), Rgb> = HashMap::new();
    for y in vy.max(0)..(vy + vh).min(i32::from(raster.height())) {
        for x in vx.max(0)..(vx + vw).min(i32::from(raster.width())) {
            if raster
                .hit(x as u16, y as u16)
                .is_some_and(|id| range.contains(&id))
            {
                let cell = raster.cell(x as u16, y as u16);
                if let Some(c) = crate::canvas::backdrop(&cell).or(cell.fg) {
                    body.insert((x, y), c);
                }
            }
        }
    }
    if body.is_empty() {
        return;
    }
    let page = theme.background.unwrap_or(Rgb(30, 30, 30));
    // 每个目标格：（颜色, 强度）取最强的一个。
    let mut target: HashMap<(i32, i32), (Rgb, f64)> = HashMap::new();
    let mut spread = |(x, y): (i32, i32), color: Rgb, alpha: f64, blur_px: f64| {
        let (rx, ry) = (
            (blur_px / 8.0)
                .round()
                .max(f64::from(u8::from(blur_px > 0.0))) as i32,
            (blur_px * aspect / 8.0).round() as i32,
        );
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let d = (f64::from(dx) / f64::from(rx.max(1)))
                    .hypot(f64::from(dy) / f64::from(ry.max(1)));
                if d > 1.0 + 1e-9 {
                    continue;
                }
                // 本体偏移后的格是实影，模糊半径里的格是淡得多的晕。
                let a = if dx == 0 && dy == 0 {
                    alpha
                } else {
                    alpha * 0.45 * (1.0 - d * 0.5)
                };
                let e = target.entry((x + dx, y + dy)).or_insert((color, 0.0));
                if a > e.1 {
                    *e = (color, a);
                }
            }
        }
    };
    // 不知道终端底色时，灰黑色的阴影（按白色页面写的"变暗"）画不出来：深色底上看不见，浅色底上
    // 按深色底算出的颜色又是一块黑。有颜色的阴影照画成光晕；很浅的颜色（白色页面上的淡粉影，
    // contributor）强度压低，是一圈淡淡的同色光晕，不是一圈亮光。
    let shadow = shadow
        .filter(|s| theme.background.is_some() || saturation(s.color) > 0.25)
        .map(|mut s| {
            if theme.background.is_none() && s.color.luminance() >= 0.6 {
                s.alpha = s.alpha.min(0.35);
            }
            s
        });
    for (&(x, y), &c) in &body {
        if let Some(s) = shadow {
            let ox = (s.dx / 8.0).round() as i32;
            let oy = (s.dy * aspect / 8.0).round() as i32;
            spread((x + ox, y + oy), s.color, s.alpha, s.blur);
        }
        if let Some(r) = blur {
            spread((x, y), c, 0.45, r);
        }
    }
    for ((x, y), (color, alpha)) in target {
        if body.contains_key(&(x, y)) || !(vx..vx + vw).contains(&x) || !(vy..vy + vh).contains(&y)
        {
            continue;
        }
        if let Some(cell) = raster.cell_mut(x, y) {
            if cell.ch == '█' {
                continue;
            }
            let under = cell.bg.unwrap_or(page);
            let mixed = under.lerp(color, alpha.clamp(0.0, 1.0));
            // 与底色几乎一样（深色底上的黑影）时不改，免得给没有背景的格平白写上背景色。
            if mixed.distance2(under) > 12 {
                cell.bg = Some(mixed);
            }
        }
    }
}

/// 注册了 `<mark>.<形状名>` 的图元按自定义图形画（G2 `register('shape.interval.petal', …)`）。
fn custom_element_shape(kind: &str, el: &Element, ctx: &mut DrawCtx<'_>) -> bool {
    if el.shape.is_empty() {
        return false;
    }
    let Some(f) = crate::shape::lookup(&format!("{kind}.{}", el.shape)) else {
        return false;
    };
    let args = ctx.shape_args("element", el);
    let tree = f(&args);
    ctx.draw_tree(el, &tree, (0.0, 0.0), true);
    true
}

/// 写入格级效果：竖排文字、放大文字（放不下时按一行写）。
pub(crate) fn apply_effects(
    effects: &crate::shape::Effects,
    raster: &mut Raster,
    protected: &mut Vec<(i32, i32)>,
) {
    for (x, y, text, style, id) in &effects.vertical {
        let n = raster.vertical_text(*x, *y, text, *style, i32::MAX);
        for k in 0..n {
            raster.set_hit(*x, y + k, *id);
            protected.push((*x, y + k));
        }
    }
    for (x, y, text, style, id) in &effects.scaled {
        let w = match raster.put_scaled(*x, *y, text, *style, i32::MAX) {
            Some(w) => {
                for k in 0..w {
                    raster.set_hit(x + k, y + 1, *id);
                    protected.push((x + k, y + 1));
                }
                w
            }
            None => raster.text(
                *x,
                *y,
                text,
                style.with(crate::raster::attr::BOLD),
                i32::MAX,
            ),
        };
        for k in 0..w {
            raster.set_hit(x + k, *y, *id);
            protected.push((x + k, *y));
        }
    }
}

/// 刻度自己的颜色（`labelFill` / `tickStroke`）覆盖主题样式。G2 示例的颜色是按白色页面选的
/// （例如 `#000` 的标签），与终端底色（主题背景；未知时按主题的配色假定深色）对比不足时用主题色，
/// 否则标签看不见。
/// `gridStroke`：G2 按白色页面写网格色。白底上很淡的网格（`#efefef`）是"弱化"的意思，
/// 深色终端里原样画出来反而最亮，这时用主题的网格色；在终端底色上看不清的也退回主题色。
fn grid_stroke(c: Option<Rgb>, theme: &Theme) -> Option<Rgb> {
    let page = theme.background.unwrap_or(Rgb(30, 30, 30));
    c.filter(|c| c.contrast(page) >= 2.0)
        .filter(|c| c.contrast(Rgb(255, 255, 255)) >= 1.5)
}

pub(crate) fn tick_style(base: Style, color: Option<Rgb>, theme: &Theme) -> Style {
    let page = theme.background.unwrap_or(Rgb(30, 30, 30));
    let color = color.filter(|c| c.contrast(page) >= 2.0);
    match color {
        Some(c) => Style {
            fg: Some(c),
            attrs: base.attrs & !attr::DIM,
            ..base
        },
        None => base,
    }
}

fn draw_axes(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    let (px, py, pw, ph) = view.plot;
    let (px, py, pw, ph) = (px as i32, py as i32, pw as i32, ph as i32);
    let has_bottom_line = view.axes.iter().any(|a| a.position == "bottom" && a.line);
    for axis in &view.axes {
        let line_style = tick_style(theme.axis, axis.colors.line, theme);
        let title_style = tick_style(theme.muted, axis.colors.title, theme);
        match axis.position {
            "left" => {
                let x = px - 1;
                if axis.line {
                    for y in py..py + ph {
                        raster.put(x, y, '│', line_style);
                    }
                }
                let mut rows_taken: Vec<i32> = Vec::new();
                for t in &axis.ticks {
                    let row = (t.pos.floor() as i32).clamp(py, py + ph - 1);
                    if axis.line {
                        raster.put(x, row, '┤', tick_style(theme.axis, t.stroke, theme));
                    }
                    if t.show && axis.colors.label_dir != 0 {
                        // 竖排标签：以刻度那一行为中心，一行一个字，与已写的标签不重叠。
                        let text = vertical_order(&t.label, axis.colors.label_dir);
                        let n = text.chars().count() as i32;
                        let top = (row - n / 2).clamp(py, (py + ph - n).max(py));
                        if !(top..top + n).any(|r| rows_taken.contains(&r)) {
                            rows_taken.extend(top..top + n);
                            let cw = text
                                .chars()
                                .map(|c| {
                                    unicode_width::UnicodeWidthChar::width(c).unwrap_or(1) as i32
                                })
                                .max()
                                .unwrap_or(1);
                            raster.vertical_text(
                                x - 1 - cw,
                                top,
                                &text,
                                tick_style(theme.muted, t.fill, theme),
                                py + ph,
                            );
                        }
                        continue;
                    }
                    // 一行只写一个标签（动画中移动的类别名不盖住停在原位的）。
                    if t.show && !rows_taken.contains(&row) {
                        rows_taken.push(row);
                        let w = width(&t.label);
                        raster.text(
                            x - 1 - w,
                            row,
                            &t.label,
                            tick_style(theme.muted, t.fill, theme),
                            x,
                        );
                    }
                }
                if let Some(title) = axis.title.as_ref().filter(|_| axis.colors.title_dir != 0) {
                    // 竖排标题：视图最左一列，对着绘图区垂直居中。
                    let text = vertical_order(title, axis.colors.title_dir);
                    let n = text.chars().count() as i32;
                    let top = (py + (ph - n) / 2).max(view.rect.1);
                    raster.vertical_text(view.rect.0, top, &text, title_style, py + ph);
                } else if let Some(title) = &axis.title {
                    let row = py - 1;
                    let start = (view.rect.0).max(x - 1 - width(title)).max(view.rect.0);
                    raster.text(
                        start,
                        row,
                        &truncate(title, view.rect.2),
                        title_style,
                        view.rect.0 + view.rect.2,
                    );
                }
            }
            "bottom" => {
                let row = py + ph;
                let mut label_row = row;
                if axis.line {
                    for x in px..px + pw {
                        raster.put(x, row, '─', line_style);
                    }
                    let left_line = view.axes.iter().any(|a| a.position == "left" && a.line);
                    if left_line {
                        raster.put(px - 1, row, '└', line_style);
                    }
                    label_row = row + 1;
                }
                let mut spans: Vec<(i32, i32)> = Vec::new();
                for t in &axis.ticks {
                    let col = t.pos.floor() as i32;
                    if axis.line && col >= px && col < px + pw {
                        raster.put(col, row, '┬', tick_style(theme.axis, t.stroke, theme));
                    }
                    let w = width(&t.label);
                    let start = (col - w / 2).clamp(
                        view.rect.0,
                        (view.rect.0 + view.rect.2 - w).max(view.rect.0),
                    );
                    if t.show && axis.colors.label_dir != 0 {
                        // 竖排标签：刻度正下方一列，从标签行往下写；相邻的列被占时跳过。
                        let text = vertical_order(&t.label, axis.colors.label_dir);
                        let cw = text
                            .chars()
                            .map(|c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(1) as i32)
                            .max()
                            .unwrap_or(1);
                        if !spans.iter().any(|&(a, b)| col < b && a < col + cw + 1) {
                            spans.push((col, col + cw));
                            let max_rows =
                                view.rect.1 + view.rect.3 - i32::from(axis.title.is_some());
                            raster.vertical_text(
                                col,
                                label_row,
                                &text,
                                tick_style(theme.muted, t.fill, theme),
                                max_rows,
                            );
                        }
                        continue;
                    }
                    // 与已写的标签重叠就不写（动画中移动的类别名不盖住停在原位的）。
                    let free = !spans.iter().any(|&(a, b)| start < b && a < start + w);
                    if t.show && free {
                        spans.push((start, start + w));
                        raster.text(
                            start,
                            label_row,
                            &t.label,
                            tick_style(theme.muted, t.fill, theme),
                            view.rect.0 + view.rect.2,
                        );
                    }
                }
                if let Some(title) = &axis.title {
                    let w = width(title);
                    let start = (px + pw - w).max(view.rect.0);
                    let label_rows = if axis.colors.label_dir != 0 {
                        axis.ticks
                            .iter()
                            .filter(|t| t.show)
                            .map(|t| t.label.chars().count() as i32)
                            .max()
                            .unwrap_or(1)
                    } else {
                        1
                    };
                    raster.text(
                        start,
                        (label_row + label_rows).min(view.rect.1 + view.rect.3 - 1),
                        title,
                        title_style,
                        view.rect.0 + view.rect.2,
                    );
                }
                let _ = has_bottom_line;
            }
            "arc" | "arc-y" => {
                let ((cx, cy), _) = view.coord.center();
                let dist = |p: (f64, f64)| (p.0 - cx).hypot((p.1 - cy) / view.coord.aspect);
                // 标签互相压住时跳过后来的（radial 的类别沿半径排在同一行，挨得很近）。
                let mut taken: Vec<(i32, i32, i32)> = Vec::new();
                // radial 的类别（G2 `axisLinear`）沿起始角那条半径排（数值 0 所在的边，归一化
                // y = 1），文字放在扫过方向的反面：条从那里开始顺着角度长出去，不压住条的起点。
                let radial_x = view.kind.radial && axis.position == "arc";
                for t in axis.ticks.iter().filter(|t| t.show) {
                    // x 的圆弧轴：(pos, 0) 在外圈；radial 的 y（角度）：取该角度上离圆心更远的一端。
                    let (x, y) = if radial_x {
                        view.coord.map((t.pos, 1.0))
                    } else if axis.position == "arc" {
                        view.coord.map((t.pos, 0.0))
                    } else {
                        let (a, b) = (view.coord.map((0.0, t.pos)), view.coord.map((1.0, t.pos)));
                        if dist(a) >= dist(b) { a } else { b }
                    };
                    let dx = x - cx;
                    let w = width(&t.label);
                    let sweep = radial_x.then(|| {
                        let (nx, ny) = view.coord.map((t.pos, 0.98));
                        (nx - x, (ny - y) / view.coord.aspect)
                    });
                    if let Some((sx, sy)) = sweep {
                        // 起始半径大致竖直（扫过方向横向）：文字放在左 / 右；大致水平：放上 / 下。
                        let (x0, row) = if sx.abs() >= sy.abs() {
                            let x0 = if sx > 0.0 {
                                x - f64::from(w) - 1.0
                            } else {
                                x + 1.0
                            };
                            (x0.round() as i32, y.floor() as i32)
                        } else {
                            let row = if sy > 0.0 { y - 1.0 } else { y + 0.5 };
                            ((x - f64::from(w) / 2.0).round() as i32, row.floor() as i32)
                        };
                        let row = row.clamp(view.rect.1, view.rect.1 + view.rect.3 - 1);
                        let x0 = x0.max(view.rect.0);
                        let x1 = x0 + w;
                        if taken
                            .iter()
                            .any(|&(r, a, b)| r == row && x0 <= b && x1 >= a)
                        {
                            continue;
                        }
                        taken.push((row, x0, x1));
                        raster.text(
                            x0,
                            row,
                            &t.label,
                            tick_style(theme.muted, t.fill, theme),
                            view.rect.0 + view.rect.2,
                        );
                        continue;
                    }
                    let lx = if dx.abs() < 1.0 {
                        x - f64::from(w) / 2.0
                    } else if dx > 0.0 {
                        x + 1.0
                    } else {
                        x - f64::from(w) - 1.0
                    };
                    let ly = if y < cy - 0.5 {
                        y - 1.0
                    } else if y > cy + 0.5 {
                        y + 0.5
                    } else {
                        y - 0.5
                    };
                    // 圆弧最低处的标签落在视图外一行时收回最后一行（浮点误差决定 29.5 舍入到哪行）。
                    let row = (ly.round() as i32).clamp(view.rect.1, view.rect.1 + view.rect.3 - 1);
                    let x0 = lx.round() as i32;
                    let x1 = x0 + w;
                    if taken
                        .iter()
                        .any(|&(r, a, b)| r == row && x0 <= b && x1 >= a)
                    {
                        continue;
                    }
                    // radial 的角度刻度画在类别标签（x 的圆弧轴）之后：不压住已有的文字和图形。
                    let blank = |xx: i32| {
                        let c = raster.cell(xx.max(0) as u16, row.max(0) as u16);
                        c.ch == ' ' || ('\u{2800}'..='\u{28ff}').contains(&c.ch)
                    };
                    if axis.position == "arc-y" && !(x0..x1).all(blank) {
                        continue;
                    }
                    taken.push((row, x0, x1));
                    raster.text(
                        x0,
                        row,
                        &t.label,
                        tick_style(theme.muted, t.fill, theme),
                        view.rect.0 + view.rect.2,
                    );
                }
                // 标题：圆（弧）下方一行居中；放不下时放在上方。
                if let Some(title) = &axis.title {
                    let bottom = (0..=48)
                        .flat_map(|i| {
                            let u = f64::from(i) / 48.0;
                            [view.coord.map((u, 0.0)), view.coord.map((0.0, u))]
                        })
                        .map(|p| p.1)
                        .fold(cy, f64::max);
                    let w = width(title);
                    let row = (bottom.floor() as i32 + 2).min(view.rect.1 + view.rect.3 - 1);
                    let x0 = (cx.round() as i32 - w / 2).max(view.rect.0);
                    if !taken
                        .iter()
                        .any(|&(r, a, b)| r == row && x0 <= b && x0 + w >= a)
                    {
                        raster.text(x0, row, title, title_style, view.rect.0 + view.rect.2);
                    }
                }
            }
            "radar" => draw_radar_axis(axis, view, theme, raster),
            "radius" | "radius-line" => {
                let mut outer: Option<(i32, i32)> = None;
                let ((cx, cy), _) = view.coord.center();
                for t in axis.ticks.iter().filter(|t| t.show) {
                    let (x, y) = view.coord.map((0.0, t.pos));
                    // 内圈（定义域最小值）与圆心处的刻度不标。
                    if t.pos >= 1.0 - 1e-9 || (x - cx).hypot((y - cy) / view.coord.aspect) < 1.0 {
                        continue;
                    }
                    let (x0, row) = (x.round() as i32 + 1, y.floor() as i32);
                    let w = raster.text(
                        x0,
                        row,
                        &t.label,
                        tick_style(theme.muted, t.fill, theme),
                        view.rect.0 + view.rect.2,
                    );
                    if outer.is_none_or(|(_, r)| row < r) {
                        outer = Some((x0 + w, row));
                    }
                }
                // 标题跟在最外圈刻度标签后面（半径轴没有单独的标题位置）。
                if let (Some(title), Some((end, row))) = (&axis.title, outer) {
                    raster.text(end + 1, row, title, title_style, view.rect.0 + view.rect.2);
                }
            }
            other => crate::guide::draw_axis(other, axis, view, theme, raster),
        }
    }
}

/// 竖排文字的书写顺序：每个字正立、从上往下按阅读顺序排（±90° 都一样）。把逆时针 90° 的字倒过来
/// 排虽然更像"转过去"，但终端里的字不会跟着转，倒序的字读不出来。
fn vertical_order(text: &str, _dir: i8) -> String {
    text.to_string()
}

/// 雷达的一条维度轴：刻度标签沿轴（避开已有文字），标题在轴外端。
fn draw_radar_axis(
    axis: &crate::model::AxisPlan,
    view: &ViewPlan,
    theme: &Theme,
    raster: &mut Raster,
) {
    let coord = &view.coord;
    let ((cx, cy), _) = coord.center();
    let u = f64::from(axis.rect.0) / f64::from(axis.rect.1.max(1));
    let limit = view.rect.0 + view.rect.2;
    let free = |raster: &Raster, x: i32, y: i32, w: i32| {
        x >= view.rect.0
            && x + w <= limit
            && (x..x + w).all(|xx| {
                let c = raster.cell(xx.max(0) as u16, y.max(0) as u16);
                c.ch == ' ' || ('\u{2800}'..='\u{28ff}').contains(&c.ch)
            })
    };
    for t in axis.ticks.iter().filter(|t| t.show) {
        let (x, y) = coord.map((u, t.pos));
        if (x - cx).hypot((y - cy) / coord.aspect) < 1.0 {
            continue;
        }
        let (lx, ly) = (x.round() as i32 + 1, y.floor() as i32);
        let w = width(&t.label);
        if free(raster, lx, ly, w) {
            raster.text(
                lx,
                ly,
                &t.label,
                tick_style(theme.muted, t.fill, theme),
                limit,
            );
        }
    }
    if let Some(title) = &axis.title {
        let (a, b) = (coord.map((u, 0.0)), coord.map((u, 1.0)));
        let outer = if (a.0 - cx).hypot((a.1 - cy) / coord.aspect)
            >= (b.0 - cx).hypot((b.1 - cy) / coord.aspect)
        {
            a
        } else {
            b
        };
        let w = width(title);
        let dx = outer.0 - cx;
        let lx = if dx.abs() < 1.0 {
            outer.0 - f64::from(w) / 2.0
        } else if dx > 0.0 {
            outer.0 + 1.0
        } else {
            outer.0 - f64::from(w) - 1.0
        };
        let ly = if outer.1 < cy - 0.5 {
            outer.1 - 1.0
        } else if outer.1 > cy + 0.5 {
            outer.1 + 0.5
        } else {
            outer.1 - 0.5
        };
        let lx = (lx.round() as i32).clamp(view.rect.0, (limit - w).max(view.rect.0));
        raster.text(
            lx,
            ly.round() as i32,
            &truncate(title, view.rect.2),
            theme.muted,
            limit,
        );
    }
}

/// 上一份布局里某个视图的标签文字：（图元 key，该图元的第几个标签）→ 文字。
fn previous_label_texts(prev: &Plan, vi: usize) -> HashMap<(Arc<str>, usize), String> {
    let mut out = HashMap::new();
    let mut nth: HashMap<u32, usize> = HashMap::new();
    if let Some(view) = prev.views.get(vi) {
        for l in &view.labels {
            let Some(el) = prev.elements.get(l.element as usize) else {
                continue;
            };
            let k = nth.entry(l.element).or_insert(0);
            out.insert((el.key.clone(), *k), l.text.clone());
            *k += 1;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_labels(
    plan: &Plan,
    view: &ViewPlan,
    theme: &Theme,
    state: &ChartState,
    raster: &mut Raster,
    canvas: &mut Canvas,
    shifts: &HashMap<u32, LabelShift>,
    tween: Option<&(HashMap<(Arc<str>, usize), String>, f64)>,
) {
    // 每个标签在所属图元里的序号（与上一份布局的标签对应）。
    let mut nth: HashMap<u32, usize> = HashMap::new();
    let tweened: Vec<Option<String>> = view
        .labels
        .iter()
        .map(|l| {
            let k = nth.entry(l.element).or_insert(0);
            let i = *k;
            *k += 1;
            let (old, t) = tween?;
            let el = plan.elements.get(l.element as usize)?;
            let from = old.get(&(el.key.clone(), i))?;
            animate::tween_text(from, &l.text, *t)
        })
        .collect();

    // 连接线。
    let connectors: Vec<&Vec<(f64, f64)>> = view
        .labels
        .iter()
        .filter(|l| l.show && l.connector.len() >= 2)
        .map(|l| &l.connector)
        .collect();
    if !connectors.is_empty() {
        canvas.reset(
            Resolution::Braille,
            u32::from(raster.width()),
            u32::from(raster.height()),
        );
        for l in view
            .labels
            .iter()
            .filter(|l| l.show && l.connector.len() >= 2)
        {
            let color = plan
                .elements
                .get(l.element as usize)
                .map_or(Rgb(128, 128, 128), |e| e.color);
            canvas.set_paint(Paint::opaque(color, 0, l.element));
            canvas.polyline(&l.connector);
        }
        canvas.composite(raster, 0, 0);
    }
    // 先画位置不动的标签，再画跟着动画图元移动的；移动中的标签碰到已画的标签就先不画，
    // 免得两段文字叠成乱码（例如 "15" 滑过 "40" 显示成 "140"）。
    let moved = |l: &&LabelPlan| {
        shifts.get(&l.element).is_some_and(|sh| {
            sh.y.round() != 0.0 || sh.left.round() != 0.0 || sh.right.round() != 0.0
        })
    };
    let ordered: Vec<usize> = (0..view.labels.len())
        .filter(|&i| view.labels[i].show && !moved(&&view.labels[i]))
        .chain((0..view.labels.len()).filter(|&i| view.labels[i].show && moved(&&view.labels[i])))
        .collect();
    let mut taken: Vec<(i32, i32, i32)> = Vec::new();
    for i in ordered {
        let l = &view.labels[i];
        let text = tweened[i].as_deref().unwrap_or(&l.text);
        let tw = width(text);
        let el = plan.elements.get(l.element as usize);
        let hidden = el.is_some_and(|e| !state.active.is_empty() && !state.active.contains(&e.key));
        let style = match l.background {
            Some(bg) => {
                // 标签底色是图元颜色：图元半透明（矩形树图的浅色块）时底色也按同样的透明度画，
                // 否则标签像一块块全亮的牌子贴在变暗的块上。
                let bg = match el {
                    Some(e) if e.opacity < 0.999 && bg == e.color => {
                        match theme.apply_opacity(bg, e.opacity) {
                            (c, 0) => c,
                            (c, _) => crate::raster::dim_bg(c),
                        }
                    }
                    _ => bg,
                };
                // 标签在图元内部：WCAG 对比度选黑或白（G2 contrastReverse）。
                let fg = if bg.contrast(Rgb(0, 0, 0)) >= bg.contrast(Rgb(255, 255, 255)) {
                    Rgb(0, 0, 0)
                } else {
                    Rgb(255, 255, 255)
                };
                // 背景铺图元颜色：字形会盖住色块，不铺底色时文字下面就成了终端默认背景。
                Style {
                    fg: Some(l.color.unwrap_or(fg)),
                    bg: Some(bg),
                    attrs: 0,
                }
            }
            // 按白色页面写的标签颜色（`#000`、深灰）在终端底色上看不见：保持色相调亮度。
            None => Style {
                fg: l.color.map(|c| theme.legible(c, 3.0)).or(theme.text.fg),
                bg: None,
                attrs: theme.text.attrs | if hidden { attr::DIM } else { 0 },
            },
        };
        let (x, y) = match shifts.get(&l.element) {
            // 在图元右侧的标签跟着右端走，其余跟着左端走；竖直方向跟着中心。
            Some(sh) => {
                let dx = if f64::from(l.x) >= sh.end_x {
                    sh.right
                } else {
                    sh.left
                };
                (l.x + dx.round() as i32, l.y + sh.y.round() as i32)
            }
            None => (l.x, l.y),
        };
        // 静止标签已在布局时去过重叠，照常画；只有移动中的标签需要避让。
        if moved(&l)
            && taken
                .iter()
                .any(|&(r, a, b)| r == y && x < b + 1 && a < x + tw + 1)
        {
            continue;
        }
        taken.push((y, x, x + tw));
        if l.background.is_some() {
            raster.text(x, y, text, style, i32::from(raster.width()));
            continue;
        }
        // 没有指定背景的标签压在色块（例如条的末端、半透明填充）上时，`put` 让字形继承色块看起来的
        // 颜色作底，再按底色调整字色，否则字形替换掉 █ 之后像在条上挖了个洞、或者字和底色一样看不见。
        let mut cx = x;
        for ch in text.chars() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as i32;
            if w == 0 {
                continue;
            }
            if cx + w > i32::from(raster.width()) {
                break;
            }
            raster.put(cx, y, ch, style);
            ensure_text_contrast(raster, cx, y, theme.background);
            cx += w;
        }
    }
}

/// 视图区域（G2 `viewStyle`）的填充：`view` / `plot` 是整个视图，`main` / `content` 是绘图区
/// （终端布局没有 G2 的 margin、inset 像素边，两两相同）。填充是颜色或渐变；描边见
/// [`draw_view_frames`]。返回填充过的区域（之后修正压在上面的文字的对比度）。
fn draw_view_areas(
    view: &ViewPlan,
    theme: &Theme,
    raster: &mut Raster,
) -> Vec<(i32, i32, i32, i32)> {
    let st = &view.style;
    let mut filled = Vec::new();
    if st.is_null() {
        return filled;
    }
    let (vx, vy, vw, vh) = view.rect;
    let (px, py, pw, ph) = view.plot;
    let plot = (
        px.floor() as i32,
        py.floor() as i32,
        (px + pw).ceil() as i32 - px.floor() as i32,
        (py + ph).ceil() as i32 - py.floor() as i32,
    );
    // content 是图形映射的区域：`inset` 时比 main（绘图区）往里缩。
    let c = &view.coord;
    let content = if view.kind.polar || view.kind.three {
        plot
    } else {
        (
            c.x.floor() as i32,
            c.y.floor() as i32,
            (c.x + c.width).ceil() as i32 - c.x.floor() as i32,
            (c.y + c.height).ceil() as i32 - c.y.floor() as i32,
        )
    };
    for (name, (x, y, w, h)) in [
        ("view", (vx, vy, vw, vh)),
        ("plot", (vx, vy, vw, vh)),
        ("main", plot),
        ("content", content),
    ] {
        let key = |k: &str| st.get(&format!("{name}{k}"));
        let opacity = key("FillOpacity").num().unwrap_or(1.0) * key("Opacity").num().unwrap_or(1.0);
        let fill = key("Fill");
        let texture = fill.str().and_then(crate::texture::Texture::parse);
        let solid = fill
            .str()
            .filter(|s| !matches!(*s, "transparent" | "none"))
            .and_then(Rgb::parse_paint);
        if let Some(base) = solid {
            let alpha = opacity * fill.str().and_then(Rgb::parse_alpha).unwrap_or(1.0);
            let bbox_px = (
                f64::from(x) * crate::texture::CELL_PX.0,
                f64::from(y) * crate::texture::CELL_PX.1,
                f64::from(x + w) * crate::texture::CELL_PX.0,
                f64::from(y + h) * crate::texture::CELL_PX.1,
            );
            for yy in y.max(0)..(y + h).min(i32::from(raster.height())) {
                for xx in x.max(0)..(x + w).min(i32::from(raster.width())) {
                    let at = (
                        (f64::from(xx) + 0.5) * crate::texture::CELL_PX.0,
                        (f64::from(yy) + 0.5) * crate::texture::CELL_PX.1,
                    );
                    let (color, a) = match &texture {
                        Some(t) => t
                            .sample(at.0, at.1, bbox_px, (8.0, 16.0))
                            .map_or((base, alpha), |s| (s.color, s.alpha * opacity)),
                        None => (base, alpha),
                    };
                    let Some(cell) = raster.cell_mut(xx, yy) else {
                        continue;
                    };
                    // 半透明：与已有底色混合；不知道底色时按深色终端压暗（与半透明填充的近似一致）。
                    let under = cell.bg.or(theme.background);
                    cell.bg = Some(match under {
                        Some(u) => u.lerp(color, a),
                        None => color.lerp(Rgb(0, 0, 0), (1.0 - a).clamp(0.0, 1.0)),
                    });
                }
            }
            // 与主题背景相同的填充不用修正文字对比度（主题的文字色本来就是按它选的）。
            if Some(base) != theme.background {
                filled.push((x, y, w, h));
            }
        }
    }
    filled
}

/// 视图区域的描边（`viewStroke`、`plotStroke`…）：在整个视图画完之后画，只画在空格上，
/// 不盖住坐标轴标题、标签（终端里边框占据最外圈的格子，G2 的边框在组件下层）。
fn draw_view_frames(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    let st = &view.style;
    if st.is_null() {
        return;
    }
    let (vx, vy, vw, vh) = view.rect;
    let (px, py, pw, ph) = view.plot;
    // 主区域的框在绘图区外一圈；绘图区贴着视图边（`axis: false`、padding 0）时收回视图里，
    // 否则整个框都在画布外。
    // `inset` 留出的边（图形映射区比绘图区小一格以上）：那一边的框画在留边里，不占绘图区外
    // 那一行（常是坐标轴标题、图例）。
    let c = &view.coord;
    let inset_top = c.y - py >= 1.0 - 1e-9;
    let inset_right = (px + pw) - (c.x + c.width) >= 1.0 - 1e-9;
    let (x0, y0) = (
        (px.floor() as i32 - 1).max(vx),
        if inset_top {
            py.floor() as i32
        } else {
            (py.floor() as i32 - 1).max(vy)
        },
    );
    let (x1, y1) = (
        if inset_right {
            (px + pw).ceil() as i32
        } else {
            ((px + pw).ceil() as i32 + 1).min(vx + vw)
        },
        ((py + ph).ceil() as i32 + 1).min(vy + vh),
    );
    let plot = (x0, y0, x1 - x0, y1 - y0);
    for (name, (x, y, w, h)) in [
        ("view", (vx, vy, vw, vh)),
        ("plot", (vx, vy, vw, vh)),
        ("main", plot),
        ("content", plot),
    ] {
        let key = |k: &str| st.get(&format!("{name}{k}"));
        if let Some(stroke) = key("Stroke")
            .str()
            .filter(|s| !matches!(*s, "transparent" | "none"))
            .and_then(Rgb::parse_paint)
            && key("LineWidth").num().unwrap_or(1.0) > 0.0
            && w >= 2
            && h >= 2
        {
            let round = key("Radius").num().unwrap_or(0.0) > 0.0;
            let style = Style::fg(stroke);
            let (r, b) = (x + w - 1, y + h - 1);
            let keep_bg = |raster: &mut Raster, cx: i32, cy: i32, ch: char| {
                if cx < 0 || cy < 0 {
                    return;
                }
                let cell = raster.cell(cx as u16, cy as u16);
                if cell.ch == ' ' {
                    // 按白色页面写的深色框线（`mainStroke: 'black'`）在深色底上看不见：
                    // 对这一格的底色调亮度（保持色相）。
                    let under = cell
                        .bg
                        .or(theme.background)
                        .unwrap_or(crate::raster::ASSUMED_DARK);
                    raster.put(
                        cx,
                        cy,
                        ch,
                        Style {
                            bg: cell.bg,
                            fg: style.fg.map(|f| f.legible_on(under, 2.0)),
                            ..style
                        },
                    );
                }
            };
            for xx in x + 1..r {
                keep_bg(raster, xx, y, '─');
                keep_bg(raster, xx, b, '─');
            }
            for yy in y + 1..b {
                keep_bg(raster, x, yy, '│');
                keep_bg(raster, r, yy, '│');
            }
            let corners = if round {
                ['╭', '╮', '╰', '╯']
            } else {
                ['┌', '┐', '└', '┘']
            };
            keep_bg(raster, x, y, corners[0]);
            keep_bg(raster, r, y, corners[1]);
            keep_bg(raster, x, b, corners[2]);
            keep_bg(raster, r, b, corners[3]);
        }
    }
}

/// 文字（及线条字形）的前景色与这一格的底色对比度不足 3 时调整：有颜色的保持色相、只调亮度
/// （[`Rgb::legible_on`]），终端默认前景色（不知道是什么颜色）换成黑白里对比度高的。底色就是主题背景、
/// 前景是终端默认色时不动（终端自己保证可读）。
fn ensure_text_contrast(raster: &mut Raster, x: i32, y: i32, page: Option<Rgb>) {
    let Some(cell) = raster.cell_mut(x, y) else {
        return;
    };
    let Some(bg) = cell.bg else { return };
    match cell.fg {
        Some(fg) if bg.contrast(fg) >= 3.0 => {}
        Some(fg) => {
            cell.fg = Some(fg.legible_on(bg, 3.0));
            cell.attrs &= !attr::DIM;
        }
        None if Some(bg) == page => {}
        None => {
            cell.fg = Some(contrast_text(bg, None));
            cell.attrs &= !attr::DIM;
        }
    }
}

/// 填充过的视图区域里，文字、线条与图元的点（`●`、盲文点）的前景色与底色对比不足时调整（主题的
/// 文字色是按终端背景选的，画在浅色的 `viewFill` 上会看不清）。规则与 [`ensure_text_contrast`] 相同：
/// 保持色相只调亮度，所以小点（字形）和大点（盲文）调整后颜色一致。色块（空格、块字形）不动。
fn fix_area_contrast(areas: &[(i32, i32, i32, i32)], raster: &mut Raster) {
    for &(x, y, w, h) in areas {
        for yy in y.max(0)..(y + h).min(i32::from(raster.height())) {
            for xx in x.max(0)..(x + w).min(i32::from(raster.width())) {
                let cell = raster.cell(xx as u16, yy as u16);
                if cell.bg.is_none() {
                    continue;
                }
                let block =
                    matches!(cell.ch, ' ' | '\u{2580}'..='\u{259f}' | '\u{1fb00}'..='\u{1fbff}');
                // 盲文：图元的点调整；没有图元的（网格线等）保持原样。
                let braille = matches!(cell.ch, '\u{2800}'..='\u{28ff}');
                if block || (braille && raster.hit(xx as u16, yy as u16).is_none()) {
                    continue;
                }
                ensure_text_contrast(raster, xx, yy, None);
            }
        }
    }
}

/// 写在色块 `bg` 上的文字颜色：指定颜色对比度够（≥ 3）就用它，否则取黑白里对比度高的。
fn contrast_text(bg: Rgb, preferred: Option<Rgb>) -> Rgb {
    if let Some(c) = preferred.filter(|c| bg.contrast(*c) >= 3.0) {
        return c;
    }
    if bg.contrast(Rgb(0, 0, 0)) >= bg.contrast(Rgb(255, 255, 255)) {
        Rgb(0, 0, 0)
    } else {
        Rgb(255, 255, 255)
    }
}

fn draw_legends(
    vi: usize,
    view: &ViewPlan,
    theme: &Theme,
    state: &ChartState,
    raster: &mut Raster,
    images: Option<&crate::image::ImageStore>,
) {
    for l in &view.legends {
        let key = &view.scales[l.scale].key;
        if l.continuous && &*l.channel == "size" {
            crate::guide::draw_size_legend(l, view, theme, raster);
            continue;
        }
        if l.continuous {
            let s = &view.scales[l.scale];
            let (x, y, w, _) = l.rect;
            let lo = s.format(&crate::data::Value::Num(s.d0));
            let hi = s.format(&crate::data::Value::Num(s.d1));
            let ramp_w = (w - width(&lo) - width(&hi) - 4).clamp(4, 24);
            let total = width(&lo) + ramp_w + width(&hi) + 2;
            let mut cx = x + (w - total) / 2;
            cx += raster.text(cx, y, &lo, theme.muted, x + w) + 1;
            for i in 0..ramp_w {
                let t = f64::from(i) / f64::from((ramp_w - 1).max(1));
                let v = s.d0 + (s.d1 - s.d0) * t;
                // 透明度色带：主题色按透明度混合到背景（终端没有 alpha）。
                let (color, attrs) = if &*l.channel == "opacity" {
                    theme.apply_opacity(theme.color, s.map(&crate::data::Value::Num(v)))
                } else {
                    let c = s
                        .map_color(&crate::data::Value::Num(v))
                        .unwrap_or(theme.color);
                    (c, 0)
                };
                let mut style = Style::fg(color);
                style.attrs |= attrs;
                raster.put(cx + i, y, '█', style);
            }
            raster.text(cx + ramp_w + 1, y, &hi, theme.muted, x + w);
            continue;
        }
        for (idx, it) in l.items.iter().enumerate() {
            let hidden = state.is_hidden(vi, key, &it.value.to_key());
            let active = state.legend_active.get(&(vi, key.clone()));
            let faded = hidden || active.is_some_and(|a| *a != it.value.to_key());
            let color = if faded {
                theme.fade(it.color)
            } else {
                it.color
            };
            let custom = (!hidden && !l.opts.get("itemMarker").is_null())
                .then(|| legend_item_marker(l, it, idx, images))
                .flatten();
            match custom {
                Some(ItemMarker::Glyph(ch)) => raster.put(it.x, it.y, ch, Style::fg(color)),
                Some(ItemMarker::Tree(tree, from_fn)) => {
                    let frame = crate::shape::PxFrame::screen(0.5);
                    let center = frame.unmap((f64::from(it.x) + 0.5, f64::from(it.y) + 0.5));
                    let m = if from_fn {
                        crate::shape::Affine::default()
                    } else {
                        crate::shape::Affine::translate(center.0, center.1)
                    };
                    raster.put(it.x, it.y, ' ', Style::default());
                    crate::shape::render_tree(
                        raster,
                        theme,
                        &tree,
                        frame,
                        m,
                        (it.x, it.y, 1, 1),
                        color,
                        images,
                    );
                }
                Some(ItemMarker::Image(src)) => {
                    draw_marker_image(raster, images, &src, (it.x, it.y), color);
                }
                None => raster.put(
                    it.x,
                    it.y,
                    if hidden { '○' } else { it.marker },
                    Style::fg(color),
                ),
            }
            // G2 `itemLabelFill`、`itemBackgroundFill`（+ `itemBackgroundFillOpacity`）：常量或按项求值。
            let item_color = |k: &str| legend_item_color(l.opts.get(k), it, idx);
            let mut style = tick_style(theme.muted, item_color("itemLabelFill"), theme);
            if hidden {
                style.attrs |= attr::DIM;
            }
            if let Some(bg) = item_color("itemBackgroundFill").filter(|_| !hidden) {
                let a = l
                    .opts
                    .get("itemBackgroundFillOpacity")
                    .num()
                    .or_else(|| l.opts.get("itemBackgroundOpacity").num())
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let page = theme.background.unwrap_or(Rgb(30, 30, 30));
                let bg = page.lerp(bg, a);
                for x in it.x..it.x + it.width {
                    if let Some(c) = raster.cell_mut(x, it.y) {
                        c.bg = Some(bg);
                    }
                }
                style.bg = Some(bg);
            }
            raster.text(it.x + 2, it.y, &it.label, style, it.x + it.width);
            raster.set_hit(it.x, it.y, crate::raster::NO_ELEMENT);
        }
    }
}

/// 图例项的颜色选项：颜色字符串，或按项求值的表达式（`d.color`、`i`，同 `itemMarker`）。
fn legend_item_color(
    o: &crate::opts::Opt,
    it: &crate::model::LegendItem,
    idx: usize,
) -> Option<Rgb> {
    if let Some(c) = o.str().and_then(Rgb::parse) {
        return Some(c);
    }
    let e = crate::expr::Expr::parse(o.expr_src()?).ok()?;
    let scope = crate::guide::LegendScope {
        label: it.label.clone(),
        value: it.value.clone(),
        color: it.color,
        index: idx,
    };
    Rgb::parse(&e.eval(&scope).to_string())
}

/// 断轴（`breaks`）：断开区间的中线上画一行（列）`≈`，盖住穿过它的柱子与坐标轴线（G2 的白色波浪带）。
fn draw_breaks(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    if view.kind.polar {
        return;
    }
    let (px, py, pw, ph) = view.plot;
    let style = Style {
        fg: theme.axis.fg.or(theme.muted.fg),
        bg: theme.background,
        attrs: 0,
    };
    for s in &view.scales {
        if s.breaks.is_empty() || !(s.name.starts_with('x') || s.name.starts_with('y')) {
            continue;
        }
        for &(start, end, _) in &s.breaks {
            let t = (s.normalize(start) + s.normalize(end)) / 2.0;
            let p = if s.name.starts_with('y') {
                (0.5, t)
            } else {
                (t, 0.5)
            };
            let (x, y) = view.coord.map(p);
            let (ax, ay) = view.coord.map(if s.name.starts_with('y') {
                (0.0, t)
            } else {
                (t, 0.0)
            });
            let (bx, by) = view.coord.map(if s.name.starts_with('y') {
                (1.0, t)
            } else {
                (t, 1.0)
            });
            if !(x.is_finite() && y.is_finite()) {
                continue;
            }
            if (ay - by).abs() < (ax - bx).abs() {
                let row = y.floor() as i32;
                for c in (px.floor() as i32 - 1)..(px + pw).ceil() as i32 {
                    raster.put(c, row, '≈', style);
                }
            } else {
                let col = x.floor() as i32;
                for r in py.floor() as i32..((py + ph).ceil() as i32 + 1) {
                    raster.put(col, r, '⦚', style);
                }
            }
        }
    }
}

/// 自定义的图例符号。
enum ItemMarker {
    Glyph(char),
    Tree(Opt, bool),
    Image(String),
}

/// 图例项的 `itemMarker`：符号名 / 一个字符、注册的符号（`symbol.<名字>`）、G 图形树、图片地址，
/// 或者按项求值的表达式（`d` 是图例项的值，`d.label` / `d.value` / `d.color`，`i` 是序号）返回上面任意一种。
fn legend_item_marker(
    l: &crate::model::LegendPlan,
    it: &crate::model::LegendItem,
    index: usize,
    images: Option<&crate::image::ImageStore>,
) -> Option<ItemMarker> {
    let spec = crate::shape::item_marker_spec(
        l.opts.get("itemMarker"),
        &it.label,
        &it.value,
        it.color,
        index,
    )?;
    let frame = crate::shape::PxFrame::screen(0.5);
    let (cx, cy) = frame.unmap((f64::from(it.x) + 0.5, f64::from(it.y) + 0.5));
    let args = crate::shape::ShapeArgs {
        part: "marker",
        x: cx,
        y: cy,
        radius: 4.0,
        index,
        label: it.label.clone(),
        color: it.color,
        bounds: (cx - 4.0, cy - 8.0, 8.0, 16.0),
        cell_px: (8.0, 16.0),
        ..Default::default()
    };
    let named = |name: &str| -> Option<ItemMarker> {
        if let Some(f) = crate::shape::registered("symbol", name) {
            return Some(ItemMarker::Tree(f(&args), true));
        }
        if name.starts_with("data:")
            || name.contains("://")
            || name.ends_with(".png")
            || images.is_some_and(|s| s.has(name))
        {
            return Some(ItemMarker::Image(name.to_string()));
        }
        crate::shape::symbol_glyph(name).map(ItemMarker::Glyph)
    };
    match spec {
        crate::shape::ItemMarkerSpec::Named(name) => named(&name),
        crate::shape::ItemMarkerSpec::Tree(tree) => Some(ItemMarker::Tree(tree, false)),
    }
}

/// 图例符号位置的图片：字符格里按半块画两格，终端支持图片协议时适配器画原图。
fn draw_marker_image(
    raster: &mut Raster,
    images: Option<&crate::image::ImageStore>,
    src: &str,
    (x, y): (i32, i32),
    color: Rgb,
) {
    let Some(image) = images.and_then(|s| s.get(src)) else {
        raster.put(x, y, '▣', Style::fg(color));
        return;
    };
    if image.rgba.is_some() {
        for c in 0..2 {
            let u0 = f64::from(c) / 2.0;
            let half = |k: f64| {
                image
                    .sample_area(u0, k / 2.0, u0 + 0.5, k / 2.0 + 0.5)
                    .filter(|(_, a)| *a > 0.3)
                    .map(|(c, _)| c)
            };
            match (half(0.0), half(1.0)) {
                (Some(t), Some(b)) => raster.put(
                    x + c,
                    y,
                    '▀',
                    Style {
                        fg: Some(t),
                        bg: Some(b),
                        attrs: 0,
                    },
                ),
                (Some(t), None) => raster.put(x + c, y, '▀', Style::fg(t)),
                (None, Some(b)) => raster.put(x + c, y, '▄', Style::fg(b)),
                (None, None) => {}
            }
        }
    }
    raster.push_image(crate::image::ImagePlacement {
        x,
        y,
        cols: 2,
        rows: 1,
        image,
        element: crate::raster::NO_ELEMENT,
    });
}

/// slider / scrollbar：轨道用坐标轴颜色的细线，窗口用主题色的粗线；slider 两端有手柄，
/// 窗口够宽时在里面写两端的数值。
fn draw_widgets(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    let accent = Style::fg(theme.color);
    for wdg in &view.widgets {
        let (x, y, w, h) = wdg.rect;
        let len = if wdg.vertical { h } else { w };
        if len <= 0 {
            continue;
        }
        let (a, b) = wdg.window;
        let (start, end) = vizcomp::track::cell_span((a, b), len);
        for i in 0..len {
            let inside = i >= start && i < end;
            let (ch, style) = match (wdg.vertical, inside) {
                (false, false) => ('─', theme.axis),
                (false, true) => ('━', accent),
                (true, false) => ('│', theme.axis),
                (true, true) => ('┃', accent),
            };
            let (cx, cy) = if wdg.vertical { (x, y + i) } else { (x + i, y) };
            raster.put(cx, cy, ch, style);
        }
        if !wdg.slider {
            continue;
        }
        if wdg.vertical {
            raster.put(x, y + start, '▄', accent);
            raster.put(x, y + end - 1, '▀', accent);
            continue;
        }
        if !draw_handle_icons(wdg, theme, raster, (x + start, x + end - 1, y)) {
            raster.put(x + start, y, '▐', accent);
            raster.put(x + end - 1, y, '▌', accent);
        }
        if let Some((lo, hi)) = &wdg.labels {
            let room = end - start - 2;
            if width(lo) + width(hi) + 2 <= room {
                raster.text(x + start + 1, y, lo, theme.text, x + end - 1);
                raster.text(x + end - 1 - width(hi), y, hi, theme.text, x + end - 1);
            }
        }
    }
}

/// slider 手柄的自定义图标（`handleIconShape`）：符号名 / 一个字符画成字形（颜色取 `handleIconFill`，
/// 渐变取代表色），G 图形树（原点在手柄中心，px）或注册的自定义图形（闭包拿到 `label` = `start` / `end`、
/// 手柄中心的画布 px）在手柄两侧各一格的范围里画。没有设置时返回 `false`（画默认的 `▐ ▌`）。
fn draw_handle_icons(
    wdg: &crate::model::WidgetPlan,
    theme: &Theme,
    raster: &mut Raster,
    (start, end, y): (i32, i32, i32),
) -> bool {
    let icon = wdg.opts.get("handleIconShape");
    if icon.is_null() || !icon.get("__unsupported_fn").is_null() {
        return false;
    }
    let fill = wdg
        .opts
        .get("handleIconFill")
        .str()
        .and_then(crate::mark::special::color_or_gradient)
        .unwrap_or(theme.color);
    let frame = crate::shape::PxFrame::screen(0.5);
    let mut drawn = false;
    for (x, which) in [(start, "start"), (end, "end")] {
        let (cx, cy) = frame.unmap((f64::from(x) + 0.5, f64::from(y) + 0.5));
        let args = crate::shape::ShapeArgs {
            part: "handle",
            x: cx,
            y: cy,
            radius: 8.0,
            value: wdg.window.0,
            label: which.to_string(),
            color: fill,
            cell_px: (8.0, 16.0),
            ..Default::default()
        };
        if let Some(ch) = icon.str().and_then(crate::shape::symbol_glyph)
            && crate::shape::registered("", icon.str().unwrap_or("")).is_none()
        {
            raster.put(x, y, ch, Style::fg(fill));
            drawn = true;
            continue;
        }
        let Some((tree, from_fn)) = crate::shape::resolve(icon, "", &args) else {
            continue;
        };
        let m = if from_fn {
            crate::shape::Affine::default()
        } else {
            crate::shape::Affine::translate(cx, cy)
        };
        raster.put(x, y, ' ', Style::default());
        crate::shape::render_tree(raster, theme, &tree, frame, m, (x - 1, y, 3, 1), fill, None);
        drawn = true;
    }
    drawn
}

fn draw_captions(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    for (x, y, w, text) in &view.captions {
        raster.text(*x, *y, text, theme.text, x + w);
    }
}

fn draw_title(view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    let Some(t) = &view.title else {
        return;
    };
    let (x, y, w) = t.rect;
    let line = |raster: &mut Raster, row: i32, text: &str, style: Style| {
        let text = truncate(text, w);
        let x0 = title::line_start(t.align, x, w, text::width(&CellText, &text, CellText::FONT));
        raster.text(x0, row, &text, style, x + w);
    };
    let paint = |base: Style, fill: Option<crate::color::Rgb>| match fill {
        Some(c) => Style {
            fg: Some(c),
            bg: base.bg,
            attrs: 0,
        },
        None => base,
    };
    let style = paint(theme.text, t.fill).with(attr::BOLD);
    let big = t.scale > 1 && {
        let x0 = title::line_start(
            t.align,
            x,
            w,
            2 * text::width::<i32>(&CellText, &t.title, CellText::FONT),
        );
        raster.put_scaled(x0, y, &t.title, style, x + w).is_some()
    };
    if !big {
        line(raster, y, &t.title, style);
    }
    if let Some(sub) = &t.subtitle {
        // 主标题占 `scale` 行，副标题紧随其后（终端没有额外间距）。
        line(
            raster,
            title::subtitle_top(y, i32::from(t.scale), 0),
            sub,
            paint(theme.muted, t.subtitle_fill),
        );
    }
}

fn draw_brush(plan: &Plan, a: (u16, u16), b: (u16, u16), theme: Theme, raster: &mut Raster) {
    let (mut x0, mut x1) = (i32::from(a.0.min(b.0)), i32::from(a.0.max(b.0)));
    let (mut y0, mut y1) = (i32::from(a.1.min(b.1)), i32::from(a.1.max(b.1)));
    // 框选遮罩（G2 `maskFill` / `maskOpacity`）与两端手柄（`maskHandle{W,E,N,S}Render`：G 图形树，
    // 原点在手柄所在边的中点；或注册的自定义图形，闭包拿到遮罩的画布 px：`bounds`）。
    if let Some((vi, kind)) = crate::interaction::brush_kind(plan, a.0, a.1) {
        let o = crate::interaction::view_interaction(plan, vi)
            .get(&kind)
            .clone();
        let custom = ["maskFill", "maskHandleWRender", "maskHandleERender"]
            .iter()
            .any(|k| !o.get(k).is_null() && o.get(k).get("__unsupported_fn").is_null());
        if custom {
            let (px, py, pw, ph) = plan.views[vi].plot;
            if kind.starts_with("brushX") {
                (y0, y1) = (py.floor() as i32, (py + ph).ceil() as i32 - 1);
            } else if kind.starts_with("brushY") {
                (x0, x1) = (px.floor() as i32, (px + pw).ceil() as i32 - 1);
            }
            draw_brush_mask(&o, (x0, y0, x1, y1), &theme, raster);
            return;
        }
    }
    let style = Style {
        fg: Some(theme.color),
        bg: None,
        attrs: 0,
    };
    for x in x0..=x1 {
        raster.put(x, y0, '─', style);
        raster.put(x, y1, '─', style);
    }
    for y in y0..=y1 {
        raster.put(x0, y, '│', style);
        raster.put(x1, y, '│', style);
    }
    raster.put(x0, y0, '┌', style);
    raster.put(x1, y0, '┐', style);
    raster.put(x0, y1, '└', style);
    raster.put(x1, y1, '┘', style);
}

/// 自定义的框选遮罩：区域内的格按 `maskFill` / `maskOpacity` 染色，手柄按 `maskHandle*Render` 画。
fn draw_brush_mask(
    o: &Opt,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
    theme: &Theme,
    raster: &mut Raster,
) {
    let fill = o
        .get("maskFill")
        .str()
        .and_then(crate::mark::special::color_or_gradient)
        .unwrap_or(Rgb(0x77, 0x77, 0x77));
    let alpha = o.get("maskOpacity").num().unwrap_or(0.3).clamp(0.0, 1.0);
    let page = theme.background.unwrap_or(Rgb(30, 30, 30));
    for y in y0..=y1 {
        for x in x0..=x1 {
            if let Some(c) = raster.cell_mut(x, y) {
                crate::shape::tint_cell(c, fill, alpha, page);
            }
        }
    }
    let frame = crate::shape::PxFrame::screen(0.5);
    let (bx0, by0) = frame.unmap((f64::from(x0), f64::from(y0)));
    let (bx1, by1) = frame.unmap((f64::from(x1 + 1), f64::from(y1 + 1)));
    let mid_y = (by0 + by1) / 2.0;
    for (edge, key) in [(x0, "W"), (x1 + 1, "E")] {
        let render = o.get(&format!("maskHandle{key}Render"));
        let color = o
            .get(&format!("maskHandle{key}Fill"))
            .str()
            .and_then(crate::mark::special::color_or_gradient)
            .unwrap_or(theme.color);
        let ex = frame.unmap((f64::from(edge), 0.0)).0;
        let args = crate::shape::ShapeArgs {
            part: "mask",
            x: ex,
            y: mid_y,
            label: key.to_string(),
            color,
            bounds: (bx0, by0, bx1 - bx0, by1 - by0),
            cell_px: (8.0, 16.0),
            ..Default::default()
        };
        let Some((tree, from_fn)) = crate::shape::resolve(render, "", &args) else {
            continue;
        };
        let m = if from_fn {
            crate::shape::Affine::default()
        } else {
            crate::shape::Affine::translate(ex, mid_y)
        };
        crate::shape::render_tree(
            raster,
            theme,
            &tree,
            frame,
            m,
            (edge - 2, y0, 4, y1 - y0 + 1),
            color,
            None,
        );
    }
}

/// 根据指针或键盘焦点求 tooltip 内容。柱、线、面积按 x 共享（G2 shared / series tooltip），
/// 其他按命中的图元。`raster` 必须是已经画好图元的画布（用它的命中表）。
pub fn tooltip(plan: &Plan, state: &ChartState, raster: &Raster) -> Option<TooltipContent> {
    let (px, py) = match (&state.focus, state.pointer) {
        (Some(key), _) => {
            let el = plan.elements.iter().find(|e| &e.key == key)?;
            let p = el.points.last().copied()?;
            ((p.0.max(0.0)) as u16, (p.1.max(0.0)) as u16)
        }
        (None, Some(p)) => p,
        (None, None) => return None,
    };
    let vi = plan.views.iter().position(|v| {
        let (x, y, w, h) = v.plot;
        f64::from(px) >= x - 0.5
            && f64::from(px) < x + w + 0.5
            && f64::from(py) >= y - 0.5
            && f64::from(py) < y + h + 0.5
    })?;
    let view = &plan.views[vi];
    // `interaction: {tooltip: false}` 关闭 tooltip。
    if plan
        .marks
        .get(vi)
        .and_then(|m| m.first())
        .is_some_and(|(_, o, _)| o.at("interaction.tooltip").is_false())
    {
        return None;
    }
    let hit = raster
        .hit(px, py)
        .and_then(|id| plan.elements.get(id as usize))
        .filter(|e| e.view == vi);
    if view.kind.polar
        && hit.is_none_or(|e| !e.series.is_empty())
        && let Some(tip) = polar_series_tooltip(plan, vi, (px, py))
    {
        return Some(tip);
    }
    let shared = !view.kind.polar
        && view.marks.iter().any(|r| {
            plan.elements[r.start as usize..r.end as usize]
                .iter()
                .any(|e| !e.series.is_empty() || e.norm.len() == 4)
        });
    if shared && hit.is_none_or(|e| !e.title.is_empty() || !e.items.is_empty()) {
        // 按 x 找同一类别（或最近的点）的所有图元。
        let (nx, _) = view
            .coord
            .invert((f64::from(px) + 0.5, f64::from(py) + 0.5));
        let along = if view.kind.transposed {
            f64::from(py) + 0.5
        } else {
            f64::from(px) + 0.5
        };
        let mut body = tooltip::Content::default();
        let mut elements: Vec<u32> = Vec::new();
        let mut anchor = along;
        let along_of = |p: &(f64, f64)| if view.kind.transposed { p.1 } else { p.0 };
        for r in &view.marks {
            for el in &plan.elements[r.start as usize..r.end as usize] {
                if el.items.is_empty() && el.title.is_empty() {
                    continue;
                }
                if !el.series.is_empty() {
                    // 系列：取 x 最近的点（终端只排除 x 为 NaN 的点）。
                    let best = tooltip::nearest(
                        el.points
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| !p.0.is_nan())
                            .map(|(i, p)| (i, along_of(p))),
                        along,
                    );
                    let Some((i, d)) = best else { continue };
                    if (d - along).abs() > (view.plot.2 / 2.0).max(2.0) {
                        continue;
                    }
                    anchor = d;
                    let row = el.series.get(i).copied().unwrap_or(el.index);
                    let item = series_item(plan, el, row);
                    body.offer_title(|| series_title(plan, el, row));
                    elements.push(el.id);
                    body.items.push(item);
                } else {
                    let (lo, hi) = if view.kind.transposed {
                        (el.bbox.1, el.bbox.3)
                    } else {
                        (el.bbox.0, el.bbox.2)
                    };
                    let band_lo = lo.floor().min(hi.floor());
                    let band_hi = hi.ceil().max(band_lo + 1.0);
                    if along >= band_lo && along < band_hi {
                        body.offer_title(|| el.title.clone());
                        elements.extend(el.items.iter().map(|_| el.id));
                        body.items.extend(el.items.iter().cloned());
                        anchor = (lo + hi) / 2.0;
                    }
                }
            }
        }
        let _ = nx;
        if body.items.is_empty() {
            return None;
        }
        let crosshair = vizcomp::crosshair::column(anchor, view.kind.transposed);
        return Some(TooltipContent {
            view: vi,
            x: if view.kind.transposed {
                i32::from(px)
            } else {
                anchor.floor() as i32
            },
            y: if view.kind.transposed {
                anchor.floor() as i32
            } else {
                i32::from(py)
            },
            body,
            elements,
            crosshair_x: crosshair,
        });
    }
    let el = hit?;
    if el.items.is_empty() && el.title.is_empty() {
        return None;
    }
    Some(TooltipContent {
        view: vi,
        x: i32::from(px),
        y: i32::from(py),
        body: tooltip::Content::new(el.title.clone(), el.items.clone()),
        elements: vec![el.id],
        crosshair_x: None,
    })
}

/// 极坐标的系列图元（雷达、径向折线）：把指针反算回归一化坐标，按角度方向取每个系列
/// 最近的点（整圈时按环形距离），而不是按屏幕 x。
fn polar_series_tooltip(plan: &Plan, vi: usize, (px, py): (u16, u16)) -> Option<TooltipContent> {
    let view = &plan.views[vi];
    let (nx, ny) = view
        .coord
        .invert((f64::from(px) + 0.5, f64::from(py) + 0.5));
    let along = |p: (f64, f64)| if view.kind.transposed { p.1 } else { p.0 };
    let key = along((nx, ny));
    let full = view.coord.full_turn();
    let gap = |v: f64| {
        let d = (v - key).abs();
        if full {
            let d = d.rem_euclid(1.0);
            d.min(1.0 - d)
        } else {
            d
        }
    };
    let mut body = tooltip::Content::default();
    let mut elements: Vec<u32> = Vec::new();
    for r in &view.marks {
        for el in &plan.elements[r.start as usize..r.end as usize] {
            if el.series.is_empty() || (el.items.is_empty() && el.title.is_empty()) {
                continue;
            }
            let n = el.series.len().min(el.norm.len());
            let Some((i, _)) = tooltip::nearest_by(
                (0..n)
                    .filter(|&i| !along(el.norm[i]).is_nan())
                    .map(|i| (i, gap(along(el.norm[i])))),
            ) else {
                continue;
            };
            let row = el.series[i];
            body.offer_title(|| series_title(plan, el, row));
            elements.push(el.id);
            body.items.push(series_item(plan, el, row));
        }
    }
    if body.items.is_empty() {
        return None;
    }
    Some(TooltipContent {
        view: vi,
        x: i32::from(px),
        y: i32::from(py),
        body,
        elements,
        crosshair_x: None,
    })
}

/// 系列图元某一行的 tooltip 项（折线按点取值）。
fn series_item(plan: &Plan, el: &Element, row: u32) -> TooltipItem {
    let mut item = el.items.first().cloned().unwrap_or(TooltipItem {
        name: String::new(),
        value: String::new(),
        color: Some(el.color),
    });
    if let Some(v) = plan.series_values.get(&(el.id, row)) {
        item.value = v.1.clone();
    }
    item
}

fn series_title(plan: &Plan, el: &Element, row: u32) -> String {
    plan.series_values
        .get(&(el.id, row))
        .map_or_else(|| el.title.clone(), |v| v.0.clone())
}

fn draw_tooltip(tip: &TooltipContent, view: &ViewPlan, theme: &Theme, raster: &mut Raster) {
    let (_px, py, _pw, ph) = view.plot;
    if let Some(cx) = tip.crosshair_x {
        for y in vizcomp::crosshair::rows(py, ph) {
            if raster.cell(cx as u16, y as u16).ch == ' ' {
                raster.put(cx, y, '│', theme.grid);
            }
        }
    }
    let has_title = !tip.body.title.is_empty();
    let mut lines: Vec<(String, Option<Rgb>, bool)> = Vec::new();
    if has_title {
        lines.push((tip.body.title.clone(), None, true));
    }
    // 等宽格里项名补齐成一列，值跟在两格之后。
    let name_w = tip
        .body
        .items
        .iter()
        .map(|i| width(&i.name))
        .max()
        .unwrap_or(0);
    for it in &tip.body.items {
        let pad = " ".repeat((name_w - width(&it.name)).max(0) as usize);
        let text = if it.name.is_empty() {
            it.value.clone()
        } else {
            format!("{}{pad}  {}", it.name, it.value)
        };
        lines.push((text, it.color, false));
    }
    let line_w = |(t, c, _): &(String, Option<Rgb>, bool)| {
        text::width::<i32>(&CellText, t, CellText::FONT) + if c.is_some() { 2 } else { 0 }
    };
    let row_ws: Vec<i32> = lines[usize::from(has_title)..].iter().map(line_w).collect();
    let (rw, rh) = (i32::from(raster.width()), i32::from(raster.height()));
    let box_layout = tooltip::layout(
        has_title.then(|| line_w(&lines[0])),
        &row_ws,
        (tip.x, tip.y),
        tooltip::Bounds {
            min_x: 0,
            min_y: 0,
            max_x: rw,
            max_y: rh,
        },
        // 一格边框 + 一格空白；每项一行；内容不超过画布宽减去两侧四格。
        &tooltip::BoxStyle {
            pad_x: 2,
            pad_y: 1,
            line_h: 1,
            title_gap: 0,
            max_inner: Some(rw - 4),
        },
        tooltip::Placement::Side { right: 2, left: 1 },
    );
    let (x, y, bw, bh) = (box_layout.x, box_layout.y, box_layout.w, box_layout.h);
    let border = Style {
        fg: theme.axis.fg,
        bg: theme.tooltip.bg,
        attrs: theme.axis.attrs,
    };
    let body = Style {
        fg: theme.tooltip.fg,
        bg: theme.tooltip.bg,
        attrs: 0,
    };
    for yy in y..y + bh {
        for xx in x..x + bw {
            let ch = match (xx == x, xx == x + bw - 1, yy == y, yy == y + bh - 1) {
                (true, _, true, _) => '╭',
                (_, true, true, _) => '╮',
                (true, _, _, true) => '╰',
                (_, true, _, true) => '╯',
                (_, _, true, _) | (_, _, _, true) => '─',
                (true, _, _, _) | (_, true, _, _) => '│',
                _ => ' ',
            };
            let style = if ch == ' ' { body } else { border };
            raster.put(
                xx,
                yy,
                ch,
                Style {
                    bg: theme.tooltip.bg.or(theme.background),
                    ..style
                },
            );
        }
    }
    let tops = box_layout.title_top.into_iter().chain(box_layout.row_tops);
    for ((text, color, bold), ty) in lines.iter().zip(tops) {
        let mut tx = x + 2;
        if let Some(c) = color {
            raster.put(
                tx,
                ty,
                '■',
                Style {
                    fg: Some(*c),
                    bg: theme.tooltip.bg.or(theme.background),
                    attrs: 0,
                },
            );
            tx += 2;
        }
        let style = Style {
            fg: body.fg,
            bg: theme.tooltip.bg.or(theme.background),
            attrs: if *bold { attr::BOLD } else { 0 },
        };
        raster.text(tx, ty, &truncate(text, x + bw - 2 - tx), style, x + bw - 2);
    }
}

#[cfg(test)]
#[path = "render_test.rs"]
mod tests;
