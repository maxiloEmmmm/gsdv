//! 图例（G2 `component/legendCategory.ts` / `legendContinuous.ts` + @antv/component 的默认外观）。

use crate::canvas::{Gradient, LineStyle};
use crate::plan::{Comp, CompKind, LegendItem, Side};
use crate::scene::Sink;
use crate::shape::symbol;
use crate::text::{Measure, font};
use crate::theme::{self, num, style_color};
use egui::{Color32, Pos2, Rect, pos2, vec2};
use std::sync::Arc;
use termchart::color::Rgb;
use termchart::data::Value;
use termchart::layout as tl;
use termchart::model::ViewPrep;
use termchart::opts::Opt;
use termchart::scale::{Kind, Scale};
use termchart::state::ChartState;
use vizcomp::legend as legend_layout;

const BLACK: Rgb = Rgb(0x1D, 0x21, 0x29);

/// 主 mark 的默认图例标记（G2 各 shape 的 `defaultMarker`）。
fn default_marker(view: &ViewPrep) -> &'static str {
    // 分面（facetRect / repeatMatrix / facetCircle）的图例在框架视图上，G2 的框架是 `cell` mark。
    if !view.opts.get("_facetFrame").is_null() || !view.opts.get("_facetCircleFrame").is_null() {
        return "square";
    }
    let Some(m) = view.marks.first() else {
        return "point";
    };
    let shape = m
        .state
        .opts
        .at("style.shape")
        .str()
        .or_else(|| m.state.opts.get("shape").str());
    match (&*m.kind, shape) {
        ("interval", Some("hollow")) => "hollowSquare",
        (
            "interval" | "rect" | "cell" | "polygon" | "density" | "heatmap" | "treemap"
            | "partition",
            _,
        ) => "square",
        ("area", Some("smooth")) => "smooth",
        ("area", Some(s @ ("hv" | "vh" | "hvh"))) => leak(s),
        ("area", _) => "square",
        (
            "line" | "trail" | "lineX" | "lineY" | "link" | "connector" | "vector",
            Some("smooth"),
        ) => "smooth",
        ("line", Some(s @ ("hv" | "vh" | "hvh"))) => leak(s),
        // G2 快照里折线类的默认图例标记是横短线（`m-8 0 16 0`），不是 `line` 符号的竖线：
        // 横线读起来就是"一条线"，竖线像分隔符。
        ("line" | "trail" | "lineX" | "lineY" | "link" | "connector" | "vector", _) => "hyphen",
        ("point", Some(s)) => leak(s),
        _ => "point",
    }
}

fn leak(s: &str) -> &'static str {
    match s {
        "hv" => "hv",
        "vh" => "vh",
        "hvh" => "hvh",
        "smooth" => "smooth",
        "square" => "square",
        "hollow" | "hollowPoint" | "hollowCircle" => "hollowPoint",
        "hollowSquare" => "hollowSquare",
        "diamond" => "diamond",
        "hollowDiamond" => "hollowDiamond",
        "triangle" => "triangle",
        "hollowTriangle" => "hollowTriangle",
        "triangleDown" => "triangleDown",
        "hollowTriangleDown" => "hollowTriangleDown",
        "hexagon" => "hexagon",
        "hollowHexagon" => "hollowHexagon",
        "bowtie" => "bowtie",
        "hollowBowtie" => "hollowBowtie",
        "cross" => "cross",
        "plus" => "plus",
        "tick" => "tick",
        "line" => "line",
        "hyphen" => "hyphen",
        _ => "point",
    }
}

/// 图例标记是 `itemMarker` 里的 G 图形树（坐标相对标记中心）。
const TREE_MARKER: &str = "\u{0}tree";

/// 分类图例：项的位置（G2 flex 布局，横排换行，超过 maxRows 分页）。
pub fn finish_category(
    c: &mut Comp,
    view: &ViewPrep,
    scales: &[Scale],
    theme: &Opt,
    m: &Measure<'_>,
    state: &ChartState,
    vi: usize,
) {
    let si = c.scales[0];
    let desc = &view.scales[si];
    let lo = tl::legend_opts(view, &desc.key).unwrap_or_default();
    let entries = tl::legend_entries(view, &scales[si], &desc.name, &lo);
    let shape_scale = c
        .scales
        .iter()
        .find(|&&i| &*view.scales[i].name == "shape")
        .map(|&i| &scales[i]);
    let base_marker: Arc<str> = Arc::from(
        c.style
            .get("itemMarker")
            .str()
            .map_or_else(|| default_marker(view).to_string(), str::to_string),
    );
    let st = &c.style;
    let marker = num(st, "itemMarkerSize", 8.0) as f32;
    let spacing0 = st
        .get("itemSpacing")
        .arr()
        .first()
        .and_then(Opt::num)
        .unwrap_or(8.0) as f32;
    let row_padding = num(st, "rowPadding", 8.0) as f32;
    let col_padding = num(st, "colPadding", 12.0) as f32;
    let fs = num(st, "itemLabelFontSize", 12.0) as f32;
    let label_h = m.height(fs);
    let item_h = label_h.max(marker);
    let vertical = matches!(c.side, Side::Left | Side::Right);
    let max_rows = st
        .get("maxRows")
        .num()
        .map_or(usize::MAX, |v| v.max(1.0) as usize);
    // 空串标题（分面框架的默认标题）只在量尺寸时占一行高度（G2 computeCategoryLegendSize），
    // 渲染时 Category 没有标题包围盒，整块图例项在区域里居中——按标题高度下移会比 G2 低半个
    // 标题（titanicPointPack* 的图例低约 14px）。
    let title_h = c.title.as_ref().filter(|t| !t.is_empty()).map_or(0.0, |_| {
        m.height(num(st, "titleFontSize", 12.0) as f32) + num(st, "titleSpacing", 4.0) as f32
    });
    let b = c.bbox;
    let origin = pos2(b.min.x, b.min.y + title_h);
    let mut items = Vec::new();
    let avail_w = b.width();
    let avail_h = (b.height() - title_h).max(item_h);
    // 项宽：标记 + 间距 + 标签（经 vizshape `Metrics` 量）。
    let item_w =
        |label: &str| marker + spacing0 + vizcomp::text::width::<f32>(m, label, font(fs, false));
    let col_w = entries
        .iter()
        .map(|e| item_w(&e.1) + col_padding)
        .fold(0.0, f32::max);
    let widths: Vec<f32> = entries.iter().map(|e| item_w(&e.1)).collect();
    // 竖排分列（放不下换列、列超出就换页），横排流式换行（满 `maxRows` 行换页）。
    let slots = if vertical {
        legend_layout::columns(
            entries.len(),
            &legend_layout::Columns {
                avail_w,
                avail_h,
                col_w,
                item_h,
                row_padding,
                eps: 1e-3,
            },
        )
    } else {
        legend_layout::flow(
            &widths,
            &legend_layout::Flow {
                avail: avail_w,
                eps: 1e-3,
                gap: col_padding,
                line: item_h + row_padding,
                max_rows,
            },
        )
    };
    let page = slots.last().map_or(0, |s| s.page);
    for ((e, slot), &w) in entries.iter().zip(&slots).zip(&widths) {
        let (x, y) = (slot.x, slot.y);
        let rect = Rect::from_min_size(origin + vec2(x, y), vec2(w, item_h));
        let item_marker = c.style.get("itemMarker");
        // 回调 / 表达式 / 图形树：按项求值（`d` 是项的值，`i` 是序号）。
        let custom = (!item_marker.is_null() && item_marker.str().is_none())
            .then(|| termchart::shape::item_marker_spec(item_marker, &e.1, &e.0, e.2, items.len()))
            .flatten();
        let marker_name = match (custom, shape_scale) {
            (Some(termchart::shape::ItemMarkerSpec::Named(n)), _) => Arc::from(n.as_str()),
            (Some(termchart::shape::ItemMarkerSpec::Tree(_)), _) => Arc::from(TREE_MARKER),
            (None, Some(s)) => Arc::from(leak(s.map_str(&e.0).as_deref().unwrap_or("point"))),
            (None, None) => base_marker.clone(),
        };
        let hidden = state.is_hidden(vi, &desc.key, &e.0.to_key());
        let color = theme::rgba(e.2, if hidden { 0.25 } else { 1.0 });
        items.push(LegendItem {
            value: e.0.clone(),
            label: e.1.clone(),
            color,
            marker: marker_name,
            rect,
            page: slot.page,
        });
    }
    // 竖排：整列在区域里垂直居中（G2 alignItems center）。
    if vertical {
        let used = items
            .iter()
            .filter(|i| i.page == 0)
            .map(|i| i.rect.max.y)
            .fold(origin.y, f32::max)
            - origin.y;
        let dy = ((avail_h - used) / 2.0).max(0.0);
        for it in &mut items {
            it.rect = it.rect.translate(vec2(0.0, dy));
        }
    } else {
        // 横排：只有一行时整行垂直居中在区域里。
        let used = items
            .iter()
            .filter(|i| i.page == 0)
            .map(|i| i.rect.max.y)
            .fold(origin.y, f32::max)
            - origin.y;
        let dy = ((avail_h - used) / 2.0).max(0.0);
        for it in &mut items {
            it.rect = it.rect.translate(vec2(0.0, dy));
        }
    }
    c.pages = (0, page + 1);
    c.items = items;
    let _ = theme;
}

/// 大小图例的刻度：比例尺映射到像素半径，位置按定义域归一化。
pub fn size_ticks(s: &Scale) -> Vec<(Value, f64, String)> {
    s.ticks()
        .into_iter()
        .filter_map(|v| {
            let t = s.normalize(v.as_f64()?);
            (-1e-9..=1.0 + 1e-9)
                .contains(&t)
                .then(|| (v.clone(), t, s.format(&v)))
        })
        .collect()
}

/// 横排图例的水平对齐（G2 `layout.justifyContent`：`flex-start` 默认、`center`、`flex-end`）。
/// 分类图例按行移动各项；连续图例把组件框收窄到色带长度后移动。
pub fn justify(c: &mut Comp, m: &Measure<'_>) {
    if matches!(c.side, Side::Left | Side::Right) {
        return;
    }
    // 靠左（及没写）不动：不能当成移动 0，横排的分支还会减去行首偏移。
    let justify = legend_layout::Justify::parse(
        c.style.at("layout.justifyContent").str(),
        legend_layout::Justify::Start,
    );
    if justify == legend_layout::Justify::Start {
        return;
    }
    let avail = c.bbox.width();
    if c.kind == CompKind::LegendCategory {
        let mut rows: Vec<(usize, f32, f32, f32)> = Vec::new();
        for it in &c.items {
            let key = (it.page, it.rect.min.y);
            match rows
                .iter_mut()
                .find(|r| r.0 == key.0 && (r.1 - key.1).abs() < 0.5)
            {
                Some(r) => {
                    r.2 = r.2.min(it.rect.min.x);
                    r.3 = r.3.max(it.rect.max.x);
                }
                None => rows.push((key.0, key.1, it.rect.min.x, it.rect.max.x)),
            }
        }
        for it in &mut c.items {
            if let Some(r) = rows
                .iter()
                .find(|r| r.0 == it.page && (r.1 - it.rect.min.y).abs() < 0.5)
            {
                let dx = justify.shift(avail, r.3 - r.2) - (r.2 - c.bbox.min.x);
                it.rect = it.rect.translate(vec2(dx, 0.0));
            }
        }
        return;
    }
    let len = c.length.unwrap_or(200.0).min(avail);
    let title_w = c.title.as_ref().map_or(0.0, |t| {
        m.width(t, num(&c.style, "titleFontSize", 12.0) as f32, false)
    });
    let w = len.max(title_w);
    let dx = justify.shift(avail, w);
    c.bbox = Rect::from_min_size(c.bbox.min + vec2(dx, 0.0), vec2(w, c.bbox.height()));
}

/// 连续 / 分段 / 大小图例：色带与刻度。
pub fn finish_continuous(c: &mut Comp, view: &ViewPrep, scales: &[Scale], m: &Measure<'_>) {
    let si = c.scales[0];
    let s = &scales[si];
    let _ = (view, m);
    let fs = num(&c.style, "labelFontSize", 12.0) as f32;
    let labels: Vec<(Value, f64, String)> = if c.kind == CompKind::LegendBlock {
        s.thresholds()
            .iter()
            .map(|&t| (Value::Num(t), 0.0, s.format(&Value::Num(t))))
            .collect()
    } else if c.kind == CompKind::LegendSize {
        size_ticks(s)
    } else {
        tl::tick_labels(s, &Opt::Null, i32::MAX)
    };
    c.ticks = labels
        .into_iter()
        .map(|(value, t, label)| crate::plan::Tick {
            value,
            anchor: pos2(t as f32, 0.0),
            normal: vec2(0.0, 1.0),
            label,
            bbox: Rect::NOTHING,
            rotate: 0.0,
            show: true,
            grid: Vec::new(),
        })
        .collect();
    let _ = fs;
}

/// 画图例。
pub fn paint(c: &Comp, view_scales: &[Scale], canvas: &mut dyn Sink<'_>, m: &Measure<'_>) {
    match c.kind {
        CompKind::LegendCategory => paint_category(c, canvas),
        CompKind::LegendContinuous | CompKind::LegendBlock | CompKind::LegendSize => {
            paint_continuous(c, view_scales, canvas, m)
        }
        _ => {}
    }
}

fn paint_title(c: &Comp, canvas: &mut dyn Sink<'_>) -> f32 {
    let st = &c.style;
    let Some(t) = &c.title else { return 0.0 };
    let fs = num(st, "titleFontSize", 12.0) as f32;
    let color =
        style_color(st, "titleFill", &["titleFillOpacity"], BLACK).unwrap_or(Color32::TRANSPARENT);
    let h = canvas.metrics().height(fs);
    canvas.text(t, c.bbox.min, fs, color, vec2(0.0, 0.0), 0.0, false);
    h + num(st, "titleSpacing", 4.0) as f32
}

fn paint_category(c: &Comp, canvas: &mut dyn Sink<'_>) {
    let st = &c.style;
    paint_title(c, canvas);
    let marker = num(st, "itemMarkerSize", 8.0) as f32;
    let spacing0 = st
        .get("itemSpacing")
        .arr()
        .first()
        .and_then(Opt::num)
        .unwrap_or(8.0) as f32;
    let fs = num(st, "itemLabelFontSize", 12.0) as f32;
    let label_color = style_color(st, "itemLabelFill", &["itemLabelFillOpacity"], BLACK)
        .unwrap_or(Color32::TRANSPARENT);
    let marker_opacity = num(st, "itemMarkerFillOpacity", 1.0) as f32;
    let page = c.pages.0;
    for (index, it) in c.items.iter().enumerate().filter(|(_, i)| i.page == page) {
        let cy = it.rect.center().y;
        let center = pos2(it.rect.min.x + marker / 2.0, cy);
        let faded = it.color.a() < 200;
        let color = if faded {
            Color32::from_gray(200)
        } else {
            it.color.gamma_multiply(marker_opacity)
        };
        // 注册的图例符号（`symbol.<名字>` 闭包，坐标是画布 px）。
        if let Some(f) = termchart::shape::registered("symbol", &it.marker) {
            let [r, g, b, _] = color.to_srgba_unmultiplied();
            let half = f64::from(marker / 2.0);
            let args = termchart::shape::ShapeArgs {
                part: "marker",
                x: f64::from(center.x),
                y: f64::from(center.y),
                center: (f64::from(center.x), f64::from(center.y)),
                radius: half,
                index,
                label: it.label.clone(),
                color: Rgb(r, g, b),
                bounds: (
                    f64::from(center.x) - half,
                    f64::from(center.y) - half,
                    2.0 * half,
                    2.0 * half,
                ),
                cell_px: (1.0, 1.0),
                ..Default::default()
            };
            crate::gtree::paint_tree(
                canvas,
                &f(&args),
                termchart::shape::Affine::default(),
                color,
            );
        } else if &*it.marker == TREE_MARKER {
            crate::gtree::paint_tree(
                canvas,
                st.get("itemMarker"),
                termchart::shape::Affine::translate(f64::from(center.x), f64::from(center.y)),
                color,
            );
        } else if crate::image::is_image_src(&it.marker, canvas.images()) {
            // 图片标记：标记大小的方块（G2 image marker）。
            let r = Rect::from_center_size(center, vec2(marker, marker));
            let quad = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ];
            let opacity = if faded { 0.35 } else { 1.0 };
            if !canvas.image(&it.marker, quad, opacity) {
                symbol(canvas, "point", center, marker / 2.0, color, 2.0);
            }
        } else {
            symbol(canvas, &it.marker, center, marker / 2.0, color, 2.0);
        }
        let lc = if faded {
            label_color.gamma_multiply(0.35)
        } else {
            label_color
        };
        canvas.text(
            &it.label,
            pos2(it.rect.min.x + marker + spacing0, cy),
            fs,
            lc,
            vec2(0.0, 0.5),
            0.0,
            false,
        );
    }
    if c.pages.1 > 1 {
        // 分页导航：右侧 "1/3" 与箭头。
        let text = format!("{}/{}", page + 1, c.pages.1);
        let nav = style_color(st, "navPageNumFill", &["navPageNumFillOpacity"], BLACK)
            .unwrap_or(Color32::GRAY);
        let btn = style_color(st, "navButtonFill", &["navButtonFillOpacity"], BLACK)
            .unwrap_or(Color32::GRAY);
        let right = c
            .items
            .iter()
            .filter(|i| i.page == page)
            .map(|i| i.rect.max.x)
            .fold(c.bbox.min.x, f32::max)
            + 12.0;
        let cy = c
            .items
            .first()
            .map_or(c.bbox.center().y, |i| i.rect.center().y);
        canvas.fill(
            &[
                pos2(right, cy),
                pos2(right + 8.0, cy - 5.0),
                pos2(right + 8.0, cy + 5.0),
            ],
            btn,
        );
        let r = canvas.text(
            &text,
            pos2(right + 12.0, cy),
            12.0,
            nav,
            vec2(0.0, 0.5),
            0.0,
            false,
        );
        let x = r.max.x + 4.0;
        canvas.fill(
            &[pos2(x + 8.0, cy), pos2(x, cy - 5.0), pos2(x, cy + 5.0)],
            btn,
        );
    }
}

fn paint_continuous(c: &Comp, scales: &[Scale], canvas: &mut dyn Sink<'_>, m: &Measure<'_>) {
    let st = &c.style;
    let Some(&si) = c.scales.first() else { return };
    let s = &scales[si];
    let title_h = paint_title(c, canvas);
    let ribbon = num(st, "ribbonSize", 12.0) as f32;
    let vertical = matches!(c.side, Side::Left | Side::Right);
    let len = c.length.unwrap_or(200.0).min(if vertical {
        c.bbox.height()
    } else {
        c.bbox.width()
    });
    let fs = num(st, "labelFontSize", 12.0) as f32;
    let label_color =
        style_color(st, "labelFill", &["labelFillOpacity"], BLACK).unwrap_or(Color32::GRAY);
    let (r0, r1) = if vertical {
        let x = c.bbox.min.x;
        let y = c.bbox.min.y + title_h;
        (pos2(x, y), pos2(x + ribbon, y + len))
    } else {
        let y = c.bbox.min.y + title_h;
        (pos2(c.bbox.min.x, y), pos2(c.bbox.min.x + len, y + ribbon))
    };
    let rect = Rect::from_min_max(r0, r1);
    // 只有透明度比例尺的连续图例（G2 `[['opacity', 'continuous']]`）：色带是主题色，
    // 透明度按比例尺从浅到深（G2 getLinearConfig 的 createColorScale + opacityScale.map）。
    let opacity_only = s.name.starts_with("opacity");
    let color_at = |t: f64| -> Color32 {
        let v = s.value_at(t);
        if opacity_only {
            let a = s.map(&v).clamp(0.0, 1.0);
            return theme::rgba(Rgb(0x17, 0x83, 0xff), a);
        }
        s.map_color(&v)
            .map_or(Color32::GRAY, |c| theme::rgba(c, 1.0))
    };
    let tick_color =
        style_color(st, "tickStroke", &["tickStrokeOpacity"], BLACK).unwrap_or(Color32::GRAY);
    let show_tick = st.get("tick").bool() != Some(false);
    let tick_len = num(st, "tickLength", 12.0) as f32;
    match c.kind {
        CompKind::LegendBlock => {
            let th = s.thresholds();
            let n = th.len() + 1;
            for i in 0..n {
                let rep = if i == 0 {
                    th.first().copied().unwrap_or(0.0) - 1.0
                } else {
                    th[i - 1]
                };
                let col = s
                    .map_color(&Value::Num(rep))
                    .map_or(Color32::GRAY, |c| theme::rgba(c, 1.0));
                let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                let cell = if vertical {
                    Rect::from_min_max(
                        pos2(rect.min.x, rect.min.y + a * len),
                        pos2(rect.max.x, rect.min.y + b * len),
                    )
                } else {
                    Rect::from_min_max(
                        pos2(rect.min.x + a * len, rect.min.y),
                        pos2(rect.min.x + b * len, rect.max.y),
                    )
                };
                canvas.rect(
                    cell.shrink2(vec2(
                        if vertical { 0.0 } else { 0.5 },
                        if vertical { 0.5 } else { 0.0 },
                    )),
                    [0.0; 4],
                    Some(col),
                    None,
                );
            }
            for (i, t) in c.ticks.iter().enumerate() {
                let f = (i + 1) as f32 / n as f32;
                let at = if vertical {
                    pos2(rect.max.x + 3.0, rect.min.y + f * len)
                } else {
                    pos2(rect.min.x + f * len, rect.max.y + 3.0)
                };
                let anchor = if vertical {
                    vec2(0.0, 0.5)
                } else {
                    vec2(0.5, 0.0)
                };
                if show_tick {
                    let (a, b) = if vertical {
                        let y = rect.min.y + f * len;
                        (pos2(rect.max.x, y), pos2(rect.max.x - tick_len, y))
                    } else {
                        let x = rect.min.x + f * len;
                        (pos2(x, rect.max.y), pos2(x, rect.max.y - tick_len))
                    };
                    canvas.line(a, b, &LineStyle::solid(1.0, tick_color));
                }
                canvas.text(&t.label, at, fs, label_color, anchor, 0.0, false);
            }
        }
        _ => {
            if c.kind == CompKind::LegendSize {
                // 大小图例：从细到粗的三角色带。G2：视图里有颜色比例尺时用 `ribbonFill`（#aaa），
                // 没有时用主题色；定义域只有一个值时 G2 的颜色映射失效，同样是灰色。
                let degenerate = s.value_at(0.0).to_key() == s.value_at(1.0).to_key();
                let col = if degenerate || scales.iter().any(|s| s.name.starts_with("color")) {
                    style_color(st, "ribbonFill", &[], Rgb(0xaa, 0xaa, 0xaa))
                        .unwrap_or(Color32::TRANSPARENT)
                } else {
                    theme::rgba(Rgb(0x17, 0x83, 0xff), 1.0)
                };
                let pts = if vertical {
                    vec![rect.left_top(), rect.left_bottom(), rect.right_bottom()]
                } else {
                    vec![rect.left_bottom(), rect.right_top(), rect.right_bottom()]
                };
                // 同一字段还映射了透明度时，色带按透明度比例尺渐变。
                let opacity = c
                    .scales
                    .iter()
                    .map(|&i| &scales[i])
                    .find(|o| o.name.starts_with("opacity"));
                match opacity {
                    Some(o) => {
                        let stops: Vec<(f32, Color32)> = (0..=16)
                            .map(|i| {
                                let t = i as f64 / 16.0;
                                let a = o.map(&s.value_at(t)).clamp(0.0, 1.0) as f32;
                                (t as f32, col.gamma_multiply(a))
                            })
                            .collect();
                        let angle = if vertical { 90.0 } else { 0.0 };
                        canvas.fill_gradient(&pts, &Gradient::Linear(angle, stops));
                    }
                    None => canvas.fill(&pts, col),
                }
            } else {
                let stops: Vec<(f32, Color32)> = (0..=16)
                    .map(|i| (i as f32 / 16.0, color_at(i as f64 / 16.0)))
                    .collect();
                let g = if vertical {
                    Gradient::Linear(90.0, stops)
                } else {
                    Gradient::Linear(0.0, stops)
                };
                let pts = [
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                ];
                canvas.fill_gradient(&pts, &g);
            }
            // 两端手柄（G2 slider 形手柄）。
            let handle_fill = theme::rgba(Rgb(0xf7, 0xf7, 0xf7), 1.0);
            let handle_stroke = theme::rgba(BLACK, 0.25);
            for t in [0.0f32, 1.0] {
                let r = if vertical {
                    Rect::from_center_size(
                        pos2(rect.center().x, rect.min.y + t * len),
                        vec2(ribbon + 4.0, 6.0),
                    )
                } else {
                    Rect::from_center_size(
                        pos2(rect.min.x + t * len, rect.center().y),
                        vec2(6.0, ribbon + 4.0),
                    )
                };
                canvas.rect(r, [2.0; 4], Some(handle_fill), Some((1.0, handle_stroke)));
            }
            // 刻度文字：首尾 + 中间刻度；刻度线从色带外缘向里横穿色带（G2 `tick`、`tickLength`）。
            // 横排文字重叠时隐藏（G2 axis labelAutoHide：保留首尾，中间按顺序放得下才画）。
            let n = c.ticks.len();
            let mut shown = vec![true; n];
            if !vertical && n > 2 {
                let span = |i: usize| {
                    let x = rect.min.x + c.ticks[i].anchor.x.clamp(0.0, 1.0) * len;
                    let w = m.width(&c.ticks[i].label, fs, false) / 2.0 + 2.0;
                    (x - w, x + w)
                };
                let last = span(n - 1);
                let mut prev = span(0);
                for (i, keep) in shown.iter_mut().enumerate().take(n - 1).skip(1) {
                    let s = span(i);
                    if s.0 < prev.1 || s.1 > last.0 {
                        *keep = false;
                    } else {
                        prev = s;
                    }
                }
                if last.0 < span(0).1 {
                    shown[n - 1] = false;
                }
            }
            for (t, _) in c.ticks.iter().zip(&shown).filter(|(_, s)| **s) {
                let f = t.anchor.x.clamp(0.0, 1.0);
                let (at, tick_a, tick_b, anchor) = if vertical {
                    let y = rect.min.y + f * len;
                    (
                        pos2(rect.max.x + 6.0, y),
                        pos2(rect.max.x, y),
                        pos2(rect.max.x - tick_len, y),
                        vec2(0.0, 0.5),
                    )
                } else {
                    let x = rect.min.x + f * len;
                    (
                        pos2(x, rect.max.y + 6.0),
                        pos2(x, rect.max.y),
                        pos2(x, rect.max.y - tick_len),
                        vec2(0.5, 0.0),
                    )
                };
                if show_tick {
                    canvas.line(tick_a, tick_b, &LineStyle::solid(1.0, tick_color));
                }
                canvas.text(&t.label, at, fs, label_color, anchor, 0.0, false);
            }
        }
    }
    let _ = m;
}

/// 命中图例项（交互）：只看当前页，项矩形外扩 2px、闭区间（[`vizcomp::legend::HitRule::PX`]）。
///
/// 例：当前页的项矩形 `(10, 10)-(30, 20)` -> 指针 `(32, 22)` 命中它，`(32.5, 15)` 不命中。
pub fn item_at(c: &Comp, p: Pos2) -> Option<&LegendItem> {
    let page = || c.items.iter().filter(|i| i.page == c.pages.0);
    let boxes = page().map(|i| (i.rect.min.x, i.rect.min.y, i.rect.max.x, i.rect.max.y));
    let k = vizcomp::legend::hit(boxes, (p.x, p.y), vizcomp::legend::HitRule::PX)?;
    page().nth(k)
}

/// 比例尺类型是否连续（图例插值用）。
pub fn is_continuous(k: Kind) -> bool {
    k.is_continuous()
}
