//! 基础 mark 的绘制细节回归。

use crate::Chart;
use crate::raster::Raster;
use crate::state::ChartState;
use std::time::Instant;

fn render(json: &str, w: u16, h: u16) -> Raster {
    let mut c = Chart::from_json(json).expect("spec");
    c.render(w, h, &ChartState::default(), Instant::now())
        .clone()
}

/// 某列（x）上有没有画出东西。
fn column_has_ink(r: &Raster, x: u16) -> bool {
    (0..r.height()).any(|y| r.cell(x, y).ch != ' ')
}

#[test]
fn nan_or_infinite_string_widths_are_ignored_not_panicking() {
    for v in [
        "nan",
        "NaN",
        "inf",
        "-infinity",
        "Infinity",
        "1e400",
        "0x10",
    ] {
        let spec = format!(
            r#"{{"type": "interval", "data": [{{"a": "x", "b": 1}}, {{"a": "y", "b": 2}}],
                "encode": {{"x": "a", "y": "b"}},
                "style": {{"maxWidth": "{v}", "minWidth": "{v}", "minHeight": "{v}"}}}}"#
        );
        let r = render(&spec, 30, 8);
        assert!(r.to_plain().contains('█'), "{v}");
    }
}

#[test]
fn js_number_strings_parse_like_number() {
    use crate::opts::Opt;
    let num = |s: &str| Opt::Str(s.into()).num();
    assert_eq!(num(" 12.5 "), Some(12.5));
    assert_eq!(num("-1e3"), Some(-1000.0));
    assert_eq!(num(".5"), Some(0.5));
    assert_eq!(num("+3"), Some(3.0));
    for bad in [
        "nan", "inf", "infinity", "Infinity", "1e400", "", "1x", "e5",
    ] {
        assert_eq!(num(bad), None, "{bad}");
    }
    assert_eq!(Opt::Num(f64::NAN).num(), None);
    assert_eq!(Opt::Num(f64::INFINITY).num(), None);
}

const GAP_DATA: &str = r#"[{"x": 0, "y": 2}, {"x": 1, "y": 3}, {"x": 2, "y": null}, {"x": 3, "y": null}, {"x": 4, "y": 3}, {"x": 5, "y": 2}]"#;

#[test]
fn gradient_line_with_connect_bridges_missing_values() {
    let spec = format!(
        r#"{{"type": "line", "data": {GAP_DATA}, "encode": {{"x": "x", "y": "y", "color": "x"}},
           "style": {{"gradient": "x", "connect": true}}, "axis": false, "legend": false}}"#
    );
    let r = render(&spec, 40, 10);
    // x = 2.5 在 40 列里约第 20 列：缺失值之间应有连接线。
    assert!(
        column_has_ink(&r, 20),
        "缺失值两侧应连起来\n{}",
        r.to_plain()
    );
}

#[test]
fn line_connect_line_dash_leaves_blank_cells() {
    let spec = format!(
        r#"{{"type": "line", "data": {GAP_DATA}, "encode": {{"x": "x", "y": "y"}},
           "style": {{"connect": true, "connectLineDash": [2, 4]}}, "axis": false, "legend": false}}"#
    );
    let r = render(&spec, 40, 10);
    let (from, to) = (12u16, 28u16);
    let inked = (from..to).filter(|&x| column_has_ink(&r, x)).count();
    assert!(
        inked > 4 && inked < (to - from) as usize - 4,
        "虚线：连接段一半的格子是空的（{inked}）\n{}",
        r.to_plain()
    );
}

#[test]
fn area_connect_fills_the_gap_between_segments() {
    let spec = format!(
        r#"{{"type": "area", "data": {GAP_DATA}, "encode": {{"x": "x", "y": "y"}},
           "style": {{"connect": true, "connectFill": "grey"}}, "axis": false, "legend": false}}"#
    );
    let r = render(&spec, 40, 10);
    assert!(
        column_has_ink(&r, 20),
        "缺失值之间补一块面积\n{}",
        r.to_plain()
    );
    let without = render(
        &spec.replace("\"connect\": true", "\"connect\": false"),
        40,
        10,
    );
    assert!(!column_has_ink(&without, 20), "{}", without.to_plain());
}

#[test]
fn thick_link_is_wider_than_a_hairline() {
    let spec = |w: f64| {
        format!(
            r#"{{"type": "link", "data": [{{"x": 1, "a": 0, "b": 10}}, {{"x": 2, "a": 0, "b": 10}}],
               "encode": {{"x": "x", "y": ["a", "b"]}}, "scale": {{"x": {{"type": "linear", "domain": [0, 3]}}}},
               "style": {{"lineWidth": {w}}}, "axis": false, "legend": false}}"#
        )
    };
    // 每行亮着的盲文子像素列数：两条线各一列（细）或各两列（粗）。
    let pixel_columns = |r: &Raster| {
        let y = r.height() / 2;
        (0..r.width())
            .map(|x| {
                let c = r.cell(x, y).ch as u32;
                if !(0x2800..=0x28ff).contains(&c) {
                    return 0;
                }
                let bits = c - 0x2800;
                usize::from(bits & 0x47 != 0) + usize::from(bits & 0xb8 != 0)
            })
            .sum::<usize>()
    };
    let thin = render(&spec(1.0), 30, 10);
    let thick = render(&spec(4.0), 30, 10);
    assert_eq!(pixel_columns(&thin), 2, "{}", thin.to_plain());
    assert_eq!(
        pixel_columns(&thick),
        4,
        "lineWidth 4 至少两个子像素宽\n{}",
        thick.to_plain()
    );
}

#[test]
fn rect_stroke_leaves_a_seam_between_adjacent_bins() {
    let spec = r#"{"type": "rect", "data": [{"a": 0, "b": 1, "v": 5}, {"a": 1, "b": 2, "v": 5}, {"a": 2, "b": 3, "v": 5}],
        "encode": {"x": "a", "x1": "b", "y": "v"}, "style": {"stroke": "white"}, "axis": false, "legend": false}"#;
    let r = render(spec, 30, 8);
    let row = r.height() - 1;
    let blanks = (0..r.width()).filter(|&x| r.cell(x, row).ch == ' ').count();
    assert!(blanks >= 2, "相邻矩形之间留缝\n{}", r.to_plain());
    let solid = render(
        &spec.replace(r#""style": {"stroke": "white"}, "#, ""),
        30,
        8,
    );
    let blanks = (0..solid.width())
        .filter(|&x| solid.cell(x, row).ch == ' ')
        .count();
    assert_eq!(blanks, 0, "{}", solid.to_plain());
}

#[test]
fn word_wrap_breaks_at_spaces_and_between_wide_chars() {
    use super::wrap_text;
    assert_eq!(
        wrap_text("Call me Ishmael. Some years ago", 12),
        vec!["Call me", "Ishmael.", "Some years", "ago"]
    );
    assert_eq!(wrap_text("受比特币影响", 5), vec!["受比", "特币", "影响"]);
    assert_eq!(wrap_text("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    assert_eq!(wrap_text("", 4), vec![""]);
}

#[test]
fn text_word_wrap_draws_a_paragraph_block() {
    let spec = r#"{"type": "text", "data": [{"t": "one two three four five six seven eight"}],
        "encode": {"text": "t"},
        "style": {"x": "10%", "y": "10%", "wordWrap": true, "wordWrapWidth": 128, "textBaseline": "top"},
        "width": 640, "height": 480, "axis": false}"#;
    let r = render(spec, 64, 12);
    let text = r.to_plain();
    let rows: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    // 128px / 640px × 64 列 ≈ 13 列一行。
    assert!(rows.len() >= 3, "{text}");
    assert!(
        rows.iter().all(|l| l.trim().chars().count() <= 13),
        "{text}"
    );
    assert!(rows[0].trim_start().starts_with("one two"), "{text}");
}

#[test]
fn text_px_position_is_relative_to_the_g2_canvas_size() {
    // 640×480 画布上 (320, 360) 是水平居中、四分之三高度处，不论终端有多大。
    for (w, h) in [(40u16, 12u16), (80, 24)] {
        let spec = r#"{"type": "text", "style": {"text": "X", "x": 320, "y": 360}, "axis": false}"#;
        let r = render(spec, w, h);
        let text = r.to_plain();
        let (row, line) = text
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains('X'))
            .expect("X");
        let col = line.chars().position(|c| c == 'X').unwrap() as f64;
        assert!((col / f64::from(w) - 0.5).abs() < 0.1, "{w}x{h}\n{text}");
        assert!(
            (row as f64 / f64::from(h) - 0.75).abs() < 0.15,
            "{w}x{h}\n{text}"
        );
    }
}

#[test]
fn text_connector_links_the_label_to_its_point() {
    let spec = r#"{"type": "text", "data": [{"x": 5, "y": 5}],
        "encode": {"x": "x", "y": "y"},
        "scale": {"x": {"domain": [0, 10]}, "y": {"domain": [0, 10]}},
        "style": {"text": "note", "dx": -200, "dy": 120, "connector": true, "startMarker": true},
        "axis": false, "legend": false}"#;
    let r = render(spec, 60, 20);
    let text = r.to_plain();
    let braille = text
        .chars()
        .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
        .count();
    assert!(text.contains("note"), "{text}");
    assert!(braille >= 3, "连接线\n{text}");
    assert!(text.contains('•'), "文字一端的标记\n{text}");
}

#[test]
fn series_sub_bars_without_dodge_are_not_squeezed_to_one_cell() {
    // G2 bar-multi-measure：两个 interval 各自用常量 series，没有 dodgeX（series 带默认 0.1 内边距）。
    let rows: Vec<String> = (0..12)
        .map(|i| format!(r#"{{"g": "g{i}", "a": {}, "b": {}}}"#, 10 + i, 5 + i))
        .collect();
    let data = rows.join(",");
    let spec = format!(
        r#"{{"type": "view", "data": [{data}], "children": [
            {{"type": "interval", "encode": {{"x": "g", "y": "a", "series": {{"expr": "'A'"}}, "color": {{"expr": "'A'"}}}}}},
            {{"type": "interval", "encode": {{"x": "g", "y": "b", "series": {{"expr": "'B'"}}, "color": {{"expr": "'B'"}}}}}}
        ], "axis": false, "legend": false}}"#
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    let text = c
        .render(84, 20, &ChartState::default(), Instant::now())
        .to_plain();
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements.len(), 24);
    for e in &plan.elements {
        let w = e.bbox.2 - e.bbox.0;
        assert!(w >= 2.0 - 1e-6, "子柱至少两格宽：{w}\n{text}");
    }
    // 同组的两根子柱不重叠。
    let (a, b) = (&plan.elements[0], &plan.elements[12]);
    assert!(
        a.bbox.2 <= b.bbox.0 + 1e-6,
        "{:?} {:?}\n{text}",
        a.bbox,
        b.bbox
    );
}

/// 所有格子（用于找点的字形）。
fn cells(r: &Raster) -> Vec<crate::raster::Cell> {
    (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .map(|(x, y)| r.cell(x, y))
        .collect()
}

#[test]
fn point_default_shape_is_hollow_like_g2() {
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}],
        "encode": {"x": "x", "y": "y"}, "axis": false, "legend": false}"#;
    let r = render(spec, 30, 10);
    let all = cells(&r);
    assert!(all.iter().any(|c| c.ch == '○'), "{}", r.to_plain());
    assert!(!all.iter().any(|c| c.ch == '●'), "{}", r.to_plain());
    // 显式写 shape: point 时仍是实心。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}],
        "encode": {"x": "x", "y": "y", "shape": "point"}, "axis": false, "legend": false}"#;
    let r = render(spec, 30, 10);
    assert!(cells(&r).iter().any(|c| c.ch == '●'), "{}", r.to_plain());
}

#[test]
fn hollow_point_takes_stroke_color_not_fill() {
    // G2 line base：point 的 style.fill 是白色内部，空心点的颜色是描边（主题色）。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}],
        "encode": {"x": "x", "y": "y"}, "style": {"fill": "white"}, "axis": false, "legend": false}"#;
    let r = render(spec, 30, 10);
    let c = cells(&r)
        .into_iter()
        .find(|c| c.ch == '○')
        .expect("hollow glyph");
    assert_ne!(c.fg, Some(crate::color::Rgb(255, 255, 255)));
}

#[test]
fn trail_splits_at_missing_values() {
    let spec = format!(
        r#"{{"type": "line", "data": {GAP_DATA}, "encode": {{"x": "x", "y": "y", "size": 4, "shape": "trail"}},
           "axis": false, "legend": false}}"#
    );
    let r = render(&spec, 40, 10);
    // x = 2.5 在 40 列里约第 20 列：缺口处不连接。
    assert!(!column_has_ink(&r, 20), "{}", r.to_plain());
    assert!(
        column_has_ink(&r, 2) && column_has_ink(&r, 37),
        "{}",
        r.to_plain()
    );
}

/// 两个相邻的方块多边形（共享 x = 1 那条边）。
fn two_squares(style: &str) -> String {
    format!(
        r#"{{"type": "polygon", "data": [
            {{"x": [0, 1, 1, 0], "y": [0, 0, 1, 1], "c": "a"}},
            {{"x": [1, 2, 2, 1], "y": [0, 0, 1, 1], "c": "a"}}],
          "encode": {{"x": "x", "y": "y", "color": "c"}},
          "scale": {{"x": {{"domain": [0, 2]}}, "y": {{"domain": [0, 1]}}}},
          "style": {style}, "axis": false, "legend": false}}"#
    )
}

#[test]
fn polygon_white_stroke_leaves_a_gap_between_neighbours() {
    let r = render(
        &two_squares(r##"{"stroke": "#fff", "lineWidth": 2}"##),
        40,
        10,
    );
    // 共享边在第 20 列附近：白色描边在终端里是一条缝（那几列不是满格）。
    let row = 5;
    let full = |x: u16| r.cell(x, row).ch == '█';
    assert!(
        !(18..22).all(full),
        "相邻多边形之间要有缝\n{}",
        r.to_plain()
    );
    let plain = render(&two_squares("{}"), 40, 10);
    assert!((18..22).all(|x| plain.cell(x, row).ch == '█'));
}

#[test]
fn polygon_colored_stroke_draws_an_outline() {
    let r = render(&two_squares(r#"{"stroke": "red"}"#), 40, 10);
    let red = crate::color::Rgb(255, 0, 0);
    assert!(
        cells(&r)
            .iter()
            .any(|c| c.fg == Some(red) || c.bg == Some(red)),
        "{}",
        r.to_plain()
    );
}

#[test]
fn polar_rect_stroke_separates_same_colored_sectors() {
    // 旭日图展开后是极坐标 rect：同色的兄弟节点之间画径向分隔线。
    let spec = r#"{"type": "rect", "data": [{"a": 0, "b": 0.5, "c": "k"}, {"a": 0.5, "b": 1, "c": "k"}],
        "encode": {"x": "a", "x1": "b", "y": 0, "y1": 1, "color": "c"},
        "scale": {"x": {"domain": [0, 1]}, "y": {"domain": [0, 1]}},
        "coordinate": {"type": "polar"}, "style": {"stroke": "red"}, "axis": false, "legend": false}"#;
    let r = render(spec, 40, 20);
    let red = crate::color::Rgb(255, 0, 0);
    assert!(
        cells(&r)
            .iter()
            .any(|c| c.fg == Some(red) || c.bg == Some(red)),
        "{}",
        r.to_plain()
    );
}

const SPEEDS: &str = r#"[{"g": "a", "v": 10}, {"g": "a", "v": 11}, {"g": "a", "v": 12}, {"g": "a", "v": 13},
    {"g": "a", "v": 14}, {"g": "a", "v": 15}, {"g": "a", "v": 40}]"#;

#[test]
fn boxplot_point_false_has_no_outliers_and_whiskers_reach_extremes() {
    let spec = format!(
        r#"{{"type": "boxplot", "data": {SPEEDS}, "encode": {{"x": "g", "y": "v"}}, "style": {{"point": false}}}}"#
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    c.render(30, 20, &ChartState::default(), Instant::now());
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements.len(), 1, "只有箱子，没有离群点");
    let with_points =
        format!(r#"{{"type": "boxplot", "data": {SPEEDS}, "encode": {{"x": "g", "y": "v"}}}}"#);
    let mut c = Chart::from_json(&with_points).expect("spec");
    c.render(30, 20, &ChartState::default(), Instant::now());
    assert_eq!(c.plan().unwrap().elements.len(), 2, "40 是离群点");
}

#[test]
fn boxplot_without_axes_shares_the_y_scale_between_box_and_outliers() {
    // 顶层 `axis: false` 时箱子和离群点仍共用一个 y 比例尺：离群点 40 在最上面一行，
    // 最小值 10 的端线在最下面一行，箱体按同一比例落在中间偏下。
    let spec = format!(
        r#"{{"type": "boxplot", "data": {SPEEDS}, "encode": {{"x": "g", "y": "v"}}, "axis": false}}"#
    );
    let r = render(&spec, 20, 24);
    let text = r.to_plain();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].contains('○'), "{text}");
    assert!(lines[23].contains('─'), "{text}");
    let body = lines.iter().position(|l| l.contains('█')).expect("箱体");
    assert!((18..23).contains(&body), "{text}");
}

#[test]
fn boxplot_box_prefixed_style_colors_the_box() {
    let spec = format!(
        r##"{{"type": "boxplot", "data": {SPEEDS}, "encode": {{"x": "g", "y": "v"}},
            "style": {{"boxFill": "#aaaaaa", "pointStroke": "#ff0000"}}}}"##
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    c.render(30, 20, &ChartState::default(), Instant::now());
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements[0].color, crate::color::Rgb(0xaa, 0xaa, 0xaa));
    assert_eq!(plan.elements[1].color, crate::color::Rgb(255, 0, 0));
}

#[test]
fn box_body_is_solid_blocks_with_whisker_glyphs() {
    let spec =
        format!(r#"{{"type": "boxplot", "data": {SPEEDS}, "encode": {{"x": "g", "y": "v"}}}}"#);
    let r = render(&spec, 20, 24);
    let text = r.to_plain();
    assert!(
        !text.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
        "箱体不是盲文点阵\n{text}"
    );
    assert!(text.contains('█') && text.contains('│'), "{text}");
}

#[test]
fn text_badge_draws_a_filled_label_pointing_at_the_point() {
    let spec = r##"{"type": "text", "data": [{"x": 0.5, "y": 0.5}],
        "encode": {"x": "x", "y": "y", "shape": "badge"},
        "scale": {"x": {"domain": [0, 1]}, "y": {"domain": [0, 1]}},
        "style": {"text": "100", "markerFill": "#6395FA"}, "axis": false, "legend": false}"##;
    let r = render(spec, 30, 11);
    let text = r.to_plain();
    let lines: Vec<&str> = text.lines().collect();
    let tip = lines.iter().position(|l| l.contains('▼')).expect("指针");
    assert!(lines[tip - 1].contains("100"), "{text}");
    let x = lines[tip - 1].find('1').unwrap() as u16;
    assert_eq!(
        r.cell(x, tip as u16 - 1).bg,
        Some(crate::color::Rgb(0x63, 0x95, 0xFA))
    );
}

#[test]
fn cell_inset_leaves_gaps_between_cells() {
    let spec = r##"{"type": "cell", "data": [{"x": "a", "y": "p", "v": 1}, {"x": "b", "y": "p", "v": 2},
        {"x": "a", "y": "q", "v": 3}, {"x": "b", "y": "q", "v": 4}],
        "encode": {"x": "x", "y": "y", "color": "v"}, "style": {"inset": 2, "stroke": "#000"},
        "axis": false, "legend": false}"##;
    let r = render(spec, 40, 10);
    // 两列格子之间有一整列空白，两行之间有半行（▀ / ▄）的缝。
    let blank_col = (1..39).any(|x| !column_has_ink(&r, x));
    assert!(blank_col, "{}", r.to_plain());
    let text = r.to_plain();
    assert!(text.contains('▀') || text.contains('▄'), "{text}");
    let plain = render(
        &spec.replace(r##""inset": 2, "stroke": "#000""##, ""),
        40,
        10,
    );
    assert!((0..40).all(|x| column_has_ink(&plain, x)));
}

#[test]
fn floating_interval_keeps_a_minimum_thickness() {
    // K 线实体：开盘、收盘几乎相同，按比例不到一个子像素。
    let spec = r#"{"type": "interval", "data": [{"d": "a", "o": 50, "c": 50.05}],
        "encode": {"x": "d", "y": ["o", "c"]}, "scale": {"y": {"domain": [0, 100]}},
        "axis": false, "legend": false}"#;
    let r = render(spec, 20, 10);
    assert!(
        (0..20).any(|x| column_has_ink(&r, x)),
        "实体至少画出一点\n{}",
        r.to_plain()
    );
}

#[test]
fn medium_filled_points_are_solid_blocks_not_sparse_braille() {
    // bin-size：半径 1–2 格的实心点用盲文画是稀疏的点阵，比 `●` 还淡。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1, "s": 1}, {"x": 2, "y": 2, "s": 12}],
        "encode": {"x": "x", "y": "y", "size": "s", "shape": "point"},
        "scale": {"size": {"type": "identity"}, "x": {"domain": [0, 3]}, "y": {"domain": [0, 3]}},
        "axis": false, "legend": false}"#;
    let text = render(spec, 40, 12).to_plain();
    assert!(
        !text.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
        "{text}"
    );
    assert!(text.contains('█') || text.contains('▄'), "{text}");
}

#[test]
fn beeswarm_size_channel_picks_glyph_tiers() {
    let rows: Vec<String> = (0..12)
        .map(|i| format!(r#"{{"g": "a", "v": {i}}}"#))
        .collect();
    let spec = format!(
        r#"{{"type": "beeswarm", "data": [{}], "encode": {{"x": "g", "y": "v", "size": "v"}},
            "scale": {{"size": {{"range": [1, 6]}}}}, "axis": false, "legend": false}}"#,
        rows.join(",")
    );
    let text = render(&spec, 30, 20).to_plain();
    assert!(text.contains('●'), "{text}");
    assert!(text.contains('·') || text.contains('•'), "{text}");
}

#[test]
fn polar_interval_size_is_relative_to_the_g2_canvas_width() {
    // apple-activity：244px 宽的画布里 52px 粗的环（G2 按坐标系 px 宽度归一化）。
    let spec = r#"{"type": "interval", "width": 244, "height": 244,
        "data": [{"k": "a", "v": 0.5}, {"k": "b", "v": 0.7}, {"k": "c", "v": 0.9}],
        "encode": {"x": "k", "y": "v", "size": 52}, "coordinate": {"type": "radial", "innerRadius": 0.2},
        "axis": false, "legend": false}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    c.render(100, 30, &ChartState::default(), Instant::now());
    for e in &c.plan().unwrap().elements {
        let w = (e.norm[1].0 - e.norm[0].0).abs();
        assert!((w - 52.0 / 244.0).abs() < 1e-6, "{w}");
    }
}

fn funnel_plan(shape: &str, style: &str) -> Vec<Vec<(f64, f64)>> {
    let spec = format!(
        r#"{{"type": "interval", "data": [{{"k": "a", "v": 50}}, {{"k": "b", "v": 30}}, {{"k": "c", "v": 10}}],
          "encode": {{"x": "k", "y": "v", "shape": "{shape}"}}, "transform": [{{"type": "symmetryY"}}],
          "coordinate": {{"transform": [{{"type": "transpose"}}]}}, "scale": {{"x": {{"padding": 0}}}},
          "style": {style}, "axis": false, "legend": false}}"#
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    c.render(40, 15, &ChartState::default(), Instant::now());
    c.plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| e.norm.clone())
        .collect()
}

#[test]
fn funnel_shape_connects_each_level_to_the_next() {
    let els = funnel_plan("funnel", "{}");
    assert_eq!(els.len(), 3);
    // 远端（p1、p2）的数值范围等于下一层近端（p0、p3）。
    for k in 0..2 {
        assert!((els[k][1].1 - els[k + 1][0].1).abs() < 1e-9, "{els:?}");
        assert!((els[k][2].1 - els[k + 1][3].1).abs() < 1e-9, "{els:?}");
    }
    // 最后一层保持矩形。
    assert!((els[2][1].1 - els[2][0].1).abs() < 1e-9);
}

#[test]
fn pyramid_shape_closes_to_a_point_and_reverse_uses_previous() {
    let els = funnel_plan("pyramid", "{}");
    let last = &els[2];
    assert!((last[1].1 - last[2].1).abs() < 1e-9, "收成一点：{last:?}");
    let els = funnel_plan("pyramid", r#"{"reverse": true}"#);
    let first = &els[0];
    assert!((first[0].1 - first[3].1).abs() < 1e-9, "{first:?}");
    assert!((els[1][0].1 - els[0][1].1).abs() < 1e-9, "{els:?}");
}

#[test]
fn line_dash_draws_every_other_cell() {
    let spec = r#"{"type": "line", "data": [{"x": 0, "y": 1}, {"x": 1, "y": 1}],
        "encode": {"x": "x", "y": "y"}, "style": {"lineDash": [4, 8]}, "axis": false, "legend": false}"#;
    let r = render(spec, 40, 10);
    let inked = (0..40).filter(|&x| column_has_ink(&r, x)).count();
    assert!((15..=25).contains(&inked), "{inked}\n{}", r.to_plain());
    let solid = render(&spec.replace(r#""lineDash": [4, 8]"#, ""), 40, 10);
    assert!((0..40).filter(|&x| column_has_ink(&solid, x)).count() >= 38);
}

#[test]
fn big_point_with_colored_stroke_keeps_fill_and_outline() {
    let spec = r#"{"type": "point", "data": [{"x": 0.5, "y": 0.5}],
        "encode": {"x": "x", "y": "y", "size": 40, "shape": "point"},
        "scale": {"x": {"domain": [0, 1]}, "y": {"domain": [0, 1]}},
        "style": {"fill": "blue", "stroke": "red"}, "axis": false, "legend": false}"#;
    let r = render(spec, 40, 20);
    let (red, blue) = (crate::color::Rgb(255, 0, 0), crate::color::Rgb(0, 0, 255));
    let all = cells(&r);
    let has = |c: crate::color::Rgb| all.iter().any(|x| x.fg == Some(c) || x.bg == Some(c));
    assert!(has(red) && has(blue), "{}", r.to_plain());
}

#[test]
fn radial_bars_with_white_stroke_leave_gaps_between_rings() {
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 1}, {"k": "b", "v": 1}, {"k": "c", "v": 1}],
        "encode": {"x": "k", "y": "v"}, "scale": {"y": {"domain": [0, 1]}, "x": {"padding": 0}},
        "coordinate": {"type": "radial", "innerRadius": 0.2}, "style": {"stroke": "white", "fill": "steelblue"},
        "axis": false, "legend": false}"#;
    let r = render(spec, 60, 30);
    let white = crate::color::Rgb(255, 255, 255);
    let all = cells(&r);
    assert!(
        !all.iter()
            .any(|c| c.fg == Some(white) || c.bg == Some(white)),
        "白色描边不画成白线\n{}",
        r.to_plain()
    );
    // 沿圆心那一行往右：三个环之间有缝，满格段至少三段。
    let row: Vec<char> = (30..60).map(|x| r.cell(x, 15).ch).collect();
    let runs = row.split(|&c| c != '█').filter(|s| !s.is_empty()).count();
    assert!(runs >= 3, "{row:?}\n{}", r.to_plain());
}

#[test]
fn vector_rotate_is_in_degrees() {
    // rotate: 90（度）是竖直向上的箭头：只占一列。按弧度算（cos 90 ≈ -0.45）会横向伸出好几格。
    let spec = r#"{"type": "vector", "data": [{"x": 0, "y": 0, "r": 90}, {"x": 10, "y": 10, "r": 90}],
        "encode": {"x": "x", "y": "y", "rotate": "r", "size": 60}, "axis": false, "legend": false}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    c.render(60, 20, &ChartState::default(), Instant::now());
    let plan = c.plan().unwrap();
    for e in &plan.elements {
        let (a, b) = (e.points[0], e.points[1]);
        assert!((a.0 - b.0).abs() < 0.5, "{:?}", e.points);
        assert!(b.1 < a.1 - 1.0, "向上：{:?}", e.points);
    }
}
