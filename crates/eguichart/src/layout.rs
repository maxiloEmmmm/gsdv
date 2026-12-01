//! 像素布局：移植 G2 `runtime/layout.ts`（`computeLayout`、`computePadding`、`placeComponents`）与
//! `runtime/component.ts`（组件推断与尺寸）。数据、比例尺推断、mark 几何、视觉映射全部来自
//! termchart 的共享核心（`Prepared`、`build_elements`）。
//!
//! 移植自 AntV G2 v5（MIT）。

use crate::plan::*;
use crate::text::{Fonts, Measure, TextMetrics};
use crate::theme::{self, num, sub};
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;
use termchart::coord::{CoordKind, Coordinate};
use termchart::data::Value;
use termchart::layout as tl;
use termchart::model::{Element, MarkPrep, Prepared, ViewPrep};
use termchart::opts::Opt;
use termchart::scale::{Domain, Kind, Scale, TickPolicy, is_position};
use termchart::state::ChartState;
use vizcomp::legend::Justify;
use vizcomp::place::{self, Group};

/// 布局参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOptions {
    /// 文字框度量。
    pub metrics: TextMetrics,
    /// 每个逻辑像素对应的物理像素数（egui 的 ppp，默认 1）。折线 / 面积的 M4 降采样按物理像素列
    /// 分桶，高分屏上不丢细节。[`crate::Chart`] 绘制和构建场景时按当次的 ppp 设置。
    pub pixel_ratio: f32,
    /// 列式快路径的最少行数（point mark 行数达到它、且适用时不逐行建 `Element`，见
    /// [`crate::plan::ColumnMark`]）；默认 [`termchart::layout::COLUMNS_MIN_ROWS`]，测试可以调低。
    pub columns_min: usize,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions {
            metrics: TextMetrics::default(),
            pixel_ratio: 1.0,
            columns_min: tl::COLUMNS_MIN_ROWS,
        }
    }
}

/// 布局全部视图。
pub fn layout(
    prep: &Prepared,
    size: Vec2,
    state: &ChartState,
    fonts: &dyn Fonts,
    options: &LayoutOptions,
) -> Plan {
    let m = Measure {
        fonts,
        metrics: options.metrics,
    };
    let ratio = f64::from(options.pixel_ratio);
    let mut plan = Plan {
        size,
        views: Vec::new(),
        elements: Vec::new(),
        marks: Vec::new(),
        series_values: HashMap::new(),
        styles: Vec::new(),
        themes: Vec::new(),
        index: None,
        columns: Vec::new(),
        last_pick: Default::default(),
    };
    // 分面格子的区域（框架视图布局后得到）。
    let mut cells: HashMap<usize, Rect> = HashMap::new();
    // 已布局的分面格子：（分组，列，行）→ 格子区域。嵌套分面的框架放进外层那一格。
    let mut parent_cells: HashMap<(i64, i64, i64), Rect> = HashMap::new();
    for (vi, view) in prep.views.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(
                (view.area.x * f64::from(size.x)) as f32,
                (view.area.y * f64::from(size.y)) as f32,
            ),
            vec2(
                (view.area.w * f64::from(size.x)) as f32,
                (view.area.h * f64::from(size.y)) as f32,
            ),
        );
        // facetCircle 的分面：放进最近的外圈视图（已布局）里对应扇形的内切圆。
        let circle_cell = view.opts.get("_facetCircle").as_obj().and_then(|_| {
            let frame = prep.views[..vi]
                .iter()
                .rposition(|v| v.opts.get("_facetCircleFrame").bool() == Some(true))?;
            crate::facet::circle_cell(view, &plan.views.get(frame)?.coord)
        });
        let vp = if let Some(cell) = circle_cell {
            layout_view(
                vi,
                &crate::facet::cell_view(view),
                cell,
                state,
                &m,
                &mut plan,
                (ratio, options.columns_min),
            )
        } else if let Some(g) = view.opts.get("_facetFrame").num() {
            // 分面框架：加上分面坐标轴，按它的绘图区排出各格。
            let members: Vec<(usize, &ViewPrep)> = prep
                .views
                .iter()
                .enumerate()
                .skip(vi + 1)
                .filter(|(_, v)| v.opts.at("_facet.group").num() == Some(g))
                .collect();
            let refs: Vec<&ViewPrep> = members.iter().map(|(_, v)| *v).collect();
            // 嵌套分面（G2 把子 facetRect 当成外层格子的子视图：x / y / 宽高取那一格，
            // margin 0、绘图区占满格子）：放进外层那一格，而不是 prepare 给的等分区域——外层
            // shareSize 时格子不等大。
            let parent =
                facet_key(view.opts.get("_facetParent")).and_then(|k| parent_cells.get(&k));
            let fv = match parent {
                Some(_) => crate::facet::frame_view(&crate::facet::nested_frame(view), &refs),
                None => crate::facet::frame_view(view, &refs),
            };
            let vp = layout_view(
                vi,
                &fv,
                parent.copied().unwrap_or(rect),
                state,
                &m,
                &mut plan,
                (ratio, options.columns_min),
            );
            cells.extend(crate::facet::cell_rects(&members, vp.plot));
            vp
        } else if let Some(cell) = cells.remove(&vi) {
            if let Some(k) = facet_key(view.opts.get("_facet")) {
                parent_cells.insert(k, cell);
            }
            let cv = crate::facet::cell_view(view);
            let mut vp = layout_view(
                vi,
                &cv,
                cell,
                state,
                &m,
                &mut plan,
                (ratio, options.columns_min),
            );
            if view.opts.get("frame").bool() != Some(false)
                && vp.marks.iter().any(|r| !r.is_empty())
            {
                vp.frame = Some(vp.inner);
            }
            vp
        } else {
            layout_view(
                vi,
                view,
                rect,
                state,
                &m,
                &mut plan,
                (ratio, options.columns_min),
            )
        };
        plan.views.push(vp);
        plan.themes.push(view.theme.clone());
        plan.marks.push(
            view.marks
                .iter()
                .map(|mk| (mk.mark.clone(), mk.state.opts.clone(), mk.kind.clone()))
                .collect(),
        );
    }
    // 大图：建拾取索引（与布局在同一线程，后台构建场景时就在后台）。
    if plan.item_count() > crate::index::MIN_ELEMENTS {
        plan.index = Some(Arc::new(crate::index::SpatialIndex::build(&plan)));
    }
    plan
}

/// 分面格子的键（分组，列，行），取自 `_facet` / `_facetParent`；缺字段时 `None`。
/// `{group: 0, col: 1, row: 2}` -> `Some((0, 1, 2))`，`Null` -> `None`。
fn facet_key(o: &Opt) -> Option<(i64, i64, i64)> {
    Some((
        o.get("group").num()? as i64,
        o.get("col").num()? as i64,
        o.get("row").num()? as i64,
    ))
}

/// 视图的四边：（左、右、上、下）。`None` 表示 `auto`。
#[derive(Debug, Clone, Copy)]
struct Sides<T> {
    left: T,
    right: T,
    top: T,
    bottom: T,
}

fn is_continuous_legend_scale(k: Kind) -> bool {
    matches!(
        k,
        Kind::Linear | Kind::Log | Kind::Pow | Kind::Sqrt | Kind::Time | Kind::Sequential
    )
}

fn is_distribution(k: Kind) -> bool {
    matches!(k, Kind::Quantize | Kind::Quantile | Kind::Threshold)
}

#[allow(clippy::too_many_lines)]
fn layout_view(
    vi: usize,
    view: &ViewPrep,
    rect: Rect,
    state: &ChartState,
    m: &Measure<'_>,
    plan: &mut Plan,
    (pixel_ratio, columns_min): (f64, usize),
) -> ViewPlan {
    let spec_theme = view.opts.get("theme");
    let theme_name = spec_theme
        .get("type")
        .str()
        .or_else(|| spec_theme.str())
        .unwrap_or(&view.theme.name);
    let theme = theme::view_theme(theme_name, view.theme.background, spec_theme);
    let coord_opts = view.opts.get("coordinate");
    let (_, kind) = termchart::coord::parse(coord_opts);

    // ---- 比例尺（位置比例尺先按刻度数实例化，测量坐标轴用）----
    let category = |n: usize| -> Vec<termchart::color::Rgb> { view.theme.categorical(n).to_vec() };
    let mut scale_by_name: HashMap<Arc<str>, usize> = HashMap::new();
    for mk in &view.marks {
        for (name, i) in &mk.scale_of {
            scale_by_name.entry(name.clone()).or_insert(*i);
        }
    }
    let viewport = |view: &ViewPrep, state: &ChartState, vi: usize, ch: &str| {
        tl::viewport(view, state, vi, ch)
    };
    let adaptive = tl::adaptive_y_domain(view, state, vi, &viewport);
    let mut scales: Vec<Scale> = view
        .scales
        .iter()
        .enumerate()
        .map(|(si, d)| {
            let n = match &d.domain {
                Domain::Cat(c) => c.len(),
                _ => 10,
            };
            let mut desc_owned;
            let mut desc = d;
            // G2 `style.columnWidthRatio`（interval）= `scale.x.padding: 1 - ratio`（option-preprocess）。
            if &*d.key == "x"
                && d.kind == Kind::Band
                && let Some(r) = view.marks.iter().find_map(|mk| {
                    (&*mk.kind == "interval")
                        .then(|| mk.state.opts.at("style.columnWidthRatio").num())
                        .flatten()
                })
            {
                desc_owned = d.clone();
                desc_owned.opts.obj_mut().set("padding", Opt::from(1.0 - r));
                desc = &desc_owned;
            }
            if let Some((yi, lo, hi)) = adaptive
                && yi == si
            {
                desc_owned = d.clone();
                desc_owned.domain = Domain::Num(lo, hi);
                desc = &desc_owned;
            }
            let tick_count = if is_position(&d.name) {
                axis_tick_count(view, &d.key)
            } else {
                None
            };
            let mut s = desc.instantiate_policy(&category(n), tick_count, TickPolicy::G2);
            if is_position(&d.name) {
                let ch = if d.name.starts_with('x') { "x" } else { "y" };
                // 独立比例尺各有 slider 时（见 `termchart::layout::widget_scales`），共用的视口窗口也作用于它们，
                // 否则拖动它们的 slider 只缩放主比例尺。
                let own = || {
                    tl::widget_scales(view, "slider", ch)
                        .iter()
                        .chain(&tl::widget_scales(view, "scrollbar", ch))
                        .any(|(i, _)| *i == si)
                };
                if (&*d.key == ch || own())
                    && let Some(w) = tl::viewport(view, state, vi, ch)
                {
                    s.window(w.0, w.1);
                }
            }
            s
        })
        .collect();

    // ---- 组件推断（G2 inferComponent）----
    let mut comps = infer_components(view, &scales, kind, &theme, state, vi);
    if theme.get("axisLabelEdgeFit").bool() == Some(true) {
        for c in comps.iter_mut().filter(|c| c.kind == CompKind::Axis) {
            c.label_edge_fit = true;
        }
    }

    // ---- computeLayout ----
    let vo = &view.opts;
    let margin_all = vo
        .get("margin")
        .num()
        .unwrap_or(num(&theme, "margin", 16.0));
    let margin = Sides {
        left: vo.get("marginLeft").num().unwrap_or(margin_all) as f32,
        right: vo.get("marginRight").num().unwrap_or(margin_all) as f32,
        top: vo.get("marginTop").num().unwrap_or(margin_all) as f32,
        bottom: vo.get("marginBottom").num().unwrap_or(margin_all) as f32,
    };
    // G2 的 `padding` 只认数字（或 'auto'）：数组形式（termchart 的扩展，终端照用）在 G2 里按自动留白算，
    // 只有分边的 `paddingLeft` 等生效。
    let g2_pad = |side: usize| {
        if matches!(vo.get("padding"), Opt::Arr(_))
            && vo
                .get(["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"][side])
                .is_null()
        {
            None
        } else {
            termchart::layout::side_padding(vo, side).map(|v| v as f32)
        }
    };
    let padding: Sides<Option<f32>> = Sides {
        left: g2_pad(3),
        right: g2_pad(1),
        top: g2_pad(0),
        bottom: g2_pad(2),
    };
    let (width, height) = (rect.width(), rect.height());
    // 极坐标：按圆弧标签算 inset（G2 computeInset）。雷达图不留：G2 只对 `polar` / `radial` 坐标系
    // 算（它的 `isRadarOptions` 其实是 `isRadial`），雷达图的半径占满绘图区，轴标题伸进留白。
    let inset_auto = if kind.polar && !kind.radar {
        polar_inset(&comps, &scales, m)
    } else {
        None
    };
    let inset_all = vo.get("inset").num().map(|v| v as f32);
    let inset = Sides {
        left: vo
            .get("insetLeft")
            .num()
            .map(|v| v as f32)
            .or(inset_all)
            .or(inset_auto.map(|i| i.0))
            .unwrap_or(0.0),
        right: vo
            .get("insetRight")
            .num()
            .map(|v| v as f32)
            .or(inset_all)
            .or(inset_auto.map(|i| i.0))
            .unwrap_or(0.0),
        top: vo
            .get("insetTop")
            .num()
            .map(|v| v as f32)
            .or(inset_all)
            .or(inset_auto.map(|i| i.0 + i.1))
            .unwrap_or(0.0),
        bottom: vo
            .get("insetBottom")
            .num()
            .map(|v| v as f32)
            .or(inset_all)
            .or(inset_auto.map(|i| i.0))
            .unwrap_or(0.0),
    };
    let rough = |p: Option<f32>| p.unwrap_or(20.0);
    let (rpt, rpb) = (rough(padding.top), rough(padding.bottom));
    // G2 的 axisX / axisY / legends 是组合（视图里没有 mark），不参与“内容区至少 1/4”的收缩。
    let has_marks = view
        .marks
        .iter()
        .any(|m| m.state.opts.get("__component").is_null());
    let clamp = |view_size: f32, a: Option<f32>, b: Option<f32>, a0: f32, b0: f32| -> (f32, f32) {
        const MIN: f32 = 0.25;
        if !has_marks {
            return (a0, b0);
        }
        let content = view_size - a0 - b0;
        if content - view_size * MIN > 0.0 {
            return (a0, b0);
        }
        let shrink = view_size * (1.0 - MIN);
        let total = (a0 + b0).max(1e-6);
        (
            if a.is_none() { shrink * a0 / total } else { a0 },
            if b.is_none() { shrink * b0 / total } else { b0 },
        )
    };
    let (pl0, pr0) = compute_padding(
        &mut comps,
        height - rpt - rpb,
        (rpt + margin.top, rpb + margin.bottom),
        [Side::Left, Side::Right],
        [padding.left, padding.right],
        &scales,
        view,
        m,
    );
    let view_w = width - margin.left - margin.right;
    // 分面格子：组件按 auto 量尺寸（G2 里格子坐标轴的大小照常计算），但绘图区占满格子（padding 0）。
    let facet_cell = vo.get("_facetCell").bool() == Some(true);
    let (mut pl, mut pr) = if facet_cell {
        (0.0, 0.0)
    } else {
        clamp(view_w, padding.left, padding.right, pl0, pr0)
    };
    let mut iw = view_w - pl - pr;
    let (pb0, pt0) = compute_padding(
        &mut comps,
        iw,
        (pl + margin.left, pr + margin.right),
        [Side::Bottom, Side::Top],
        [padding.bottom, padding.top],
        &scales,
        view,
        m,
    );
    let view_h = height - margin.top - margin.bottom;
    let (pb, pt) = if facet_cell {
        (0.0, 0.0)
    } else {
        clamp(view_h, padding.bottom, padding.top, pb0, pt0)
    };
    let ih = view_h - pb - pt;
    // 显式 padding 时横轴首尾标签超出则扩边（G2 computeLayout 末尾）。
    if let Some(ax) = comps
        .iter()
        .find(|c| c.kind == CompKind::Axis && c.side == Side::Bottom && c.label_rotate == 0.0)
        && !kind.transposed
        && (padding.left.is_some() || padding.right.is_some())
        && let Some(&si) = ax.scales.first()
        // 时间轴不扩：G2 量的是 Date 对象（不是刻度文字），结果不扩边；这里的定义域是毫秒数，
        // 量 `1335830400000` 这样的数字串会平白在右边多留 ~27px（aaplLineSlider*）。
        && !(view.scales.get(si).is_some_and(|d| d.temporal) || scales[si].kind == Kind::Time)
    {
        let s = &scales[si];
        let domain: Vec<Value> = if s.is_discrete() {
            s.cats.clone()
        } else {
            vec![Value::Num(s.d0), Value::Num(s.d1)]
        };
        let fs = num(&ax.style, "labelFontSize", 12.0) as f32;
        let default_left = margin.left == 16.0 && padding.left.is_none();
        let default_right = margin.right == 16.0 && padding.right.is_none();
        if let (Some(first), Some(last)) = (domain.first(), domain.last()) {
            if default_left {
                let w = m.width(&first.to_string(), fs, false);
                let diff = w / 2.0 - margin.left - pl;
                if diff > 0.0 {
                    iw -= diff;
                    pl += w / 2.0 - margin.left;
                }
            }
            if default_right {
                let w = m.width(&last.to_string(), fs, false);
                let diff = w / 2.0 - margin.right - pr;
                if diff > 0.0 {
                    iw -= diff;
                    pr += w / 2.0 - margin.right;
                }
            }
        }
    }
    if !kind.transposed && !facet_cell {
        fit_edge_labels(
            &comps,
            [padding.left.is_none(), padding.right.is_none()],
            (margin.left, margin.right),
            &mut pl,
            &mut pr,
            &mut iw,
        );
    }
    let main = Rect::from_min_size(
        rect.min + vec2(margin.left, margin.top),
        vec2(view_w.max(0.0), view_h.max(0.0)),
    );
    let inner = Rect::from_min_size(
        rect.min + vec2(margin.left + pl, margin.top + pt),
        vec2(iw.max(0.0), ih.max(0.0)),
    );
    let plot = Rect::from_min_max(
        inner.min + vec2(inset.left, inset.top),
        inner.max - vec2(inset.right, inset.bottom),
    );
    let (mut coord, kind) = Coordinate::new(
        coord_opts,
        f64::from(plot.min.x),
        f64::from(plot.min.y),
        f64::from(plot.width().max(0.0)),
        f64::from(plot.height().max(0.0)),
        1.0,
    );
    coord.fit_full_circle();

    // ---- 放置组件（G2 placeComponents）----
    place_components(
        &mut comps,
        rect,
        Sides {
            left: pl + margin.left,
            right: pr + margin.right,
            top: pt + margin.top,
            bottom: pb + margin.bottom,
        },
        margin,
        inner,
        plot,
    );
    for c in &mut comps {
        finish_component(c, view, &scales, &coord, kind, plot, &theme, m, state, vi);
    }

    // ---- 图元 ----
    let mut mark_ranges = Vec::new();
    let mut labels = Vec::new();
    let columns_ok = !kind.polar && columns_interaction_ok(&view.opts);
    for (mi, mk) in view.marks.iter().enumerate() {
        let start = plan.elements.len() as u32;
        let options = tl::ElementOptions {
            pixel: true,
            pixel_ratio,
        };
        if columns_ok
            && mk.state.index.len() >= columns_min
            && let Some(cols) =
                tl::build_columns(vi, mi, view, mk, &scales, &coord, kind, state, options)
            && !cols
                .classes
                .iter()
                .any(|e| crate::shape::has_custom(e, &mk.kind))
        {
            push_columns(plan, vi, mi, view, mk, cols, &theme);
            mark_ranges.push(start..start);
            continue;
        }
        tl::build_elements_with(
            vi,
            mi,
            view,
            mk,
            &scales,
            &coord,
            kind,
            state,
            &mut plan.elements,
            &mut plan.series_values,
            tl::ElementOptions {
                pixel: true,
                pixel_ratio,
            },
        );
        let end = plan.elements.len() as u32;
        g2_hollow_points(mk, &mut plan.elements[start as usize..end as usize]);
        mark_ranges.push(start..end);
        let styles = crate::style::resolve(
            mk,
            &mk.kind,
            &plan.elements[start as usize..end as usize],
            &theme,
        );
        plan.styles.extend(styles);
        crate::label::place(
            view,
            mk,
            &scales,
            &coord,
            kind,
            &plan.elements[start as usize..end as usize],
            &theme,
            m,
            &mut labels,
        );
    }
    crate::label::transforms(
        view,
        &mut labels,
        &plan.elements,
        rect,
        inner,
        kind.polar,
        m,
    );
    // 比例尺 map 结果用到的通道名。
    let _ = &mut scales;
    // G2 视图的四层区域背景：view（整个）、plot（去掉 margin）、main（去掉 padding）、content（去掉 inset）。
    // 选项在 `viewStyle` 里或视图顶层（`viewFill` 等），再看主题的 `view`，view 默认取主题。
    let fill_of = |k: &str| -> Option<egui::Color32> {
        let s = view
            .opts
            .at("viewStyle")
            .get(k)
            .str()
            .or_else(|| view.opts.get(k).str())
            .or_else(|| view.opts.at("style").get(k).str())
            // 主题树的 `view`（G2 `theme.view.viewFill` 等，例如示例 style/theme/dark）。
            .or_else(|| theme.at("view").get(k).str())
            .or_else(|| {
                (k == "viewFill")
                    .then(|| theme.get("viewFill").str())
                    .flatten()
            })?;
        let ok = format!("{k}Opacity");
        let op = view
            .opts
            .at("viewStyle")
            .get(&ok)
            .num()
            .or_else(|| view.opts.at("style").get(&ok).num())
            .unwrap_or(1.0);
        termchart::color::Rgb::parse(s).map(|c| theme::color(Some(s), op, c))
    };
    let fills = [
        fill_of("viewFill").map(|c| (rect, c)),
        fill_of("plotFill").map(|c| (main, c)),
        fill_of("mainFill").map(|c| (inner, c)),
        fill_of("contentFill").map(|c| (plot, c)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    let view_fill = fill_of("viewFill");
    // slider / scrollbar 窗口外的数据：G2 按窗口过滤数据，这里保留相邻点保证连续，所以裁到绘图区。
    let clip = view.opts.get("clip").bool() == Some(true)
        || comps.iter().any(|c| {
            matches!(c.kind, CompKind::Slider | CompKind::Scrollbar)
                && (c.window.0 > 1e-9 || c.window.1 < 1.0 - 1e-9)
        });
    ViewPlan {
        rect,
        main,
        inner,
        plot,
        coord,
        kind,
        scales,
        scale_by_name,
        marks: mark_ranges,
        comps,
        labels,
        theme,
        view_fill,
        fills,
        frame: (view.opts.get("frame").bool() == Some(true)).then_some(inner),
        clip,
    }
}

/// G2 point 的 defaultShape 是 `hollow`（终端默认实心点，形状没写时这里按 G2 改回空心）。
fn g2_hollow_points(mk: &MarkPrep, elements: &mut [Element]) {
    if &*mk.kind == "point"
        && mk.state.channel("shape").is_none()
        && mk.state.opts.at("style.shape").is_null()
        && mk.state.opts.get("shape").is_null()
    {
        let hollow: Arc<str> = Arc::from("hollow");
        for el in elements {
            if &*el.shape == "point" {
                el.shape = hollow.clone();
            }
        }
    }
}

/// 视图的交互允许列式快路径：按颜色 / x 分组的高亮与选中、框选高亮要遍历全部图元的 key，
/// 这些交互开着时大 mark 仍逐行建 `Element`。
fn columns_interaction_ok(opts: &Opt) -> bool {
    let inter = opts.get("interaction");
    ![
        "elementHighlightByColor",
        "elementHighlightByX",
        "elementSelectByColor",
        "elementSelectByX",
    ]
    .iter()
    .any(|k| {
        let v = inter.get(k);
        !v.is_null() && !v.is_false()
    })
}

/// 登记一个列式 mark：代表图元按 G2 改空心、按视觉类求样式。
fn push_columns(
    plan: &mut Plan,
    vi: usize,
    mi: usize,
    view: &ViewPrep,
    mk: &MarkPrep,
    mut cols: termchart::model::Columns,
    theme: &Opt,
) {
    g2_hollow_points(mk, &mut cols.classes);
    let styles = crate::style::resolve(mk, &mk.kind, &cols.classes, theme);
    let first = plan.columns.iter().map(|c| c.cols.len() as u32).sum();
    let source_view = ViewPrep {
        marks: Vec::new(),
        ..view.clone()
    };
    let mut source_mark = mk.clone();
    source_mark.state.index = Vec::new();
    plan.columns.push(crate::plan::ColumnMark {
        view: vi,
        mark: mi,
        first,
        cols,
        styles,
        source: Arc::new((source_view, source_mark)),
    });
}

/// 坐标轴选项里的 `tickCount`（G2 `createScale` 里坐标轴的 tickCount 优先于比例尺）。
fn axis_tick_count(view: &ViewPrep, key: &str) -> Option<usize> {
    tl::main_guides(view, key)
        .iter()
        .find_map(|o| o.get("tickCount").num())
        .map(termchart::ticks::tick_count)
}

/// 坐标轴的主题样式：`axis` ⊕ `axis{Side}` ⊕ 用户选项（G2 `styleOf`）。
fn axis_style(theme: &Opt, side: Side, user: &Opt) -> Opt {
    let mut s = theme.get("axis").clone();
    let key = match side {
        Side::Top => "axisTop",
        Side::Bottom => "axisBottom",
        Side::Left => "axisLeft",
        Side::Right => "axisRight",
        Side::Center => "axisLinear",
        Side::Inner | Side::Outer => "axisArc",
    };
    s.merge(theme.get(key));
    // G2 inferArcStyle：圆弧轴外侧标签平行于切线、内侧垂直（覆盖主题的 horizontal，用户可再改）。
    match side {
        Side::Outer => s.obj_mut().set("labelAlign", Opt::from("parallel")),
        Side::Inner => s.obj_mut().set("labelAlign", Opt::from("perpendicular")),
        _ => {}
    }
    if user.as_obj().is_some() {
        theme::deep_mix(&mut s, user);
        // G2 axis 的 `style` 子对象等价于顶层键。
        let style = user.get("style").clone();
        if style.as_obj().is_some() {
            theme::deep_mix(&mut s, &style);
        }
    }
    s
}

/// G2 inferComponent：标题、slider / scrollbar、图例、坐标轴。
#[allow(clippy::too_many_lines)]
fn infer_components(
    view: &ViewPrep,
    scales: &[Scale],
    kind: CoordKind,
    theme: &Opt,
    state: &ChartState,
    vi: usize,
) -> Vec<Comp> {
    let mut comps = Vec::new();
    // slider / scrollbar。
    if !kind.polar {
        for channel in ["x", "y"] {
            for (name, ck) in [
                ("slider", CompKind::Slider),
                ("scrollbar", CompKind::Scrollbar),
            ] {
                let Some(o) = tl::widget_opts(view, name, channel) else {
                    continue;
                };
                // G2 把 slider / scrollbar 挂在比例尺上（addGuideToScale）：独立比例尺各有一个；
                // 否则整个视图一个，挂在主比例尺上。
                let mut per_scale = tl::widget_scales(view, name, channel);
                if per_scale.is_empty() {
                    per_scale = view
                        .scales
                        .iter()
                        .position(|s| &*s.key == channel)
                        .map(|i| (i, o.clone()))
                        .into_iter()
                        .collect();
                    if per_scale.is_empty() {
                        per_scale.push((usize::MAX, o.clone()));
                    }
                }
                for (si, o) in per_scale {
                    let vertical = (channel == "x") == kind.transposed;
                    let default_side = if vertical { Side::Left } else { Side::Bottom };
                    let side = o
                        .get("position")
                        .str()
                        .and_then(Side::parse)
                        .unwrap_or(default_side);
                    let mut style = theme.get(name).clone();
                    style.merge(&o);
                    let mut c = Comp::new(ck, side, 1.0, 12.0, style);
                    c.channel = channel;
                    c.window = tl::viewport(view, state, vi, channel).unwrap_or((0.0, 1.0));
                    if si != usize::MAX {
                        c.scales.push(si);
                    }
                    comps.push(c);
                }
            }
        }
    }
    // 标题。
    let title = view.opts.get("title");
    let title_text = match title {
        Opt::Str(s) => Some((s.to_string(), None)),
        Opt::Obj(_) => title
            .get("title")
            .str()
            .or_else(|| title.get("text").str())
            .map(|t| {
                (
                    t.to_string(),
                    title.get("subtitle").str().map(str::to_string),
                )
            }),
        _ => None,
    };
    if let Some((t, subtitle)) = title_text {
        let mut style = theme.get("title").clone();
        if title.as_obj().is_some() {
            style.merge(title);
        }
        let mut c = Comp::new(CompKind::Title, Side::Top, 2.0, 20.0, style);
        c.title = Some(t);
        c.handle_labels = subtitle.map(|s| (s, String::new()));
        comps.push(c);
    }
    // 图例：按字段合并 color / shape / size / opacity（G2 inferLegendComponentType）。
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (si, desc) in view.scales.iter().enumerate() {
        if !matches!(&*desc.name, "color" | "shape" | "size" | "opacity") {
            continue;
        }
        if matches!(desc.kind, Kind::Identity) {
            continue;
        }
        if desc.kind == Kind::Constant && &*desc.name == "size" {
            continue;
        }
        let empty = match &desc.domain {
            Domain::Empty => true,
            Domain::Cat(c) => c.is_empty(),
            Domain::Sorted(v) => v.is_empty(),
            Domain::Num(a, b) => !(a.is_finite() && b.is_finite()),
        };
        if empty && desc.opts.get("domain").arr().is_empty() {
            continue;
        }
        let key = if desc.fields.is_empty() {
            format!("#{si}")
        } else {
            desc.fields
                .iter()
                .map(|f| f.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(si),
            None => groups.push((key, vec![si])),
        }
    }
    for (_, members) in groups {
        let primary = members
            .iter()
            .copied()
            .find(|&i| &*view.scales[i].name == "color")
            .unwrap_or(members[0]);
        let desc = &view.scales[primary];
        if desc.kind == Kind::Constant {
            continue;
        }
        let Some(lo) = tl::legend_opts(view, &desc.key) else {
            continue;
        };
        let discrete = members.iter().all(|&i| {
            let k = view.scales[i].kind;
            k.is_discrete() && !is_distribution(k) || k == Kind::Constant
        });
        let has_color = members.iter().any(|&i| &*view.scales[i].name == "color");
        let has_size = members.iter().any(|&i| &*view.scales[i].name == "size");
        let ck = if discrete {
            CompKind::LegendCategory
        } else if has_color && is_distribution(scales[primary].kind) {
            CompKind::LegendBlock
        } else if has_size && !has_color {
            CompKind::LegendSize
        } else if (has_color || &*desc.name == "opacity")
            && is_continuous_legend_scale(scales[primary].kind)
        {
            // G2 LEGEND_INFER_STRATEGIES：连续颜色，或只有连续透明度（`[['opacity', 'continuous']]`）。
            CompKind::LegendContinuous
        } else {
            continue;
        };
        let side = lo
            .get("position")
            .str()
            .and_then(Side::parse)
            .unwrap_or(Side::Top);
        let theme_key = if ck == CompKind::LegendCategory {
            "legendCategory"
        } else {
            "legendContinuous"
        };
        let mut style = theme.get(theme_key).clone();
        if lo.as_obj().is_some() {
            style.merge(&lo);
            let st = lo.get("style").clone();
            if st.as_obj().is_some() {
                style.merge(&st);
            }
        }
        let mut c = Comp::new(ck, side, 1.0, 12.0, style);
        c.scales = members.clone();
        // G2 图例的 defaultPadding：分类 12，连续 [横 20, 竖 10]；组名默认按位置（`legend-top` 等），
        // `group: 'independent'` 不成组。
        let horizontal_side = matches!(side, Side::Top | Side::Bottom);
        c.padding = lo.get("padding").num().unwrap_or(match ck {
            CompKind::LegendCategory => 12.0,
            _ if horizontal_side => 20.0,
            _ => 10.0,
        }) as f32;
        c.group = match lo.get("group") {
            Opt::Str(g) if &**g == "independent" => None,
            Opt::Str(g) => Some(g.to_string()),
            _ if side.padding_area() => Some(format!("legend-{side:?}")),
            _ => None,
        };
        if ck != CompKind::LegendCategory {
            c.length = Some(lo.get("length").num().unwrap_or(200.0) as f32);
        } else if let Some(l) = lo.get("length").num() {
            c.length = Some(l as f32);
        }
        // 图例标题：显式字符串；连续图例默认字段名（分类图例主题 `title: false`）。
        c.title = match lo.get("title") {
            Opt::Str(s) => Some(s.to_string()),
            Opt::Bool(false) => None,
            _ if ck != CompKind::LegendCategory => desc
                .fields
                .first()
                .filter(|f| !f.starts_with("__"))
                .map(|f| f.to_string()),
            // G2 facetRect / facetCircle 给颜色图例的标题：外层 `encode.color` 的字段名，没有时是空串
            // （空串也占一行标题的高度）。
            _ if !view.opts.get("_facetFrame").is_null()
                || view.opts.get("_facetCircleFrame").bool() == Some(true) =>
            {
                Some(view.opts.at("encode.color").str().unwrap_or("").to_string())
            }
            _ => None,
        };
        comps.push(c);
    }
    // 坐标轴。
    if kind.theta || kind.helix {
        return comps;
    }
    for (si, desc) in view.scales.iter().enumerate() {
        let dim = if desc.name.starts_with('x') {
            "x"
        } else if desc.name.starts_with('y') {
            "y"
        } else if desc.name.starts_with("position") {
            "position"
        } else {
            continue;
        };
        let guides: Vec<Opt> = if &*desc.key == "x" || &*desc.key == "y" {
            tl::main_guides(view, &desc.key)
        } else if dim == "position" {
            let o = view.opts.get("axis").get(&desc.key);
            if view.opts.get("axis").is_false() || o.is_false() {
                Vec::new()
            } else {
                vec![o.clone()]
            }
        } else if let Some((_, pos)) = desc.key.split_once('@') {
            // 组件 mark（axisX / axisY）产生的独立比例尺：key 形如 `y@right`，选项在 `axis.<key>`。
            let o = view.opts.get("axis").get(&desc.key);
            if view.opts.get("axis").is_false() || o.is_false() {
                Vec::new()
            } else {
                let mut o = if o.as_obj().is_some() {
                    o.clone()
                } else {
                    Opt::obj()
                };
                if o.get("position").is_null() {
                    o.obj_mut().set("position", Opt::from(pos));
                }
                vec![o]
            }
        } else {
            // 独立比例尺（`scale.y.independent` / `scale.y.key`）：选项取比例尺自己的 guide。
            if view.opts.get("axis").is_false()
                || desc.guide.is_false()
                || desc.opts.get("guide").is_false()
                || desc.opts.get("axis").is_false()
                || desc.key.contains('#')
            {
                Vec::new()
            } else if desc.guide.as_obj().is_some() {
                vec![desc.guide.clone()]
            } else {
                vec![Opt::obj()]
            }
        };
        for o in guides {
            let (ck, default_side) = match dim {
                "x" if kind.radial => (CompKind::AxisLinear, Side::Center),
                "x" if kind.polar && !kind.radar => (CompKind::AxisArc, Side::Outer),
                "x" if kind.radar => (CompKind::AxisArc, Side::Outer),
                "y" if kind.radial => (CompKind::AxisArc, Side::Outer),
                "y" if kind.polar => (CompKind::AxisLinear, Side::Center),
                "x" => (
                    CompKind::Axis,
                    if kind.transposed {
                        Side::Left
                    } else {
                        Side::Bottom
                    },
                ),
                "y" => (
                    CompKind::Axis,
                    if kind.transposed {
                        Side::Bottom
                    } else {
                        Side::Left
                    },
                ),
                _ if kind.radar => (CompKind::AxisRadar, Side::Center),
                _ if kind.parallel => (CompKind::Axis, Side::Center),
                _ => (CompKind::Axis, Side::Left),
            };
            let side = if matches!(ck, CompKind::Axis) && default_side != Side::Center {
                o.get("position")
                    .str()
                    .and_then(Side::parse)
                    .filter(|s| s.padding_area())
                    .unwrap_or(default_side)
            } else if ck == CompKind::AxisArc {
                if o.get("position").str() == Some("inner") {
                    Side::Inner
                } else {
                    Side::Outer
                }
            } else {
                default_side
            };
            let style = axis_style(theme, side, &o);
            let mut c = Comp::new(ck, side, 0.0, 12.0, style);
            c.scales.push(si);
            c.title = match o.get("title") {
                Opt::Bool(false) => None,
                Opt::Str(s) => Some(s.to_string()),
                _ if ck == CompKind::AxisArc => None,
                _ => tl::axis_title(&o, desc),
            };
            if c.style.get("title").is_false() {
                c.title = None;
            }
            if ck == CompKind::AxisLinear {
                let (a0, _) = angles(view.opts.get("coordinate"));
                c.angle = Some(a0);
            }
            comps.push(c);
        }
    }
    let _ = scales;
    comps
}

/// 坐标系的起止角（G2 angleOf）。
fn angles(coord: &Opt) -> (f64, f64) {
    let mut out = (-PI / 2.0, PI * 3.0 / 2.0);
    let mut visit = |o: &Opt| {
        if matches!(
            o.get("type").str(),
            Some("polar" | "theta" | "radial" | "radar")
        ) {
            out = (
                o.get("startAngle").num().unwrap_or(-PI / 2.0),
                o.get("endAngle").num().unwrap_or(PI * 3.0 / 2.0),
            );
        }
    };
    visit(coord);
    for t in coord.get("transform").arr() {
        visit(t);
    }
    out
}

/// 坐标轴刻度文字：值、在比例尺上的位置（带中心）、文字。
fn tick_texts(s: &Scale, style: &Opt) -> Vec<(Value, f64, String)> {
    tl::tick_labels(s, style, i32::MAX)
}

/// G2 computeInset：极坐标按坐标轴标签高度留 inset（四边一样），标题加在上边。
fn polar_inset(comps: &[Comp], scales: &[Scale], m: &Measure<'_>) -> Option<(f32, f32)> {
    let axes: Vec<&Comp> = comps.iter().filter(|c| c.kind.is_axis()).collect();
    if axes.is_empty() {
        return None;
    }
    let spacing = axes
        .iter()
        .map(|c| num(&c.style, "labelSpacing", 0.0) as f32)
        .fold(0.0, f32::max);
    let mut h = 0.0f32;
    for c in &axes {
        if c.style.get("label").is_false() {
            continue;
        }
        let Some(&si) = c.scales.first() else {
            continue;
        };
        let fs = num(&c.style, "labelFontSize", 12.0) as f32;
        if !tick_texts(&scales[si], &c.style).is_empty() {
            h = h.max(m.height(fs));
        }
    }
    let title = axes
        .iter()
        .filter(|c| c.title.is_some())
        .map(|c| m.height(num(&c.style, "titleFontSize", 12.0) as f32))
        .fold(0.0, f32::max);
    Some((h + spacing, title))
}

/// G2 computePadding：一对边（左右或上下）的留白。
#[allow(clippy::too_many_arguments)]
fn compute_padding(
    comps: &mut [Comp],
    cross_size: f32,
    cross_padding: (f32, f32),
    sides: [Side; 2],
    values: [Option<f32>; 2],
    scales: &[Scale],
    view: &ViewPrep,
    m: &Measure<'_>,
) -> (f32, f32) {
    let mut out = [0.0f32; 2];
    for (k, side) in sides.iter().enumerate() {
        let members: Vec<usize> = (0..comps.len())
            .filter(|&i| comps[i].side == *side)
            .collect();
        // 第一条坐标轴不留 crossPadding。
        if let Some(min_order) = members.iter().map(|&i| comps[i].order).reduce(f64::min)
            && let Some(&first) = members
                .iter()
                .find(|&&i| comps[i].kind.is_axis() && comps[i].order == min_order)
        {
            comps[first].cross_padding = 0.0;
        }
        match values[k] {
            Some(v) => {
                for &i in &members {
                    if comps[i].size == 0.0 {
                        comps[i].size = default_size(&comps[i]);
                    }
                    if comps[i].kind == CompKind::Axis {
                        // G2 maybeHide：显式 padding 时坐标轴默认隐藏重叠标签。
                        let lab = tick_texts_for(&comps[i], scales);
                        let fs = num(&comps[i].style, "labelFontSize", 12.0) as f32;
                        set_axis_labels(&mut comps[i], lab, m, fs);
                    }
                }
                out[k] = v;
            }
            None if members.is_empty() => out[k] = 0.0,
            None => {
                let horizontal = side.horizontal();
                let size = if horizontal {
                    cross_size + cross_padding.0 + cross_padding.1
                } else {
                    cross_size
                };
                let groups = group_components(comps, &members, size);
                let mut total = 0.0;
                for g in &groups {
                    for &i in &g.members {
                        compute_component_size(
                            &mut comps[i],
                            cross_size,
                            cross_padding,
                            *side,
                            scales,
                            view,
                            m,
                        );
                    }
                    let (gsize, cp) = place::thickness(
                        g.members
                            .iter()
                            .map(|&i| (comps[i].size, comps[i].cross_padding)),
                    );
                    if g.members.len() > 1 {
                        for &i in &g.members {
                            comps[i].size = gsize;
                        }
                    }
                    total += gsize + cp;
                }
                out[k] = total;
            }
        }
    }
    (out[0], out[1])
}

/// G2 组件的 `defaultSize`。
fn default_size(c: &Comp) -> f32 {
    match c.kind {
        CompKind::Title => 36.0,
        CompKind::LegendCategory => 40.0,
        CompKind::LegendContinuous | CompKind::LegendBlock | CompKind::LegendSize => 60.0,
        CompKind::Slider | CompKind::Scrollbar => 24.0,
        _ => 45.0,
    }
}

/// G2 groupComponents（computePadding 里带交叉长度的那次）：同组成员的长度合计放得下时合成一组，
/// 没有长度的成员均分剩余长度；放不下时整组改为独立组件。
fn group_components(comps: &mut [Comp], members: &[usize], cross: f32) -> Vec<Group> {
    let groups = place::units(members, |i| comps[i].group.as_ref(), |i| comps[i].order);
    let mut out = Vec::new();
    for g in groups {
        if g.members.len() < 2 {
            out.push(g);
            continue;
        }
        let lengths: Vec<Option<f32>> = g.members.iter().map(|&i| comps[i].length).collect();
        match place::fill(&lengths, cross) {
            // 放不下：整组拆成独立组件。
            None => {
                for &i in &g.members {
                    comps[i].group = None;
                    out.push(Group {
                        members: vec![i],
                        order: comps[i].order,
                    });
                }
            }
            Some(filled) => {
                for (&i, len) in g.members.iter().zip(filled) {
                    comps[i].length = len;
                }
                out.push(g);
            }
        }
    }
    out
}

fn tick_texts_for(c: &Comp, scales: &[Scale]) -> Vec<(Value, f64, String)> {
    match c.scales.first() {
        Some(&si) if !c.style.get("label").is_false() => tick_texts(&scales[si], &c.style),
        _ => Vec::new(),
    }
}

/// 在组件上记下刻度文字（尚未定位）。
fn set_axis_labels(c: &mut Comp, labels: Vec<(Value, f64, String)>, m: &Measure<'_>, fs: f32) {
    c.ticks = labels
        .into_iter()
        .map(|(value, t, label)| {
            let (w, h) = m.size(&label, fs, false);
            Tick {
                value,
                anchor: pos2(t as f32, 0.0),
                normal: Vec2::ZERO,
                label,
                bbox: Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
                rotate: 0.0,
                show: true,
                grid: Vec::new(),
            }
        })
        .collect();
}

/// G2 computeComponentSize。
#[allow(clippy::too_many_arguments)]
fn compute_component_size(
    c: &mut Comp,
    cross_size: f32,
    cross_padding: (f32, f32),
    side: Side,
    scales: &[Scale],
    view: &ViewPrep,
    m: &Measure<'_>,
) {
    if !side.padding_area() {
        return;
    }
    let vertical = matches!(side, Side::Left | Side::Right);
    match c.kind {
        CompKind::Title => {
            let fs = num(&c.style, "titleFontSize", 16.0) as f32;
            let mut size = m.height(fs);
            if let Some((sub, _)) = &c.handle_labels {
                let sfs = num(&c.style, "subtitleFontSize", 12.0) as f32;
                size += num(&c.style, "spacing", 8.0) as f32 + m.size(sub, sfs, false).1;
            }
            c.size = size;
        }
        CompKind::Axis => {
            let mut tick_len = if c.style.get("tick").is_false() {
                0.0
            } else {
                num(&c.style, "tickLength", 4.0) as f32
            };
            // `tickLength` 回调：轴区按最长的刻度线留位置。
            if let Some(&si) = c.scales.first() {
                let ticks = crate::layout_ticks(&scales[si], &c.style);
                if let Some(l) = crate::axis::tick_lengths(c, &ticks) {
                    tick_len = l.into_iter().fold(0.0, f32::max);
                }
            }
            let spacing = num(&c.style, "labelSpacing", 4.0) as f32;
            let fs = num(&c.style, "labelFontSize", 12.0) as f32;
            let labels = tick_texts_for(c, scales);
            set_axis_labels(c, labels, m, fs);
            let padding_tick = tick_len + spacing;
            if c.ticks.is_empty() {
                c.size = tick_len;
            } else {
                let max_w = c.ticks.iter().map(|t| t.bbox.width()).fold(0.0, f32::max);
                let max_h = c.ticks.iter().map(|t| t.bbox.height()).fold(0.0, f32::max);
                if vertical {
                    c.size = max_w + padding_tick;
                } else {
                    let auto_rotate = c.style.get("labelAutoRotate");
                    let explicit = c.style.get("labelTransform").str().is_some();
                    // 显式 `size` 的轴不做默认的 90° 旋转：G2 `autoSizeOf` 见到 size 就跳过
                    // computeAxisSize，`rotate(90)` 只在那里设（写了 `labelAutoRotate` 的照样在
                    // 渲染时按候选角度转）。转了的长标签也会被固定的轴高截断。分面格子同理：G2 给
                    // 每格 padding 0（数值），也不走 computeAxisSize，格子里的刻度横排、相撞的隐藏。
                    let fixed = c.style.get("size").num().is_some()
                        || view.opts.get("_facetCell").bool() == Some(true);
                    // G2：标签放不下、相撞或首尾伸出绘图区都转 90°。`label_edge_fit`（gsdv 宿主主题）时
                    // 只在放不下 / 相撞时转，首尾伸出由 `fit_edge_labels` 加宽自动留白。
                    let overflow = if c.label_edge_fit {
                        labels_collide(c, cross_size)
                    } else {
                        overflow_x(c, cross_size, cross_padding)
                    };
                    let angles: Vec<f32> = auto_rotate
                        .get("optionalAngles")
                        .arr()
                        .iter()
                        .filter_map(Opt::num)
                        .map(|a| a as f32)
                        .collect();
                    if overflow && !explicit && !auto_rotate.is_false() && !angles.is_empty() {
                        // G2 `labelAutoRotate.optionalAngles`：依次试这些角度，取第一个不相撞的；
                        // 都相撞时 `recoverWhenFailed`（默认 true）转回 0，否则停在最后一个。
                        let recover = auto_rotate.get("recoverWhenFailed").bool() != Some(false);
                        c.label_rotate = pick_rotation(c, &angles, recover);
                        let rot = c.label_rotate;
                        let ext = c
                            .ticks
                            .iter()
                            .map(|t| rotated_extent(t.bbox.size(), rot).1)
                            .fold(0.0, f32::max);
                        c.size = ext + padding_tick;
                    } else if overflow && !explicit && !fixed && !auto_rotate.is_false() {
                        c.label_rotate = std::f32::consts::FRAC_PI_2;
                        c.size = max_w + padding_tick;
                    } else {
                        if let Some(rot) =
                            c.style.get("labelTransform").str().and_then(parse_rotate)
                        {
                            c.label_rotate = rot;
                            let ext = c
                                .ticks
                                .iter()
                                .map(|t| rotated_extent(t.bbox.size(), rot).1)
                                .fold(0.0, f32::max);
                            c.size = ext + padding_tick;
                        } else {
                            c.size = max_h + padding_tick;
                        }
                    }
                }
            }
            if let Some(title) = &c.title {
                let tfs = num(&c.style, "titleFontSize", 12.0) as f32;
                let (tw, th) = m.size(title, tfs, false);
                let ts = num(&c.style, "titleSpacing", 12.0) as f32;
                // 左右轴的标题竖排（rotate(-90)），占的宽度是文字高度。
                let _ = tw;
                c.size += ts + th;
            }
        }
        CompKind::LegendCategory => {
            legend_category_size(c, cross_size, cross_padding, side, scales, view, m)
        }
        CompKind::LegendContinuous | CompKind::LegendBlock | CompKind::LegendSize => {
            let ribbon = num(&c.style, "ribbonSize", 12.0) as f32;
            let handle = num(&c.style, "handleIconSize", 12.0 / 1.8) as f32;
            c.size = place::handle_thickness(ribbon, handle);
            let fs = num(&c.style, "labelFontSize", 12.0) as f32;
            if !c.style.get("label").is_false() {
                let si = c.scales[0];
                let labels = if c.kind == CompKind::LegendSize {
                    crate::legend::size_ticks(&scales[si])
                } else {
                    tick_texts(&scales[si], &Opt::Null)
                };
                let key = |l: &str| {
                    let (w, h) = m.size(l, fs, false);
                    if vertical { w } else { h }
                };
                let size = labels.iter().map(|l| key(&l.2)).fold(0.0, f32::max);
                c.size += size + num(&c.style, "labelSpacing", 3.0) as f32;
            }
            if let Some(t) = &c.title {
                let tfs = num(&c.style, "titleFontSize", 12.0) as f32;
                let (tw, th) = m.size(t, tfs, false);
                if vertical {
                    c.size = c.size.max(tw);
                } else {
                    c.size += num(&c.style, "titleSpacing", 4.0) as f32 + th;
                }
            }
        }
        CompKind::Slider => {
            let track = num(&c.style, "trackSize", 16.0) as f32;
            let handle = num(&c.style, "handleIconSize", 10.0) as f32;
            c.size = place::handle_thickness(track, handle);
        }
        CompKind::Scrollbar => {
            c.size = num(&c.style, "trackSize", 6.0) as f32;
        }
        _ => {}
    }
    if let Some(s) = c.style.get("size").num() {
        c.size = s as f32;
    }
}

fn parse_rotate(s: &str) -> Option<f32> {
    let inner = s.trim().strip_prefix("rotate(")?.strip_suffix(')')?;
    let deg: f32 = inner.trim().trim_end_matches("deg").parse().ok()?;
    Some(deg.to_radians())
}

/// 旋转后的包围盒（宽、高）。
fn rotated_extent(size: Vec2, rot: f32) -> (f32, f32) {
    vizcomp::axis::rotated_extent((size.x, size.y), rot)
}

/// 横轴标签按 `angles`（度，顺时针）依次试转，返回第一个相邻标签不相撞的角度（弧度）。
/// 转 a 度后相邻两个标签在轴向上至少要隔开 `高 / sin a`（文字行的法向厚度投影到轴上）；
/// 0 度按横排的宽度判断。都相撞时 `recover` 为真返回 0，否则返回最后一个角度。
/// 例：标签高 14、间距 20，`[30, 60]` → 30° 需要 28 不够，60° 需要 16.2 够 → 60° 的弧度。
fn pick_rotation(c: &Comp, angles: &[f32], recover: bool) -> f32 {
    let mut anchors: Vec<f32> = c.ticks.iter().map(|t| t.anchor.x).collect();
    anchors.sort_by(f32::total_cmp);
    let gap = anchors
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f32::INFINITY, f32::min);
    let height = c.ticks.iter().map(|t| t.bbox.height()).fold(0.0, f32::max);
    let width = c.ticks.iter().map(|t| t.bbox.width()).fold(0.0, f32::max);
    let fits = |deg: f32| -> bool {
        let s = deg.to_radians().sin().abs();
        if s < 1e-3 {
            width <= gap
        } else {
            height / s <= gap
        }
    };
    match angles.iter().find(|a| fits(**a)) {
        Some(a) => a.to_radians(),
        None if recover => 0.0,
        None => angles.last().map_or(0.0, |a| a.to_radians()),
    }
}

/// G2 overflowX：横轴标签横排放不下（总宽超出、超出边界或相邻重叠）。
/// 标签放不下：总宽超出、相邻标签相撞（G2 overflowX 去掉首尾伸出绘图区那一条）。
fn labels_collide(c: &Comp, cross: f32) -> bool {
    overflow_check(c, cross, None)
}

/// G2 overflowX：放不下、相撞，或首尾标签伸出 `[-cp.0, cross + cp.1]`。
fn overflow_x(c: &Comp, cross: f32, cp: (f32, f32)) -> bool {
    overflow_check(c, cross, Some(cp))
}

/// [`vizcomp::axis::overflow`] 的接入：标签取（沿轴位置、框宽）。没有比例尺（只有标签）时只看总宽。
///
/// 示例：两个 30px 宽的标签在 0.25 / 0.75、轴长 100 -> 相撞，`true`。
fn overflow_check(c: &Comp, cross: f32, edges: Option<(f32, f32)>) -> bool {
    let labels: Vec<(f32, f32)> = c
        .ticks
        .iter()
        .map(|t| (t.anchor.x, t.bbox.width()))
        .collect();
    if c.scales.is_empty() {
        let total: f32 = labels.iter().map(|l| l.1).sum();
        return total > cross;
    }
    // G2 把比例尺的 range 换成 [0, crossSize] 再量：反向的比例尺（转置后的 y）也按从左到右排。
    let reversed = c.ticks.len() > 1 && c.ticks[0].anchor.x > c.ticks[c.ticks.len() - 1].anchor.x;
    vizcomp::axis::overflow(&labels, cross, reversed, edges)
}

/// 不转的横轴首尾标签伸出绘图区时，加宽自动留白（左右各自，只在该边 padding 是 auto 时）让标签完整显示。
///
/// 示例：宽 600 的绘图区、最后一个刻度在右端、标签宽 40、右边距 16 + 留白 0 -> 右留白加 4，绘图区窄 4。
fn fit_edge_labels(
    comps: &[Comp],
    auto: [bool; 2],
    margin: (f32, f32),
    pl: &mut f32,
    pr: &mut f32,
    iw: &mut f32,
) {
    let Some(ax) = comps.iter().find(|c| {
        c.kind == CompKind::Axis
            && c.side == Side::Bottom
            && c.label_rotate == 0.0
            && c.label_edge_fit
    }) else {
        return;
    };
    if ax.ticks.is_empty() || *iw <= 0.0 {
        return;
    }
    let reversed =
        ax.ticks.len() > 1 && ax.ticks[0].anchor.x > ax.ticks[ax.ticks.len() - 1].anchor.x;
    let labels: Vec<(f32, f32)> = ax
        .ticks
        .iter()
        .map(|t| (t.anchor.x, t.bbox.width()))
        .collect();
    let (left, right) = vizcomp::axis::overhang(&labels, *iw, reversed);
    if auto[0] {
        let diff = left - margin.0 - *pl;
        if diff > 0.0 {
            *pl += diff;
            *iw -= diff;
        }
    }
    if auto[1] {
        let diff = right - margin.1 - *pr;
        if diff > 0.0 {
            *pr += diff;
            *iw -= diff;
        }
    }
}

/// G2 computeCategoryLegendSize。
#[allow(clippy::too_many_arguments)]
fn legend_category_size(
    c: &mut Comp,
    cross0: f32,
    cp: (f32, f32),
    side: Side,
    scales: &[Scale],
    view: &ViewPrep,
    m: &Measure<'_>,
) {
    let vertical = matches!(side, Side::Left | Side::Right);
    let st = &c.style;
    let marker = num(st, "itemMarkerSize", 8.0) as f32;
    let spacing: Vec<f32> = st
        .get("itemSpacing")
        .arr()
        .iter()
        .filter_map(|v| v.num().map(|x| x as f32))
        .collect();
    let spacing0 = spacing.first().copied().unwrap_or(8.0);
    let row_padding = num(st, "rowPadding", 8.0) as f32;
    let col_padding = num(st, "colPadding", 12.0) as f32;
    let max_rows = st.get("maxRows").num().map_or(usize::MAX, |v| v as usize);
    let max_cols = st.get("maxCols").num().map_or(usize::MAX, |v| v as usize);
    let cross = c
        .length
        .unwrap_or(cross0 + if vertical { 0.0 } else { cp.0 + cp.1 });
    let fs = num(st, "itemLabelFontSize", 12.0) as f32;
    let entries = legend_items_text(c, view, scales);
    let label_w: Vec<f32> = entries.iter().map(|t| m.width(t, fs, false)).collect();
    let label_h = m.height(fs);
    let height = label_h.max(marker) + row_padding;
    let width_of = |w: f32, pad: f32| marker + w + spacing0 + pad;
    let title_h = c
        .title
        .as_ref()
        .map(|_| m.height(num(st, "titleFontSize", 12.0) as f32));
    if vertical {
        let max_size = label_w
            .iter()
            .map(|&w| width_of(w, col_padding))
            .fold(0.0f32, f32::max);
        let max_h = cross - title_h.unwrap_or(0.0);
        let (cols, max_pos) = vizcomp::legend::column_extent(label_w.len(), height, max_h);
        c.size = max_size * cols.min(max_cols) as f32;
        c.length = Some(max_pos + title_h.unwrap_or(0.0));
    } else if let Some(cols) = c.style.get("cols").num() {
        let cols = cols.max(1.0) as usize;
        let rows = label_w.len().div_ceil(cols);
        let max_w = label_w
            .iter()
            .map(|&w| width_of(w, 0.0))
            .fold(0.0, f32::max)
            * cols as f32;
        c.size = height * rows.min(max_rows) as f32 - row_padding;
        c.length = Some(max_w.min(cross));
    } else {
        let (rows, max_pos) =
            vizcomp::legend::wrap_extent(label_w.iter().map(|&w| width_of(w, col_padding)), cross);
        c.size = height * rows.min(max_rows) as f32 - row_padding;
        c.length = Some(max_pos);
    }
    if let Some(th) = title_h {
        if vertical {
            let tw = m.width(
                c.title.as_deref().unwrap_or(""),
                num(st, "titleFontSize", 12.0) as f32,
                false,
            );
            c.size = c.size.max(tw);
        } else {
            c.size += num(st, "titleSpacing", 4.0) as f32 + th;
        }
    }
}

/// 分类图例各项的文字（未截断）。
fn legend_items_text(c: &Comp, view: &ViewPrep, scales: &[Scale]) -> Vec<String> {
    let si = c.scales[0];
    let desc = &view.scales[si];
    let lo = tl::legend_opts(view, &desc.key).unwrap_or_default();
    tl::legend_entries(view, &scales[si], &desc.name, &lo)
        .into_iter()
        .map(|e| e.1)
        .collect()
}

/// G2 placeComponents。`pad` 是包含 margin 的四边留白。
fn place_components(
    comps: &mut [Comp],
    rect: Rect,
    pad: Sides<f32>,
    margin: Sides<f32>,
    inner: Rect,
    plot: Rect,
) {
    let (x0, y0) = (rect.min.x, rect.min.y);
    let (w, h) = (rect.width(), rect.height());
    let plot_width = w - margin.left - margin.right;
    for side in [Side::Top, Side::Bottom, Side::Left, Side::Right] {
        let mut members: Vec<usize> = (0..comps.len())
            .filter(|&i| comps[i].side == side)
            .collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by(|&a, &b| comps[a].order.total_cmp(&comps[b].order));
        // （主方向起点，主方向长度，交叉起点，交叉长度，是否竖向排列，是否反向）
        let (main_start, main_size, cross_start, cross_size, vertical, reverse) = match side {
            Side::Top => (y0, pad.top, x0 + pad.left, inner.width(), true, true),
            Side::Bottom => (
                y0 + h - pad.bottom,
                pad.bottom,
                x0 + pad.left,
                inner.width(),
                true,
                false,
            ),
            Side::Left => (x0, pad.left, y0 + pad.top, inner.height(), false, true),
            _ => (
                x0 + w - pad.right,
                pad.right,
                y0 + pad.top,
                inner.height(),
                false,
                false,
            ),
        };
        let large_start = x0 + margin.left;
        // G2 groupComponents：同一组（默认同一侧的图例）合成一个单元，厚度取最大、order 取最大，
        // 再和其他组件一起按 order 由内向外排。
        let mut units = place::units(&members, |i| comps[i].group.as_ref(), |i| comps[i].order);
        units.sort_by(|a, b| a.order.total_cmp(&b.order));
        let start = if reverse {
            main_start + main_size
        } else {
            main_start
        };
        let extents: Vec<(f32, f32)> = units
            .iter()
            .map(|u| {
                place::thickness(
                    u.members
                        .iter()
                        .map(|&i| (comps[i].size, comps[i].cross_padding)),
                )
            })
            .collect();
        let mains = place::stack(start, &extents, reverse);
        for ((unit, &(size, _)), &main) in units.iter().zip(&extents).zip(&mains) {
            let unit = &unit.members;
            let first = unit[0];
            let large = unit.len() > 1 || comps[first].kind.is_large();
            let (cs, csize) = if vertical && large {
                (large_start, plot_width)
            } else {
                (cross_start, cross_size)
            };
            let bbox = if vertical {
                Rect::from_min_size(pos2(cs, main), vec2(csize, size))
            } else {
                Rect::from_min_size(pos2(main, cs), vec2(size, csize))
            };
            if unit.len() > 1 {
                // 组内沿交叉方向依次排开：每个成员占自己的长度（没有长度时均分），成员之间隔各自的 padding；
                // 整组按成员的 `layout.justifyContent` 对齐（默认 flex-start）。
                let justify = Justify::parse_group(
                    unit.iter()
                        .rev()
                        .find_map(|&i| comps[i].style.at("layout.justifyContent").str())
                        .unwrap_or("flex-start"),
                );
                let parts: Vec<(Option<f32>, f32)> = unit
                    .iter()
                    .map(|&i| (comps[i].length, comps[i].padding))
                    .collect();
                let start = if vertical { bbox.min.x } else { bbox.min.y };
                let slots = place::spread(start, csize, &parts, justify);
                for (&j, (at, len)) in unit.iter().zip(slots) {
                    comps[j].bbox = if vertical {
                        Rect::from_min_size(pos2(at, bbox.min.y), vec2(len, size))
                    } else {
                        Rect::from_min_size(pos2(bbox.min.x, at), vec2(size, len))
                    };
                }
            } else {
                comps[first].bbox = bbox;
            }
        }
    }
    for c in comps.iter_mut() {
        if !c.side.padding_area() {
            c.bbox = plot;
        }
    }
}

/// 组件定位后的细节：坐标轴刻度位置、标签避让、图例项排列、slider 文字。
#[allow(clippy::too_many_arguments)]
fn finish_component(
    c: &mut Comp,
    view: &ViewPrep,
    scales: &[Scale],
    coord: &Coordinate,
    kind: CoordKind,
    plot: Rect,
    theme: &Opt,
    m: &Measure<'_>,
    state: &ChartState,
    vi: usize,
) {
    match c.kind {
        CompKind::Axis => crate::axis::finish_linear(c, scales, coord, kind, plot, m),
        CompKind::AxisArc => crate::axis::finish_arc(c, scales, coord, kind, m),
        CompKind::AxisLinear => crate::axis::finish_radius(c, scales, coord, kind, m, None),
        CompKind::AxisRadar => crate::axis::finish_radar(c, view, scales, coord, kind, m),
        CompKind::LegendCategory => {
            crate::legend::finish_category(c, view, scales, theme, m, state, vi);
            crate::legend::justify(c, m);
        }
        CompKind::LegendContinuous | CompKind::LegendBlock | CompKind::LegendSize => {
            crate::legend::finish_continuous(c, view, scales, m);
            crate::legend::justify(c, m);
        }
        CompKind::Slider => {
            if let Some(&si) = c.scales.first() {
                let desc = &view.scales[si];
                let full = desc.instantiate_policy(&[], None, TickPolicy::G2);
                // G2 slider 的手柄文字：`labelFormatter`（d3-format 串或表达式），否则比例尺的
                // 默认格式；时间显示 `YYYY/M/D`，数值按刻度间隔取精度（不显示浮点长尾）。
                let formatter = termchart::scale::parse_formatter(c.style.get("labelFormatter"));
                let fmt = |t: f64| match full.value_at(t) {
                    v if formatter.is_some() => formatter
                        .as_ref()
                        .and_then(|f| f.apply(&v, full.offset_ms))
                        .unwrap_or_else(|| full.format_slider(&v)),
                    Value::Time(ms) => {
                        let d = termchart::time::DateTime::from_millis(ms, full.offset_ms);
                        format!("{}/{}/{}", d.year, d.month, d.day)
                    }
                    v if desc.temporal => {
                        let d = termchart::time::DateTime::from_millis(
                            v.as_f64().unwrap_or(0.0) as i64,
                            full.offset_ms,
                        );
                        format!("{}/{}/{}", d.year, d.month, d.day)
                    }
                    v => full.format_slider(&v),
                };
                c.handle_labels = Some((fmt(c.window.0), fmt(c.window.1)));
                // 缩略折线（G2 sparkline）：第一个 line / area / interval 的 y，按 x 排序。
                if c.channel == "x"
                    && let Some(mk) = view
                        .marks
                        .iter()
                        .find(|m| matches!(&*m.kind, "line" | "area" | "interval"))
                {
                    let st = &mk.state;
                    let mut groups: Vec<(String, Vec<(f64, f64)>)> = Vec::new();
                    for &r in &st.index {
                        let key = st.value("series", r).to_key().to_string();
                        let key = if key.is_empty() {
                            st.value("color", r).to_key().to_string()
                        } else {
                            key
                        };
                        let x = full.map(&st.value("x", r));
                        let y = st.num("y", r);
                        if !x.is_finite() || !y.is_finite() {
                            continue;
                        }
                        match groups.iter_mut().find(|g| g.0 == key) {
                            Some(g) => g.1.push((x, y)),
                            None => groups.push((key, vec![(x, y)])),
                        }
                    }
                    let (lo, hi) = groups
                        .iter()
                        .flat_map(|g| g.1.iter().map(|p| p.1))
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| {
                            (a.min(y), b.max(y))
                        });
                    if hi > lo {
                        for (_, mut g) in groups.into_iter().take(8) {
                            g.sort_by(|a, b| a.0.total_cmp(&b.0));
                            // 降到最多 200 点。
                            let step = (g.len() / 200).max(1);
                            c.spark.push(
                                g.iter()
                                    .step_by(step)
                                    .map(|p| ((p.1 - lo) / (hi - lo)) as f32)
                                    .collect(),
                            );
                        }
                    }
                }
            }
        }
        _ => {}
    }
    let _ = sub;
}
