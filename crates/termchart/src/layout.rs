//! layout 阶段：已知尺寸后测量组件、确定绘图区与刻度、实例化比例尺、计算几何与图元、放置标签。
//! 对应 G2 `initializeState`（`computeLayout`、`createCoordinate`、`placeComponents`、mark 计算）。
//! 全部以整数格计算：文字宽度就是 `unicode-width`。

use crate::canvas::Resolution;
use crate::color::Rgb;
use crate::coord::{CoordKind, Coordinate};
use crate::data::{Row, Table, Value};
use crate::expr::{Expr, RowScope};
/// 坐标轴选项（`axis.x` 可以是数组）与主坐标轴的选取：两个后端共用。
pub use crate::guide::{main_guides, primary_guide};
use crate::mark::{GeomCtx, TooltipMode};
use crate::metrics::{CellText, width};
use crate::model::*;
use crate::opts::Opt;
use crate::scale::{Kind, Scale, is_position, parse_formatter};
use crate::state::ChartState;
use crate::theme::Theme;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use vizcomp::title::Align as TitleAlign;
use vizcomp::viewport;
use vizcomp::{axis, legend};
use vizshape::metrics::Metrics;

/// 布局结果。
#[derive(Clone)]
pub struct Plan {
    /// 宽（格）。
    pub width: u16,
    /// 高（行）。
    pub height: u16,
    /// 视图。
    pub views: Vec<ViewPlan>,
    /// 全部图元（id = 下标）。
    pub elements: Vec<Element>,
    /// 视图主题。
    pub themes: Vec<Theme>,
    /// 每个视图的 mark：实现、选项、类型名（render 与动画用）。
    pub marks: Vec<Vec<(Arc<dyn crate::mark::Mark>, Opt, Arc<str>)>>,
    /// 系列图元每一行的 tooltip 标题与值：（图元 id，行）→（标题，值）。
    pub series_values: HashMap<(u32, u32), (String, String)>,
}

impl std::fmt::Debug for Plan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plan")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("views", &self.views.len())
            .field("elements", &self.elements.len())
            .finish()
    }
}

impl Plan {
    /// 按 key 找图元。
    pub fn element(&self, key: &str) -> Option<&Element> {
        self.elements.iter().find(|e| &*e.key == key)
    }
}

/// 布局参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOptions {
    /// 格子宽高比（宽 / 高）。
    pub aspect: f64,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions { aspect: 0.5 }
    }
}

/// 截断到 `max` 格，超出时以 `…` 结尾（[`CellText`] 的逐字累加写法；`max <= 0` 返回空串）。
///
/// 示例：`truncate("abcdef", 4) -> "abc…"`。
pub fn truncate(s: &str, max: i32) -> String {
    CellText.ellipsis(s, CellText::FONT, f64::from(max))
}

/// 视图标题：字符串，或 `{title | text, subtitle, align, titleFill, subtitleFill}`。
fn title_of(o: &Opt, rect: (i32, i32, i32)) -> Option<TitlePlan> {
    let color = |k: &str| o.get(k).str().and_then(Rgb::parse);
    match o {
        Opt::Str(s) => Some(TitlePlan {
            title: s.to_string(),
            subtitle: None,
            rect,
            align: TitleAlign::Left,
            fill: None,
            subtitle_fill: None,
            scale: 1,
        }),
        Opt::Obj(_) => {
            let t = o.get("title").str().or_else(|| o.get("text").str())?;
            Some(TitlePlan {
                title: t.to_string(),
                subtitle: o.get("subtitle").str().map(str::to_string),
                rect,
                align: TitleAlign::parse(o.get("align").str()),
                fill: color("titleFill"),
                subtitle_fill: color("subtitleFill"),
                // 大字号标题放大两倍（终端支持时适配器画真正的大字，否则是块字体）。
                scale: if o.get("titleFontSize").num().unwrap_or(14.0) >= crate::shape::BIG_FONT
                    && 2 * width(t) <= rect.2
                {
                    2
                } else {
                    1
                },
            })
        }
        _ => None,
    }
}

/// 某通道是否用了离散颜色（图例、tooltip 名字）。
pub fn channel_scale<'a>(
    view: &'a ViewPrep,
    scales: &'a [Scale],
    mark: &MarkPrep,
    name: &str,
) -> Option<&'a Scale> {
    let _ = view;
    mark.scale_of
        .iter()
        .find(|(n, _)| &**n == name)
        .map(|(_, i)| &scales[*i])
}

/// 某比例尺（按 key）的图例选项；`legend: false` 或该比例尺图例关闭时为 `None`。
pub fn legend_opts(view: &ViewPrep, key: &str) -> Option<Opt> {
    let legend = view.opts.get("legend");
    if legend.is_false() {
        return None;
    }
    let o = legend.get(key);
    if o.is_false() {
        return None;
    }
    let off = view
        .scales
        .iter()
        .find(|s| &*s.key == key)
        .is_some_and(|s| s.opts.get("guide").is_false() || s.opts.get("legend").is_false());
    if off {
        return None;
    }
    Some(o.clone())
}

/// 计算一个视图的整数格区域。
fn view_rect(area: Area, w: u16, h: u16) -> (i32, i32, i32, i32) {
    let (w, h) = (f64::from(w), f64::from(h));
    let x0 = (area.x * w).round() as i32;
    let y0 = (area.y * h).round() as i32;
    let x1 = ((area.x + area.w) * w).round() as i32;
    let y1 = ((area.y + area.h) * h).round() as i32;
    (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// 应用视口：把比例尺的定义域缩到 [a, b]（归一化区间，见 [`Scale::window`]）。
fn apply_viewport(scale: &mut Scale, range: Option<&(f64, f64)>) {
    let Some(&(a, b)) = range else { return };
    scale.window(a, b);
}

/// 视图某个位置通道上的 slider / scrollbar 选项（`slider: {x: {...}}`、`slider: {x: true}`）。
pub fn widget_opts(view: &ViewPrep, kind: &str, channel: &str) -> Option<Opt> {
    let o = view.opts.get(kind);
    if o.is_false() {
        return None;
    }
    match o.get(channel) {
        Opt::Null | Opt::Bool(false) => None,
        Opt::Obj(_) => Some(o.get(channel).clone()),
        _ => Some(Opt::obj()),
    }
}

/// 有几个独立位置比例尺（`scale.y.independent`）时，各自的 slider / scrollbar：（比例尺下标，
/// 用到它的 mark 自己写的 `<kind>.<channel>` 选项按 mark 顺序合并）。G2 把这些选项挂在比例尺上，
/// 每个比例尺一个组件、手柄文字是它自己的定义域；只有一个位置比例尺、或 mark 都没写时为空
/// （视图共用一个，挂在主比例尺上）。像素后端（eguichart）用；字符后端每个通道只画一条——
/// 一格宽的竖向轨道写不下各自的手柄值，多条只是一样的轨道（视口本来就作用于全部位置比例尺）。
/// 三个 mark 各写 `slider.y`、两个独立 y -> `[(1, {}), (3, {}), (4, {position: right})]`。
pub fn widget_scales(view: &ViewPrep, kind: &str, channel: &str) -> Vec<(usize, Opt)> {
    let base = |name: &str| {
        name.trim_end_matches(|c: char| c.is_ascii_digit())
            .to_string()
    };
    let positions: Vec<usize> = view
        .scales
        .iter()
        .enumerate()
        .filter(|(_, s)| base(&s.name) == channel && !s.key.contains(['#', '@']))
        .map(|(i, _)| i)
        .collect();
    if positions.len() < 2 {
        return Vec::new();
    }
    let mut out: Vec<(usize, Opt)> = Vec::new();
    for &si in &positions {
        let mut merged: Option<Opt> = None;
        for mk in &view.marks {
            if !mk
                .scale_of
                .iter()
                .any(|(n, i)| *i == si && base(n) == channel)
            {
                continue;
            }
            let o = match mk.state.opts.get(kind).get(channel) {
                Opt::Null | Opt::Bool(false) => continue,
                o @ Opt::Obj(_) => o.clone(),
                _ => Opt::obj(),
            };
            merged = Some(match merged {
                Some(m) => m.merged(&o),
                None => o,
            });
        }
        if let Some(o) = merged {
            out.push((si, o));
        }
    }
    out
}

/// 视口：交互状态里的优先；没有时取 spec 的初始值——slider 的 `values`，scrollbar 的
/// `ratio`（可见比例，默认 0.5）与 `value`（滚动位置 0..1）。
pub fn viewport(
    view: &ViewPrep,
    state: &ChartState,
    vi: usize,
    channel: &str,
) -> Option<(f64, f64)> {
    let live = if channel == "x" {
        state.viewport_x.get(&vi)
    } else {
        state.viewport_y.get(&vi)
    };
    if let Some(v) = live {
        return Some(*v);
    }
    // slider / scrollbar 的值是沿组件从上到下（从左到右）的屏幕比例；G2 的 y 比例尺 range 是 [1, 0]，
    // 所以非转置的 y 要翻过来才是定义域比例（sliderFilter 的 `scale.invert`）。
    let flip = channel == "y"
        && !crate::coord::parse(view.opts.get("coordinate"))
            .1
            .transposed;
    if let Some(o) = widget_opts(view, "slider", channel) {
        let v = o.get("values").arr();
        if let [a, b] = v {
            return viewport::slider_initial(a.num()?, b.num()?, flip);
        }
    }
    if let Some(o) = widget_opts(view, "scrollbar", channel) {
        return viewport::scrollbar_initial(o.get("ratio").num(), o.get("value").num(), flip);
    }
    None
}

/// G2 sliderFilter 的 adaptiveMode（默认 `filter`）：只有 x 方向的 slider 且窗口不是全部时，
/// 视图某一边的 padding（像素）：`paddingLeft` 等单边优先，否则取 `padding`。`padding` 可以是数字、
/// `"auto"` 或 CSS 顺序的数组（`[全部]`、`[上下, 左右]`、`[上, 左右, 下]`、`[上, 右, 下, 左]`）。
/// `"auto"`（或没写）返回 `None`。`side`：0 上、1 右、2 下、3 左。
pub fn side_padding(opts: &Opt, side: usize) -> Option<f64> {
    const EACH: [&str; 4] = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"];
    match opts.get(EACH[side]) {
        Opt::Null => {}
        v => return v.num(),
    }
    let all = opts.get("padding");
    if let Some(v) = all.num() {
        return Some(v);
    }
    let a = all.arr();
    let i = match (a.len(), side) {
        (1, _) => 0,
        (2, s) => s % 2,
        (3, 3) => 1,
        (3, s) => s,
        (4, s) => s,
        _ => return None,
    };
    a[i].num()
}

/// 主 y 比例尺（没有显式定义域）的定义域取窗口内各行的 y 值范围。返回（y 比例尺下标，最小，最大）。
pub fn adaptive_y_domain(
    view: &ViewPrep,
    state: &ChartState,
    vi: usize,
    viewport: &dyn Fn(&ViewPrep, &ChartState, usize, &str) -> Option<(f64, f64)>,
) -> Option<(usize, f64, f64)> {
    if widget_opts(view, "slider", "x").is_none() || widget_opts(view, "slider", "y").is_some() {
        return None;
    }
    let window = viewport(view, state, vi, "x")?;
    let xi = view.scales.iter().position(|s| &*s.key == "x")?;
    let yi = view.scales.iter().position(|s| &*s.key == "y")?;
    let yd = &view.scales[yi];
    if !yd.kind.is_continuous()
        || ["domain", "domainMin", "domainMax"]
            .iter()
            .any(|k| !yd.opts.get(k).is_null())
    {
        return None;
    }
    let mut xs = view.scales[xi].instantiate(&[], None);
    apply_viewport(&mut xs, Some(&window));
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for m in &view.marks {
        let channels = |i: usize| -> Vec<&str> {
            m.scale_of
                .iter()
                .filter(|(_, s)| *s == i)
                .map(|(c, _)| &**c)
                .collect()
        };
        let (xc, yc) = (channels(xi), channels(yi));
        let Some(&x) = xc.first() else { continue };
        for &r in &m.state.index {
            let p = xs.map(&m.state.value(x, r));
            if !(-1e-9..=1.0 + 1e-9).contains(&p) {
                continue;
            }
            for &y in &yc {
                let v = m.state.num(y, r);
                if v.is_finite() {
                    (lo, hi) = (lo.min(v), hi.max(v));
                }
            }
        }
    }
    (lo <= hi).then_some((yi, lo, hi))
}

/// 离散位置比例尺的类别数（显式 `domain` 优先）。
pub fn category_count(desc: &crate::scale::ScaleDesc) -> usize {
    let explicit = desc.opts.get("domain").arr().len();
    if explicit > 0 {
        explicit
    } else {
        match &desc.domain {
            crate::scale::Domain::Cat(c) => c.len(),
            _ => 0,
        }
    }
}

/// 类别放不下时的自动视口：x / y 的带或点比例尺类别数超过绘图区沿该方向的格数时，只显示
/// 格数那么多的连续一段（一格一类，标签逐个可读，没有两类挤进同一行或被吞掉），起点取交互
/// 状态里的视口（滚动位置）。没有滚动条时补一条，它占的行 / 列从绘图区里扣掉；分面格子里
/// 没地方放就不补，显示的类别数取整组最小的绘图区（各格显示同样的类别）。返回（通道，视口）。
fn overflow_viewports(
    view: &ViewPrep,
    state: &ChartState,
    vi: usize,
    kind: CoordKind,
    (plot_w, plot_h): (&mut f64, &mut f64),
    widget_specs: &mut Vec<(bool, &'static str, bool)>,
    slot: &Slot,
) -> Vec<(&'static str, (f64, f64))> {
    let mut out = Vec::new();
    if view.opts.at("terminal.overflow").str() == Some("squeeze") {
        return out;
    }
    for desc in &view.scales {
        let channel: &'static str = match &*desc.name {
            "x" => "x",
            "y" => "y",
            _ => continue,
        };
        if !matches!(desc.kind, Kind::Band | Kind::Point) || out.iter().any(|(c, _)| *c == channel)
        {
            continue;
        }
        let total = category_count(desc);
        let vertical = (channel == "x") == kind.transposed;
        let group_len = |w: f64, h: f64| match slot.group_plot {
            Some((gw, gh)) => (w.min(gw), h.min(gh)),
            None => (w, h),
        };
        let (pw, ph) = group_len(*plot_w, *plot_h);
        let len = if vertical { ph } else { pw }.floor();
        let (a, b) = viewport(view, state, vi, channel).unwrap_or((0.0, 1.0));
        let start = ((a * total as f64).round().max(0.0) as usize).min(total.max(1) - 1);
        let visible = ((b * total as f64).round() as usize).clamp(start + 1, total.max(1)) - start;
        if len < 1.0 || visible as f64 <= len {
            continue;
        }
        if slot.plot.is_none() && !widget_specs.iter().any(|w| w.1 == channel) {
            // 滚动条：竖向占右侧两列，横向占坐标轴下面一行。
            if vertical {
                *plot_w = (*plot_w - 2.0).max(1.0);
            } else {
                *plot_h = (*plot_h - 1.0).max(1.0);
            }
            widget_specs.push((false, channel, vertical));
        }
        let (pw, ph) = group_len(*plot_w, *plot_h);
        let len = (if vertical { ph } else { pw }.floor() as usize).max(1);
        let start = start.min(total - len);
        let n = total as f64;
        out.push((channel, (start as f64 / n, (start + len) as f64 / n)));
    }
    out
}

struct AxisSpec {
    scale: usize,
    opts: Opt,
    title: Option<String>,
}

/// 布局全部视图。
pub fn layout(prep: &Prepared, w: u16, h: u16, state: &ChartState, options: LayoutOptions) -> Plan {
    let mut plan = Plan {
        width: w,
        height: h,
        views: Vec::new(),
        elements: Vec::new(),
        themes: Vec::new(),
        marks: Vec::new(),
        series_values: HashMap::new(),
    };
    // facetRect：每格的位置约束（第一次遇到某组分面时整组算好）、每格绘图区（嵌套分面用）。
    let mut slots: HashMap<usize, Slot> = HashMap::new();
    let mut cell_plots: HashMap<(i64, i64, i64), (i32, i32, i32, i32)> = HashMap::new();
    let cell_key = |o: &Opt| -> Option<(i64, i64, i64)> {
        Some((
            o.get("group").num()? as i64,
            o.get("col").num()? as i64,
            o.get("row").num()? as i64,
        ))
    };
    for (vi, view) in prep.views.iter().enumerate() {
        // facetCircle 的分面按外圈视图的极坐标放进各自的扇形（需要已布局的外圈视图）。
        let placed =
            crate::facet_circle::place(view, &prep.views[..vi], &plan.views, w, h, options.aspect);
        let view = placed.as_ref().unwrap_or(view);
        let mut slot = slots.remove(&vi).unwrap_or_default();
        // 嵌套分面的框架视图放进外层那一格的绘图区。
        if let Some(r) = cell_key(view.opts.get("_facetParent")).and_then(|k| cell_plots.get(&k)) {
            slot.rect = Some(*r);
        }
        if let Some(g) = view.opts.at("_facet.group").num()
            && slot.plot.is_none()
        {
            let frame = (0..vi)
                .rev()
                .find(|&i| prep.views[i].opts.get("_facetFrame").num() == Some(g));
            let region = frame.map_or_else(
                || view_rect(view.area, w, h),
                |f| {
                    let (x, y, pw, ph) = plan.views[f].plot;
                    (x as i32, y as i32, pw as i32, ph as i32)
                },
            );
            let members: Vec<usize> = (vi..prep.views.len())
                .filter(|&i| prep.views[i].opts.at("_facet.group").num() == Some(g))
                .collect();
            slots.extend(facet_grid(prep, &members, region, w, h, state, options));
            slot = slots.remove(&vi).unwrap_or_default();
        }
        let vp = layout_view(
            vi,
            view,
            w,
            h,
            state,
            options,
            &mut plan.elements,
            &mut plan.series_values,
            slot,
        );
        if let Some(k) = cell_key(view.opts.get("_facet")) {
            let (x, y, pw, ph) = vp.plot;
            cell_plots.insert(k, (x as i32, y as i32, pw as i32, ph as i32));
        }
        plan.views.push(vp);
        plan.themes.push(view.theme.clone());
        plan.marks.push(
            view.marks
                .iter()
                .map(|m| (m.mark.clone(), m.state.opts.clone(), m.kind.clone()))
                .collect(),
        );
    }
    plan
}

/// 视图的位置约束（分面网格用）。
#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    /// 视图区域（格），代替 `area` 换算。
    rect: Option<(i32, i32, i32, i32)>,
    /// 绘图区（格），代替按坐标轴、图例留边算出来的区域。
    plot: Option<(f64, f64, f64, f64)>,
    /// 只量绘图区（不生成图元）。
    measure: bool,
    /// 坐标轴标签宽度上限的参照宽度（分面：整组宽度）。
    room: Option<i32>,
    /// 已按带比例尺整格对齐后的大小重新布局过（不再递归）。
    recentered: bool,
    /// 分面：整组里最小的绘图区宽高（类别放不下时各格显示同样多的类别）。
    group_plot: Option<(f64, f64)>,
}

/// 按权重把 total 分成整数段（向下取整，等权时各段一样大；每段至少 1）。余数由调用方处理
/// （分面网格把它平分到网格两侧，整组居中）。
fn split_weighted(total: i32, ws: &[f64]) -> Vec<i32> {
    let sum: f64 = ws.iter().sum::<f64>().max(1e-9);
    ws.iter()
        .map(|w| ((f64::from(total) * w / sum).floor() as i32).max(1))
        .collect()
}

/// 一组分面的网格（G2 facetRect 的 cell 布局）：先在等分的格子里量出每格的四边留白
/// （坐标轴、行列标题），每列取左右留白的最大值、每行取上下留白的最大值，再把剩下的宽高按
/// 列 / 行权重（shareSize）分给各格绘图区。这样同一列的绘图区左右对齐、同一行上下对齐，
/// 只有最左列留 y 轴的宽度、最下行留 x 轴的高度。
#[allow(clippy::too_many_arguments)]
fn facet_grid(
    prep: &Prepared,
    members: &[usize],
    region: (i32, i32, i32, i32),
    w: u16,
    h: u16,
    state: &ChartState,
    options: LayoutOptions,
) -> Vec<(usize, Slot)> {
    let (rx, ry, rw, rh) = region;
    let info = |i: usize| prep.views[i].opts.get("_facet");
    let Some(&first) = members.first() else {
        return Vec::new();
    };
    // 行列数来自 prepare（已有上限），这里再夹一次：spec 里手写的 `_facet` 也不能让它分配巨大的权重表。
    let count = |k: &str| (info(first).get(k).num().unwrap_or(1.0).max(1.0) as usize).min(1024);
    let (cols, rows) = (count("cols"), count("rows"));
    let weights = |k: &str, n: usize| -> Vec<f64> {
        let w: Vec<f64> = info(first)
            .get(k)
            .arr()
            .iter()
            .map(|v| v.num().unwrap_or(1.0).max(1e-9))
            .collect();
        if w.len() == n { w } else { vec![1.0; n] }
    };
    let (cw, rwt) = (weights("colWeights", cols), weights("rowWeights", rows));
    let pos = |i: usize| -> (usize, usize) {
        let o = info(i);
        (
            (o.get("col").num().unwrap_or(0.0) as usize).min(cols - 1),
            (o.get("row").num().unwrap_or(0.0) as usize).min(rows - 1),
        )
    };
    // 1. 等分格子里量留白。
    let gap_x = if cols > 1 { 2 } else { 0 };
    let gap_y = if rows > 1 { 1 } else { 0 };
    let naive_w = split_weighted(rw - gap_x * (cols as i32 - 1), &cw);
    let naive_h = split_weighted(rh - gap_y * (rows as i32 - 1), &rwt);
    let offset = |sizes: &[i32], gap: i32, k: usize| -> i32 {
        sizes[..k].iter().sum::<i32>() + gap * k as i32
    };
    let (mut left, mut right) = (vec![0; cols], vec![0; cols]);
    let (mut top, mut bottom) = (vec![0; rows], vec![0; rows]);
    for &i in members {
        let (c, r) = pos(i);
        let rect = (
            rx + offset(&naive_w, gap_x, c),
            ry + offset(&naive_h, gap_y, r),
            naive_w[c],
            naive_h[r],
        );
        let vp = layout_view(
            i,
            &prep.views[i],
            w,
            h,
            state,
            options,
            &mut Vec::new(),
            &mut HashMap::new(),
            Slot {
                rect: Some(rect),
                plot: None,
                measure: true,
                room: Some(rw),
                recentered: false,
                group_plot: None,
            },
        );
        let (px, py, pw, ph) = vp.plot;
        let (px, py, pw, ph) = (px as i32, py as i32, pw as i32, ph as i32);
        left[c] = left[c].max(px - rect.0);
        right[c] = right[c].max(rect.0 + rect.2 - (px + pw));
        top[r] = top[r].max(py - rect.1);
        bottom[r] = bottom[r].max(rect.1 + rect.3 - (py + ph));
    }
    // 2. 剩下的宽高按权重分给绘图区。
    let inner_w =
        rw - left.iter().sum::<i32>() - right.iter().sum::<i32>() - gap_x * (cols as i32 - 1);
    let inner_h =
        rh - top.iter().sum::<i32>() - bottom.iter().sum::<i32>() - gap_y * (rows as i32 - 1);
    let plot_w = split_weighted(inner_w.max(cols as i32), &cw);
    let plot_h = split_weighted(inner_h.max(rows as i32), &rwt);
    let group_plot = Some((
        f64::from(plot_w.iter().copied().min().unwrap_or(1)),
        f64::from(plot_h.iter().copied().min().unwrap_or(1)),
    ));
    // 取整剩下的行列平分到网格两侧（整组居中），而不是全堆在最下面 / 最右边。
    let rest_w = (inner_w - plot_w.iter().sum::<i32>()).max(0);
    let rest_h = (inner_h - plot_h.iter().sum::<i32>()).max(0);
    let mut xs = Vec::with_capacity(cols);
    let mut x = rx + rest_w / 2;
    for c in 0..cols {
        xs.push(x + left[c]);
        x += left[c] + plot_w[c] + right[c] + gap_x;
    }
    let mut ys = Vec::with_capacity(rows);
    let mut y = ry + rest_h / 2;
    for r in 0..rows {
        ys.push(y + top[r]);
        y += top[r] + plot_h[r] + bottom[r] + gap_y;
    }
    members
        .iter()
        .map(|&i| {
            let (c, r) = pos(i);
            let plot = (xs[c], ys[r], plot_w[c], plot_h[r]);
            let rect = (
                plot.0 - left[c],
                plot.1 - top[r],
                left[c] + plot.2 + right[c],
                top[r] + plot.3 + bottom[r],
            );
            (
                i,
                Slot {
                    rect: Some(rect),
                    plot: Some((
                        f64::from(plot.0),
                        f64::from(plot.1),
                        f64::from(plot.2),
                        f64::from(plot.3),
                    )),
                    measure: false,
                    room: Some(rw),
                    recentered: false,
                    group_plot,
                },
            )
        })
        .collect()
}

/// 布局一个视图：比例尺、坐标轴、图元、标签、图例、控件和文字区（格）。
/// 例：100×30 的折线视图 -> 绘图区约 (6, 2, 92, 25)，左轴占前 6 列。
#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
fn layout_view(
    vi: usize,
    view: &ViewPrep,
    w: u16,
    h: u16,
    state: &ChartState,
    options: LayoutOptions,
    elements: &mut Vec<Element>,
    series_values: &mut HashMap<(u32, u32), (String, String)>,
    slot: Slot,
) -> ViewPlan {
    // chartIndex：按指针处的值归一化折线（改变 y 数据与定义域）。
    let original_view = view;
    let indexed = crate::pointer::chart_index_view(view, vi, state);
    let view = indexed.as_ref().unwrap_or(view);
    let theme = &view.theme;
    let rect = slot.rect.unwrap_or_else(|| view_rect(view.area, w, h));
    // 视图有描边（`viewStroke` / `plotStroke`）时框线占最外圈的格子：内容往里收一格，
    // 坐标轴标签、标题不压在框线上（G2 的框在组件下层，像素宽的线不占地方）。
    let framed = {
        let st = view_style(view);
        ["viewStroke", "plotStroke"].iter().any(|k| {
            st.get(k)
                .str()
                .is_some_and(|s| !matches!(s, "transparent" | "none"))
                && st
                    .get(&k.replace("Stroke", "LineWidth"))
                    .num()
                    .unwrap_or(1.0)
                    > 0.0
        })
    };
    let (vx, vy, vw, vh) = if framed && rect.2 >= 8 && rect.3 >= 6 {
        (rect.0 + 1, rect.1 + 1, rect.2 - 2, rect.3 - 2)
    } else {
        rect
    };
    // fisheye 交互：在坐标系上追加焦点跟随指针的 fisheye 变换。
    let fisheye = crate::pointer::fisheye_coordinate(view, vi, state);
    let coord_opts = fisheye.as_ref().unwrap_or(view.opts.get("coordinate"));
    let (_, kind) = crate::coord::parse(coord_opts);
    let facet = view.opts.get("facet").bool() == Some(true);
    // ---- 非位置比例尺（与尺寸无关）----
    let mut scales: Vec<Scale> = view
        .scales
        .iter()
        .map(|d| {
            let n = match &d.domain {
                crate::scale::Domain::Cat(c) => c.len(),
                _ => 10,
            };
            d.instantiate(theme.categorical(n), None)
        })
        .collect();
    let mut scale_by_name: HashMap<Arc<str>, usize> = HashMap::new();
    for m in &view.marks {
        for (name, i) in &m.scale_of {
            scale_by_name.entry(name.clone()).or_insert(*i);
        }
    }
    let find = |name: &str| -> Option<usize> { view.scales.iter().position(|s| &*s.key == name) };
    // ---- 顶部：标题、图例 ----
    let mut top = 0;
    let title = title_of(view.opts.get("title"), (vx, vy, vw));
    if let Some(t) = &title {
        top += i32::from(t.scale) + i32::from(t.subtitle.is_some());
    }
    let mut legends: Vec<LegendPlan> = Vec::new();
    let mut side_legends: Vec<(usize, Side, i32, Vec<LegendEntry>, Vec<String>, Opt)> = Vec::new();
    let mut legend_rows_bottom = 0;
    for (si, desc) in view.scales.iter().enumerate() {
        let name = &*desc.name;
        // 只有连续透明度、同一字段没有颜色比例尺时，G2 画透明度色带（`[['opacity', 'continuous']]`）；
        // 同字段有颜色时并进颜色图例，不另画一个。
        let opacity_only = name == "opacity"
            && desc.kind.is_continuous()
            && !view
                .scales
                .iter()
                .any(|s| &*s.name == "color" && s.fields == desc.fields);
        if !(name == "color"
            || name == "shape"
            || opacity_only
            || (name == "size" && desc.kind.is_discrete()))
            || desc.kind == Kind::Identity
            || desc.kind == Kind::Constant
        {
            continue;
        }
        let Some(lo) = legend_opts(view, &desc.key) else {
            continue;
        };
        // 没有数据的比例尺（自定义回调没能求值、数据为空）不画图例：0–1 的色带没有意义。
        let explicit_domain = !desc.opts.get("domain").arr().is_empty();
        let empty = match &desc.domain {
            crate::scale::Domain::Empty => true,
            crate::scale::Domain::Cat(c) => c.is_empty(),
            crate::scale::Domain::Sorted(v) => v.is_empty(),
            crate::scale::Domain::Num(a, b) => !(a.is_finite() && b.is_finite()),
        };
        if empty && !explicit_domain {
            continue;
        }
        let scale = &scales[si];
        // 同一字段的多个分类图例合并（G2 按字段合并 color / shape / size 图例）。
        if let Some(existing) = legends.iter_mut().find(|l| {
            !l.continuous && !desc.fields.is_empty() && view.scales[l.scale].fields == desc.fields
        }) {
            if name == "shape" {
                for it in &mut existing.items {
                    it.marker = crate::mark::point_glyph(
                        scale.map_str(&it.value).as_deref().unwrap_or("point"),
                    );
                }
            }
            continue;
        }
        let position = lo.get("position").str().unwrap_or("top").to_string();
        let continuous = scale.kind.is_continuous();
        let lw = vw;
        if continuous {
            let y = if position == "bottom" { -1 } else { vy + top };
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
                rect: (vx, y, lw, 1),
                opts: lo.clone(),
            });
            if position == "bottom" {
                legend_rows_bottom += 1
            } else {
                top += 1
            }
            continue;
        }
        // 分类图例：`● 标签` 流式排列。
        let entries = legend_entries(view, scale, name, &lo);
        let max_rows = lo.get("maxRows").num().map_or(3, |n| n as i32);
        if matches!(position.as_str(), "right" | "left" | "center") {
            // 竖排：每项一行，放在绘图区一侧（宽度取最长标签，最多三分之一宽）；
            // `center`（G2：绘图区中央、纵向排列，常放在环形图中间）不占边。
            let cap = (vw / 3).max(6) - 2;
            let labels: Vec<String> = entries.iter().map(|e| truncate(&e.1, cap)).collect();
            let lw = labels.iter().map(|l| width(l) + 2).max().unwrap_or(0);
            let side = match position.as_str() {
                "left" => Side::Left,
                "right" => Side::Right,
                _ => Side::Center,
            };
            side_legends.push((si, side, lw, entries, labels, lo.clone()));
            continue;
        }
        let mut items = Vec::new();
        // 标签放得下就不截断；行数超过 maxRows 时才逐级截短。
        let mut row = 0;
        for cap in [i32::MAX, 24, 16, 10, 6] {
            items.clear();
            let max_label = (vw - 4).max(4).min(cap);
            let labels: Vec<String> = entries.iter().map(|e| truncate(&e.1, max_label)).collect();
            // 项宽：标记一格 + 空一格 + 标签；项间空两格，放不下（且不是行首）就换行，不分页。
            let widths: Vec<i32> = labels
                .iter()
                .map(|l| 2 + vizcomp::text::width::<i32>(&CellText, l, CellText::FONT))
                .collect();
            let flow = legend::Flow {
                avail: vw,
                eps: 0,
                gap: 2,
                line: 1,
                max_rows: usize::MAX,
            };
            let slots = legend::flow(&widths, &flow);
            row = slots.last().map_or(0, |s| s.row as i32);
            for (((v, _, color, marker), label), (slot, item_w)) in
                entries.iter().zip(labels).zip(slots.iter().zip(&widths))
            {
                items.push(LegendItem {
                    value: v.clone(),
                    label,
                    color: *color,
                    marker: *marker,
                    x: vx + slot.x,
                    y: slot.y,
                    width: *item_w,
                });
            }
            if row < max_rows {
                break;
            }
        }
        let rows = (row + 1).min(max_rows);
        items.retain(|i| i.y < rows);
        let base = if position == "bottom" { 0 } else { vy + top };
        for it in &mut items {
            it.y += base;
        }
        // 横向对齐：默认居中；`layout.justifyContent`（G2 flex 布局）可以靠左 / 靠右。
        let justify = legend::Justify::parse(
            lo.at("layout").get("justifyContent").str(),
            legend::Justify::Center,
        );
        for r in 0..rows {
            let row_items: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, it)| it.y == base + r)
                .map(|(i, _)| i)
                .collect();
            if let (Some(&first), Some(&last)) = (row_items.first(), row_items.last()) {
                let used = items[last].x + items[last].width - items[first].x;
                let shift = justify.shift(vw, used);
                for &i in &row_items {
                    items[i].x += shift;
                }
            }
        }
        legends.push(LegendPlan {
            scale: si,
            channel: desc.name.clone(),
            title: None,
            continuous: false,
            items,
            rect: (vx, base, vw, rows),
            opts: lo.clone(),
        });
        if position == "bottom" {
            legend_rows_bottom += rows
        } else {
            top += rows
        }
    }
    // 竖排图例（legend.position: right / left）：在标题、横排图例之下垂直居中。
    let (mut side_left, mut side_right) = (0, 0);
    for (si, side, lw, entries, labels, lo) in side_legends {
        let avail = (vh - top - legend_rows_bottom).max(1);
        let n = (entries.len() as i32).min(avail);
        let y0 = vy + top + ((avail - n) / 2).max(0);
        let x0 = match side {
            Side::Left => vx + side_left,
            Side::Right => vx + vw - side_right - lw,
            Side::Center => vx + ((vw - lw) / 2).max(0),
        };
        let items: Vec<LegendItem> = entries
            .into_iter()
            .zip(labels)
            .take(n as usize)
            .enumerate()
            .map(|(i, ((value, _, color, marker), label))| LegendItem {
                value,
                width: 2 + width(&label),
                label,
                color,
                marker,
                x: x0,
                y: y0 + i as i32,
            })
            .collect();
        legends.push(LegendPlan {
            scale: si,
            channel: view.scales[si].name.clone(),
            title: None,
            continuous: false,
            items,
            rect: (x0, y0, lw, n),
            opts: lo,
        });
        match side {
            Side::Left => side_left += lw + 1,
            Side::Right => side_right += lw + 1,
            Side::Center => {}
        }
    }
    // 分面的行列标题（`_facet.colTitle` / `rowTitle`）：列标题占上方（或下方）一行，
    // 行标题占右侧（或左侧）一列，宽度取标题宽、最多三分之一。
    let facet_info = view.opts.get("_facet");
    let col_title = facet_info.get("colTitle").str().map(str::to_string);
    let row_title = facet_info.get("rowTitle").str().map(str::to_string);
    let col_bottom = facet_info.get("colTitlePos").str() == Some("bottom");
    let row_left = facet_info.get("rowTitlePos").str() == Some("left");
    if col_title.is_some() {
        if col_bottom {
            legend_rows_bottom += 1;
        } else {
            top += 1;
        }
    }
    let row_title_w = row_title
        .as_deref()
        .map_or(0, |t| width(t).min((vw / 3).max(3)) + 1);
    if row_left {
        side_left += row_title_w;
    } else {
        side_right += row_title_w;
    }
    // 竖排图例与行标题占的列从绘图用的区域里去掉（视图 rect 不变）。
    let (vx, vw) = (vx + side_left, (vw - side_left - side_right).max(1));
    // 坐标轴标签宽度上限的参照宽度：分面里取整组的宽度（只有最左列画 y 轴，标签不必挤在一格里）。
    let room = slot.room.unwrap_or(vw);
    // 组件坐标轴、平行坐标轴、连续大小图例需要的额外空间。
    let extra = crate::guide::reserve(view, kind, (vx, vy + top, vw, vh - top), &mut legends);
    top += extra.legend_rows;
    // ---- 坐标轴 ----
    let x_key = find("x");
    let y_key = find("y");
    // 主坐标轴：`axis.x` 可以是数组；画在默认一侧（左 / 下）的那条走这里，其余由 guide 画在对侧。
    // 极坐标没有对侧，取第一条。
    let main_axis = |key: &str, i: usize| -> Option<AxisSpec> {
        let guides = crate::guide::main_guides(view, key);
        let vertical = (key == "x") == kind.transposed;
        let pick = if kind.polar {
            (!guides.is_empty()).then_some(0)
        } else {
            crate::guide::primary_guide(&guides, vertical)
        };
        let o = guides.into_iter().nth(pick?)?;
        Some(AxisSpec {
            title: axis_title(&o, &view.scales[i]),
            scale: i,
            opts: o,
        })
    };
    let axis_x = x_key.and_then(|i| main_axis("x", i));
    let axis_y = y_key.and_then(|i| main_axis("y", i));
    // G2 不给 theta 与 helix 画坐标轴（helix 的刻度会叠在螺旋上）。
    // 3D 的坐标轴画在场景里（`three::draw_axes`），不占绘图区四周。
    let show_axes = !kind.theta && !kind.helix && !kind.three;
    // 直角坐标：竖轴（左）、横轴（下）。转置时 x 在左、y 在下。
    let (left_axis, bottom_axis) = if kind.transposed {
        (axis_x.as_ref(), axis_y.as_ref())
    } else {
        (axis_y.as_ref(), axis_x.as_ref())
    };
    let mut axes: Vec<AxisPlan> = Vec::new();
    let pad = view
        .opts
        .get("padding")
        .num()
        .map(|p| (p / 8.0).round() as i32);
    // slider / scrollbar（只在直角坐标里画）：（是否 slider，通道，是否竖向）。
    let widget_specs: Vec<(bool, &'static str, bool)> = if kind.polar {
        Vec::new()
    } else {
        let mut v = Vec::new();
        for channel in ["x", "y"] {
            for (kind_name, slider) in [("slider", true), ("scrollbar", false)] {
                if widget_opts(view, kind_name, channel).is_some() {
                    v.push((slider, channel, (channel == "x") == kind.transposed));
                }
            }
        }
        v
    };
    let mut slider_labels: Vec<(&'static str, (String, String))> = Vec::new();
    let (plot_x, plot_y, plot_w, plot_h);
    if kind.polar {
        // 极坐标：给环绕标签留边。
        let arc_labels = show_axes
            && (axis_x.is_some() || kind.radar || (kind.radial && axis_y.is_some()))
            && !kind.theta;
        // 外部标签（饼图 outside / spider）需要更宽的边：标签宽度 + 连接线。
        let outside = view
            .marks
            .iter()
            .flat_map(|m| m.state.opts.get("labels").arr())
            .any(|l| matches!(l.get("position").str(), Some("outside" | "spider")));
        let margin_x = if outside {
            10
        } else if arc_labels {
            6
        } else {
            1
        };
        let margin_y = if outside { 2 } else { i32::from(arc_labels) };
        plot_x = f64::from(vx + margin_x);
        plot_y = f64::from(vy + top + margin_y);
        plot_w = f64::from((vw - 2 * margin_x).max(1));
        plot_h = f64::from((vh - top - legend_rows_bottom - 2 * margin_y).max(1));
    } else {
        // 竖排的刻度标签（`labelTransform: rotate(±90)`）：占最长标签字数那么多行（最多视图高度的三分之一）。
        let vertical_rows = |a: &AxisSpec| -> i32 {
            let s = view.scales[a.scale].instantiate(&[], Some(10));
            let probe = Coordinate::cartesian(0.0, 0.0, 1.0, 1.0);
            axis_ticks(&s, &probe, true, kind, &a.opts, 40)
                .iter()
                .map(|t| t.label.chars().count() as i32)
                .max()
                .unwrap_or(1)
                .clamp(1, (vh / 3).max(1))
        };
        let bottom_rows_for = |spec: Option<&AxisSpec>| -> i32 {
            match spec {
                Some(a) if show_axes => {
                    let labels = if a.opts.get("label").is_false() {
                        0
                    } else if crate::model::rotate_dir(a.opts.get("labelTransform").str()) != 0 {
                        vertical_rows(a)
                    } else {
                        1
                    };
                    labels
                        + i32::from(a.title.is_some())
                        + i32::from(a.opts.get("line").bool() != Some(false))
                }
                _ => 0,
            }
        };
        let bottom = bottom_rows_for(bottom_axis) + legend_rows_bottom;
        // y 轴标题放在绘图区上方一行。
        // 竖排的 y 轴标题（`titleTransform: rotate(±90)`）放在标签左边一列，不占上方那一行。
        let left_title_vertical = left_axis.is_some_and(|a| {
            a.title.is_some() && crate::model::rotate_dir(a.opts.get("titleTransform").str()) != 0
        });
        let left_title_row = i32::from(
            (left_axis.is_some_and(|a| a.title.is_some() && !left_title_vertical)
                || extra.title_row)
                && show_axes,
        );
        let mut ph = (vh - top - bottom - left_title_row).max(1);
        // 先按高度实例化竖轴比例尺，测标签宽度。
        let mut left_w = 0;
        if let Some(a) = left_axis.filter(|_| show_axes) {
            let target = tick_target(&a.opts, ph, 3);
            let s = view.scales[a.scale].instantiate(&[], Some(target));
            let mut s = s;
            apply_viewport(
                &mut s,
                viewport(view, state, vi, if kind.transposed { "x" } else { "y" }).as_ref(),
            );
            let max_cat = if s.is_discrete() {
                (room / 4).clamp(4, 20)
            } else {
                20
            };
            // 用坐标轴自己的 labelFormatter 测宽（例如排名 `i + 1` 只占一两格）。
            let probe = Coordinate::cartesian(0.0, 0.0, 1.0, 1.0);
            let vertical_labels = crate::model::rotate_dir(a.opts.get("labelTransform").str()) != 0;
            left_w = if a.opts.get("label").is_false() {
                // 不画标签（分面内部的坐标轴）：只留轴线的一格。
                i32::from(a.opts.get("line").bool() != Some(false))
            } else if vertical_labels {
                // 竖排标签：一列字（宽字符两格）。
                axis_ticks(&s, &probe, false, kind, &a.opts, max_cat)
                    .iter()
                    .flat_map(|t| t.label.chars())
                    .map(|c| unicode_width::UnicodeWidthChar::width(c).unwrap_or(1) as i32)
                    .max()
                    .unwrap_or(1)
                    + 2
            } else {
                axis_ticks(&s, &probe, false, kind, &a.opts, max_cat)
                    .iter()
                    .map(|t| width(&t.label))
                    .max()
                    .unwrap_or(0)
                    + 2
            };
            left_w = left_w.min(room / 2) + if left_title_vertical { 2 } else { 0 };
        }
        let right = if bottom_axis.is_some() && show_axes {
            2
        } else {
            0
        };
        let (mut pl, mut pr, mut pt, mut pb) = match pad {
            Some(p) => (p.max(left_w), p, p, p),
            None => (left_w, right, 0, 0),
        };
        // G2 的 paddingLeft / paddingRight / paddingTop / paddingBottom（像素，约 8px 一格、16px 一行），
        // 以及终端专用的 `terminal.padding`（格；数字或 [上, 右, 下, 左]），后者优先。
        let px = |k: &str, per: f64| view.opts.get(k).num().map(|v| (v / per).round() as i32);
        if let Some(v) = px("paddingLeft", 8.0) {
            pl = v.max(left_w);
        }
        if let Some(v) = px("paddingRight", 8.0) {
            pr = v;
        }
        if let Some(v) = px("paddingTop", 16.0) {
            pt = v;
        }
        if let Some(v) = px("paddingBottom", 16.0) {
            pb = v;
        }
        // 数组 padding（CSS 顺序）：没有单边值的边取数组里的值。
        if !view.opts.get("padding").arr().is_empty() {
            let side =
                |i: usize, per: f64| side_padding(&view.opts, i).map(|v| (v / per).round() as i32);
            if let Some(v) = side(3, 8.0) {
                pl = v.max(left_w);
            }
            if let Some(v) = side(1, 8.0) {
                pr = v;
            }
            if let Some(v) = side(0, 16.0) {
                pt = v;
            }
            if let Some(v) = side(2, 16.0) {
                pb = v;
            }
        }
        let tp = view.opts.at("terminal.padding");
        match (tp.num(), tp.arr()) {
            (Some(v), _) => {
                let v = v as i32;
                (pl, pr, pt, pb) = (v.max(left_w), v, v, v);
            }
            (None, [t, r, b, l]) => {
                let n = |o: &Opt| o.num().unwrap_or(0.0) as i32;
                (pt, pr, pb, pl) = (n(t), n(r), n(b), n(l).max(left_w));
            }
            _ => {}
        }
        // slider / scrollbar：横向的占坐标轴下面一行，竖向的占右侧一列。
        let (widget_rows, widget_cols) =
            widget_specs.iter().fold(
                (0, 0),
                |(r, c), w| {
                    if w.2 { (r, c + 2) } else { (r + 1, c) }
                },
            );
        let (pl, pr, pt, pb) = (
            pl + extra.left,
            pr.max(extra.right) + widget_cols,
            pt + extra.top,
            pb + extra.bottom + widget_rows,
        );
        ph = (ph - pt - pb).max(1);
        plot_x = f64::from(vx + pl);
        plot_y = f64::from(vy + top + left_title_row + pt);
        plot_w = f64::from((vw - pl - pr).max(1));
        plot_h = f64::from(ph);
    }
    let (plot_x, plot_y, plot_w, plot_h) = slot.plot.unwrap_or((plot_x, plot_y, plot_w, plot_h));
    if slot.measure {
        let (coord, kind) =
            Coordinate::new(coord_opts, plot_x, plot_y, plot_w, plot_h, options.aspect);
        return ViewPlan {
            rect,
            plot: (plot_x, plot_y, plot_w, plot_h),
            coord,
            kind,
            scales,
            scale_by_name,
            marks: Vec::new(),
            axes: Vec::new(),
            legends,
            title,
            labels: Vec::new(),
            captions: Vec::new(),
            widgets: Vec::new(),
            style: Opt::Null,
            text_area: rect,
        };
    }
    // 带比例尺对齐整格（见 `Scale::snap_to_cells`）：每个带宽度取整、起点取整，步长可以是小数。
    // 只有两种情况把绘图区收缩成"整数步长 × 类别数"：设置了 `terminal.bandStep`（每类最多几格），
    // 或者收缩浪费的格数很少（一般 ≤ 1/10，步长很小时 ≤ 1/4）——否则大片空白比间距不均更难看。
    let mut snapped: Vec<(usize, bool)> = Vec::new();
    let (mut plot_w, mut plot_h) = (plot_w, plot_h);
    let mut widget_specs = widget_specs;
    // 类别比格子多（一格一类都放不下）时不挤压：只显示放得下的连续一段类别，配一条滚动条
    // （`terminal.overflow: "squeeze"` 关闭，退回按小数位置挤在一起）。
    let auto_viewports = if kind.polar || kind.three || slot.measure {
        Vec::new()
    } else {
        overflow_viewports(
            view,
            state,
            vi,
            kind,
            (&mut plot_w, &mut plot_h),
            &mut widget_specs,
            &slot,
        )
    };
    let viewport = |view: &ViewPrep, state: &ChartState, vi: usize, channel: &str| {
        auto_viewports
            .iter()
            .find(|(c, _)| *c == channel)
            .map(|(_, w)| *w)
            .or_else(|| viewport(view, state, vi, channel))
    };
    let before_snap = (plot_w, plot_h);
    let mut capped = false;
    if !kind.polar && !kind.three {
        for (si, desc) in view.scales.iter().enumerate() {
            if !(desc.kind == Kind::Band && (&*desc.name == "x" || &*desc.name == "y")) {
                continue;
            }
            let n = category_count(desc);
            // 视口（slider / scrollbar）只显示一部分类别。
            let n = match viewport(view, state, vi, &desc.name) {
                Some((a, b)) => {
                    let start = ((a * n as f64).round().max(0.0) as usize).min(n.max(1) - 1);
                    ((b * n as f64).round() as usize).clamp(start + 1, n.max(1)) - start
                }
                None => n,
            };
            // x 通道在转置时沿纵向。
            let vertical = (&*desc.name == "x") == kind.transposed;
            let len = if vertical { plot_h } else { plot_w };
            if n == 0 || (n as f64) > len.floor() {
                continue;
            }
            // `terminal.bandStep`：每个类别最多占几格（排行榜一行一项用 1）。
            let cap = view
                .opts
                .at("terminal.bandStep")
                .num()
                .map(|c| c.max(1.0).floor());
            let whole = (len.floor() / n as f64).floor();
            let waste = len.floor() - whole * n as f64;
            // 步长小时间距或宽度忽大忽小很显眼，容忍更多空白：不足 2 格的柱（间隙零星出现，像分组），
            // 以及不足 4 格的无间距热力格（宽窄交替 2、3、2、3 行）。步长更大时相差一格不明显，铺满。
            let gapless = desc.instantiate(&[], None).padding_inner() <= 1e-9;
            let tolerance = if whole < 2.0 || (gapless && whole < 4.0) {
                0.25
            } else {
                0.1
            };
            let shrink = match cap {
                Some(c) => Some(whole.min(c)),
                None if waste <= len.floor() * tolerance => Some(whole),
                None => None,
            };
            if let Some(step) = shrink {
                let snapped_len = step * n as f64;
                if vertical {
                    plot_h = snapped_len;
                } else {
                    plot_w = snapped_len;
                }
            }
            capped |= cap.is_some();
            snapped.push((si, shrink.is_some()));
        }
    }
    // 绘图区收缩成整数步长后空出来的行 / 列不留在绘图区下方（坐标轴标签下一片空白、底部图例
    // 悬空）：视图按收缩后的大小重新布局，整体居中；`terminal.bandStep` 指定步长时（排行榜）
    // 贴着上边。分面的绘图区由网格统一分配，不动。
    let freed = (
        (before_snap.0 - plot_w).floor() as i32,
        (before_snap.1 - plot_h).floor() as i32,
    );
    if slot.plot.is_none() && !slot.recentered && (freed.0 > 0 || freed.1 > 0) {
        let (rx, ry, rw, rh) = rect;
        let (dx, dy) = if capped {
            (0, 0)
        } else {
            (freed.0 / 2, freed.1 / 2)
        };
        let mut plan = layout_view(
            vi,
            original_view,
            w,
            h,
            state,
            options,
            elements,
            series_values,
            Slot {
                rect: Some((rx + dx, ry + dy, rw - freed.0, rh - freed.1)),
                recentered: true,
                ..slot
            },
        );
        // 视图区域保持原样（宿主、spaceLayer 按它定位），只有内容整体移动。
        plan.rect = rect;
        return plan;
    }
    // G2 `inset` / `insetLeft`…（px）：坐标轴、网格、主区域框留在绘图区边上，图形映射到往里缩进
    // 的区域（点不会压在坐标轴线上）。横向 8px、纵向 16px 一格，四舍五入，至少留一格绘图区。
    let inset = |side: &str, per: f64| -> f64 {
        view.opts
            .get(side)
            .num()
            .or_else(|| view.opts.get("inset").num())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map_or(0.0, |v| (v / per).round())
    };
    // 带比例尺的方向不缩：带已经按整格对齐（`snap_to_cells` 按绘图区宽度），带的内外边距本身
    // 就把图形和坐标轴隔开。
    let band_along = |horizontal: bool| {
        view.scales.iter().any(|d| {
            d.kind == Kind::Band
                && ((&*d.name == "x" && horizontal != kind.transposed)
                    || (&*d.name == "y" && horizontal == kind.transposed))
        })
    };
    let (band_h, band_v) = (band_along(true), band_along(false));
    let (il, ir, it, ib) = if kind.polar || kind.three {
        (0.0, 0.0, 0.0, 0.0)
    } else {
        (
            if band_h { 0.0 } else { inset("insetLeft", 8.0) },
            if band_h {
                0.0
            } else {
                inset("insetRight", 8.0)
            },
            if band_v { 0.0 } else { inset("insetTop", 16.0) },
            if band_v {
                0.0
            } else {
                inset("insetBottom", 16.0)
            },
        )
    };
    let (cx, cw) = if plot_w - il - ir >= 1.0 {
        (plot_x + il, plot_w - il - ir)
    } else {
        (plot_x, plot_w)
    };
    let (cy, ch) = if plot_h - it - ib >= 1.0 {
        (plot_y + it, plot_h - it - ib)
    } else {
        (plot_y, plot_h)
    };
    let (mut coord, kind) = Coordinate::new(coord_opts, cx, cy, cw, ch, options.aspect);
    if kind.three {
        coord.three = Some(Arc::new(crate::three::Projection::new(
            view.opts.get("_three"),
            state.rotation.get(&vi).copied().unwrap_or((0.0, 0.0)),
            (plot_x, plot_y, plot_w, plot_h),
            options.aspect,
        )));
    }
    if kind.polar {
        fit_center_legends(&mut legends, &coord);
    }
    // ---- 位置比例尺：按绘图区实例化 ----
    let horizontal_len = if kind.polar { coord.square().2 } else { plot_w };
    let vertical_len = if kind.polar { coord.square().3 } else { plot_h };
    let adaptive = adaptive_y_domain(view, state, vi, &viewport);
    for (si, desc) in view.scales.iter().enumerate() {
        if !is_position(&desc.name) {
            continue;
        }
        // slider 只控制 x 时，y 按窗口里的数据重新取定义域（G2 sliderFilter 的 adaptiveMode）。
        let adapted;
        let desc = match adaptive {
            Some((yi, lo, hi)) if yi == si => {
                let mut d = desc.clone();
                d.domain = crate::scale::Domain::Num(lo, hi);
                adapted = d;
                &adapted
            }
            _ => desc,
        };
        let along_x = (desc.name.starts_with('x')) != kind.transposed;
        let axis_o = if desc.name.starts_with('x') {
            axis_x.as_ref().map(|a| &a.opts)
        } else {
            axis_y.as_ref().map(|a| &a.opts)
        };
        let target = match axis_o {
            // 3D：刻度沿透视缩短的棱排列，网格画在三面墙上，刻度少一些才看得清。
            _ if kind.three => 5,
            Some(o) if along_x => tick_target(o, horizontal_len as i32, 10),
            Some(o) => tick_target(o, vertical_len as i32, 3),
            None => 5,
        };
        let n = match &desc.domain {
            crate::scale::Domain::Cat(c) => c.len(),
            _ => 10,
        };
        let mut s = desc.instantiate(theme.categorical(n), Some(target));
        let channel = if desc.name.starts_with('x') { "x" } else { "y" };
        let vp = viewport(view, state, vi, channel);
        // slider 两端的数值标签用整个定义域（视口之前）的值。
        if &*desc.key == channel
            && let Some(o) = widget_opts(view, "slider", channel)
        {
            let (a, b) = vp.unwrap_or((0.0, 1.0));
            let fmt = |t: f64| -> String {
                let v = s.value_at(t);
                crate::scale::parse_formatter(o.get("labelFormatter"))
                    .and_then(|f| f.apply(&v, s.offset_ms))
                    .unwrap_or_else(|| s.format_slider(&v))
            };
            slider_labels.push((channel, (fmt(a), fmt(b))));
        }
        apply_viewport(&mut s, vp.as_ref());
        // 分面：位置比例尺不随单个分面收缩（定义域已在 prepare 同步）。
        let _ = facet;
        if let Some(&(_, shrunk)) = snapped.iter().find(|(i, _)| *i == si) {
            if shrunk {
                s.snap_band_padding();
            }
            let vertical = desc.name.starts_with('x') == kind.transposed;
            s.snap_to_cells(if vertical { plot_h } else { plot_w });
        }
        scales[si] = s;
    }
    // G2 `scale.y.groupTransform`：同一视图里同名（y）的连续比例尺一起调整定义域（双轴刻度对齐）。
    for name in ["x", "y"] {
        let group: Vec<usize> = view
            .scales
            .iter()
            .enumerate()
            .filter(|(i, d)| &*d.name == name && scales[*i].kind.is_continuous())
            .map(|(i, _)| i)
            .collect();
        let Some(t) = group.iter().find_map(|&i| {
            crate::scale::group_transform(view.scales[i].opts.get("groupTransform"))
        }) else {
            continue;
        };
        let mut domains: Vec<(f64, f64)> = group
            .iter()
            .map(|&i| (scales[i].d0, scales[i].d1))
            .collect();
        t(&mut domains);
        for (&i, (d0, d1)) in group.iter().zip(domains) {
            if d0.is_finite() && d1.is_finite() {
                scales[i].d0 = d0;
                scales[i].d1 = d1;
            }
        }
    }
    // 分组柱（dodgeX）：series 带比例尺在一个 x 带内部取值 [0, 1]，按 x 带的整格宽度对齐，
    // 每根子柱同宽、起点在整格上。
    if let Some(&(xi, _)) = snapped.iter().find(|(i, _)| &*view.scales[*i].name == "x") {
        let group_cells = {
            let cells = scales[xi].bandwidth() * if kind.transposed { plot_h } else { plot_w };
            let whole = cells.round();
            if (cells - whole).abs() < 1e-6 {
                whole
            } else {
                0.0
            }
        };
        for (si, desc) in view.scales.iter().enumerate() {
            if &*desc.name == "series" && desc.kind == Kind::Band {
                scales[si].pack_to_cells(group_cells);
            }
        }
    }
    // ---- 坐标轴刻度 ----
    if show_axes && !kind.polar {
        if let Some(a) = left_axis {
            let s = &scales[a.scale];
            let max_cat = if s.is_discrete() {
                (room / 4).clamp(4, 20)
            } else {
                40
            };
            let ticks = axis_ticks(s, &coord, false, kind, &a.opts, max_cat);
            let label_w = ticks
                .iter()
                .filter(|t| t.show)
                .map(|t| width(&t.label))
                .max()
                .unwrap_or(0);
            axes.push(AxisPlan {
                position: "left",
                scale: a.scale,
                ticks,
                title: a.title.clone(),
                // 离散 y 默认不画网格；显式 `grid: true`（点比例尺的类别行）照画。
                grid: a.opts.get("grid").bool().unwrap_or(!s.is_discrete()),
                line: a.opts.get("line").bool().unwrap_or(true),
                colors: crate::model::AxisStyle::of(&a.opts),
                rect: (
                    plot_x as i32 - label_w - 2,
                    plot_y as i32,
                    label_w + 2,
                    plot_h as i32,
                ),
            });
        }
        if let Some(a) = bottom_axis {
            let s = &scales[a.scale];
            let ticks = axis_ticks(s, &coord, true, kind, &a.opts, 40);
            axes.push(AxisPlan {
                position: "bottom",
                scale: a.scale,
                ticks,
                title: a.title.clone(),
                grid: a
                    .opts
                    .get("grid")
                    .bool()
                    .unwrap_or(kind.transposed && !s.is_discrete()),
                line: a.opts.get("line").bool().unwrap_or(true),
                colors: crate::model::AxisStyle::of(&a.opts),
                rect: (plot_x as i32, (plot_y + plot_h) as i32, plot_w as i32, 2),
            });
        }
    } else if show_axes && kind.polar {
        // 极坐标的刻度与直角坐标走同一条路（tickFilter、labelFormatter）；位置是归一化值。
        // 标签宽度受环绕留边限制（见上面的 margin_x）。标题只画显式写出的（字段名当标题
        // 在圆周旁边没有对应的轴线可指）。
        // 标签最长到圆两侧空出来的宽度（宽终端上圆两边很宽，不必截到 10 个字）。
        let ((cx, _), r) = coord.center();
        let side = (cx - r - f64::from(vx)).min(f64::from(vx + vw) - cx - r) - 1.0;
        let max_label = (side.floor() as i32).clamp(10, 40);
        let polar_ticks = |a: &AxisSpec| -> Vec<Tick> {
            tick_labels(&scales[a.scale], &a.opts, max_label)
                .into_iter()
                .map(|(value, pos, label)| {
                    let (fill, stroke) = tick_colors(&a.opts, &value, &label);
                    Tick {
                        label,
                        value,
                        pos,
                        show: true,
                        fill,
                        stroke,
                    }
                })
                .collect()
        };
        let explicit_title = |a: &AxisSpec| a.opts.get("title").str().map(str::to_string);
        if let Some(a) = axis_x.as_ref() {
            axes.push(AxisPlan {
                position: "arc",
                scale: a.scale,
                ticks: polar_ticks(a),
                title: explicit_title(a),
                grid: a.opts.get("grid").bool().unwrap_or(true),
                // G2 的轴线默认不画；`line: true` 时圆弧轴画外圈（见 render 的 draw_polar_axis_line）。
                line: a.opts.get("line").bool().unwrap_or(false),
                colors: crate::model::AxisStyle::of(&a.opts),
                rect: (vx, vy, vw, vh),
            });
        }
        axes.extend(crate::guide::radar_axes(view, &scales, kind));
        if let Some(a) = axis_y.as_ref() {
            let ticks = polar_ticks(a);
            // radial 的 y 是角度：标签沿外圈（仪表盘的刻度）；网格（辐射线）默认不画——G2 的
            // 网格只覆盖轨道那一段，终端里画成穿过整个圆的辐射线反而压住图形。
            let (position, grid) = if kind.radial {
                ("arc-y", a.opts.get("grid").bool().unwrap_or(false))
            } else if a.opts.get("gridConnect").str() == Some("line") {
                // `gridConnect: 'line'`：网格是连接各类别角度的多边形（G2 默认圆弧）。
                ("radius-line", a.opts.get("grid").bool().unwrap_or(true))
            } else {
                ("radius", a.opts.get("grid").bool().unwrap_or(true))
            };
            axes.push(AxisPlan {
                position,
                scale: a.scale,
                ticks,
                title: explicit_title(a),
                grid,
                line: false,
                colors: crate::model::AxisStyle::of(&a.opts),
                rect: (vx, vy, vw, vh),
            });
        }
    }
    axes.extend(crate::guide::axes(
        view,
        &scales,
        &coord,
        kind,
        (plot_x, plot_y, plot_w, plot_h),
        &extra,
    ));
    // 分面格子里放不下全部类别、又没有地方放滚动条时，坐标轴标题注明只显示了几类
    // （`variety 1–3/10 ↓`），不悄悄丢数据。
    if slot.plot.is_some() {
        for (channel, (a, b)) in &auto_viewports {
            if widget_specs.iter().any(|w| w.1 == *channel) {
                continue;
            }
            for axis in &mut axes {
                let s = &scales[axis.scale];
                if &*s.name != *channel || !s.is_discrete() {
                    continue;
                }
                let total = view
                    .scales
                    .iter()
                    .find(|d| &*d.name == *channel)
                    .map_or(0, category_count);
                let first = (a * total as f64).round() as usize;
                let last = ((b * total as f64).round() as usize).min(total);
                if let Some(t) = axis.title.as_mut().filter(|_| last - first < total) {
                    t.push_str(&format!(" {}–{}/{total} ↓", first + 1, last));
                }
            }
        }
    }
    // 底部图例的行位置。
    let bottom_y = vy + vh - legend_rows_bottom;
    for l in &mut legends {
        if l.rect.1 < 0
            || view
                .opts
                .at("legend")
                .get(&view.scales[l.scale].key)
                .get("position")
                .str()
                == Some("bottom")
        {
            let dy = bottom_y - l.rect.1;
            l.rect.1 = bottom_y;
            for it in &mut l.items {
                it.y += dy;
            }
        }
    }
    // ---- mark 几何与图元 ----
    let mut mark_ranges = Vec::new();
    let mut labels = Vec::new();
    for (mi, m) in view.marks.iter().enumerate() {
        let start = elements.len() as u32;
        build_elements(
            vi,
            mi,
            view,
            m,
            &scales,
            &coord,
            kind,
            state,
            elements,
            series_values,
            false,
        );
        let end = elements.len() as u32;
        mark_ranges.push(start..end);
        place_labels(
            view,
            m,
            &scales,
            &coord,
            kind,
            &elements[start as usize..end as usize],
            &mut labels,
        );
    }
    // 数据标签与 text mark 的文字区（终端里文字整格盖住坐标轴标签就读不出来）：直角坐标左边不压
    // y 轴标签、上边不压标题 / 图例 / y 轴标题、下边不压 x 轴那一行、右边不压右侧副轴；没有副轴时
    // 右边可以用到视图右边（绘图区右侧本来就留了空）。极坐标的外部标签本来就放在绘图区外的留边里，
    // 按视图收。没画坐标轴的一边（`axis: false`，常配合 `terminal.padding` 把标签放在留边里）不限制，
    // 标签可以用到视图边缘；右侧竖向 slider / scrollbar 占的列不给标签。
    let vertical_widgets = widget_specs.iter().filter(|w| w.2).count() as i32;
    let text_area = if kind.polar {
        (vx, vy, vw, vh)
    } else {
        let (px, py, ph) = (plot_x as i32, plot_y as i32, plot_h as i32);
        let drawn = |pos: &str| {
            axes.iter()
                .any(|a| a.position == pos && (a.line || a.ticks.iter().any(|t| t.show)))
        };
        let left = if drawn("left") { px } else { vx };
        let bottom = if drawn("bottom") { py + ph } else { vy + vh };
        let right = if drawn("right") {
            (plot_x + plot_w) as i32
        } else {
            vx + vw - 2 * vertical_widgets
        };
        (left, py, (right - left).max(1), (bottom - py).max(1))
    };
    label_transforms(view, &mut labels, text_area, elements);
    // slider / scrollbar 控件的位置：横向的在 x 轴标签（和标题）下面，竖向的在右侧坐标轴之外。
    let mut widgets = Vec::new();
    {
        let below = axes.iter().find(|a| a.position == "bottom").map_or(0, |a| {
            i32::from(a.line)
                + i32::from(a.ticks.iter().any(|t| t.show))
                + i32::from(a.title.is_some())
        });
        let right_axes: i32 = axes
            .iter()
            .filter(|a| a.position == "right")
            .map(|a| {
                vizcomp::axis::side_axis_width(
                    a.ticks
                        .iter()
                        .filter(|t| t.show)
                        .map(|t| width(&t.label))
                        .max()
                        .unwrap_or(0),
                )
            })
            .sum();
        // 竖向控件紧跟在绘图区、右侧坐标轴和最右边的数据标签（例如留边里的名字）之后，最远到视图边缘。
        let labels_right = labels
            .iter()
            .filter(|l| l.show)
            .map(|l| l.x + l.width + 1)
            .max()
            .unwrap_or(0);
        let first_col = vizcomp::track::first_column(
            (plot_x + plot_w) as i32,
            right_axes,
            labels_right,
            vx + vw,
            vertical_widgets,
        );
        let mut cells = vizcomp::track::Cells {
            row: (plot_y + plot_h) as i32 + below,
            col: first_col,
        };
        let plot_cells = (plot_x as i32, plot_y as i32, plot_w as i32, plot_h as i32);
        for &(slider, channel, vertical) in &widget_specs {
            let window = viewport(view, state, vi, channel).unwrap_or((0.0, 1.0));
            // 竖向控件从上往下：数据从下往上排（连续 y 轴、从下往上的类别）时窗口要翻过来。
            let reversed = vertical && {
                let s = if channel == "x" { x_key } else { y_key }.map(|i| &scales[i]);
                s.is_some_and(|s| {
                    let at = |t: f64| {
                        let p = s.map(&s.value_at(t));
                        let p = if s.is_discrete() {
                            p + s.bandwidth() / 2.0
                        } else {
                            p
                        };
                        coord
                            .map(if channel == "x" { (p, 0.5) } else { (0.5, p) })
                            .1
                    };
                    at(0.0) > at(1.0)
                })
            };
            let window = if reversed {
                (1.0 - window.1, 1.0 - window.0)
            } else {
                window
            };
            let rect = cells.next(vertical, plot_cells);
            let labels = slider
                .then(|| slider_labels.iter().find(|(c, _)| *c == channel))
                .flatten()
                .map(|(_, l)| l.clone());
            let opts = view
                .opts
                .get(if slider { "slider" } else { "scrollbar" })
                .get(channel)
                .clone();
            widgets.push(WidgetPlan {
                slider,
                channel,
                vertical,
                rect,
                window,
                reversed,
                labels,
                opts,
            });
        }
    }
    // 分面行列标题：列标题在视图最上（或最下）一行、对着绘图区居中；行标题在右（或左）侧、
    // 对着绘图区垂直居中。
    let mut captions = Vec::new();
    let (rx, ry, rw, rh) = rect;
    if let Some(t) = col_title {
        let text = truncate(&t, (plot_w as i32).max(1));
        let tw = width(&text);
        let x = (plot_x as i32 + (plot_w as i32 - tw) / 2).max(rx);
        let y = if col_bottom { ry + rh - 1 } else { ry };
        captions.push((x, y, plot_w as i32, text));
    }
    if let Some(t) = row_title {
        let text = truncate(&t, (row_title_w - 1).max(1));
        let tw = width(&text);
        let x = if row_left { rx } else { rx + rw - tw };
        let y = (plot_y + plot_h / 2.0).floor() as i32;
        captions.push((x, y, row_title_w, text));
    }
    ViewPlan {
        rect,
        plot: (plot_x, plot_y, plot_w, plot_h),
        coord,
        kind,
        scales,
        scale_by_name,
        marks: mark_ranges,
        axes,
        legends,
        title,
        labels,
        captions,
        widgets,
        style: view_style(view),
        text_area,
    }
}

/// 竖排图例放在哪里。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Center,
}

/// 一个分类图例项：（值，文字，颜色，标记）。
pub type LegendEntry = (Value, String, Rgb, char);

/// 分类图例的各项（未截断）。图例的 `labelFormatter` 优先于比例尺的格式。
/// 分段颜色比例尺（quantize / quantile / threshold）每段一项：`< a`、`a–b`、`≥ b`。
pub fn legend_entries(view: &ViewPrep, scale: &Scale, name: &str, lo: &Opt) -> Vec<LegendEntry> {
    let mut entries = legend_entries_raw(view, scale, name, lo);
    // 空值类别（G2 的离散定义域保留 null）：图例写 `null`。
    for (value, label, _, _) in &mut entries {
        if value.is_null() && label.is_empty() {
            *label = "null".to_string();
        }
    }
    // G2 `itemLabelText`：常量文字，或按项求值的表达式（`d.label` / `d.value`、`i`）。
    let text = lo.get("itemLabelText");
    if !text.is_null() {
        let expr = match text {
            Opt::Str(s) if s.contains("d.") || s.contains("label") => {
                crate::expr::Expr::parse(s).ok()
            }
            Opt::Str(_) => None,
            o => o.expr_src().and_then(|s| crate::expr::Expr::parse(s).ok()),
        };
        for (i, (value, label, color, _)) in entries.iter_mut().enumerate() {
            let scope = crate::guide::LegendScope {
                label: label.clone(),
                value: value.clone(),
                color: *color,
                index: i,
            };
            match (&expr, text) {
                (Some(e), _) => match e.eval(&scope) {
                    Value::Null => {}
                    v => *label = v.to_string(),
                },
                (None, Opt::Str(s)) => *label = s.to_string(),
                (None, Opt::Func(f)) => {
                    let row = crate::data::Table::from_rows([[
                        ("label", Value::from(label.as_str())),
                        ("value", value.clone()),
                    ]]);
                    let r = crate::data::Row {
                        table: &row,
                        index: 0,
                    };
                    *label = f(r, Some(value)).to_string();
                }
                _ => {}
            }
        }
    }
    // G2 `itemValueText`：标签后面的数值（常量或按项求值）。
    let value_text = lo.get("itemValueText");
    if !value_text.is_null() {
        let expr = value_text
            .expr_src()
            .filter(|_| !matches!(value_text, Opt::Num(_)))
            .and_then(|s| crate::expr::Expr::parse(s).ok());
        for (i, (value, label, color, _)) in entries.iter_mut().enumerate() {
            let scope = crate::guide::LegendScope {
                label: label.clone(),
                value: value.clone(),
                color: *color,
                index: i,
            };
            let v = match (&expr, value_text) {
                (Some(e), _) => e.eval(&scope),
                (None, Opt::Num(n)) => Value::Num(*n),
                _ => Value::Null,
            };
            if !v.is_null() {
                label.push(' ');
                label.push_str(&v.to_string());
            }
        }
    }
    entries
}

fn legend_entries_raw(view: &ViewPrep, scale: &Scale, name: &str, lo: &Opt) -> Vec<LegendEntry> {
    let formatter = parse_formatter(lo.get("labelFormatter"));
    let fmt = |v: &Value| -> String {
        formatter
            .as_ref()
            .and_then(|f| f.apply(v, scale.offset_ms))
            .unwrap_or_else(|| scale.format(v))
    };
    if matches!(
        scale.kind,
        Kind::Quantize | Kind::Quantile | Kind::Threshold
    ) {
        // 分段点没有刻度步长可参照：默认取最短表示。
        let fmt = |v: &Value| -> String {
            formatter
                .as_ref()
                .and_then(|f| f.apply(v, scale.offset_ms))
                .unwrap_or_else(|| {
                    v.as_f64().map_or_else(
                        || v.to_string(),
                        |x| crate::format::shortest(crate::format::round_to_significant(x, 6)),
                    )
                })
        };
        let t = scale.thresholds();
        if t.is_empty() {
            return Vec::new();
        }
        let marker = legend_marker(view);
        return (0..=t.len())
            .map(|i| {
                let rep = if i == 0 { t[0] - 1.0 } else { t[i - 1] };
                let label = if i == 0 {
                    format!("< {}", fmt(&Value::Num(t[0])))
                } else if i == t.len() {
                    format!("≥ {}", fmt(&Value::Num(t[i - 1])))
                } else {
                    format!("{}–{}", fmt(&Value::Num(t[i - 1])), fmt(&Value::Num(t[i])))
                };
                let color = scale
                    .map_color(&Value::Num(rep))
                    .unwrap_or(view.theme.color);
                (Value::Num(i as f64), label, color, marker)
            })
            .collect();
    }
    scale
        .cats
        .iter()
        .map(|v| {
            let color = if name == "color" {
                scale.map_color(v).unwrap_or(view.theme.color)
            } else {
                view.theme.color
            };
            let marker = if name == "shape" {
                crate::mark::point_glyph(scale.map_str(v).as_deref().unwrap_or("point"))
            } else {
                legend_marker(view)
            };
            (v.clone(), fmt(v), color, marker)
        })
        .collect()
}

/// 分类图例的默认标记字形（按第一个 mark 的类型）。
pub fn legend_marker(view: &ViewPrep) -> char {
    let Some(m) = view.marks.first() else {
        return '■';
    };
    match &*m.kind {
        "line" => '━',
        // 图例符号跟着散点的形状走：G2 默认空心圆。
        "point" => {
            let st = &m.state;
            let shape = st
                .channel("shape")
                .filter(|c| c.constant && !c.column.is_empty())
                .map(|c| c.column.get(0).to_key())
                .or_else(|| st.opts.at("style").get("shape").arc_str())
                .or_else(|| st.opts.get("shape").arc_str());
            crate::mark::point_glyph(shape.as_deref().unwrap_or("hollow"))
        }
        _ => '■',
    }
}

/// 坐标轴标题：坐标轴选项的 `title` 优先，其次比例尺的 `title`，最后是字段名。
pub fn axis_title(o: &Opt, desc: &crate::scale::ScaleDesc) -> Option<String> {
    match o.get("title") {
        Opt::Bool(false) => None,
        Opt::Str(s) => Some(s.to_string()),
        _ => match desc.opts.get("title") {
            Opt::Str(s) => Some(s.to_string()),
            Opt::Bool(false) => None,
            _ => (!desc.fields.is_empty()).then(|| {
                desc.fields
                    .iter()
                    .map(|f| f.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
        },
    }
}

/// 期望刻度数：坐标轴选项 `tickCount` 优先，否则按可用格数每 `per` 格一个（[`vizcomp::axis::tick_target`]）。
///
/// 例：`tick_target(&{}, 60, 10) -> 6`；`tick_target(&{tickCount: 3}, 60, 10) -> 3`
fn tick_target(o: &Opt, len: i32, per: i32) -> usize {
    match o.get("tickCount").num() {
        // `tickCount: -1`：对数轴每个数量级一个刻度（[`crate::ticks::EVERY_DECADE`]）。
        Some(-1.0) => crate::ticks::EVERY_DECADE,
        n => vizcomp::axis::tick_target(n, len, per),
    }
}

/// 计算坐标轴刻度及避让：放不下时先隐藏一部分（每 N 个显示一个），最后截断。
/// 坐标轴的刻度值与文字：按 `tickFilter`（`(d, i, ticks)`）过滤、按坐标轴的 `labelFormatter`
/// （其次比例尺的格式）格式化、截断到 `max_label` 格。返回（值，归一化位置（带中心），文字）。
/// 直角坐标与极坐标（圆弧轴）共用。
pub fn tick_labels(s: &Scale, o: &Opt, max_label: i32) -> Vec<(Value, f64, String)> {
    // 坐标轴级 labelFormatter 优先于比例尺级。
    let axis_formatter = parse_formatter(o.get("labelFormatter"));
    let all = s.ticks();
    // 回调参数：值（d / value）、序号（i，从 0 开始）、全部刻度（ticks）。
    struct V<'a>(&'a Value, usize, &'a [Value]);
    impl crate::expr::Scope for V<'_> {
        fn field(&self, _: &str) -> Value {
            Value::Null
        }
        fn var(&self, n: &str) -> Option<Value> {
            match n {
                "value" | "v" | "d" | "datum" => Some(self.0.clone()),
                "i" | "index" => Some(Value::Num(self.1 as f64)),
                _ => None,
            }
        }
        fn list(&self, n: &str) -> Option<Vec<Value>> {
            matches!(n, "ticks" | "array" | "data" | "__data").then(|| self.2.to_vec())
        }
    }
    let format = |v: &Value, index: usize| -> String {
        match &axis_formatter {
            Some(crate::scale::Formatter::Number(f)) => {
                v.as_f64().map_or_else(|| v.to_string(), |x| f.format(x))
            }
            Some(crate::scale::Formatter::Time(p)) => v.as_f64().map_or_else(
                || v.to_string(),
                |x| crate::format::time_format(x as i64, p, s.offset_ms),
            ),
            // 求值失败（未知变量、外部函数）时退回默认格式，而不是空标签。
            Some(crate::scale::Formatter::Expr(e)) => match e.eval(&V(v, index, &all)) {
                Value::Null => s.format(v),
                r => r.to_string(),
            },
            None => s.format(v),
        }
    };
    let tick_filter = o
        .get("tickFilter")
        .expr_src()
        .and_then(|src| Expr::parse(src).ok());
    let keep = |v: &Value, index: usize| -> bool {
        let Some(e) = &tick_filter else { return true };
        match e.eval(&V(v, index, &all)) {
            Value::Null => true,
            r => r.truthy(),
        }
    };
    let mut out = Vec::new();
    for (index, v) in all.iter().enumerate() {
        let p = s.map(v);
        if p.is_nan() || !(-1e-9..=1.0 + 1e-9).contains(&p) || !keep(v, index) {
            continue;
        }
        out.push((
            v.clone(),
            s.band_center(v),
            truncate(&format(v, index), max_label),
        ));
    }
    out
}

fn axis_ticks(
    s: &Scale,
    coord: &Coordinate,
    horizontal: bool,
    _kind: CoordKind,
    o: &Opt,
    max_label: i32,
) -> Vec<Tick> {
    let mut ticks: Vec<Tick> = Vec::new();
    for (v, p, label) in tick_labels(s, o, max_label) {
        // 沿轴位置：x 通道映射 (p, 0)，y 通道映射 (0, p)，再取横向或纵向分量（转置自动处理）。
        let norm = if s.name.starts_with('x') {
            (p, 0.0)
        } else {
            (0.0, p)
        };
        let (cx, cy) = coord.map(norm);
        let pos = if horizontal { cx } else { cy };
        let (fill, stroke) = tick_colors(o, &v, &label);
        ticks.push(Tick {
            label,
            value: v,
            pos,
            show: true,
            fill,
            stroke,
        });
    }
    // 横轴避让：相邻标签至少间隔 1 格；放不下时按步长隐藏。
    if horizontal && ticks.len() > 1 {
        // 竖排的标签（`labelTransform: rotate(±90)`）每个只占一列。
        let vertical = crate::model::rotate_dir(o.get("labelTransform").str()) != 0;
        let label_w = |t: &Tick| -> f64 {
            if vertical {
                1.0
            } else {
                CellText.text_width(&t.label, CellText::FONT)
            }
        };
        let stride = axis::min_stride(ticks.len(), |stride| {
            axis::spaced(
                ticks.iter().step_by(stride).map(|t| (t.pos, label_w(t))),
                1.0,
            )
        });
        for (i, t) in ticks.iter_mut().enumerate() {
            t.show = axis::show(i, stride);
        }
    }
    if !horizontal && ticks.len() > 1 {
        thin_vertical_ticks(&mut ticks, s.is_discrete());
    }
    // `label: false`：保留刻度位置（网格线），不画标签。
    if o.get("label").is_false() {
        for t in &mut ticks {
            t.show = false;
        }
    }
    ticks
}

/// 竖轴刻度：同一行只留一个标签。连续比例尺按步长隐藏（每隔 k 个留一个，从第一个起），留下的
/// 刻度间隔相等；逐个贪心会留下 5M、20M、30M 这种不等距的标签。离散比例尺逐个贪心。
pub(crate) fn thin_vertical_ticks(ticks: &mut [Tick], discrete: bool) {
    if discrete {
        let show = axis::first_per_row(ticks.iter().map(|t| t.pos));
        for (t, s) in ticks.iter_mut().zip(show) {
            t.show = s;
        }
        return;
    }
    let stride = axis::min_stride(ticks.len(), |stride| {
        axis::distinct_rows(ticks.iter().step_by(stride).map(|t| t.pos))
    });
    for (i, t) in ticks.iter_mut().enumerate() {
        t.show = axis::show(i, stride);
    }
}

/// [`build_elements_with`] 的后端参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ElementOptions {
    /// 像素后端（eguichart）：几何按 px 单位计算，不调用终端专用的 [`Mark::fit`]。
    ///
    /// [`Mark::fit`]: crate::mark::Mark::fit
    pub pixel: bool,
    /// 像素后端每个坐标系单位（逻辑 px）对应的物理像素数（egui 的 ppp）。折线 / 面积的 M4
    /// 降采样按物理像素列分桶。终端后端不使用；非正数或非有限值按 1 处理。
    pub pixel_ratio: f64,
}

impl Default for ElementOptions {
    fn default() -> Self {
        ElementOptions {
            pixel: false,
            pixel_ratio: 1.0,
        }
    }
}

/// 计算一个 mark 的图元：通道映射、mark 几何（归一化）、坐标变换，以及颜色 / 透明度 / 形状 /
/// 大小 / tooltip / 匹配 key 等视觉属性（G2 `initializeMarks` + `plotView` 的视觉部分）。
///
/// `pixel` 为真时是像素后端（eguichart）：几何按 px 单位计算，不调用终端专用的 [`Mark::fit`]。
/// 等同于 `pixel_ratio` 为 1 的 [`build_elements_with`]。
///
/// [`Mark::fit`]: crate::mark::Mark::fit
#[allow(clippy::too_many_arguments)]
pub fn build_elements(
    vi: usize,
    mi: usize,
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    state: &ChartState,
    out: &mut Vec<Element>,
    series_values: &mut HashMap<(u32, u32), (String, String)>,
    pixel: bool,
) {
    build_elements_with(
        vi,
        mi,
        view,
        m,
        scales,
        coord,
        kind,
        state,
        out,
        series_values,
        ElementOptions {
            pixel,
            pixel_ratio: 1.0,
        },
    );
}

/// 每个通道映射后的数值（长度 = 数据行数，不在 index 中的行为 NaN）与通道的比例尺
/// （[`build_elements_with`] 与 [`build_columns`] 共用）。
fn channel_values<'a>(
    view: &'a ViewPrep,
    m: &'a MarkPrep,
    scales: &'a [Scale],
) -> (HashMap<Arc<str>, Vec<f64>>, HashMap<Arc<str>, &'a Scale>) {
    let st = &m.state;
    let len = st.data.len();
    let mut values: HashMap<Arc<str>, Vec<f64>> = HashMap::new();
    let mut by_name: HashMap<Arc<str>, &Scale> = HashMap::new();
    for c in &st.channels {
        let Some(s) = channel_scale(view, scales, m, &c.name) else {
            continue;
        };
        by_name.insert(c.name.clone(), s);
        let mut v = vec![f64::NAN; len];
        match (&*c.column, s.map_f64(0.0).is_some()) {
            // 连续比例尺 + 数值列：直接映射，不构造 Value。
            (crate::data::Column::Num(nums), true) => match s.linear_coefficients() {
                Some((k, b)) => {
                    for &r in &st.index {
                        v[r as usize] = nums[r as usize] * k + b;
                    }
                }
                None => {
                    for &r in &st.index {
                        v[r as usize] = s.map_f64(nums[r as usize]).unwrap_or(f64::NAN);
                    }
                }
            },
            // 离散比例尺（band / point / ordinal）上的数值列：同一个值映射结果相同，按值记住，
            // 省掉逐行构造 Value 和比例尺里按字符串 key 的查找。
            (crate::data::Column::Num(nums), false) => {
                let mut memo: HashMap<u64, f64> = HashMap::new();
                for &r in &st.index {
                    let x = nums[r as usize];
                    v[r as usize] = *memo
                        .entry(x.to_bits())
                        .or_insert_with(|| s.map(&Value::Num(x)));
                }
            }
            _ => {
                for &r in &st.index {
                    v[r as usize] = s.map(&c.column.get(r as usize));
                }
            }
        }
        values.insert(c.name.clone(), v);
    }
    (values, by_name)
}

/// 图例过滤：隐藏值所在的行从 index 中去掉（比例尺定义域不变）；没有隐藏值时为 `None`。
fn legend_filtered(
    vi: usize,
    view: &ViewPrep,
    m: &MarkPrep,
    state: &ChartState,
) -> Option<MarkState> {
    let st = &m.state;
    let key = m
        .scale_of
        .iter()
        .find(|(n, _)| &**n == "color")
        .map(|(_, i)| view.scales[*i].key.clone())?;
    let c = st.channel("color")?;
    if !state.hidden.contains_key(&(vi, key.clone())) {
        return None;
    }
    let mut filtered = st.clone();
    filtered
        .index
        .retain(|&r| !state.is_hidden(vi, &key, &c.column.get(r as usize).to_key()));
    Some(filtered)
}

/// [`build_elements`]，带完整的后端参数（[`ElementOptions`]）。
#[allow(clippy::too_many_arguments)]
pub fn build_elements_with(
    vi: usize,
    mi: usize,
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    state: &ChartState,
    out: &mut Vec<Element>,
    series_values: &mut HashMap<(u32, u32), (String, String)>,
    options: ElementOptions,
) {
    let pixel = options.pixel;
    let st = &m.state;
    let theme = &view.theme;
    let (values, by_name) = channel_values(view, m, scales);
    let filtered = legend_filtered(vi, view, m, state);
    let st_ref: &MarkState = filtered.as_ref().unwrap_or(st);
    let ctx = GeomCtx {
        state: st_ref,
        values: &values,
        scales: &by_name,
        coord,
        kind,
        pixel,
        pixel_ratio: options.pixel_ratio,
    };
    let mut geoms = Vec::new();
    m.mark.geometry(&ctx, &mut geoms);
    let packed_unit = crate::transform::apply_modifier(
        st.opts.get("_modifier"),
        coord,
        &mut geoms,
        view.opts.get("dataDomain").num(),
        pixel,
    );
    // 像素后端返回 pack 的格子边长（px），终端返回单位的视觉边长（格）。
    let pack_cell = packed_unit.filter(|_| pixel);
    let props = m.mark.props();
    let style = st.opts.get("style");
    let color_scale = by_name.get("color").copied();
    let shape_scale = by_name.get("shape").copied();
    let size_scale = by_name.get("size").copied();
    let opacity_scale = by_name.get("opacity").copied();
    let terminal_res = st
        .opts
        .at("terminal.resolution")
        .str()
        .and_then(Resolution::parse);
    let mut seen_keys: HashMap<Arc<str>, u32> = HashMap::new();
    let text_channel = st.channel("text");
    let tooltip_opt = st.opts.get("tooltip");
    let stroke_colored = matches!(
        &*m.kind,
        "line" | "lineX" | "lineY" | "link" | "connector" | "vector" | "trail"
    );
    let first_element = out.len();
    // 有与行有关的 style 键（G2 样式回调）时，终端逐行求值存进图元。
    let row_style = !pixel
        && style
            .as_obj()
            .is_some_and(|o| o.iter().any(|(_, v)| crate::row_style::row_dependent(v)));
    let mut style_exprs = crate::row_style::ExprCache::default();
    for g in geoms {
        let r = g.index as usize;
        let color_value = st.channel("color").map_or(Value::Null, |c| c.column.get(r));
        let shape: Arc<str> = shape_scale
            .and_then(|s| s.map_str(&st.value("shape", g.index)))
            .or_else(|| {
                st.channel("shape")
                    .filter(|c| c.constant)
                    .map(|c| c.column.get(r).to_key())
            })
            .or_else(|| style.get("shape").arc_str())
            .or_else(|| st.opts.get("shape").arc_str())
            .unwrap_or_else(|| Arc::from(props.default_shape));
        // G2 空心点（point 的默认形状）用 stroke 上色，fill 只是内部：一个字形只有一种颜色，取描边色。
        let hollow_point = &*m.kind == "point" && shape.starts_with("hollow");
        let row_ref = Row {
            table: &st.data,
            index: r,
        };
        let mut color = color_scale
            .and_then(|s| s.map_color(&color_value))
            .or_else(|| {
                if hollow_point {
                    style_key_color(style, "stroke", row_ref)
                        .or_else(|| style_key_color(style, "color", row_ref))
                } else {
                    style_color(
                        style,
                        row_ref,
                        // 区域类 mark 的 stroke 是轮廓（例如扇形间的白色分隔线），不是图元颜色。
                        matches!(
                            &*m.kind,
                            "interval" | "area" | "rect" | "range" | "rangeX" | "rangeY" | "cell"
                        ),
                    )
                }
            })
            .unwrap_or(theme.color);
        // G2：style 的颜色优先于 color 通道（shape 里 `.call(applyStyle, style)` 最后执行）。
        // fill 对所有 mark 生效；stroke 只对用描边上色的线类 mark 生效（柱、扇形的 stroke 是描边）。
        let fill_override = if hollow_point {
            None
        } else {
            style_key_color(style, "fill", row_ref)
        };
        let mut styled = false;
        if let Some(c) = fill_override.or_else(|| {
            (stroke_colored || hollow_point)
                .then(|| style_key_color(style, "stroke", row_ref))
                .flatten()
        }) {
            color = c;
            styled = true;
        }
        // 渐变 / 图案填充（线类 mark 也看描边）：逐子像素着色，`color` 取它的代表色。
        // 颜色比例尺的值域也可以是渐变（G2 gauge 的 `scale.color.range`）。
        let texture = (!hollow_point)
            .then(|| style_texture(style, "fill", row_ref))
            .flatten()
            .or_else(|| {
                (stroke_colored || hollow_point)
                    .then(|| style_texture(style, "stroke", row_ref))
                    .flatten()
            })
            .or_else(|| {
                color_scale
                    .and_then(|s| s.map_str(&color_value))
                    .and_then(|n| crate::texture::Texture::parse(&n))
            })
            .map(Arc::new);
        if let Some(c) = texture.as_ref().and_then(|t| t.representative()) {
            color = c;
        }
        // rough 渲染器（G 插件）的 `fillStyle`：阴影线、交叉线、点等手绘填充。`colorAttribute:
        // 'fillStyle'` 时颜色通道映射出来的是填充样式名。
        let texture = texture.or_else(|| {
            let fill_style = if style.get("colorAttribute").str() == Some("fillStyle") {
                color_scale.and_then(|s| s.map_str(&color_value))
            } else {
                style.get("fillStyle").arc_str()
            }?;
            let lw = style.get("lineWidth").num().unwrap_or(1.0);
            // 示例按白色页面写的黑色线条在终端底色上看不见：退回主题文字色。
            let page = theme.background.unwrap_or(Rgb(30, 30, 30));
            let ink = if color.contrast(page) < 2.0 {
                theme.text.fg.unwrap_or(Rgb(200, 200, 200))
            } else {
                color
            };
            crate::texture::Texture::rough(&fill_style, ink, lw).map(Arc::new)
        });
        if let Some(c) = st.channel("color").filter(|c| c.visual)
            && let Some(rgb) = c
                .column
                .get(r)
                .to_key()
                .parse::<String>()
                .ok()
                .and_then(|s| Rgb::parse(&s))
        {
            color = rgb;
        }
        let opacity = opacity_scale
            .map(|s| s.map(&st.value("opacity", g.index)))
            .filter(|v| !v.is_nan())
            .or_else(|| {
                // 线类 mark 的透明度是描边透明度。逐行求值（G2 的回调 `fillOpacity: d => …`、
                // 每行拼出的 `rgba(…, a)`），与 G2 一样 `opacity` × `fillOpacity` × 颜色里的 alpha。
                let stroke_only = hollow_point
                    || matches!(&*m.kind, "line" | "link" | "lineX" | "lineY" | "vector");
                let (alpha_key, color_key) = if stroke_only {
                    ("strokeOpacity", "stroke")
                } else {
                    ("fillOpacity", "fill")
                };
                let parts = [
                    style_key_num(style, alpha_key, row_ref),
                    style_key_num(style, "opacity", row_ref),
                    style_key_alpha(style, color_key, row_ref),
                ];
                parts
                    .iter()
                    .any(Option::is_some)
                    .then(|| parts.iter().flatten().product::<f64>().clamp(0.0, 1.0))
            })
            .unwrap_or(1.0);
        // 示例的颜色是按白色页面写的：显式写的颜色（style、常量 / 视觉通道、主题色）在终端底色上
        // 对比度不够时保持色相调亮度（文字 ≥ 3，区域 ≥ 2）。比例尺映射出来的彩色不动（会和图例对不上、
        // 压缩色带），其中的黑、灰（几乎没有彩度）照样调整（进度条的黑色轨道）。线、点常画在别的填充上
        // （地图上的黑色航线），按页面底色调亮反而看不清：它们在渲染时按每格实际的底色调整
        // （`render::legible_strokes`）。
        if texture.is_none() && (crate::render::area_like(&m.kind) || &*m.kind == "text") {
            let channel = st.channel("color");
            let explicit = styled || channel.is_none_or(|c| c.constant || c.visual);
            let area = crate::render::area_like(&m.kind);
            if explicit || color.to_hsl().1 < 0.15 {
                color = if &*m.kind == "text" {
                    // 文字：半透明（弱化）之后仍要看得清。
                    theme.legible_translucent(color, opacity, 3.0)
                } else {
                    theme.legible(color, if area { 2.0 } else { 3.0 })
                };
            }
        }
        let size = size_scale
            .map(|s| s.map(&st.value("size", g.index)))
            .filter(|v| !v.is_nan())
            .or_else(|| style.get("r").num().or_else(|| style.get("size").num()))
            .unwrap_or(3.0);
        // 像素后端的 pack：单点图形（point）缩放到格子大小，半径是格子边长的一半。
        let size = match pack_cell {
            Some(cell) if g.points.len() == 1 => cell / 2.0,
            _ => size,
        };
        let points: Vec<(f64, f64)> = g.points.iter().map(|&p| coord.map(p)).collect();
        let bbox = points
            .iter()
            .filter(|p| !p.0.is_nan() && !p.1.is_nan())
            .fold(
                (
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ),
                |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
            );
        let x_value = st.value("x", g.index);
        // 匹配 key：key 通道 > 系列值 > x + 颜色。
        let base_key: Arc<str> = if let Some(k) = st.channel("key") {
            k.column.get(r).to_key()
        } else if !g.series.is_empty() {
            st.channel("series")
                .or_else(|| st.channel("color"))
                .map_or_else(|| Arc::from("series"), |c| c.column.get(r).to_key())
        } else {
            Arc::from(format!("{}|{}", x_value.to_key(), color_value.to_key()))
        };
        let n = seen_keys.entry(base_key.clone()).or_insert(0);
        *n += 1;
        let key: Arc<str> = if *n == 1 {
            Arc::from(format!("{}/{base_key}", m.key))
        } else {
            Arc::from(format!("{}/{base_key}#{n}", m.key))
        };
        let text = text_channel
            .map(|c| format_text(&c.column.get(r), st.opts.get("style").get("formatter")))
            .or_else(|| style.get("text").str().map(str::to_string));
        let resolution =
            terminal_res.unwrap_or_else(|| m.mark.resolution_with(kind, &shape, &st.opts));
        // `style.gradient`（G2 MaybeGradient）：一条线内按每个点的颜色通道着色。
        let gradient = match style.get("gradient") {
            Opt::Null => false,
            Opt::Bool(b) => *b,
            _ => true,
        };
        let point_colors: Vec<Rgb> = match (color_scale, st.channel("color")) {
            (Some(s), Some(c)) if gradient && g.series.len() > 1 => {
                let colors: Vec<Rgb> = g
                    .series
                    .iter()
                    .map(|&row| s.map_color(&c.column.get(row as usize)).unwrap_or(color))
                    .collect();
                if colors.iter().all(|&x| x == colors[0]) {
                    Vec::new()
                } else {
                    colors
                }
            }
            _ => Vec::new(),
        };
        // G2 trail：size 通道给每个点一个线宽。
        let point_sizes: Vec<f64> = match size_scale {
            Some(s) if &*shape == "trail" && g.series.len() > 1 => g
                .series
                .iter()
                .map(|&row| s.map(&st.value("size", row)))
                .map(|v| if v.is_finite() { v } else { size })
                .collect(),
            _ => Vec::new(),
        };
        let (title, items) = tooltip_of(view, m, scales, &g, props.tooltip, tooltip_opt, color);
        if !g.series.is_empty() && !tooltip_opt.is_false() {
            let id = out.len() as u32;
            let fmt = |name: &str, v: &Value| -> String {
                channel_scale(view, scales, m, name).map_or_else(
                    || v.to_string(),
                    |s| {
                        if s.is_discrete() {
                            v.to_string()
                        } else {
                            s.format_full(v)
                        }
                    },
                )
            };
            let y_field = st.channel("y").and_then(|c| c.field.clone()).filter(|f| {
                st.data.column(f).is_some() && st.opts.get("_aggregated").bool() != Some(true)
            });
            for &row in &g.series {
                let title = fmt("x", &st.value("x", row));
                let value = match &y_field {
                    Some(f) => fmt("y", &st.data.get(row as usize, f)),
                    None => fmt("y", &st.value("y", row)),
                };
                series_values.insert((id, row), (title, value));
            }
        }
        out.push(Element {
            id: out.len() as u32,
            view: vi,
            mark: mi,
            key,
            index: g.index,
            series: g.series,
            norm: g.points,
            points,
            bbox,
            color,
            opacity,
            shape,
            size,
            text,
            color_value,
            x_value,
            title,
            items,
            resolution,
            point_colors,
            point_sizes,
            texture,
            z: g.z,
            anim: element_anim(st, &values, r),
            packed: packed_unit.filter(|_| !pixel && &*m.kind == "point"),
            // 终端绘制读的逐行 style（像素后端自己按同一条路径求值）。
            style: row_style
                .then(|| crate::row_style::resolve_row(style, row_ref, &mut style_exprs))
                .flatten()
                .map(Arc::new),
        });
    }
    if pixel {
        return;
    }
    m.mark.fit(
        &mut out[first_element..],
        coord,
        kind,
        terminal_res.is_some(),
    );
    // 图案填充是子像素点阵：整个 mark 改用盲文（2×4，最细；盖满的格子背景色作图案底色、
    // 点作图案前景）。块字形一格只有一两个像素，图案画不出来。
    if terminal_res.is_none()
        && out[first_element..]
            .iter()
            .any(|e| e.texture.as_ref().is_some_and(|t| t.is_pattern()))
    {
        for el in &mut out[first_element..] {
            el.resolution = Resolution::Braille;
        }
    }
}

/// 列式快路径适用的最少行数（像素后端；更小的 mark 逐行建 [`Element`] 也很快）。
pub const COLUMNS_MIN_ROWS: usize = 10_000;

/// 样式值与行无关（列式快路径的前提：同一视觉类的各行样式相同）。
fn style_row_independent(key: &str, v: &Opt) -> bool {
    if matches!(key, "fillStyle" | "colorAttribute" | "gradient") {
        return false;
    }
    match v {
        Opt::Null | Opt::Bool(_) | Opt::Num(_) => true,
        Opt::Arr(a) => a.iter().all(|x| matches!(x, Opt::Num(_))),
        Opt::Str(s) => {
            let expr_like =
                s.contains("d.") || s.contains('?') || s.starts_with("d[") || s.contains("=>");
            if expr_like || crate::texture::Texture::parse(s).is_some() {
                return false;
            }
            match key {
                "fill" | "stroke" | "color" => {
                    Rgb::parse_paint(s).is_some() || matches!(&**s, "none" | "transparent" | "")
                }
                "opacity" | "fillOpacity" | "strokeOpacity" | "lineWidth" | "r" | "size" => false,
                _ => true,
            }
        }
        Opt::Obj(_) | Opt::Func(_) | Opt::Table(_) => false,
    }
}

/// mark 是否可以走列式快路径（[`build_columns`]）：point / interval / cell，通道只有位置 / 颜色 / 大小 / 透明度 /
/// 系列 / tooltip，形状是常量，没有修饰器、动画通道、文字，样式与行无关。
/// 行数阈值和交互（按颜色高亮等）由调用方判断。
pub fn columns_eligible(m: &MarkPrep) -> bool {
    if !matches!(&*m.kind, "point" | "interval" | "cell") {
        return false;
    }
    let st = &m.state;
    for c in &st.channels {
        match &*c.name {
            "x" | "y" | "x1" | "y1" | "dx" | "dy" | "series" | "size" | "opacity" | "key" => {}
            // 堆叠 / 分组的辅助通道（transform 已算进位置）。
            n if n.starts_with('_') => {}
            "color" if !c.visual => {}
            "shape" if c.constant => {}
            n if n.starts_with("tooltip") || n.starts_with("title") => {}
            _ => return false,
        }
    }
    if !st.opts.get("_modifier").is_null() || !st.opts.get("labels").arr().is_empty() {
        return false;
    }
    if st.opts.at("terminal.resolution").str().is_some() {
        return false;
    }
    ["style", "_pixelStyle"]
        .iter()
        .all(|k| match st.opts.get(k) {
            Opt::Null => true,
            Opt::Obj(o) => o.0.iter().all(|(k, v)| style_row_independent(k, v)),
            _ => false,
        })
}

/// 列式快路径：大 point / interval / cell mark 不逐行建 [`Element`]，直接从比例尺映射后的通道
/// （point）或 mark 的几何（interval / cell，每项 4 个点）得到每项的坐标、大小和视觉类。每个视觉类（颜色、透明度相同的行）按代表行完整求值一个 [`Element`]（与
/// [`build_elements_with`] 同一份代码），tooltip 按行现算（[`row_tooltip`]）。
///
/// 结果与 [`build_elements_with`] 逐项相同：第 `i` 项的坐标等于对应图元的 `points[0]`（转成
/// f32），大小等于 `size`，颜色、透明度、形状、纹理等于它的视觉类。不适用（[`columns_eligible`]
/// 为假、视觉类太多、有纹理填充）时返回 `None`，调用方改走 [`build_elements_with`]。
#[allow(clippy::too_many_arguments)]
pub fn build_columns(
    vi: usize,
    mi: usize,
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    state: &ChartState,
    options: ElementOptions,
) -> Option<Columns> {
    if !columns_eligible(m) {
        return None;
    }
    let st = &m.state;
    let (values, by_name) = channel_values(view, m, scales);
    let filtered = legend_filtered(vi, view, m, state);
    let st_ref: &MarkState = filtered.as_ref().unwrap_or(st);
    let ctx = GeomCtx {
        state: st_ref,
        values: &values,
        scales: &by_name,
        coord,
        kind,
        pixel: options.pixel,
        pixel_ratio: options.pixel_ratio,
    };
    // point 逐行算位置（不建 Geom）；interval / cell 用 mark 自己的几何（每项 4 个点）。
    let points_only = &*m.kind == "point";
    let pos = if points_only {
        Some(crate::mark::PointPositions::new(&ctx)?)
    } else {
        None
    };
    let mut geoms = Vec::new();
    if !points_only {
        m.mark.geometry(&ctx, &mut geoms);
        if geoms
            .iter()
            .any(|g| g.points.len() != 4 || !g.series.is_empty() || !g.z.is_empty())
        {
            return None;
        }
    }
    let style = st.opts.get("style");
    let color_scale = by_name.get("color").copied();
    let color_col = st.channel("color").map(|c| c.column.clone());
    let opacity_scale = by_name.get("opacity").copied();
    let opacity_col = st.channel("opacity").map(|c| c.column.clone());
    let size_scale = by_name.get("size").copied();
    let size_col = st.channel("size").map(|c| c.column.clone());
    // 与 build_elements_with 相同：size 通道 > style.r > style.size > 3。
    let size_default = style
        .get("r")
        .num()
        .or_else(|| style.get("size").num())
        .unwrap_or(3.0);
    let n = if points_only {
        st_ref.index.len()
    } else {
        geoms.len()
    };
    let stride = if points_only { 1 } else { 4 };
    let mut out = Columns {
        rows: Vec::with_capacity(n),
        stride,
        points: Vec::with_capacity(n * stride),
        sizes: Vec::with_capacity(n),
        class: Vec::new(),
        classes: Vec::new(),
    };
    let classed = color_scale.is_some() || opacity_scale.is_some();
    if classed {
        out.class.reserve(n);
    }
    // 视觉类：（颜色比例尺的映射结果，颜色值是否缺失，透明度）→ 下标。
    let mut color_memo: HashMap<u64, Option<Rgb>> = HashMap::new();
    let mut class_of: HashMap<(Option<Rgb>, bool, u64), u32> = HashMap::new();
    let mut reps: Vec<u32> = Vec::new();
    let mut geoms = geoms.into_iter();
    let mut rows = st_ref.index.iter();
    loop {
        let i = if let Some(pos) = &pos {
            let Some(&i) = rows.next() else { break };
            let Some(p) = pos.at(i as usize) else {
                continue;
            };
            let (x, y) = coord.map(p);
            out.points.push((x as f32, y as f32));
            i
        } else {
            let Some(g) = geoms.next() else { break };
            for &p in &g.points {
                let (x, y) = coord.map(p);
                out.points.push((x as f32, y as f32));
            }
            g.index
        };
        let r = i as usize;
        out.rows.push(i);
        let size = match size_scale {
            Some(s) => {
                let v = s.map(&size_col.as_ref().map_or(Value::Null, |c| c.get(r)));
                if v.is_nan() { size_default } else { v }
            }
            None => size_default,
        };
        out.sizes.push(size as f32);
        if classed {
            let v = color_col.as_ref().map_or(Value::Null, |c| c.get(r));
            let unknown = matches!(v, Value::Null) || matches!(v, Value::Num(n) if n.is_nan());
            // 数值颜色按值记住映射结果（连续色带逐行插值较慢，热力图的值通常重复很多）。
            let color = match (&v, color_scale) {
                (Value::Num(x), Some(s)) => *color_memo
                    .entry(x.to_bits())
                    .or_insert_with(|| s.map_color(&v)),
                _ => color_scale.and_then(|s| s.map_color(&v)),
            };
            let opacity = opacity_scale.map_or(0, |s| {
                s.map(&opacity_col.as_ref().map_or(Value::Null, |c| c.get(r)))
                    .to_bits()
            });
            let next = reps.len() as u32;
            let k = *class_of
                .entry((color, unknown, opacity))
                .or_insert_with(|| {
                    reps.push(i);
                    next
                });
            if k == next && reps.len() > 65_536 {
                return None;
            }
            out.class.push(k);
        } else if reps.is_empty() {
            reps.push(i);
        }
    }
    if reps.is_empty() {
        return Some(out);
    }
    // 代表行按 build_elements_with 完整求值（颜色、透明度、形状、纹理、tooltip 规则）。
    // 代表行抽成一张小表（比例尺已定，映射与原表逐行相同），不再把整列重新映射一遍。
    let mut rep_mark = m.clone();
    let len = st.data.len();
    let compact = st.channels.iter().all(|c| c.column.len() == len);
    if compact {
        rep_mark.state.data = Arc::new(st.data.take(&reps));
        for c in &mut rep_mark.state.channels {
            c.column = Arc::new(c.column.take(&reps));
        }
        rep_mark.state.index = (0..reps.len() as u32).collect();
    } else {
        rep_mark.state.index = reps.clone();
    }
    let mut series_values = HashMap::new();
    build_elements_with(
        vi,
        mi,
        view,
        &rep_mark,
        scales,
        coord,
        kind,
        state,
        &mut out.classes,
        &mut series_values,
        options,
    );
    let ok = out.classes.len() == rep_mark.state.index.len()
        && out.classes.iter().all(|e| {
            e.texture.is_none()
                && e.point_colors.is_empty()
                && e.anim.is_none()
                && e.points.len() == stride
                && !matches!(&*e.shape, "funnel" | "pyramid")
        });
    if !ok {
        return None;
    }
    // 按代表行排回视觉类的顺序（几何不一定按 index 顺序输出），`index` 换回原表的行号。
    let slot: HashMap<u32, usize> = if compact {
        (0..reps.len()).map(|j| (j as u32, j)).collect()
    } else {
        reps.iter().enumerate().map(|(j, &r)| (r, j)).collect()
    };
    let mut ordered: Vec<Option<Element>> = vec![None; reps.len()];
    for mut e in std::mem::take(&mut out.classes) {
        let j = *slot.get(&e.index)?;
        e.index = reps[j];
        if ordered[j].replace(e).is_some() {
            return None;
        }
    }
    out.classes = ordered.into_iter().collect::<Option<Vec<_>>>()?;
    Some(out)
}

/// 第 `row` 行的 tooltip（标题，项）：与 [`build_elements_with`] 给这一行的图元算的相同。
pub fn row_tooltip(
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    row: u32,
    color: Rgb,
) -> (String, Vec<TooltipItem>) {
    let g = Geom {
        index: row,
        ..Geom::default()
    };
    tooltip_of(
        view,
        m,
        scales,
        &g,
        m.mark.props().tooltip,
        m.state.opts.get("tooltip"),
        color,
    )
}

/// 刻度的标签颜色与刻度线颜色（G2 `labelFill` / `tickStroke`：颜色，或以刻度
/// `{value, label}` 为 `d` 的表达式）。
pub(crate) fn tick_colors(o: &Opt, value: &Value, label: &str) -> (Option<Rgb>, Option<Rgb>) {
    if o.get("labelFill").is_null() && o.get("tickStroke").is_null() {
        return (None, None);
    }
    let table = Table::from_rows(vec![vec![
        ("value", value.clone()),
        ("label", Value::from(label)),
    ]]);
    let row = Row {
        table: &table,
        index: 0,
    };
    (
        style_key_color(o, "labelFill", row),
        style_key_color(o, "tickStroke", row),
    )
}

/// 视图区域样式：主题的 `view` 与 spec 的 `viewStyle` 合并（G2 `Object.assign({}, theme.view, style)`）。
fn view_style(view: &ViewPrep) -> Opt {
    let mut out = view.opts.at("theme.view").clone();
    let own = view.opts.get("viewStyle");
    if !own.is_null() {
        out.merge(own);
    }
    if out.as_obj().is_some_and(|o| o.0.is_empty()) {
        Opt::Null
    } else {
        out
    }
}

/// 按图元指定的动画参数：`enterType` / `enterDelay` / `enterDuration` / `enterEasing`
/// （update、exit 同理）通道。延迟、时长取比例尺映射后的值（毫秒；G2 默认 enterDelay 映射到
/// [0, 1000]、enterDuration 到 [300, 1000]，常量与视觉通道原样）。
fn element_anim(
    st: &MarkState,
    values: &HashMap<Arc<str>, Vec<f64>>,
    row: usize,
) -> Option<Arc<crate::animate::ElementAnim>> {
    use crate::animate::{ElementAnim, Override};
    if !st.channels.iter().any(|c| {
        ["enter", "update", "exit"]
            .iter()
            .any(|p| c.name.starts_with(p))
    }) {
        return None;
    }
    let phase = |p: &str| -> Override {
        let text = |suffix: &str| -> Option<Arc<str>> {
            let v = st.channel(&format!("{p}{suffix}"))?.column.get(row);
            match v {
                Value::Str(s) => Some(s),
                Value::Bool(false) => Some(Arc::from("false")),
                _ => None,
            }
        };
        let num = |suffix: &str| -> Option<f64> {
            let name = format!("{p}{suffix}");
            values
                .get(name.as_str())
                .map(|v| v[row])
                .filter(|v| v.is_finite())
                .or_else(|| st.channel(&name)?.column.get(row).as_f64())
        };
        Override {
            kind: text("Type"),
            delay: num("Delay"),
            duration: num("Duration"),
            easing: text("Easing"),
        }
    };
    let anim = ElementAnim {
        enter: phase("enter"),
        update: phase("update"),
        exit: phase("exit"),
    };
    (anim != ElementAnim::default()).then(|| Arc::new(anim))
}

fn style_color(style: &Opt, row: Row<'_>, area_mark: bool) -> Option<Rgb> {
    let keys: &[&str] = if area_mark {
        &["fill", "color"]
    } else {
        &["fill", "stroke", "color"]
    };
    for &key in keys {
        if let Some(c) = style_key_color(style, key, row) {
            return Some(c);
        }
        // 显式给了填充但解析不出颜色：不要退到描边色（否则描边色被当成整块填充）。
        // `none` / `transparent` 的填充则由描边色代表图元。
        let value = style.get(key);
        let explicit_fill = key == "fill"
            && !value.is_null()
            && !matches!(value.str(), Some("none" | "transparent"));
        if explicit_fill {
            return None;
        }
    }
    None
}

/// style 里某个颜色键的纹理（渐变字符串、图案对象，或求出它们的表达式 / 回调）。
fn style_texture(style: &Opt, key: &str, row: Row<'_>) -> Option<crate::texture::Texture> {
    use crate::texture::Texture;
    let value = style.get(key);
    match value {
        Opt::Str(s) => Texture::parse(s).or_else(|| match Expr::parse(s) {
            Ok(e) => match e.eval(&RowScope { row, value: None }) {
                Value::Str(v) => Texture::parse(&v),
                _ => None,
            },
            Err(_) => None,
        }),
        Opt::Obj(_) => match value.expr_src() {
            Some(src) => match Expr::parse(src).ok()?.eval(&RowScope { row, value: None }) {
                Value::Str(v) => Texture::parse(&v),
                _ => None,
            },
            None => Texture::from_opt(&crate::opts::eval_object(value, row)),
        },
        Opt::Func(f) => match f(row, None) {
            Value::Str(v) => Texture::parse(&v),
            _ => None,
        },
        _ => None,
    }
}

/// style 里某个数值键（常量、表达式或回调）按行求出的值。
fn style_key_num(style: &Opt, key: &str, row: Row<'_>) -> Option<f64> {
    let value = style.get(key);
    if let Some(n) = value.num() {
        return Some(n);
    }
    let scope = RowScope { row, value: None };
    let v = match value {
        Opt::Obj(_) => Expr::parse(value.expr_src()?).ok()?.eval(&scope),
        Opt::Str(s) => Expr::parse(s).ok()?.eval(&scope),
        Opt::Func(f) => f(row, None),
        _ => return None,
    };
    v.as_f64().filter(|n| n.is_finite())
}

/// style 里某个颜色键按行求出的 `rgba(…, a)` / `#rrggbbaa` 透明度。
fn style_key_alpha(style: &Opt, key: &str, row: Row<'_>) -> Option<f64> {
    let value = style.get(key);
    let scope = RowScope { row, value: None };
    let text = match value {
        Opt::Str(s) => match Rgb::parse_alpha(s) {
            Some(a) => return Some(a),
            // 普通颜色、渐变：没有透明度，不当表达式解析（每行都解析一次很慢）。
            None if Rgb::parse(s).is_some() || crate::texture::Texture::parse(s).is_some() => {
                return None;
            }
            None => match Expr::parse(s).ok()?.eval(&scope) {
                Value::Str(v) => v,
                _ => return None,
            },
        },
        Opt::Obj(_) => match Expr::parse(value.expr_src()?).ok()?.eval(&scope) {
            Value::Str(v) => v,
            _ => return None,
        },
        Opt::Func(f) => match f(row, None) {
            Value::Str(v) => v,
            _ => return None,
        },
        _ => return None,
    };
    Rgb::parse_alpha(&text)
}

/// style 里某个颜色键（常量、表达式或回调）求出的颜色。
fn style_key_color(style: &Opt, key: &str, row: Row<'_>) -> Option<Rgb> {
    let value = style.get(key);
    let value = match value {
        Opt::Obj(_) => match value.expr_src() {
            Some(src) => &Opt::from(src),
            None => value,
        },
        other => other,
    };
    match value {
        Opt::Str(s) => Rgb::parse_paint(s).or_else(|| match Expr::parse(s) {
            Ok(e) => match e.eval(&RowScope { row, value: None }) {
                Value::Str(v) => Rgb::parse_paint(&v),
                _ => None,
            },
            Err(_) => None,
        }),
        Opt::Func(f) => match f(row, None) {
            Value::Str(v) => Rgb::parse_paint(&v),
            _ => None,
        },
        _ => None,
    }
}

fn format_text(v: &Value, formatter: &Opt) -> String {
    match parse_formatter(formatter) {
        Some(crate::scale::Formatter::Number(f))
            if v.as_f64().is_some() && !matches!(v, Value::Str(_)) =>
        {
            f.format(v.as_f64().unwrap_or(f64::NAN))
        }
        _ => v.to_string(),
    }
}

/// tooltip 标题与项（G2 `tooltip1d` / `tooltip2d` 与用户 `tooltip` 配置）。
fn tooltip_of(
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    g: &Geom,
    mode: TooltipMode,
    o: &Opt,
    color: Rgb,
) -> (String, Vec<TooltipItem>) {
    let st = &m.state;
    let r = g.index;
    if o.is_false() || (mode == TooltipMode::None && o.is_null()) {
        return (String::new(), Vec::new());
    }
    let fmt = |name: &str, v: &Value| -> String {
        channel_scale(view, scales, m, name).map_or_else(
            || v.to_string(),
            |s| {
                if s.is_discrete() {
                    v.to_string()
                } else {
                    s.format_full(v)
                }
            },
        )
    };
    let row = Row {
        table: &st.data,
        index: r as usize,
    };
    let field_value = |field: &str| -> Value { st.data.get(r as usize, field) };
    // 用户配置。
    if !o.is_null() && !o.as_obj().is_none_or(|ob| ob.0.is_empty()) {
        let title = match o.get("title") {
            Opt::Str(f) if st.data.column(f).is_some() => field_value(f).to_string(),
            Opt::Str(s) => Expr::parse(s)
                .map(|e| e.eval(&RowScope { row, value: None }).to_string())
                .unwrap_or_else(|_| s.to_string()),
            Opt::Obj(_) => {
                let t = o.get("title");
                let src = t.expr_src().or_else(|| t.at("__object.value").expr_src());
                match (t.get("field").str(), src) {
                    (Some(f), _) => field_value(f).to_string(),
                    (None, Some(src)) => Expr::parse(src)
                        .map(|e| e.eval(&RowScope { row, value: None }).to_string())
                        .unwrap_or_default(),
                    _ => String::new(),
                }
            }
            _ => String::new(),
        };
        let mut items = Vec::new();
        for it in o.get("items").arr() {
            // 回调转换来的项：`{__object: {name: {expr}, value: {expr}}}`。
            if let Some(obj) = it.get("__object").as_obj() {
                let eval = |k: &str| -> Option<String> {
                    let src = obj.get(k)?.expr_src()?;
                    Expr::parse(src)
                        .ok()
                        .map(|e| e.eval(&RowScope { row, value: None }).to_string())
                };
                let value = eval("value").unwrap_or_default();
                let name = eval("name")
                    .or_else(|| obj.get("channel").and_then(|c| c.str()).map(str::to_string))
                    .unwrap_or_default();
                items.push(TooltipItem {
                    name,
                    value,
                    color: Some(color),
                });
                continue;
            }
            let (field, channel, name, formatter) = match it {
                Opt::Str(f) => (Some(f.to_string()), None, None, None),
                Opt::Obj(_) => (
                    it.get("field").str().map(str::to_string),
                    it.get("channel").str().map(str::to_string),
                    it.get("name").str().map(str::to_string),
                    parse_formatter(it.get("valueFormatter")),
                ),
                _ => continue,
            };
            let value = match (&field, &channel) {
                (Some(f), _) => field_value(f),
                (None, Some(c)) => st.value(c, r),
                _ => continue,
            };
            let text = match formatter {
                Some(crate::scale::Formatter::Number(f)) => value
                    .as_f64()
                    .map_or_else(|| value.to_string(), |x| f.format(x)),
                _ => match &channel {
                    Some(c) => fmt(c, &value),
                    None => value.to_string(),
                },
            };
            items.push(TooltipItem {
                name: name.or(field).or(channel).unwrap_or_default(),
                value: text,
                color: Some(color),
            });
        }
        return (title, items);
    }
    let x_title = st
        .channel("x")
        .map(|c| fmt("x", &c.column.get(r as usize)))
        .unwrap_or_default();
    let name_of = |ch: &str| -> String {
        st.channel(ch)
            .and_then(|c| c.field.as_deref().map(str::to_string))
            .unwrap_or_else(|| ch.to_string())
    };
    // 原始值：变换没有聚合时显示数据里的字段值（堆叠后仍显示原值，与 G2 一致）。
    let aggregated = st.opts.get("_aggregated").bool() == Some(true);
    let y_text = |ch: &str| -> String {
        let c = st.channel(ch);
        match c.and_then(|c| c.field.clone()) {
            Some(f) if !aggregated && st.data.column(&f).is_some() => fmt(ch, &field_value(&f)),
            _ => fmt(ch, &st.value(ch, r)),
        }
    };
    let series_name = st
        .channel("color")
        .filter(|c| !c.constant && !c.visual)
        .map(|c| c.column.get(r as usize).to_string());
    match mode {
        TooltipMode::OneD => {
            let name = series_name.unwrap_or_else(|| name_of("y"));
            let value = if st.channel("y").is_some() {
                y_text("y")
            } else {
                String::new()
            };
            (
                x_title,
                vec![TooltipItem {
                    name,
                    value,
                    color: Some(color),
                }],
            )
        }
        TooltipMode::TwoD => {
            let mut items = vec![
                TooltipItem {
                    name: name_of("x"),
                    value: y_text("x"),
                    color: Some(color),
                },
                TooltipItem {
                    name: name_of("y"),
                    value: y_text("y"),
                    color: Some(color),
                },
            ];
            if let Some(s) = series_name {
                items.insert(
                    0,
                    TooltipItem {
                        name: name_of("color"),
                        value: s,
                        color: Some(color),
                    },
                );
            }
            (String::new(), items)
        }
        TooltipMode::None => (String::new(), Vec::new()),
    }
}

/// 数据标签：`labels: [{text, position, formatter, style, transform}]`。
fn place_labels(
    view: &ViewPrep,
    m: &MarkPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    elements: &[Element],
    out: &mut Vec<LabelPlan>,
) {
    let props = m.mark.props();
    for spec in m.state.opts.get("labels").arr() {
        let position_expr = row_expr(spec.get("position"));
        let static_position = spec
            .get("position")
            .str()
            .filter(|_| position_expr.is_none())
            .unwrap_or(if kind.polar && kind.theta {
                "inside"
            } else {
                props.label_position
            })
            .to_string();
        // dx / dy 写在标签顶层或 `style` 里都可以是逐行表达式（G2 `style: {dy: d => …}`）。
        let offset_expr = |k: &str| match spec.get(k) {
            Opt::Null => row_expr(spec.at("style").get(k)),
            o => row_expr(o),
        };
        let (dx_expr, dy_expr) = (offset_expr("dx"), offset_expr("dy"));
        let inside = spec.get("inside").bool() == Some(true);
        let clip = matches!(spec.get("textOverflow").str(), Some("clip" | "ellipsis"));
        let formatter = parse_formatter(spec.get("formatter"));
        let fill = spec
            .at("style")
            .get("fill")
            .str()
            .and_then(Rgb::parse)
            .or_else(|| spec.get("fill").str().and_then(Rgb::parse));
        let fill_expr = match spec.at("style").get("fill") {
            Opt::Null => row_expr(spec.get("fill")),
            o => row_expr(o),
        };
        // dx / dy 是 px：换算成整格（见 `px_offset_cells`）。
        let dx = spec
            .get("dx")
            .num()
            .or_else(|| spec.at("style").get("dx").num())
            .unwrap_or(0.0);
        let dy = spec
            .get("dy")
            .num()
            .or_else(|| spec.at("style").get("dy").num())
            .unwrap_or(0.0);
        let selector = spec.get("selector").str();
        // spider 标签：(第一行在 out 里的下标, 行数, 在右列)。
        let mut spider: Vec<(usize, usize, bool)> = Vec::new();
        // G2 的 textAlign / textBaseline（标签选项顶层或 style 里）。
        // 可以是逐行表达式（例如树图按是否叶子节点选 start / end）。
        let align_opt = match spec.get("textAlign") {
            Opt::Null => spec.at("style").get("textAlign"),
            o => o,
        };
        let align_expr = row_expr(align_opt);
        let static_align = align_opt.str().and_then(Align::parse);
        let baseline_opt = match spec.get("textBaseline") {
            Opt::Null => spec.at("style").get("textBaseline"),
            o => o,
        };
        let baseline_expr = row_expr(baseline_opt);
        let static_baseline = baseline_opt.str().map(str::to_string);
        for el in elements {
            let st = &m.state;
            // 系列图元（折线、面积）：G2 给每个点一个标签（文字取该点所在行），selector 选 first / last。
            // 其他图元：一个标签，锚在图元包围盒上。
            let series_targets = el.series.len() > 1 && &*m.kind != "polygon";
            let targets: Vec<(u32, Vec<(f64, f64)>)> = if series_targets {
                let n = el.series.len().min(el.points.len());
                let pick: Vec<usize> = match selector {
                    Some("first") => vec![0],
                    Some("last") => vec![n.saturating_sub(1)],
                    // 面积标签的位置由整个面积决定：每个系列只要一个。
                    None if static_position == "area" && position_expr.is_none() => vec![0],
                    None => (0..n).collect(),
                    // 不认识的 selector（G2 会报错）：退回最后一个点。
                    Some(_) => vec![n.saturating_sub(1)],
                };
                pick.into_iter()
                    .filter(|&k| k < n)
                    .map(|k| (el.series[k], vec![el.points[k]]))
                    .collect()
            } else {
                vec![(el.index, el.points.clone())]
            };
            for (row_index, anchor_points) in targets {
                let row = Row {
                    table: &st.data,
                    index: row_index as usize,
                };
                let Some(text) = label_text(spec, st, formatter.as_ref(), row_index) else {
                    continue;
                };
                let eval_row = |e: &Expr| e.eval(&RowScope { row, value: None });
                // fill 也可以是逐行表达式（例如大值白字、小值黑字）。
                let fill = fill_expr
                    .as_ref()
                    .and_then(|e| Rgb::parse(&eval_row(e).to_string()))
                    .or(fill);
                let position = position_expr
                    .as_ref()
                    .map_or_else(|| static_position.clone(), |e| eval_row(e).to_string());
                let dx_px = dx_expr
                    .as_ref()
                    .and_then(|e| eval_row(e).as_f64())
                    .unwrap_or(dx);
                let dy_px = dy_expr
                    .as_ref()
                    .and_then(|e| eval_row(e).as_f64())
                    .unwrap_or(dy);
                let (dx, dy) = (px_offset_cells(dx_px, 8.0), px_offset_cells(dy_px, 16.0));
                let (x0, y0, x1, y1) = anchor_points.iter().fold(
                    (
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ),
                    |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)),
                );
                if !(x0.is_finite() && y0.is_finite()) {
                    continue;
                }
                // 区域图元的内部标签（G2 `inferNonCircularStyle`：left / top 等位置在图元边界以内），
                // 可按图元宽度截断（`textOverflow`）。
                if inside && !kind.polar && el.norm.len() >= 2 {
                    if let Some(l) =
                        inside_label(&text, &position, (x0, y0, x1, y1), (dx, dy), clip)
                    {
                        out.push(LabelPlan {
                            element: el.id,
                            width: width(&l.0),
                            text: l.0,
                            x: l.1,
                            y: l.2,
                            color: fill,
                            background: (spec.get("background").bool() != Some(false))
                                .then_some(el.color),
                            show: true,
                            connector: Vec::new(),
                        });
                    }
                    continue;
                }
                // 多行文字（`\n`）：每行一个标签，整块按位置对齐（上方的标签向上堆叠）。
                // `wordWrap` + `wordWrapWidth`（px，按标签 px 偏移同样的 8 px 一格换算）再折行。
                let wrap_cols = (spec.get("wordWrap").bool() == Some(true))
                    .then(|| spec.get("wordWrapWidth").num())
                    .flatten()
                    .filter(|w| w.is_finite() && *w > 0.0)
                    .map(|w| ((w / 8.0).round() as usize).max(4));
                let lines: Vec<String> = text
                    .split('\n')
                    .flat_map(|line| match wrap_cols {
                        Some(cols) => crate::mark::wrap_text(line, cols),
                        None => vec![line.to_string()],
                    })
                    .collect();
                let w = lines
                    .iter()
                    .map(|l| f64::from(width(l)))
                    .fold(0.0, f64::max);
                let block = lines.len() as f64;
                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let mut connector = Vec::new();
                let mut spider_side: Option<bool> = None;
                // (左边, 第一行的行, 背景, 对齐时的锚点 x)
                let area_anchor = (position == "area" && !kind.polar)
                    .then(|| area_label_anchor(&el.points))
                    .flatten();
                if position == "area" && !kind.polar && area_anchor.is_none() {
                    continue;
                }
                let (lx, ly, background, anchor) = if let Some((ax, ay)) = area_anchor {
                    // G2 `position: 'area'`：放在面积最厚处的中线上（不在首尾两个点上）。
                    (ax - w / 2.0, ay - block / 2.0, Some(el.color), None)
                } else if kind.polar && el.norm.len() >= 4 {
                    // 扇形：沿角平分线放在内部或外部。
                    let ((ox, oy), radius) = coord.center();
                    let mid_norm = (
                        (el.norm[0].0 + el.norm[2].0) / 2.0,
                        (el.norm[0].1 + el.norm[2].1) / 2.0,
                    );
                    let mid = coord.map(mid_norm);
                    let (dxn, dyn_) = (mid.0 - ox, (mid.1 - oy) / coord.aspect);
                    let len = (dxn * dxn + dyn_ * dyn_).sqrt().max(1e-9);
                    if position == "spider" {
                        // G2 spider：文字排成圆左右两列（列边距圆 `full` + 2 格），引线从扇形外端
                        // 沿角平分线出来再水平拐到列边。列内的上下避让在所有标签放完之后做。
                        let full = radius;
                        let edge_r = el
                            .points
                            .iter()
                            .map(|p| (p.0 - ox).hypot((p.1 - oy) / coord.aspect))
                            .filter(|d| d.is_finite())
                            .fold(0.0, f64::max)
                            .min(full)
                            .max(1.0);
                        let r = edge_r + 1.5;
                        let (px, py) = (ox + dxn / len * r, oy + dyn_ / len * r * coord.aspect);
                        let right = dxn >= 0.0;
                        let col = if right {
                            ox + full + 2.0
                        } else {
                            ox - full - 2.0
                        };
                        connector = vec![
                            (
                                ox + dxn / len * edge_r,
                                oy + dyn_ / len * edge_r * coord.aspect,
                            ),
                            (px, py),
                            (col, py),
                        ];
                        spider_side = Some(right);
                        let lx = if right { col + 1.0 } else { col - w - 1.0 };
                        (lx, py - block / 2.0, None, None)
                    } else if position == "outside" {
                        // 从扇形外端（玫瑰图各扇形长短不一）向外引线。
                        let radius = el
                            .points
                            .iter()
                            .map(|p| (p.0 - ox).hypot((p.1 - oy) / coord.aspect))
                            .filter(|d| d.is_finite())
                            .fold(0.0, f64::max)
                            .min(radius)
                            .max(1.0);
                        let r = radius + 2.0;
                        let px = ox + dxn / len * r;
                        let py = oy + dyn_ / len * r * coord.aspect;
                        connector = vec![
                            (
                                ox + dxn / len * radius,
                                oy + dyn_ / len * radius * coord.aspect,
                            ),
                            (px, py),
                        ];
                        let lx = if px >= ox { px + 1.0 } else { px - w - 1.0 };
                        (lx, py - block / 2.0, None, None)
                    } else {
                        (mid.0 - w / 2.0, mid.1 - block / 2.0, Some(el.color), None)
                    }
                } else if let Some((ax, ay)) = label_offset(spec, (x0, y0, x1, y1)) {
                    // G2 标签的 x / y（px 或百分比）：相对图元包围盒左上角的锚点。
                    let text_align = align_expr
                        .as_ref()
                        .and_then(|e| Align::parse(&eval_row(e).to_string()))
                        .or(static_align)
                        .unwrap_or(Align::Start);
                    let baseline = baseline_expr
                        .as_ref()
                        .map(|e| eval_row(e).to_string())
                        .or_else(|| static_baseline.clone());
                    let ly = match baseline.as_deref() {
                        Some("top" | "hanging") => ay.floor(),
                        Some("bottom" | "alphabetic") => (ay - block).round(),
                        _ => ay - block / 2.0,
                    };
                    (text_align.left(ax, w), ly, None, Some((text_align, ax)))
                } else {
                    // 终端默认：标签放在图元外侧、隔一格（top 在上一行，left / right 在左右）。
                    // 显式写了与默认不同的 textAlign 时按 G2 语义：以图元该侧的边为锚点对齐
                    // （例如 position 'left' + textAlign 'start'：从点的位置向右写）。
                    // 单点图元（散点）：字形占 floor(y) 那一行，上方 / 下方的标签按整行放，
                    // 不随点在格内的位置四舍五入到点自己那一行。
                    let point_like = (y1 - y0).abs() < 1e-9 && (x1 - x0).abs() < 1e-9;
                    let middle = cy - block / 2.0;
                    let above = if point_like {
                        y0.floor() - block
                    } else {
                        y0 - block
                    };
                    let below = if point_like { y1.floor() + 1.0 } else { y1 };
                    let (default, anchor_x) = match position.as_str() {
                        "inside" | "center" => (Align::Center, cx),
                        "left" | "bottom-left" | "bottomLeft" => (Align::End, x0),
                        "right" | "bottom-right" | "bottomRight" => (Align::Start, x1),
                        "top-left" | "topLeft" => (Align::Start, x0),
                        "top-right" | "topRight" => (Align::End, x1),
                        _ if kind.transposed && el.norm.len() >= 4 => (Align::Start, x1),
                        _ => (Align::Center, cx),
                    };
                    let ly = match position.as_str() {
                        "bottom" | "bottom-left" | "bottomLeft" | "bottom-right"
                        | "bottomRight" => below,
                        "top-left" | "topLeft" | "top-right" | "topRight" => above,
                        "inside" | "center" | "left" | "right" => middle,
                        _ if kind.transposed && el.norm.len() >= 4 => middle,
                        _ => above,
                    };
                    // textBaseline：middle 锚点上的标签按 G2 基线上下移动（bottom = 文字在锚点所在行的上方，
                    // top = 下方；锚点所在行留给图元本身，例如 lineY 的线）。
                    let text_baseline = baseline_expr
                        .as_ref()
                        .map(|e| eval_row(e).to_string())
                        .or_else(|| static_baseline.clone());
                    let ly = match (text_baseline.as_deref(), ly == middle) {
                        (Some("bottom" | "alphabetic"), true) => cy.floor() - block,
                        (Some("top" | "hanging"), true) => cy.floor() + 1.0,
                        (Some("top" | "hanging"), false) if ly == above => y0,
                        _ => ly,
                    };
                    let background =
                        matches!(position.as_str(), "inside" | "center").then_some(el.color);
                    let text_align = align_expr
                        .as_ref()
                        .and_then(|e| Align::parse(&eval_row(e).to_string()))
                        .or(static_align);
                    // 单点锚点（折线上的点、散点）上显式左右对齐（或没写对齐、写了向右的 dx，
                    // G2 默认 start 对齐）：放在点旁边、与点同一行，不盖住点（G2 的文字紧贴点的一侧）。
                    let side = match text_align {
                        _ if !point_like || !matches!(position.as_str(), "top" | "bottom") => None,
                        Some(a @ (Align::Start | Align::End)) => Some(a),
                        None if dx_px > 0.0 => Some(Align::Start),
                        _ => None,
                    };
                    if let Some(a) = side {
                        let px = anchor_x.floor();
                        let lx = if a == Align::Start { px + 1.0 } else { px - w };
                        let row = cy.floor() - ((block - 1.0) / 2.0).floor();
                        (lx, row, background, Some((a, anchor_x)))
                    } else {
                        match text_align.filter(|a| *a != default) {
                            Some(a) => (a.left(anchor_x, w), ly, background, Some((a, anchor_x))),
                            None => {
                                let lx = match (position.as_str(), default) {
                                    // 按图元占用的整格边界留一格空隙（条的末端可能是半格字形）。
                                    ("left", _) => x0.floor() - w - 1.0,
                                    ("right", _) => {
                                        // 同一图元已有的标签（例如溢出条外的数值）后面再接着放。
                                        out.iter()
                                            .filter(|l| {
                                                l.element == el.id && l.y == ly.round() as i32
                                            })
                                            .map(|l| f64::from(l.x + l.width + 1))
                                            .fold(x1.ceil() + 1.0, f64::max)
                                    }
                                    (_, Align::Start) if anchor_x == x1 && x1 > x0 => {
                                        x1.ceil() + 1.0
                                    }
                                    (_, a) => a.left(anchor_x, w),
                                };
                                (lx, ly, background, Some((default, anchor_x)))
                            }
                        }
                    }
                };
                let background = if spec.get("background").bool() == Some(false) {
                    None
                } else {
                    background
                };
                let first = out.len();
                for (k, line) in lines.iter().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let lw = f64::from(width(line));
                    // 多行：每行按同一对齐方式各自定位。
                    let left = match anchor {
                        Some((a, _)) if lines.len() > 1 => match a {
                            Align::Start => lx,
                            Align::End => lx + w - lw,
                            Align::Center => lx + (w - lw) / 2.0,
                        },
                        _ if lines.len() > 1 => lx + (w - lw) / 2.0,
                        _ => lx,
                    };
                    let (x, mut y) = (
                        offset_round(left, dx_px, 8.0),
                        offset_round(ly + k as f64, dy_px, 16.0),
                    );
                    // 偏移把标签挪到了单点图元自己的字形上（例如 G2 的 dy 让标签略低于点）：
                    // 再沿偏移方向跨过那一格，否则点被文字盖住。
                    if dy != 0
                        && (x1 - x0).abs() < 1e-9
                        && (y1 - y0).abs() < 1e-9
                        && y == y0.floor() as i32
                        && (x..x + lw as i32).contains(&(x0.floor() as i32))
                    {
                        y += dy.signum();
                    }
                    out.push(LabelPlan {
                        element: el.id,
                        text: (*line).to_string(),
                        x,
                        y,
                        width: lw as i32,
                        color: fill,
                        background,
                        show: true,
                        connector: if k == 0 {
                            connector.clone()
                        } else {
                            Vec::new()
                        },
                    });
                }
                if let Some(right) = spider_side.filter(|_| out.len() > first) {
                    spider.push((first, out.len() - first, right));
                }
            }
        }
        let rows = (
            coord.y.floor() as i32,
            (coord.y + coord.height).ceil() as i32 - 1,
        );
        for side in [false, true] {
            let group: Vec<(usize, usize)> = spider
                .iter()
                .filter(|g| g.2 == side)
                .map(|g| (g.0, g.1))
                .collect();
            spider_dodge(out, &group, rows);
        }
        let _ = (scales, view);
    }
}

/// `legend.position: 'center'` 在环形图里：放进内圈的空洞（以真正的圆心为中心），标签按
/// 空洞在这几行上的宽度截短，不压住环。空洞放不下（没有内半径、行数超过空洞高度、截到
/// 不足 4 个字）时保持原样。
fn fit_center_legends(legends: &mut [LegendPlan], coord: &Coordinate) {
    let ((cx, cy), _) = coord.center();
    let hole = coord.inner_radius();
    let aspect = coord.aspect.max(1e-9);
    for lg in legends.iter_mut() {
        if lg.continuous || lg.opts.get("position").str() != Some("center") || lg.items.is_empty() {
            continue;
        }
        let n = lg.items.len() as f64;
        // 文字块上下边离圆心最远 n/2 行（换成列单位），空洞在那里的半宽，两边各留一格。
        let half_h = n / 2.0 / aspect;
        if hole <= half_h {
            continue;
        }
        let half_w = (hole * hole - half_h * half_h).sqrt() - 1.0;
        let max_w = (2.0 * half_w).floor() as i32;
        let lw = lg.items.iter().map(|i| i.width).max().unwrap_or(0);
        let lw = if lw <= max_w {
            lw
        } else if max_w - 2 >= 4 {
            for it in &mut lg.items {
                it.label = truncate(&it.label, max_w - 2);
                it.width = 2 + width(&it.label);
            }
            lg.items.iter().map(|i| i.width).max().unwrap_or(0)
        } else {
            continue;
        };
        let x0 = (cx - f64::from(lw) / 2.0).round() as i32;
        let y0 = (cy - n / 2.0).round() as i32;
        for (k, it) in lg.items.iter_mut().enumerate() {
            it.x = x0;
            it.y = y0 + k as i32;
        }
        lg.rect = (x0, y0, lw, n as i32);
    }
}

/// G2 spider 标签的 `hideAndDodgeY`（`shape/label/position/utils.ts`），按行计：一列里放不下的
/// 标签从最上面开始隐藏；其余按理想行排序，重叠的合并成块、块整体收进 `rows`（含两端），
/// 块内逐行排开。引线的最后一点跟着文字的行走。
fn spider_dodge(out: &mut [LabelPlan], group: &[(usize, usize)], (top, bottom): (i32, i32)) {
    let mut items: Vec<(usize, usize)> = group.to_vec();
    // 按扇形方向（引线第一段的单位向量的 y 分量，同一侧内随角度单调）排序，而不是按取整后的
    // 行：几个小扇形挤在 12 点方向时理想行相同、外沿半径又各不一样，按行或拐点高度排都会让
    // 引线交叉成辫子。
    let direction = |i: usize| match out[i].connector.as_slice() {
        [a, b, ..] => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy);
            (len > 1e-9).then(|| dy / len)
        }
        _ => None,
    };
    items.sort_by(|&(a, _), &(b, _)| match (direction(a), direction(b)) {
        (Some(ya), Some(yb)) => ya.total_cmp(&yb),
        _ => out[a].y.cmp(&out[b].y),
    });
    let room = (bottom - top + 1).max(0) as usize;
    while items.iter().map(|g| g.1).sum::<usize>() > room && !items.is_empty() {
        let (i, n) = items.remove(0);
        for l in &mut out[i..i + n] {
            l.show = false;
        }
    }
    // (起始行, 结束行（不含）, 成员)
    let mut boxes: Vec<(i32, i32, Vec<(usize, usize)>)> = items
        .iter()
        .map(|&(i, n)| (out[i].y, out[i].y + n as i32, vec![(i, n)]))
        .collect();
    let clamp = |b: &mut (i32, i32, Vec<(usize, usize)>)| {
        let h = b.1 - b.0;
        b.1 = b.1.min(bottom + 1).max(top + h);
        b.0 = b.1 - h;
    };
    for b in &mut boxes {
        clamp(b);
    }
    let mut overlap = true;
    while overlap {
        overlap = false;
        let mut k = boxes.len();
        while k > 1 {
            k -= 1;
            if boxes[k - 1].1 > boxes[k].0 {
                overlap = true;
                let b = boxes.remove(k);
                let prev = &mut boxes[k - 1];
                prev.1 += b.1 - b.0;
                prev.2.extend(b.2);
                clamp(prev);
            }
        }
    }
    for (start, _, members) in boxes {
        let mut row = start;
        for (i, n) in members {
            let shift = row - out[i].y;
            for l in &mut out[i..i + n] {
                l.y += shift;
            }
            // 引线最后一段从拐点直接斜着连到文字行（每个标签一条线；先水平再竖直的走法会让
            // 挤在一起的小扇形共用一段竖线，分不清谁连谁）。
            if let Some(last) = out[i].connector.last_mut() {
                last.1 = f64::from(row) + n as f64 / 2.0;
            }
            row += n as i32;
        }
    }
}

/// G2 面积标签位置（`shape/label/position/area.ts`）：上沿与下沿相距最大的点（不取首尾），
/// 返回该处中线上的点（格坐标）。面积在那里不到一行厚时返回 `None`——文字放不进面积里，
/// 只会压住相邻的系列。
fn area_label_anchor(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    let n = points.len() / 2;
    if n < 2 || points.len() != n * 2 {
        return None;
    }
    let (top, bottom) = points.split_at(n);
    let thickness = |i: usize| {
        let t = (bottom[i].1 - top[i].1).abs();
        if t.is_finite() { t } else { -1.0 }
    };
    let best = (0..n).max_by(|&a, &b| thickness(a).total_cmp(&thickness(b)))?;
    let idx = if n >= 3 { best.clamp(1, n - 2) } else { best };
    if thickness(idx) < 1.0 {
        return None;
    }
    Some((top[idx].0, (top[idx].1 + bottom[idx].1) / 2.0))
}

/// 标签的 px 偏移（dx / dy）换算成整格。终端里四舍五入会把常见的几 px 偏移
/// （例如散点标签的 `dy: 6`）抹成 0，标签照旧压在自己的图元上；所以达到四分之一格
/// （4px 以上）的偏移至少移动一格，再小的当作微调忽略。
fn px_offset_cells(px: f64, per_cell: f64) -> i32 {
    if !px.is_finite() || px.abs() < 4.0 {
        return 0;
    }
    let cells = (px.abs() / per_cell).round().max(1.0);
    (cells * px.signum()) as i32
}

/// `base`（格）加上 px 偏移后取整：与偏移一起四舍五入（保留几 px 的精度）。`base`
/// 已经是整格（例如散点标签按点所在行放在上一行）时，一起取整会把几 px 的偏移系统性地
/// 抹掉；这时达到四分之一格的偏移至少挪动一格（见 [`px_offset_cells`]）。
fn offset_round(base: f64, px: f64, per_cell: f64) -> i32 {
    let at = base.round() as i32;
    let step = px_offset_cells(px, per_cell);
    if step == 0 {
        return at;
    }
    let moved = (base + px / per_cell).round() as i32;
    if moved == at && (base - base.round()).abs() < 1e-6 {
        at + step.signum()
    } else {
        moved
    }
}

/// 标签选项 `x` / `y`（G2 `inferNonCircularStyle`：px 或 `'50%'`，相对图元包围盒左上角）。
/// 两个都没写时返回 `None`；只写一个时另一个取包围盒中心。
fn label_offset(spec: &Opt, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let along = |o: &Opt, len: f64, per_cell: f64| -> Option<f64> {
        match o {
            Opt::Num(px) => Some(px / per_cell),
            Opt::Str(s) => s
                .strip_suffix('%')
                .and_then(|p| p.trim().parse::<f64>().ok())
                .map(|p| p / 100.0 * len),
            _ => None,
        }
    };
    let ox = along(spec.get("x"), x1 - x0, 8.0);
    let oy = along(spec.get("y"), y1 - y0, 16.0);
    if ox.is_none() && oy.is_none() {
        return None;
    }
    Some((
        x0 + ox.unwrap_or((x1 - x0) / 2.0),
        y0 + oy.unwrap_or((y1 - y0) / 2.0),
    ))
}

/// 标签的水平对齐（G2 textAlign）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Start,
    Center,
    End,
}

impl Align {
    /// G2 textAlign 关键字。
    fn parse(s: &str) -> Option<Align> {
        match s {
            "start" | "left" => Some(Align::Start),
            "end" | "right" => Some(Align::End),
            "center" | "middle" => Some(Align::Center),
            _ => None,
        }
    }

    /// 以 `anchor` 为锚点、宽 `w` 的文字左边。
    fn left(self, anchor: f64, w: f64) -> f64 {
        match self {
            Align::Start => anchor,
            Align::Center => anchor - w / 2.0,
            Align::End => anchor - w,
        }
    }
}

/// 逐行求值的标签选项：`{expr: "…"}`，或不是位置关键字、含 `d.` 的表达式字符串。
/// 数据标签的文字（G2 `labels[].text` + `formatter`）：字段名、通道名、表达式（普通单词求不出值时按
/// 常量文字）、闭包或常数，再经 formatter。`None` 表示这一行不画标签（不支持的 `{…}` 模板、空文字）。
/// 两个后端共用。
pub fn label_text(
    spec: &Opt,
    st: &MarkState,
    formatter: Option<&crate::scale::Formatter>,
    row_index: u32,
) -> Option<String> {
    let row = Row {
        table: &st.data,
        index: row_index as usize,
    };
    // 文字来源：字段名 / 表达式 / 通道名。
    let raw = match spec.get("text") {
        Opt::Str(f) if st.data.column(f).is_some() => st.data.get(row_index as usize, f),
        Opt::Str(f) if st.channel(f).is_some() => st.value(f, row_index),
        // 既不是字段也不是通道：表达式；普通单词（例如 'hazardous'）求不出值时按常量文字。
        Opt::Str(s) => match Expr::parse(s) {
            Ok(e) => {
                let v = e.eval(&RowScope { row, value: None });
                let word = s
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | ' ' | '-'));
                if v.is_null() && word {
                    Value::from(s.to_string())
                } else {
                    v
                }
            }
            // G2 spec 模式的 `{…}` 模板表达式不支持：不画，免得把源码当标签显示出来。
            Err(_) if s.starts_with('{') && s.ends_with('}') => return None,
            Err(_) => Value::from(s.to_string()),
        },
        Opt::Func(f) => f(row, None),
        Opt::Num(n) => Value::Num(*n),
        o @ Opt::Obj(_) => row_expr(o)?.eval(&RowScope { row, value: None }),
        _ => return None,
    };
    let text = match formatter {
        Some(crate::scale::Formatter::Number(f)) => raw
            .as_f64()
            .map_or_else(|| raw.to_string(), |x| f.format(x)),
        Some(crate::scale::Formatter::Expr(e)) => e
            .eval(&RowScope {
                row,
                value: Some(raw.clone()),
            })
            .to_string(),
        Some(crate::scale::Formatter::Time(p)) => raw.as_f64().map_or_else(
            || raw.to_string(),
            |x| crate::format::time_format(x as i64, p, 0),
        ),
        None => raw.to_string(),
    };
    (!text.trim().is_empty()).then_some(text)
}

fn row_expr(o: &Opt) -> Option<Expr> {
    match o {
        Opt::Obj(_) => o.get("expr").str().and_then(|s| Expr::parse(s).ok()),
        Opt::Str(s) if s.contains("d.") => Expr::parse(s).ok(),
        _ => None,
    }
}

/// 图元内部的标签位置（格）：返回（文字，x，y）。`clip` 时按可用宽度截断，放不下（少于 5 格）就不显示；
/// 图元不足半行高时也不显示。
fn inside_label(
    text: &str,
    position: &str,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
    (dx, dy): (i32, i32),
    clip: bool,
) -> Option<(String, i32, i32)> {
    let (cx0, cx1) = (x0.round() as i32, x1.round() as i32);
    let (cy0, cy1) = (y0.round() as i32, y1.round() as i32);
    if cy1 <= cy0 || cx1 <= cx0 {
        return None;
    }
    let left = position.contains("left");
    let right = position.contains("right");
    let row = if position.starts_with("top") {
        cy0
    } else if position.starts_with("bottom") {
        cy1 - 1
    } else {
        (((y0 + y1) / 2.0).floor() as i32).clamp(cy0, cy1 - 1)
    } + dy;
    let start = if left { cx0 + dx } else { cx0 };
    let end = if right { cx1 + dx } else { cx1 };
    let avail = end.min(cx1) - start.max(cx0);
    let full = width(text);
    let text = if clip && full > avail {
        if avail < full.min(5) {
            return None;
        }
        truncate(text, avail)
    } else {
        text.to_string()
    };
    let w = width(&text);
    let x = if left {
        start.max(cx0)
    } else if right {
        end.min(cx1) - w
    } else {
        ((x0 + x1) / 2.0 - f64::from(w) / 2.0).round() as i32 + dx
    };
    Some((text, x, row))
}

/// 把标签收进视图（终端里画到画布外的文字直接丢失）。
///
/// 纵向：同一图元的标签整体平移（保留多行、多个标签之间的相对位置）。
/// 横向：超出不到一半时平移；超出更多（例如条末端的长标签）时截断到剩余宽度，
/// 剩余不足 4 格才平移——平移太多会盖住别的图元，也和自己的图元脱离。
fn keep_in_view(
    labels: &mut [LabelPlan],
    (vx, vy, vw, vh): (i32, i32, i32, i32),
    elements: &[Element],
) {
    let (top, bottom) = (vy, vy + vh - 1);
    let mut shift: HashMap<u32, i32> = HashMap::new();
    for l in labels.iter().filter(|l| l.y < top) {
        let e = shift.entry(l.element).or_insert(0);
        *e = (*e).max(top - l.y);
    }
    for l in labels.iter().filter(|l| l.y > bottom) {
        let e = shift.entry(l.element).or_insert(0);
        if *e <= 0 {
            *e = (*e).min(bottom - l.y);
        }
    }
    for l in labels.iter_mut() {
        l.y = (l.y + shift.get(&l.element).copied().unwrap_or(0)).clamp(top, bottom.max(top));
        let right = vx + vw;
        let over = l.x + l.width - right;
        if over > 0 {
            let room = right - l.x;
            if over * 2 > l.width && room >= 4 {
                l.text = truncate(&l.text, room);
                l.width = width(&l.text);
            } else {
                l.x = (right - l.width).max(vx);
                // 平移后压到自己的实心图元（例如最长的条）上：放进图元末端内侧、留一格，
                // 用图元颜色做背景（前景自动取反差色），不贴着条尾、也不盖住条。
                if let Some(el) = elements
                    .get(l.element as usize)
                    .filter(|e| e.id == l.element)
                    .or_else(|| elements.iter().find(|e| e.id == l.element))
                {
                    let (x0, y0, x1, y1) = el.bbox;
                    let (bx0, bx1) = (
                        crate::mark::cell_edge(x0) as i32,
                        crate::mark::cell_edge(x1) as i32,
                    );
                    let on_row = l.y >= y0.floor() as i32 && l.y < y1.ceil() as i32;
                    // 只对实心的单个图元（条、矩形）；折线、面积等系列图元的包围盒覆盖整个绘图区。
                    let solid = el.series.len() <= 1 && !el.shape.contains("line");
                    if solid
                        && on_row
                        && l.x < bx1
                        && bx1 - bx0 >= l.width + 2
                        && l.background.is_none()
                    {
                        // 文字一直写到条尾最后一个有墨的格（含 `▉`、`▎` 之类的半格字形）：
                        // 留空一格的话那一格会露出半格字形，像文字后面的残片。
                        let ink_end = (x1 - 1.0 / 16.0).ceil() as i32;
                        l.x = ink_end.max(bx1) - l.width;
                        l.background = Some(el.color);
                    }
                }
            }
        }
        if l.x < vx {
            l.x = vx;
        }
    }
}

/// 标签变换：overlapHide（默认）、overlapDodgeY、exceedAdjust、overflowHide、contrastReverse。
/// 最后把标签收进标签区 `rect`（直角坐标是绘图区加右侧留边，极坐标是视图；终端里画到区外的
/// 文字要么被截掉，要么压住坐标轴）。
fn label_transforms(
    view: &ViewPrep,
    labels: &mut [LabelPlan],
    rect: (i32, i32, i32, i32),
    elements: &[Element],
) {
    let mut transforms: Vec<String> = view
        .opts
        .get("labelTransform")
        .arr()
        .iter()
        .filter_map(|t| t.get("type").str().map(str::to_string))
        .collect();
    for m in &view.marks {
        for l in m.state.opts.get("labels").arr() {
            for t in l.get("transform").arr() {
                if let Some(n) = t.get("type").str() {
                    transforms.push(n.to_string());
                }
            }
        }
    }
    let (vx, vy, vw, vh) = rect;
    for t in &transforms {
        match t.as_str() {
            "exceedAdjust" => {
                for l in labels.iter_mut() {
                    l.x = l.x.clamp(vx, (vx + vw - l.width).max(vx));
                    l.y = l.y.clamp(vy, vy + vh - 1);
                }
            }
            "overlapDodgeY" => {
                let overlaps =
                    |a: &LabelPlan, b: &LabelPlan| a.x < b.x + b.width && b.x < a.x + a.width;
                labels.sort_by_key(|l| (l.y, l.x));
                for i in 1..labels.len() {
                    for j in 0..i {
                        let (a, b) = (labels[j].clone(), &labels[i]);
                        if a.y == b.y && overlaps(&a, b) {
                            labels[i].y = a.y + 1;
                        }
                    }
                }
                // 往下推出了标签区（x 轴那一行）：从最下面往上收，压到的标签依次上移。
                let bottom = vy + vh - 1;
                for i in (0..labels.len()).rev() {
                    if labels[i].y > bottom {
                        labels[i].y = bottom;
                    }
                    let below = labels[i].clone();
                    for j in (0..i).rev() {
                        if labels[j].y >= below.y && overlaps(&labels[j], &below) {
                            labels[j].y = below.y - 1;
                        }
                    }
                }
            }
            // G2 overflowHide：标签超出所属图元的包围盒就隐藏（按图元占用的整格算）。
            "overflowHide" => {
                for l in labels.iter_mut() {
                    let el = elements
                        .get(l.element as usize)
                        .filter(|e| e.id == l.element)
                        .or_else(|| elements.iter().find(|e| e.id == l.element));
                    let Some(el) = el else { continue };
                    let (x0, y0, x1, y1) = el.bbox;
                    // 纵向与横向同一个规则：不到半格的部分算在图元外（几乎为 0 的柱只有
                    // 一条细线，标签放不进去）。
                    let (bx0, by0) = (
                        crate::mark::cell_edge(x0) as i32,
                        crate::mark::cell_edge(y0) as i32,
                    );
                    let (bx1, by1) = (
                        crate::mark::cell_edge(x1) as i32,
                        crate::mark::cell_edge(y1) as i32,
                    );
                    if l.x < bx0 || l.x + l.width > bx1 || l.y < by0 || l.y >= by1 {
                        l.show = false;
                    }
                }
            }
            _ => {}
        }
    }
    keep_in_view(labels, rect, elements);
    // 显式写了 overlapHide 时，压在折线、散点字形上的标签也隐藏：终端里文字会把线、点
    // 整格盖掉（G2 只比较标签之间）。默认的 overlapHide 只比较标签，免得末端标签之类被藏掉。
    let obstacles = if transforms.iter().any(|t| t == "overlapHide") {
        let vi = labels
            .iter()
            .find_map(|l| elements.iter().find(|e| e.id == l.element))
            .map(|e| e.view);
        vi.map(|vi| glyph_cells(view, elements, vi))
            .unwrap_or_default()
    } else {
        HashSet::new()
    };
    // 默认做 overlapHide：后面的标签与已显示的重叠就隐藏（终端里重叠的文字无法辨认）。
    let mut shown: Vec<(i32, i32, i32)> = Vec::new();
    for l in labels.iter_mut() {
        if !l.show {
            continue;
        }
        if shown
            .iter()
            .any(|&(x, y, w)| y == l.y && l.x < x + w + 1 && x < l.x + l.width + 1)
            || (l.x..l.x + l.width).any(|x| obstacles.contains(&(x, l.y)))
        {
            l.show = false;
        } else {
            shown.push((l.x, l.y, l.width));
        }
    }
}

/// 视图里折线、散点占用的格子（近似：折线按线段逐格采样，点取字形所在格）。
fn glyph_cells(view: &ViewPrep, elements: &[Element], vi: usize) -> HashSet<(i32, i32)> {
    let mut cells = HashSet::new();
    for el in elements.iter().filter(|e| e.view == vi) {
        let Some(m) = view.marks.get(el.mark) else {
            continue;
        };
        match &*m.kind {
            "line" => {
                for w in el.points.windows(2) {
                    let ((ax, ay), (bx, by)) = (w[0], w[1]);
                    if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
                        continue;
                    }
                    let steps = ((bx - ax).abs().max((by - ay).abs()) * 4.0).ceil().max(1.0);
                    for k in 0..=steps as i32 {
                        let t = f64::from(k) / steps;
                        cells.insert((
                            (ax + (bx - ax) * t).floor() as i32,
                            (ay + (by - ay) * t).floor() as i32,
                        ));
                    }
                }
            }
            "point" => {
                for &(x, y) in &el.points {
                    if x.is_finite() && y.is_finite() {
                        cells.insert((x.floor() as i32, y.floor() as i32));
                    }
                }
            }
            _ => {}
        }
    }
    cells
}

#[cfg(test)]
#[path = "layout_test.rs"]
mod tests;
