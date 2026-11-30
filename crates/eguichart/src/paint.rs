//! 整张图的绘制顺序：背景 → 网格 → 图元 → 数据标签 → 坐标轴 → 图例 → 标题 / slider / scrollbar。
//! 交互状态（高亮、选中、图例过滤）按 G2 的状态样式叠加。

use crate::canvas::LineStyle;
use crate::plan::{Comp, CompKind, Plan, ViewPlan};
use crate::scene::{Marker, Prim, SceneSink, Sink};
use crate::style::{ElemStyle, Paint};
use crate::text::Measure;
use crate::theme::{self, num, style_color};
use egui::{Color32, Rect, pos2, vec2};
use termchart::color::Rgb;
use termchart::model::Element;
use termchart::opts::Opt;
use termchart::state::ChartState;
use vizcomp::title::{self, Align};

const BLACK: Rgb = Rgb(0x1D, 0x21, 0x29);

/// 渐变 / 图案填充的列式点逐个按轮廓着色的上限（每个点一块覆盖率网格 + 一条颜料记录）；超过时画代表色。
const PAINTED_POINTS_MAX: usize = 50_000;

/// 图元的交互状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElemState {
    /// 无。
    Normal,
    /// 高亮。
    Active,
    /// 高亮时的其余图元。
    Inactive,
    /// 选中。
    Selected,
    /// 选中时的其余图元。
    Unselected,
}

/// 图元当前的状态（选中优先于高亮，与 G2 优先级一致）。
pub fn elem_state(el: &Element, state: &ChartState, legend_active: Option<&str>) -> ElemState {
    if !state.selected.is_empty() {
        return if state.selected.contains(&el.key) {
            ElemState::Selected
        } else {
            ElemState::Unselected
        };
    }
    if let Some(v) = legend_active {
        return if &*el.color_value.to_key() == v {
            ElemState::Active
        } else {
            ElemState::Inactive
        };
    }
    if !state.active.is_empty() || state.active_region.is_some() {
        let c = (
            ((el.bbox.0 + el.bbox.2) / 2.0) as f32,
            ((el.bbox.1 + el.bbox.3) / 2.0) as f32,
        );
        return if state.active.contains(&el.key) || in_region(state, el.view, c) {
            ElemState::Active
        } else {
            ElemState::Inactive
        };
    }
    ElemState::Normal
}

/// 区域高亮（[`ChartState::active_region`]）：视图 `view` 里中心 `c` 在矩形内（含边）。
pub fn in_region(state: &ChartState, view: usize, c: (f32, f32)) -> bool {
    state
        .active_region
        .is_some_and(|(v, r)| v == view && c.0 >= r[0] && c.0 <= r[2] && c.1 >= r[1] && c.1 <= r[3])
}

/// 视图的默认状态描边色（主题 `stateStroke`：浅色 #000 与 G2 相同，深色 #fff）。
pub fn state_stroke(view: &ViewPlan) -> Color32 {
    view.theme
        .get("stateStroke")
        .str()
        .and_then(|s| match crate::style::parse_paint(s, 1.0) {
            Some(Paint::Solid(c)) => Some(c),
            _ => None,
        })
        .unwrap_or(Color32::BLACK)
}

/// 叠加状态样式（mark 的 `state.active` 等；G2 默认 active / selected 加 1px 描边，颜色
/// `default_stroke` 见 [`state_stroke`]）。
pub fn apply_state(
    st: &ElemStyle,
    s: ElemState,
    mark_opts: &Opt,
    default_stroke: Color32,
) -> ElemStyle {
    let (key, adds_stroke) = match s {
        ElemState::Normal => return st.clone(),
        ElemState::Active => ("active", true),
        ElemState::Selected => ("selected", true),
        ElemState::Inactive => ("inactive", false),
        ElemState::Unselected => ("unselected", false),
    };
    let o = mark_opts.at("state").get(key);
    let mut out = st.clone();
    if adds_stroke && o.is_null() {
        out.stroke = Some(Paint::Solid(default_stroke));
        out.line_width = out.line_width.max(1.0);
        return out;
    }
    let opacity = o.get("opacity").num().map(|v| v as f32);
    let fill_opacity = o.get("fillOpacity").num().map(|v| v as f32).or(opacity);
    let stroke_opacity = o.get("strokeOpacity").num().map(|v| v as f32).or(opacity);
    if let Some(a) = fill_opacity {
        out.fill = out.fill.map(|f| f.alpha(a));
        out.fill_gpu = out.fill_gpu.map(|f| f.alpha(a));
    }
    if let Some(a) = stroke_opacity {
        out.stroke = out.stroke.map(|f| f.alpha(a));
        out.stroke_gpu = out.stroke_gpu.map(|f| f.alpha(a));
    }
    if let Some(c) = o
        .get("fill")
        .str()
        .and_then(|s| crate::style::parse_paint(s, 1.0))
    {
        out.fill = Some(c);
        out.fill_gpu = None;
    }
    if let Some(c) = o
        .get("stroke")
        .str()
        .and_then(|s| crate::style::parse_paint(s, 1.0))
    {
        out.stroke = Some(c);
        out.stroke_gpu = None;
        if out.line_width <= 0.0 {
            out.line_width = 1.0;
        }
    }
    if let Some(w) = o
        .get("lineWidth")
        .num()
        .or_else(|| o.get("lineWidth").str().and_then(|s| s.parse().ok()))
    {
        out.line_width = w as f32;
    }
    out
}

/// 绘制参数。
pub struct PaintInput<'a> {
    /// 布局。
    pub plan: &'a Plan,
    /// 图元样式（与 `plan.elements` 同序）。
    pub styles: &'a [ElemStyle],
    /// 交互状态。
    pub state: &'a ChartState,
    /// 动画中的图元（替换同 id 的图元；`None` 时用布局结果）。
    pub animated: Option<&'a [Element]>,
    /// 每个图元的整体不透明度（淡入淡出），与 `animated` 同序。
    pub alpha: Option<&'a [f32]>,
}

/// 画整张图（不含 tooltip 等浮层）。
pub fn paint_plan(input: &PaintInput<'_>, canvas: &mut dyn Sink<'_>) {
    let plan = input.plan;
    let m = Measure {
        fonts: canvas.fonts(),
        metrics: canvas.metrics(),
    };
    let full = Rect::from_min_size(pos2(0.0, 0.0), plan.size);
    let base_clip = canvas.clip();
    for (vi, view) in plan.views.iter().enumerate() {
        let state_stroke = state_stroke(view);
        for (r, c) in &view.fills {
            canvas.rect(*r, [0.0; 4], Some(*c), None);
        }
        if let Some(r) = view.frame {
            canvas.rect(r, [0.0; 4], None, Some((1.0, egui::Color32::BLACK)));
        }
        for c in &view.comps {
            crate::axis::paint_grid(c, canvas);
        }
        if view.clip {
            canvas.set_clip(view.plot.intersect(base_clip));
        }
        // 图例高亮（legendHighlight）。
        let legend_active = input
            .state
            .legend_active
            .iter()
            .find(|((v, _), _)| *v == vi)
            .map(|(_, val)| val.to_string());
        let elements: &[Element] = input.animated.unwrap_or(&plan.elements);
        for (mi, range) in view.marks.iter().enumerate() {
            let Some((_, opts, kind)) = plan.marks.get(vi).and_then(|m| m.get(mi)) else {
                continue;
            };
            let mark_clip = opts.get("clip").bool() == Some(true) && !view.clip;
            if mark_clip {
                canvas.set_clip(view.plot.intersect(base_clip));
            }
            if let Some(ci) = plan.column_of(vi, mi) {
                paint_columns(
                    &plan.columns[ci],
                    view,
                    kind,
                    opts,
                    input.state,
                    legend_active.as_deref(),
                    canvas,
                    crate::animate::tag::column(ci),
                );
                canvas.set_tag(0);
            }
            let mut column: Option<BarColumn> = None;
            for id in range.clone() {
                let i = id as usize;
                let Some(el) = elements.get(i).or_else(|| plan.elements.get(i)) else {
                    continue;
                };
                let Some(st) = input.styles.get(i) else {
                    continue;
                };
                let s = elem_state(el, input.state, legend_active.as_deref());
                let st = apply_state(st, s, opts, state_stroke);
                let a = input.alpha.and_then(|a| a.get(i)).copied().unwrap_or(1.0);
                // 窄于一个像素的柱子按像素列合并（见 `BarColumn`）。
                if let Some(col) = subpixel_bar_column(kind, view, el, &st) {
                    if let Some(c) = column.as_mut()
                        && c.accepts(col, &st, a)
                    {
                        c.add(el, crate::animate::tag::element(i));
                        continue;
                    }
                    if let Some(c) = column.take() {
                        c.paint(kind, opts, view, canvas);
                    }
                    canvas.set_tag(crate::animate::tag::element(i));
                    column = Some(BarColumn::new(
                        col,
                        el,
                        st,
                        a,
                        crate::animate::tag::element(i),
                    ));
                    continue;
                }
                if let Some(c) = column.take() {
                    c.paint(kind, opts, view, canvas);
                }
                canvas.set_alpha(a);
                canvas.set_tag(crate::animate::tag::element(i));
                let prev = (id > range.start).then(|| elements.get(i - 1)).flatten();
                let next = (id + 1 < range.end).then(|| elements.get(i + 1)).flatten();
                crate::shape::paint(el, &st, kind, opts, view, canvas, (prev, next));
                // GPU 交互状态：只有填充的图元（面积、多边形）在 active / selected 下的描边先记下来，
                // shader 按状态显示（矩形、扇形、点、线在 shader 里直接改描边）。
                if s == ElemState::Normal
                    && canvas.ghost_strokes()
                    && wants_ghost_kind(kind)
                    && (st.stroke.is_none() || st.line_width <= 0.0)
                    && let Some(g) = [ElemState::Active, ElemState::Selected]
                        .into_iter()
                        .map(|x| apply_state(&st, x, opts, state_stroke))
                        .find(|g| g.stroke.is_some() && g.line_width > 0.0)
                {
                    canvas.begin_ghost();
                    crate::shape::paint(el, &g, kind, opts, view, canvas, (prev, next));
                    canvas.end_ghost();
                }
                canvas.set_tag(0);
                canvas.set_alpha(1.0);
            }
            if let Some(c) = column.take() {
                c.paint(kind, opts, view, canvas);
            }
            canvas.set_tag(0);
            if mark_clip {
                canvas.set_clip(base_clip);
            }
        }
        if view.clip {
            canvas.set_clip(base_clip);
        }
        for l in &view.labels {
            let a = input
                .alpha
                .and_then(|a| a.get(l.element as usize))
                .copied()
                .unwrap_or(1.0);
            canvas.set_alpha(a);
            canvas.set_tag(crate::animate::tag::element(l.element as usize));
            crate::label::paint(l, canvas);
            canvas.set_tag(0);
            canvas.set_alpha(1.0);
        }
        for (ci, c) in view.comps.iter().enumerate() {
            // 离散坐标轴的刻度标签跟着类别移动（动画标签；连续轴的刻度是数值本身，不打标签）。
            let discrete = c.kind.is_axis()
                && c.scales
                    .first()
                    .and_then(|&s| view.scales.get(s))
                    .is_some_and(|s| s.kind.is_discrete());
            canvas.set_tag(if discrete {
                crate::animate::tag::axis(vi, ci)
            } else {
                0
            });
            paint_component(c, view, canvas, &m);
        }
        canvas.set_tag(0);
    }
    let _ = full;
}

/// 要记状态描边的 mark（[`Sink::ghost_strokes`]）：画成填充网格的那些。矩形 / 扇形 / 点 / 线类在 shader 里改描边。
fn wants_ghost_kind(kind: &str) -> bool {
    !matches!(
        kind,
        "point"
            | "beeswarm"
            | "line"
            | "link"
            | "lineX"
            | "lineY"
            | "connector"
            | "vector"
            | "trail"
            | "text"
            | "image"
            | "cell"
            | "rect"
            | "interval"
    )
}

/// 一个像素列里相邻的窄柱子（同样式、同不透明度）合成的一根柱子。
///
/// 柱子窄于一个像素时（例如 900px 里 30 万根），每根只按很小的覆盖率混进像素：几百次低透明度
/// 叠加既到不了柱色（浅色下发白），8 位缓冲的逐次取整还让各通道停在不同的值上，深色下出现
/// 一段段色带。G2 在 canvas 上期望看到的是一片近乎实心的柱色，所以把同一像素列里连续的窄柱子
/// 合成一根：沿带方向取并集，沿值方向取外包络。
struct BarColumn {
    col: i64,
    first: Element,
    st: ElemStyle,
    alpha: f32,
    count: usize,
    /// 第一根 / 最后一根柱子的标签（合成的柱子带第一根的标签；交互状态按区间找到它）。
    tags: (u32, u32),
    min: (f64, f64),
    max: (f64, f64),
}

/// 可以按像素列合并的柱子：直角坐标的普通矩形柱（实色、无描边 / 圆角 / 内缩 / 最小宽高），
/// 沿带方向窄于 1px。返回它中心所在的像素列。
fn subpixel_bar_column(kind: &str, view: &ViewPlan, el: &Element, st: &ElemStyle) -> Option<i64> {
    if kind != "interval"
        || view.kind.polar
        || el.norm.len() < 4
        || &*el.shape != "rect"
        || !matches!(st.fill, Some(Paint::Solid(_)))
        || (st.stroke.is_some() && st.line_width > 0.0)
        || st.radius.iter().chain(&st.inset).any(|v| *v != 0.0)
        || ["minWidth", "minHeight", "maxWidth"]
            .iter()
            .any(|k| !st.opts.get(k).is_null())
    {
        return None;
    }
    let (min, max) = extent(&el.points)?;
    let (lo, hi) = if view.kind.transposed {
        (min.1, max.1)
    } else {
        (min.0, max.0)
    };
    (hi - lo < 1.0).then(|| ((lo + hi) / 2.0).floor() as i64)
}

fn extent(pts: &[(f64, f64)]) -> Option<((f64, f64), (f64, f64))> {
    if pts.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
        return None;
    }
    pts.iter().fold(None, |acc, &p| {
        Some(match acc {
            None => (p, p),
            Some((a, b)) => ((p.0.min(a.0), p.1.min(a.1)), (p.0.max(b.0), p.1.max(b.1))),
        })
    })
}

impl BarColumn {
    fn new(col: i64, el: &Element, st: ElemStyle, alpha: f32, tag: u32) -> Self {
        let (min, max) = extent(&el.points).unwrap_or_default();
        BarColumn {
            col,
            first: el.clone(),
            st,
            alpha,
            count: 1,
            tags: (tag, tag),
            min,
            max,
        }
    }

    fn accepts(&self, col: i64, st: &ElemStyle, alpha: f32) -> bool {
        self.col == col && self.st.fill == st.fill && self.alpha == alpha
    }

    fn add(&mut self, el: &Element, tag: u32) {
        self.tags.1 = tag;
        if let Some((min, max)) = extent(&el.points) {
            self.min = (self.min.0.min(min.0), self.min.1.min(min.1));
            self.max = (self.max.0.max(max.0), self.max.1.max(max.1));
        }
        self.count += 1;
    }

    /// 合成的柱子：第一根柱子的顶点按左右 / 上下归到并集的边上（保持顶点顺序与朝向）。
    fn merged(&self) -> Element {
        let mut el = self.first.clone();
        if self.count > 1 {
            let (c0, c1) = extent(&el.points).unwrap_or_default();
            let (cx, cy) = ((c0.0 + c1.0) / 2.0, (c0.1 + c1.1) / 2.0);
            for p in &mut el.points {
                p.0 = if p.0 <= cx { self.min.0 } else { self.max.0 };
                p.1 = if p.1 <= cy { self.min.1 } else { self.max.1 };
            }
        }
        el
    }

    fn paint(self, kind: &str, opts: &Opt, view: &ViewPlan, canvas: &mut dyn Sink<'_>) {
        canvas.set_tag(self.tags.0);
        canvas.alias_tags(self.tags.0, self.tags.1);
        canvas.set_alpha(self.alpha);
        let el = self.merged();
        crate::shape::paint(&el, &self.st, kind, opts, view, canvas, (None, None));
        canvas.set_alpha(1.0);
    }
}

/// 列式第 `i` 项的外框中心（与 [`crate::plan::ColumnMark::element`] 的 `bbox` 中心相同）。
pub(crate) fn item_center(cols: &termchart::model::Columns, i: usize) -> (f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    );
    for &(x, y) in cols.item_points(i) {
        if x.is_nan() || y.is_nan() {
            continue;
        }
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

/// 画一个列式 mark（与逐个图元画逐项相同：每个视觉类一个代表图元，逐项只换坐标和大小）。
fn paint_columns(
    cm: &crate::plan::ColumnMark,
    view: &ViewPlan,
    kind: &str,
    opts: &Opt,
    state: &ChartState,
    legend_active: Option<&str>,
    canvas: &mut dyn Sink<'_>,
    tag_base: u32,
) {
    let cols = &cm.cols;
    if cols.is_empty() || cols.classes.is_empty() {
        return;
    }
    // 交互状态：选中 / 高亮的 key 是 `{mark key}/#{行号}`，先换成行号集合。
    let prefix = cm.key_prefix();
    let rows_of =
        |keys: &std::collections::HashSet<std::sync::Arc<str>>| -> std::collections::HashSet<u32> {
            keys.iter()
                .filter_map(|k| k.strip_prefix(prefix.as_str())?.parse().ok())
                .collect()
        };
    let selected = (!state.selected.is_empty()).then(|| rows_of(&state.selected));
    let active = (!state.active.is_empty()).then(|| rows_of(&state.active));
    let color_col = cm.source.1.state.channel("color").map(|c| c.column.clone());
    let item_state = |i: usize| -> ElemState {
        let row = cols.rows[i];
        if let Some(sel) = &selected {
            return if sel.contains(&row) {
                ElemState::Selected
            } else {
                ElemState::Unselected
            };
        }
        if let Some(v) = legend_active {
            let cv = color_col
                .as_ref()
                .map_or(termchart::data::Value::Null, |c| c.get(row as usize));
            return if &*cv.to_key() == v {
                ElemState::Active
            } else {
                ElemState::Inactive
            };
        }
        if active.is_some() || state.active_region.is_some() {
            let c = item_center(cols, i);
            return if active.as_ref().is_some_and(|a| a.contains(&row))
                || in_region(state, cm.view, c)
            {
                ElemState::Active
            } else {
                ElemState::Inactive
            };
        }
        ElemState::Normal
    };
    let stateful = selected.is_some()
        || legend_active.is_some()
        || active.is_some()
        || state.active_region.is_some();
    // 每个（视觉类，状态）一个样式和一个可改写坐标的代表图元。
    let mut scratch: Vec<Option<Element>> = vec![None; cols.classes.len()];
    let mut styled: std::collections::HashMap<(usize, u8), ElemStyle> =
        std::collections::HashMap::new();
    // 点的标记模板：每个（视觉类，状态）先在原点画一个半径 1 的代表点，只产生一个标记时，
    // 逐项只换圆心和半径（`paint_point` → `symbol_styled` 的标记只有这两项随图元变）。
    let mut templates: std::collections::HashMap<(usize, u8), Option<Marker>> =
        std::collections::HashMap::new();
    // 每个（视觉类，状态）的效果（阴影、透明组；[`crate::shape::effect_of`]）。
    let mut effects: std::collections::HashMap<(usize, u8), Option<crate::scene::Effect>> =
        std::collections::HashMap::new();
    let fonts = canvas.fonts();
    let metrics = canvas.metrics();
    let probe = |el: &Element,
                 st: &ElemStyle|
     -> Option<(Marker, Option<std::sync::Arc<crate::fill::GpuFill>>)> {
        if cols.stride != 1 || !matches!(kind, "point" | "beeswarm") {
            return None;
        }
        let mut el = el.clone();
        el.points = vec![(0.0, 0.0)];
        el.size = 1.0;
        let mut sink = SceneSink::new(fonts, metrics, 1.0, Rect::EVERYTHING, None);
        crate::shape::paint_plain(&el, st, kind, opts, view, &mut sink, (None, None));
        let ir = sink.finish();
        let mut prims = ir
            .prims
            .iter()
            .filter(|p| !matches!(p, Prim::Clip(_) | Prim::Alpha(_)));
        let (first, second) = (prims.next(), prims.next());
        // 渐变 / 图案填充的点：不多时逐个按轮廓着色（不走标记模板）；超过上限时走标记模板（列式快路径），
        // 模板带上填充的颜料，GPU 路径按点的包围盒相对着色（`Sink::marker_paint`，§2.23），CPU 画代表色。
        let (first, second, paint) = match (first, second) {
            (Some(Prim::Painted { cpu, parts }), None) if cols.len() > PAINTED_POINTS_MAX => {
                let mut inner = cpu
                    .iter()
                    .filter(|p| !matches!(p, Prim::Clip(_) | Prim::Alpha(_)));
                let paint = parts.iter().find_map(|p| p.fill.clone());
                (inner.next(), inner.next(), paint)
            }
            (a, b) => (a, b, None),
        };
        match (first, second) {
            (Some(Prim::Markers(list)), None)
                if list.len() == 1 && list[0].center == pos2(0.0, 0.0) && list[0].radius == 1.0 =>
            {
                Some((list[0], paint))
            }
            _ => None,
        }
    };
    canvas.set_alpha(1.0);
    // 过绘严重的散点：密度模式（每个点计入物理像素计数，再着色；[`crate::field`]）。
    if kind == "point" && cols.stride == 1 && !stateful {
        let option = crate::field::density_option(opts);
        let n = cols.len();
        let mean_r = cols.sizes.iter().filter(|r| r.is_finite()).sum::<f32>() / n.max(1) as f32;
        if option == Some(true)
            || (option.is_none() && crate::field::auto_density(n, mean_r, view.plot))
        {
            // 每个视觉类的颜色：标记模板的填充（可见时）或描边；有效果或画不成单个标记的类不走密度。
            let colors: Option<Vec<Color32>> = (0..cols.classes.len())
                .map(|c| {
                    let st = &cm.styles[c];
                    if crate::shape::effect_of(st).is_some() {
                        return None;
                    }
                    let (t, _) = probe(&cols.classes[c], st)?;
                    t.fill.filter(|f| f.a() > 0).or(t.stroke.map(|s| s.1))
                })
                .collect();
            if let Some(colors) = colors {
                let field = crate::field::density_field(
                    view.plot.expand(mean_r + 1.0),
                    n,
                    |i| {
                        let (x, y) = cols.points[i];
                        (pos2(x, y), cols.class_of(i))
                    },
                    &colors,
                    mean_r,
                    crate::field::transfer_option(opts),
                    1.0,
                );
                canvas.set_tag(tag_base | crate::animate::tag::COLUMN_FIELD);
                canvas.field(std::sync::Arc::new(field));
                return;
            }
        }
    }
    // 窄于一个像素的柱子按像素列合并（见 `BarColumn`）。
    let mut column: Option<BarColumn> = None;
    for i in 0..cols.len() {
        let c = cols.class_of(i);
        canvas.set_tag(tag_base | i as u32);
        let s = if stateful {
            item_state(i)
        } else {
            ElemState::Normal
        };
        let st = match s {
            ElemState::Normal => &cm.styles[c],
            s => styled
                .entry((c, s as u8))
                .or_insert_with(|| apply_state(&cm.styles[c], s, opts, state_stroke(view))),
        };
        let template = templates.entry((c, s as u8)).or_insert_with(|| {
            probe(&cols.classes[c], st).map(|(mut m, paint)| {
                // 相对颜料登记一次，模板的每个点带同一个编号（CPU sink 返回 0，照旧画代表色）。
                if let Some(f) = paint
                    && m.fill.is_some()
                {
                    m.paint = canvas.marker_paint(&f);
                }
                m
            })
        });
        let fx = *effects
            .entry((c, s as u8))
            .or_insert_with(|| crate::shape::effect_of(st));
        let grouped = fx.is_some_and(|fx| canvas.begin_effect(&fx));
        if let Some(t) = template {
            let (x, y) = cols.points[i];
            let center = pos2(x, y);
            if center.x.is_finite() && center.y.is_finite() {
                let marker = Marker {
                    center,
                    radius: cols.sizes[i].max(0.0),
                    ..*t
                };
                crate::shape::draw_marker(canvas, &marker);
            }
            if grouped {
                canvas.end_effect();
            }
            continue;
        }
        let el = scratch[c].get_or_insert_with(|| cols.classes[c].clone());
        for (d, &(x, y)) in el.points.iter_mut().zip(cols.item_points(i)) {
            *d = (f64::from(x), f64::from(y));
        }
        el.size = f64::from(cols.sizes[i]);
        el.index = cols.rows[i];
        if let Some(col) = subpixel_bar_column(kind, view, el, st) {
            if let Some(c) = column.as_mut()
                && c.accepts(col, st, 1.0)
            {
                c.add(el, tag_base | i as u32);
                continue;
            }
            if let Some(c) = column.take() {
                c.paint(kind, opts, view, canvas);
            }
            column = Some(BarColumn::new(
                col,
                el,
                st.clone(),
                1.0,
                tag_base | i as u32,
            ));
            continue;
        }
        if let Some(c) = column.take() {
            c.paint(kind, opts, view, canvas);
            canvas.set_tag(tag_base | i as u32);
        }
        crate::shape::paint_plain(el, st, kind, opts, view, canvas, (None, None));
        if grouped {
            canvas.end_effect();
        }
    }
    if let Some(c) = column.take() {
        c.paint(kind, opts, view, canvas);
    }
    canvas.set_alpha(1.0);
}

/// 画一个组件。
pub fn paint_component(c: &Comp, view: &ViewPlan, canvas: &mut dyn Sink<'_>, m: &Measure<'_>) {
    match c.kind {
        k if k.is_axis() => crate::axis::paint(c, canvas),
        k if k.is_legend() => crate::legend::paint(c, &view.scales, canvas, m),
        CompKind::Title => paint_title(c, canvas),
        CompKind::Slider => paint_slider(c, canvas),
        CompKind::Scrollbar => paint_scrollbar(c, canvas),
        _ => {}
    }
}

fn paint_title(c: &Comp, canvas: &mut dyn Sink<'_>) {
    let st = &c.style;
    let Some(title) = &c.title else { return };
    let b = c.bbox;
    // egui 按锚点排文字：对齐方式决定锚点 x 与锚点比例。
    let align = Align::parse(st.get("align").str());
    let x = match align {
        Align::Left => b.min.x,
        Align::Center => b.center().x,
        Align::Right => b.max.x,
    };
    let ax = align.fraction();
    let fs = num(st, "titleFontSize", 16.0) as f32;
    let bold = !matches!(
        st.get("titleFontWeight").str(),
        Some("normal" | "lighter" | "400")
    ) && st.get("titleFontWeight").num().is_none_or(|w| w >= 600.0);
    let color =
        style_color(st, "titleFill", &["titleFillOpacity"], BLACK).unwrap_or(Color32::BLACK);
    let r = canvas.text(title, pos2(x, b.min.y), fs, color, vec2(ax, 0.0), 0.0, bold);
    if let Some((sub, _)) = &c.handle_labels {
        let sfs = num(st, "subtitleFontSize", 12.0) as f32;
        let sc = style_color(st, "subtitleFill", &["subtitleFillOpacity"], BLACK)
            .unwrap_or(Color32::GRAY);
        let y = title::subtitle_top(
            b.min.y,
            canvas.metrics().height(fs),
            num(st, "spacing", 8.0) as f32,
        );
        canvas.text(sub, pos2(x, y), sfs, sc, vec2(ax, 0.0), 0.0, false);
    }
    let _ = r;
}

fn slider_track(c: &Comp, size: f32) -> Rect {
    let b = c.bbox;
    if c.side.horizontal() {
        Rect::from_min_size(
            pos2(b.min.x, b.center().y - size / 2.0),
            vec2(b.width(), size),
        )
    } else {
        Rect::from_min_size(
            pos2(b.center().x - size / 2.0, b.min.y),
            vec2(size, b.height()),
        )
    }
}

/// 竖向 slider / scrollbar 的窗口比例 0 是否在下端：y 通道（值域 [1, 0]，小值在下）是；转置后
/// 竖着放的 x 通道（值域 [0, 1] 从上往下排，第一个日期在最上）不是——否则窗口与手柄文字和
/// 绘图区里的数据上下颠倒。横向控件不用它。
/// `channel "y"` -> `true`，`channel "x"`（转置）-> `false`。
pub fn vertical_low_at_bottom(c: &Comp) -> bool {
    c.channel != "x"
}

/// slider / scrollbar 的窗口在控件上的范围（竖向时按 [`vertical_low_at_bottom`] 定方向）。
pub fn window_rect(c: &Comp, track: Rect) -> Rect {
    let w = (c.window.0 as f32, c.window.1 as f32);
    if c.side.horizontal() {
        let (x0, x1) = vizcomp::track::window_span(w, track.min.x, track.width(), false);
        Rect::from_min_max(pos2(x0, track.min.y), pos2(x1, track.max.y))
    } else if vertical_low_at_bottom(c) {
        let (y0, y1) = vizcomp::track::window_span(w, track.max.y, track.height(), true);
        Rect::from_min_max(pos2(track.min.x, y0), pos2(track.max.x, y1))
    } else {
        let (y0, y1) = vizcomp::track::window_span(w, track.min.y, track.height(), false);
        Rect::from_min_max(pos2(track.min.x, y0), pos2(track.max.x, y1))
    }
}

/// slider 的 `handleIconShape`：符号名、注册的图形（闭包按手柄中心、`label` = start / end 调用）或
/// G 图形树（坐标相对手柄中心）。返回是否画了。
fn paint_handle_icon(
    c: &Comp,
    canvas: &mut dyn Sink<'_>,
    center: egui::Pos2,
    index: usize,
    size: f32,
    fill: Color32,
) -> bool {
    let icon = c.style.get("handleIconShape");
    if icon.is_null() {
        return false;
    }
    let [r, g, b, _] = fill.to_srgba_unmultiplied();
    let (x, y) = (f64::from(center.x), f64::from(center.y));
    let args = termchart::shape::ShapeArgs {
        part: "handle",
        x,
        y,
        center: (x, y),
        radius: f64::from(size),
        value: if index == 0 { c.window.0 } else { c.window.1 },
        label: if index == 0 { "start" } else { "end" }.to_string(),
        color: Rgb(r, g, b),
        bounds: (
            x - f64::from(size),
            y - f64::from(size),
            2.0 * f64::from(size),
            2.0 * f64::from(size),
        ),
        cell_px: (1.0, 1.0),
        ..Default::default()
    };
    if let Some(name) = icon.str()
        && termchart::shape::registered("", name).is_none()
    {
        crate::shape::symbol(canvas, name, center, size / 2.0, fill, 1.0);
        return true;
    }
    let Some((tree, from_fn)) = termchart::shape::resolve(icon, "", &args) else {
        return false;
    };
    let m = if from_fn {
        termchart::shape::Affine::default()
    } else {
        termchart::shape::Affine::translate(x, y)
    };
    crate::gtree::paint_tree(canvas, &tree, m, fill);
    true
}

fn paint_slider(c: &Comp, canvas: &mut dyn Sink<'_>) {
    let st = &c.style;
    let size = num(st, "trackSize", 16.0) as f32;
    let track = slider_track(c, size);
    let track_fill = style_color(
        st,
        "trackFill",
        &["trackFillOpacity"],
        Rgb(0x41, 0x61, 0x80),
    )
    .unwrap_or(Color32::TRANSPARENT)
    .gamma_multiply(0.05);
    canvas.rect(track, [0.0; 4], Some(track_fill), None);
    // 缩略折线（G2 sparkline）。
    if c.side.horizontal() {
        let spark_color = sel_color(st).gamma_multiply(2.5);
        for series in &c.spark {
            let n = series.len().max(2);
            let pts: Vec<egui::Pos2> = series
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    pos2(
                        track.min.x + track.width() * i as f32 / (n - 1) as f32,
                        track.max.y - 1.0 - (track.height() - 2.0) * v,
                    )
                })
                .collect();
            canvas.stroke(&pts, false, &LineStyle::solid(1.0, spark_color));
        }
    }
    let sel = window_rect(c, track);
    let sel_fill = style_color(
        st,
        "selectionFill",
        &["selectionFillOpacity"],
        Rgb(0x17, 0x83, 0xFF),
    )
    .unwrap_or(Color32::TRANSPARENT);
    canvas.rect(sel, [0.0; 4], Some(sel_fill), None);
    // 手柄：圆角小矩形 + 两道竖纹。
    let icon = num(st, "handleIconSize", 10.0) as f32;
    let fill = style_color(
        st,
        "handleIconFill",
        &["handleIconFillOpacity"],
        Rgb(0xf7, 0xf7, 0xf7),
    )
    .unwrap_or(Color32::WHITE);
    let stroke = style_color(st, "handleIconStroke", &["handleIconStrokeOpacity"], BLACK)
        .unwrap_or(Color32::GRAY);
    let horizontal = c.side.horizontal();
    let ends = if horizontal {
        [
            pos2(sel.min.x, sel.center().y),
            pos2(sel.max.x, sel.center().y),
        ]
    } else if vertical_low_at_bottom(c) {
        [
            pos2(sel.center().x, sel.max.y),
            pos2(sel.center().x, sel.min.y),
        ]
    } else {
        [
            pos2(sel.center().x, sel.min.y),
            pos2(sel.center().x, sel.max.y),
        ]
    };
    let lc = style_color(st, "handleLabelFill", &["handleLabelFillOpacity"], BLACK)
        .unwrap_or(Color32::GRAY);
    for (i, p) in ends.iter().enumerate() {
        let r = if horizontal {
            Rect::from_center_size(*p, vec2(icon, icon * 2.4))
        } else {
            Rect::from_center_size(*p, vec2(icon * 2.4, icon))
        };
        if paint_handle_icon(c, canvas, *p, i, icon, fill) {
            // 自定义手柄图形（handleIconShape）。
        } else {
            canvas.rect(r, [2.0; 4], Some(fill), Some((1.0, stroke)));
        }
        if st.get("handleIconShape").is_null() {
            for d in [-1.5, 1.5] {
                // 横向手柄两道竖纹；竖向手柄转 90°，两道横纹。
                let (a, b) = if horizontal {
                    (
                        pos2(p.x + d, p.y - icon * 0.5),
                        pos2(p.x + d, p.y + icon * 0.5),
                    )
                } else {
                    (
                        pos2(p.x - icon * 0.5, p.y + d),
                        pos2(p.x + icon * 0.5, p.y + d),
                    )
                };
                canvas.line(a, b, &LineStyle::solid(1.0, stroke));
            }
        }
        if let Some((a, b)) = &c.handle_labels
            && st.get("handleLabel").bool() != Some(false)
            && !horizontal
        {
            // 竖向 slider（G2 同样画）：文字顺时针转 90°，沿轨道放在手柄外侧（窗口外）；外侧
            // 到轨道端头放不下时翻到内侧（窗口里）。G2 的手柄文字也是这个规则。
            let text = if i == 0 { a } else { b };
            let len = Measure {
                fonts: canvas.fonts(),
                metrics: canvas.metrics(),
            }
            .width(text, 12.0, false);
            let gap = icon / 2.0 + 4.0;
            // 外侧：起点手柄（i == 0）在下端时朝下，否则朝上；终点手柄相反。
            let out_down = (i == 0) == vertical_low_at_bottom(c);
            let room = if out_down {
                track.max.y - p.y
            } else {
                p.y - track.min.y
            };
            let outside = room >= gap + len;
            let down = out_down == outside;
            let (anchor, off) = if down {
                (vec2(0.0, 0.5), gap)
            } else {
                (vec2(1.0, 0.5), -gap)
            };
            canvas.text(
                text,
                pos2(p.x, p.y + off),
                12.0,
                lc,
                anchor,
                std::f32::consts::FRAC_PI_2,
                false,
            );
        }
        if let Some((a, b)) = &c.handle_labels {
            let text = if i == 0 { a } else { b };
            if st.get("handleLabel").bool() != Some(false) && horizontal {
                // 与竖向相同：放在手柄外侧，外侧到轨道端头放不下时翻进窗口里（G2 的规则；
                // 否则起点的值伸出轨道、压到左边的坐标轴区域）。
                let len = Measure {
                    fonts: canvas.fonts(),
                    metrics: canvas.metrics(),
                }
                .width(text, 12.0, false);
                let gap = icon / 2.0 + 4.0;
                let room = if i == 0 {
                    p.x - track.min.x
                } else {
                    track.max.x - p.x
                };
                let left = (i == 0) == (room >= gap + len);
                let (anchor, off) = if left {
                    (vec2(1.0, 0.5), -gap)
                } else {
                    (vec2(0.0, 0.5), gap)
                };
                canvas.text(text, pos2(p.x + off, p.y), 12.0, lc, anchor, 0.0, false);
            }
        }
    }
}

fn sel_color(st: &Opt) -> Color32 {
    style_color(
        st,
        "selectionFill",
        &["selectionFillOpacity"],
        Rgb(0x17, 0x83, 0xFF),
    )
    .unwrap_or(Color32::TRANSPARENT)
}

fn paint_scrollbar(c: &Comp, canvas: &mut dyn Sink<'_>) {
    let st = &c.style;
    let size = num(st, "trackSize", 6.0) as f32;
    let track = slider_track(c, size);
    let tf = style_color(
        st,
        "trackFill",
        &["trackFillOpacity"],
        Rgb(0xe5, 0xe5, 0xe5),
    )
    .unwrap_or(Color32::TRANSPARENT);
    canvas.rect(track, [size / 2.0; 4], Some(tf), None);
    let thumb = window_rect(c, track);
    let fill =
        style_color(st, "thumbFill", &["thumbFillOpacity"], Rgb(0, 0, 0)).unwrap_or(Color32::GRAY);
    canvas.rect(thumb, [size / 2.0; 4], Some(fill), None);
}

/// 背景色（主题 viewFill）：浅色主题透明，深色主题 #141414。
pub fn background(plan: &Plan) -> Option<Color32> {
    plan.views.first().and_then(|v| v.view_fill)
}

/// 颜色辅助：G2 主题文字色。
pub fn text_color(theme: &Opt) -> Color32 {
    theme
        .get("axis")
        .get("labelFill")
        .str()
        .and_then(Rgb::parse)
        .map_or(Color32::BLACK, |c| theme::rgba(c, 1.0))
}
