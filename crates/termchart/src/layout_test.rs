use crate::Chart;
use crate::state::ChartState;
use std::time::Instant;

fn render(json: &str, w: u16, h: u16) -> (Chart, String) {
    let mut c = Chart::from_json(json).expect("spec");
    let text = c
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain();
    (c, text)
}

/// 一行里连续 `█` 的 (起点, 长度)，按字符计。
fn runs(line: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '█' {
            let s = i;
            while i < chars.len() && chars[i] == '█' {
                i += 1;
            }
            out.push((s, i - s));
        } else {
            i += 1;
        }
    }
    out
}

fn letters(n: u8) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"k": "{}", "v": 1}}"#, (b'A' + i) as char))
        .collect();
    format!("[{}]", rows.join(","))
}

#[test]
fn band_bars_have_equal_width_and_gap_and_use_full_width() {
    let spec = format!(
        r#"{{"type": "interval", "data": {}, "encode": {{"x": "k", "y": "v"}},
             "axis": false, "legend": false}}"#,
        letters(26)
    );
    let (_, text) = render(&spec, 95, 12);
    let line = text.lines().nth(8).unwrap();
    let r = runs(line);
    assert_eq!(r.len(), 26, "{text}");
    assert!(r.iter().all(|&(_, w)| w == r[0].1), "宽度一致: {r:?}");
    for pair in r.windows(2) {
        assert!(pair[1].0 > pair[0].0 + pair[0].1, "至少一格空隙: {r:?}");
    }
    let last = r[25];
    assert!(last.0 + last.1 >= 90, "不应收缩绘图区留下大片空白: {r:?}");
}

#[test]
fn transposed_band_labels_sit_on_a_bar_row_with_constant_spacing() {
    // 10 个类别、每类 2 行（偶数步长）：标签总在条所在的行，不在上下两行之间跳。
    let rows: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"k": "c{i}", "v": {}}}"#, i + 1))
        .collect();
    let spec = format!(
        r#"{{"type": "interval", "data": [{}], "encode": {{"x": "k", "y": "v"}},
             "coordinate": {{"transform": [{{"type": "transpose"}}]}},
             "scale": {{"x": {{"padding": 0}}}}, "legend": false}}"#,
        rows.join(",")
    );
    let (_, text) = render(&spec, 60, 24);
    let lines: Vec<&str> = text.lines().collect();
    let mut label_rows = Vec::new();
    for i in 0..10 {
        let label = format!("c{i} ┤");
        let row = lines
            .iter()
            .position(|l| l.contains(&label))
            .unwrap_or_else(|| panic!("{label}\n{text}"));
        let rest = &lines[row][lines[row].find('┤').unwrap() + '┤'.len_utf8()..];
        assert!(
            rest.starts_with('█') || rest.starts_with(|c: char| ('▏'..='▉').contains(&c)),
            "标签所在行应该有条: {label}\n{text}"
        );
        label_rows.push(row);
    }
    let gaps: Vec<i64> = label_rows
        .windows(2)
        .map(|w| w[1] as i64 - w[0] as i64)
        .collect();
    assert!(gaps.iter().all(|&g| g == gaps[0]), "{gaps:?}\n{text}");
}

#[test]
fn cell_heatmap_rows_have_uniform_height_and_no_padding() {
    let mut rows = Vec::new();
    for y in 0..10 {
        for x in 0..4 {
            rows.push(format!(r#"{{"x": {x}, "y": {y}, "v": {}}}"#, (x + y) % 3));
        }
    }
    let spec = format!(
        r#"{{"type": "cell", "data": [{}], "encode": {{"x": "x", "y": "y", "color": "v"}},
             "legend": false}}"#,
        rows.join(",")
    );
    let (c, _) = render(&spec, 40, 25);
    let plan = c.plan().unwrap();
    let heights: Vec<i64> = plan
        .elements
        .iter()
        .map(|e| ((e.norm[2].1 - e.norm[0].1).abs() * 1e6).round() as i64)
        .collect();
    assert!(heights.iter().all(|&h| h == heights[0]), "{heights:?}");
    // G2 maybeZeroPadding：相邻格之间没有间距。
    let first = &plan.elements[0];
    let next = plan
        .elements
        .iter()
        .filter(|e| e.norm[0].0 > first.norm[0].0 + 1e-9)
        .min_by(|a, b| a.norm[0].0.total_cmp(&b.norm[0].0))
        .unwrap();
    assert!((next.norm[0].0 - first.norm[1].0).abs() < 1e-9);
}

#[test]
fn interval_max_width_and_size_limit_bar_width_in_pixels() {
    // maxWidth 80px ≈ 10 格；size 通道 40px ≈ 5 格。都以带中心为准。
    let data = r#"[{"k": "a", "v": 1}, {"k": "b", "v": 1}]"#;
    for (encode, want) in [
        (
            r#""encode": {"x": "k", "y": "v"}, "style": {"maxWidth": 80}"#,
            10,
        ),
        (r#""encode": {"x": "k", "y": "v", "size": 40}"#, 5),
    ] {
        let spec = format!(
            r#"{{"type": "interval", "data": {data}, {encode}, "axis": false, "legend": false}}"#
        );
        let (_, text) = render(&spec, 80, 10);
        let r = runs(text.lines().nth(6).unwrap());
        assert_eq!(r.len(), 2, "{text}");
        assert!(r.iter().all(|&(_, w)| w == want), "{encode}: {r:?}\n{text}");
        // 居中：第一根柱子的中心在第一个带（40 格）的中心附近。
        let mid = r[0].0 as f64 + r[0].1 as f64 / 2.0;
        assert!((mid - 20.0).abs() <= 1.5, "{mid}\n{text}");
    }
}

#[test]
fn large_point_shapes_keep_their_form() {
    // shape 'line' 半径 16px（2 格）：竖线，不是圆斑；'hyphen' 是横线。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1}],
        "encode": {"x": "x", "y": "y", "shape": "line", "size": 16},
        "axis": false, "legend": false}"#;
    let (_, text) = render(spec, 30, 12);
    assert!(text.contains('│'), "{text}");
    assert!(
        !text.chars().any(|c| ('\u{2800}'..='\u{28ff}').contains(&c)),
        "{text}"
    );
    let spec = spec.replace("\"line\"", "\"hyphen\"");
    let (_, text) = render(&spec, 30, 12);
    assert!(text.contains("──"), "{text}");
}

#[test]
fn small_point_sizes_get_distinct_glyphs() {
    let spec = r#"{"type": "point",
        "data": [{"x": 1, "y": 1, "s": 1}, {"x": 2, "y": 2, "s": 2}, {"x": 3, "y": 3, "s": 4}],
        "encode": {"x": "x", "y": "y", "size": "s", "shape": "point"},
        "scale": {"size": {"type": "identity"}}, "axis": false, "legend": false}"#;
    let (_, text) = render(spec, 30, 12);
    for g in ['·', '•', '●'] {
        assert!(text.contains(g), "{g}\n{text}");
    }
}

#[test]
fn point_uses_midpoint_of_x1_and_y_axis_minimum_stays_visible() {
    // x 区间 [0, 10] 的点画在 5（定义域 [0, 20] 的 1/4）；y 等于最小值的点画在绘图区最后一行，不被坐标轴盖住。
    let spec = r#"{"type": "point",
        "data": [{"x": 0, "x1": 10, "y": 0}, {"x": 20, "x1": 20, "y": 10}],
        "encode": {"x": "x", "x1": "x1", "y": "y", "shape": "point"},
        "scale": {"x": {"domain": [0, 20], "nice": false}, "y": {"domain": [0, 10], "nice": false}},
        "axis": false, "legend": false}"#;
    let (c, text) = render(spec, 41, 11);
    let plan = c.plan().unwrap();
    assert!(
        (plan.elements[0].norm[0].0 - 0.25).abs() < 1e-9,
        "{:?}\n{text}",
        plan.elements[0].norm
    );
    let rows: Vec<&str> = text.lines().collect();
    let last = rows.iter().rposition(|l| l.contains('●')).unwrap();
    assert_eq!(last, 10, "{text}");
    assert_eq!(rows[10].chars().position(|c| c == '●'), Some(10), "{text}");
}

#[test]
fn point_glyph_wins_over_later_thin_line_in_same_cell() {
    let spec = r#"{"type": "view", "data": [{"x": 0, "y": 1}, {"x": 1, "y": 1}, {"x": 2, "y": 1}],
        "axis": false, "legend": false,
        "children": [
          {"type": "point", "encode": {"x": "x", "y": "y", "shape": "point"}},
          {"type": "line", "encode": {"x": "x", "y": "y"}}
        ]}"#;
    let (_, text) = render(spec, 30, 9);
    assert_eq!(text.matches('●').count(), 3, "{text}");
}

#[test]
fn jitter_spreads_points_across_their_band() {
    let rows: Vec<String> = (0..40)
        .map(|i| format!(r#"{{"k": "{}", "v": {}}}"#, ["a", "b"][i % 2], i % 5))
        .collect();
    let spec = format!(
        r#"{{"type": "point", "data": [{}], "transform": [{{"type": "jitterX"}}],
             "encode": {{"x": "k", "y": "v", "shape": "point"}}, "scale": {{"x": {{"type": "point"}}}},
             "axis": false, "legend": false}}"#,
        rows.join(",")
    );
    let (c, _) = render(&spec, 60, 10);
    let xs: Vec<f64> = c
        .plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| e.norm[0].0)
        .collect();
    // 两个类别各占一半：a 在 [0, 0.5)，b 在 (0.5, 1]，每组内部散开。
    let (a, b): (Vec<f64>, Vec<f64>) = xs.iter().partition(|&&x| x < 0.5);
    assert_eq!((a.len(), b.len()), (20, 20), "{xs:?}");
    let spread = |v: &[f64]| {
        v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min)
    };
    assert!(spread(&a) > 0.2 && spread(&b) > 0.2, "{xs:?}");
}

fn labels_of(c: &Chart) -> Vec<(String, i32, i32, bool)> {
    c.plan().unwrap().views[0]
        .labels
        .iter()
        .map(|l| (l.text.clone(), l.x, l.y, l.show))
        .collect()
}

#[test]
fn line_labels_every_point_with_its_own_row_text() {
    let data = r#"[{"x": 1, "y": 10}, {"x": 2, "y": 20}, {"x": 3, "y": 30}]"#;
    let spec = format!(
        r#"{{"type": "line", "data": {data}, "encode": {{"x": "x", "y": "y"}},
             "labels": [{{"text": "y"}}], "legend": false}}"#
    );
    let (c, _) = render(&spec, 60, 16);
    let texts: Vec<String> = labels_of(&c).into_iter().map(|l| l.0).collect();
    assert_eq!(texts, vec!["10", "20", "30"]);
    // selector: 'last' 只标最后一个点，文字取最后一行（不是系列第一行）。
    let spec = spec.replace(r#""text": "y""#, r#""text": "y", "selector": "last""#);
    let (c, _) = render(&spec, 60, 16);
    let texts: Vec<String> = labels_of(&c).into_iter().map(|l| l.0).collect();
    assert_eq!(texts, vec!["30"]);
}

#[test]
fn multi_line_label_text_is_split_into_rows() {
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 5}],
        "encode": {"x": "k", "y": "v"},
        "labels": [{"text": {"expr": "d.k + '\n' + d.v"}, "position": "inside"}],
        "axis": false, "legend": false}"#;
    let (c, text) = render(spec, 30, 12);
    let labels = labels_of(&c);
    assert_eq!(labels.len(), 2, "{labels:?}\n{text}");
    assert_eq!((labels[0].0.as_str(), labels[1].0.as_str()), ("a", "5"));
    assert_eq!(labels[1].2, labels[0].2 + 1);
}

#[test]
fn label_past_the_right_edge_stays_on_canvas() {
    // lineY 的标签放在线的右侧：超出画布时收进来，而不是画到画布外丢掉；
    // 普通单词的 text（不是字段）按常量文字显示。
    let spec = r#"{"type": "view", "data": [{"x": "a", "y": 1}, {"x": "b", "y": 3}],
        "axis": false, "legend": false,
        "children": [
          {"type": "interval", "encode": {"x": "x", "y": "y"}},
          {"type": "lineY", "data": [2], "labels": [{"text": "limit", "position": "right"}]}
        ]}"#;
    let (_, text) = render(spec, 40, 12);
    assert!(text.contains("limit"), "{text}");
}

#[test]
fn explicit_text_align_anchors_label_at_element_edge() {
    // position 'left' + textAlign 'start'（G2 point-label）：从点的位置向右写，不跑到点左边。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1, "n": "name"}],
        "encode": {"x": "x", "y": "y", "shape": "point"},
        "scale": {"x": {"domain": [0, 2]}, "y": {"domain": [0, 2]}},
        "labels": [{"text": "n", "position": "left", "textAlign": "start", "dx": 10}],
        "axis": false, "legend": false}"#;
    let (_, text) = render(spec, 41, 11);
    let row = text.lines().find(|l| l.contains('●')).unwrap();
    let point = row.chars().position(|c| c == '●').unwrap();
    let label = row.find("name").map(|b| row[..b].chars().count()).unwrap();
    assert!(label > point, "{text}");
}

#[test]
fn overflow_hide_hides_labels_wider_than_their_bar() {
    let rows: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"k": "c{i}", "v": {}}}"#, i + 1))
        .collect();
    let spec = format!(
        r#"{{"type": "interval", "data": [{}], "encode": {{"x": "k", "y": "v"}},
             "labels": [{{"text": {{"expr": "'value ' + d.v"}}, "position": "inside",
                          "transform": [{{"type": "overflowHide"}}]}}],
             "axis": false, "legend": false}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 40, 12);
    assert!(labels_of(&c).iter().all(|l| !l.3), "{text}");
}

const LINE_DATA: &str = r#"[{"t": "2020-01-01", "v": 10}, {"t": "2020-06-01", "v": 40},
    {"t": "2021-01-01", "v": 20}]"#;

#[test]
fn data_less_text_with_style_position_keeps_view_axes() {
    let spec = format!(
        r#"{{"type": "view", "children": [
            {{"type": "line", "data": {LINE_DATA}, "encode": {{"x": "t", "y": "v"}}}},
            {{"type": "text", "style": {{"text": "HELLO", "x": "50%", "y": "50%", "textAlign": "center"}}}}
        ]}}"#
    );
    let (_, text) = render(&spec, 60, 16);
    assert!(text.contains("HELLO"), "{text}");
    assert!(text.contains('└'), "坐标轴还在:\n{text}");
    // 在绘图区中间附近。
    let row = text.lines().position(|l| l.contains("HELLO")).unwrap();
    assert!((5..=9).contains(&row), "{text}");
}

#[test]
fn text_with_scalar_tuple_data_shares_the_time_axis() {
    // data: [date, 100]（G2 maybeTuple：一个点）不应把共享的时间 x 轴弄坏。
    let spec = format!(
        r#"{{"type": "view", "children": [
            {{"type": "line", "data": {LINE_DATA}, "encode": {{"x": "t", "y": "v"}}}},
            {{"type": "text", "data": ["2020-06-01T00:00:00.000Z", 40], "style": {{"text": "PEAK"}}}}
        ]}}"#
    );
    let (c, text) = render(&spec, 60, 16);
    assert!(text.contains("PEAK") && text.contains('└'), "{text}");
    let plan = c.plan().unwrap();
    let peak = plan
        .elements
        .iter()
        .find(|e| e.text.as_deref() == Some("PEAK"))
        .unwrap();
    // 落在折线第二个点（2020-06-01, 40）上。
    let line = plan.elements.iter().find(|e| e.points.len() == 3).unwrap();
    assert!((peak.points[0].0 - line.points[1].0).abs() < 1.0, "{text}");
    assert!((peak.points[0].1 - line.points[1].1).abs() < 1.0, "{text}");
}

#[test]
fn style_fill_callback_overrides_color_channel_but_bar_stroke_does_not() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 1}, {"k": "b", "v": 2}],
        "encode": {"x": "k", "y": "v", "color": "k"},
        "style": {"fill": {"expr": "d.k === 'a' ? '#ff0000' : '#00ff00'"}, "stroke": "#ffffff"}}"##;
    let (c, _) = render(spec, 40, 12);
    let colors: Vec<crate::color::Rgb> =
        c.plan().unwrap().elements.iter().map(|e| e.color).collect();
    assert_eq!(
        colors,
        vec![crate::color::Rgb(255, 0, 0), crate::color::Rgb(0, 255, 0)]
    );
    // 柱子的 stroke 是描边，不改变填充色。
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 1}],
        "encode": {"x": "k", "y": "v", "color": "k"}, "style": {"stroke": "#ffffff"}}"##;
    let (c, _) = render(spec, 40, 12);
    assert_ne!(
        c.plan().unwrap().elements[0].color,
        crate::color::Rgb(255, 255, 255)
    );
}

#[test]
fn point_glyphs_outside_the_plot_are_clipped() {
    // 定义域外的点（domain 固定、不 clamp）不画到坐标轴和刻度标签上。
    let spec = r#"{"type": "point", "data": [{"x": 5, "y": 5}, {"x": -3, "y": 5}],
        "encode": {"x": "x", "y": "y", "shape": "point"},
        "scale": {"x": {"domain": [0, 10]}, "y": {"domain": [0, 10]}}}"#;
    let (_, text) = render(spec, 40, 12);
    assert_eq!(text.matches('●').count(), 1, "{text}");
}

fn braille_cells(text: &str) -> usize {
    text.chars()
        .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
        .count()
}

#[test]
fn line_connect_bridges_missing_values() {
    let spec = r#"{"type": "line",
        "data": [{"x": 0, "y": 1}, {"x": 1, "y": 2}, {"x": 2, "y": null}, {"x": 3, "y": null},
                 {"x": 4, "y": 2}, {"x": 5, "y": 1}],
        "encode": {"x": "x", "y": "y"}, "axis": false, "style": {"connect": true}}"#;
    let (_, with) = render(spec, 40, 10);
    let (_, without) = render(
        &spec.replace("\"connect\": true", "\"connect\": false"),
        40,
        10,
    );
    assert!(
        braille_cells(&with) > braille_cells(&without) + 5,
        "{with}\n{without}"
    );
}

#[test]
fn trail_shape_gets_thicker_with_size() {
    let spec = r#"{"type": "line",
        "data": [{"x": 0, "y": 1, "s": 1}, {"x": 1, "y": 1, "s": 1}, {"x": 2, "y": 1, "s": 40},
                 {"x": 3, "y": 1, "s": 40}],
        "encode": {"x": "x", "y": "y", "size": "s"}, "scale": {"size": {"type": "identity"}},
        "style": {"shape": "trail"}, "axis": false, "legend": false}"#;
    let (_, text) = render(spec, 40, 12);
    // 右半段线宽 40px（约 2.5 行），左半段 1px：右边占的行数更多。
    let rows = |range: std::ops::Range<usize>| {
        text.lines()
            .filter(|l| {
                l.chars()
                    .enumerate()
                    .any(|(i, c)| range.contains(&i) && c != ' ')
            })
            .count()
    };
    assert!(rows(30..38) > rows(2..10), "{text}");
}

#[test]
fn link_vhv_draws_an_elbow_and_arrow_style_draws_a_head() {
    let base = r#"{"type": "link", "data": [{"x": 0, "y": 0, "x1": 10, "y1": 10}],
        "encode": {"x": ["x", "x1"], "y": ["y", "y1"]}, "axis": false, "style": {SHAPE}}"#;
    let (_, vhv) = render(&base.replace("{SHAPE}", r#"{"shape": "vhv"}"#), 40, 12);
    // 肘形：有一整段水平线（盲文最上 / 最下一排点连成一行）。
    assert!(
        vhv.lines()
            .any(|l| l.matches(['⠉', '⠒', '⠤', '⣀']).count() >= 15),
        "{vhv}"
    );
    let (_, arrow) = render(&base.replace("{SHAPE}", r#"{"arrow": true}"#), 40, 12);
    assert!(arrow.contains(['↗', '↘', '→', '↑']), "{arrow}");
}

#[test]
fn boxplot_violin_shape_is_a_thin_box() {
    let rows: Vec<String> = (0..40)
        .map(|i| format!(r#"{{"k": "a", "v": {}}}"#, (i * 7) % 23))
        .collect();
    let spec = format!(
        r#"{{"type": "boxplot", "data": [{}], "encode": {{"x": "k", "y": "v", "shape": "violin"}},
             "axis": false, "legend": false}}"#,
        rows.join(",")
    );
    let (_, text) = render(&spec, 40, 12);
    let widest = text
        .lines()
        .map(|l| l.chars().filter(|c| *c != ' ').count())
        .max()
        .unwrap_or(0);
    assert!((1..=3).contains(&widest), "{text}");
}

#[test]
fn label_that_does_not_fit_after_the_longest_bar_moves_inside_its_end() {
    // 最长的条贴到右边界：数值放不下，应进入条末端内侧（不贴着条尾、不盖到别处）。
    let spec = r#"{"type": "interval",
        "data": [{"k": "a", "v": 99.5}, {"k": "b", "v": 40}],
        "encode": {"x": "k", "y": "v"},
        "scale": {"y": {"domain": [0, 100], "nice": false}},
        "coordinate": {"transform": [{"type": "transpose"}]},
        "labels": [{"text": "v", "formatter": ".1f"}],
        "axis": false, "legend": false,
        "terminal": {"bandStep": 1}}"#;
    let (c, text) = render(spec, 40, 4);
    let plan = c.plan().unwrap();
    let long = plan
        .views
        .iter()
        .flat_map(|v| v.labels.iter())
        .find(|l| l.text == "99.5")
        .expect("99.5 label");
    assert!(long.show, "{text}");
    assert!(long.background.is_some(), "label sits on the bar: {text}");
    let line = text.lines().find(|l| l.contains("99.5")).unwrap();
    let chars: Vec<char> = line.chars().collect();
    let at = line[..line.find("99.5").unwrap()].chars().count();
    assert_eq!(chars[at - 1], '█', "bar continues before the label: {line}");
    // 标签写到条尾，后面不露出条尾的半格字形残片。
    assert!(
        chars[at + 4..].iter().all(|c| *c == ' '),
        "no bar-end remnant after the label: {line}"
    );
    // 短条的标签仍在条外。
    let short = plan
        .views
        .iter()
        .flat_map(|v| v.labels.iter())
        .find(|l| l.text == "40.0")
        .unwrap();
    assert!(short.background.is_none());
}

#[test]
fn small_px_label_offset_moves_at_least_one_cell_and_skips_its_own_point() {
    // G2 point-range：`dy: 6` 让标签略低于点；四舍五入成 0 行时标签压在点上。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1, "n": "A"}, {"x": 2, "y": 2, "n": "B"}, {"x": 3, "y": 1.37, "n": "C"}],
        "encode": {"x": "x", "y": "y"}, "scale": {"x": {"domain": [0, 4]}, "y": {"domain": [0, 3]}},
        "labels": [{"text": "n", "dy": 6}], "axis": false, "legend": false}"#;
    let (c, text) = render(spec, 40, 13);
    let plan = c.plan().unwrap();
    for (el, label) in plan.elements.iter().zip(&plan.views[0].labels) {
        let (px, py) = (el.points[0].0.floor() as i32, el.points[0].1.floor() as i32);
        assert!(label.show, "{text}");
        assert_eq!(label.y, py + 1, "标签在点的下一行：{label:?}\n{text}");
        assert!(label.x <= px && px < label.x + label.width, "{text}");
    }
    for line in ["A", "B", "C"] {
        assert!(text.contains(line), "{text}");
    }
    let dots = text.chars().filter(|c| "○◦●•·".contains(*c)).count();
    assert_eq!(dots, 3, "点没有被标签盖住\n{text}");
    // 没有偏移时标签在点的上一行（不随点在格内的位置落到点自己那一行）。
    let (c, text) = render(&spec.replace(r#", "dy": 6"#, ""), 40, 13);
    let plan = c.plan().unwrap();
    for (el, label) in plan.elements.iter().zip(&plan.views[0].labels) {
        assert_eq!(label.y, el.points[0].1.floor() as i32 - 1, "{text}");
    }
}

#[test]
fn px_offsets_below_a_quarter_cell_are_ignored() {
    assert_eq!(super::px_offset_cells(3.0, 8.0), 0);
    assert_eq!(super::px_offset_cells(4.0, 8.0), 1);
    assert_eq!(super::px_offset_cells(6.0, 16.0), 1);
    assert_eq!(super::px_offset_cells(-6.0, 16.0), -1);
    assert_eq!(super::px_offset_cells(40.0, 16.0), 3);
    assert_eq!(super::px_offset_cells(f64::NAN, 16.0), 0);
}

#[test]
fn area_position_label_sits_in_the_thickest_part_of_its_band() {
    let spec = r#"{"type": "area",
        "data": [{"x": 0, "y": 1, "s": "thin"}, {"x": 1, "y": 1, "s": "thin"}, {"x": 2, "y": 1, "s": "thin"}, {"x": 3, "y": 1, "s": "thin"},
                 {"x": 0, "y": 1, "s": "wide"}, {"x": 1, "y": 2, "s": "wide"}, {"x": 2, "y": 9, "s": "wide"}, {"x": 3, "y": 2, "s": "wide"}],
        "encode": {"x": "x", "y": "y", "color": "s"}, "transform": [{"type": "stackY"}],
        "scale": {"y": {"domain": [0, 40]}},
        "labels": [{"text": "s", "position": "area", "selector": "first"}],
        "axis": false, "legend": false}"#;
    let (c, text) = render(spec, 40, 20);
    let labels = labels_of(&c);
    let wide = labels.iter().find(|l| l.0 == "wide").expect("wide 标签");
    // 最厚处在 x = 2（第 3 个点，约第 27 列），标签居中在那里、在面积中线附近。
    assert!((22..=30).contains(&(wide.1 + 2)), "{labels:?}\n{text}");
    assert!(wide.2 > 10, "{labels:?}\n{text}");
    // 不到一行厚的面积放不下文字：不画标签。
    let thin_rows = labels.iter().filter(|l| l.0 == "thin").count();
    assert_eq!(thin_rows, 0, "{labels:?}\n{text}");
}

#[test]
fn explicit_overlap_hide_hides_labels_that_cover_the_line() {
    // 锯齿折线：每个点的标签都在上一行，大多压在相邻线段上。
    let rows: Vec<String> = (0..30)
        .map(|i| format!(r#"{{"x": {i}, "y": {}}}"#, if i % 2 == 0 { 0 } else { 10 }))
        .collect();
    let spec = format!(
        r#"{{"type": "line", "data": [{}], "encode": {{"x": "x", "y": "y"}},
           "scale": {{"y": {{"domain": [0, 20]}}}},
           "labels": [{{"text": "y", "transform": [{{"type": "overlapHide"}}]}}],
           "axis": false, "legend": false}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 60, 12);
    let plan = c.plan().unwrap();
    let shown: Vec<_> = plan.views[0].labels.iter().filter(|l| l.show).collect();
    assert!(!shown.is_empty(), "{text}");
    assert!(
        shown.len() < plan.views[0].labels.len(),
        "压线的标签被隐藏\n{text}"
    );
    // 渲染时被标签盖住的格子不再是盲文；所以改用不带 overlapHide 的同一张图找线占的格子。
    let (_, bare) = render(
        &spec
            .replace(r#", "transform": [{"type": "overlapHide"}]"#, "")
            .replace(r#""labels": [{"text": "y"}],"#, ""),
        60,
        12,
    );
    let line: std::collections::HashSet<(i32, i32)> = bare
        .lines()
        .enumerate()
        .flat_map(|(y, l)| {
            l.chars()
                .enumerate()
                .filter(|(_, ch)| ('\u{2801}'..='\u{28ff}').contains(ch))
                .map(move |(x, _)| (x as i32, y as i32))
                .collect::<Vec<_>>()
        })
        .collect();
    for l in &shown {
        assert!(
            (l.x..l.x + l.width).all(|x| !line.contains(&(x, l.y))),
            "显示的标签不压线：{l:?}\n{text}"
        );
    }
}

#[test]
fn spider_labels_line_up_in_two_columns_and_dodge_vertically() {
    // 很多小扇形挤在一起（G2 spider-label-overlap）：标签排成左右两列、逐行错开，不互相隐藏。
    let spec = r#"{"type": "interval",
        "data": [{"t": "a", "v": 93}, {"t": "b", "v": 6.7}, {"t": "c", "v": 4.8}, {"t": "d", "v": 1.4},
                 {"t": "e", "v": 1.1}, {"t": "f", "v": 1.05}, {"t": "g", "v": 0.8}, {"t": "h", "v": 0.4}],
        "encode": {"y": "v", "color": "t"}, "transform": [{"type": "stackY"}],
        "coordinate": {"type": "theta"},
        "labels": [{"text": "t", "position": "spider"}],
        "legend": false}"#;
    let (c, text) = render(spec, 80, 24);
    let view = &c.plan().unwrap().views[0];
    let ((ox, _), _) = view.coord.center();
    let shown: Vec<_> = view.labels.iter().filter(|l| l.show).collect();
    assert_eq!(shown.len(), 8, "{text}");
    let (left, right): (Vec<&crate::model::LabelPlan>, Vec<_>) =
        shown.iter().copied().partition(|l| f64::from(l.x) < ox);
    assert!(!left.is_empty() && !right.is_empty(), "{text}");
    // 同一列的标签：右列左对齐，左列右对齐。
    assert!(right.iter().all(|l| l.x == right[0].x), "{text}");
    assert!(
        left.iter()
            .all(|l| l.x + l.width == left[0].x + left[0].width),
        "{text}"
    );
    // 每个标签一行，同一列里不重叠。
    for col in [&left, &right] {
        let mut rows: Vec<i32> = col.iter().map(|l| l.y).collect();
        rows.sort_unstable();
        rows.dedup();
        assert_eq!(rows.len(), col.len(), "{text}");
    }
}

#[test]
fn spider_left_column_follows_slice_angle_so_connectors_do_not_braid() {
    // 小扇形挤在 12 点左侧：左列从上到下应是离 12 点最近的扇形（数据最后一个）往回排，
    // 而不是按取整后的理想行（同行时按数据顺序）排——那样引线会交叉成辫子。
    let spec = r#"{"type": "interval",
        "data": [{"t": "a", "v": 93}, {"t": "b", "v": 6.7}, {"t": "c", "v": 4.8}, {"t": "d", "v": 1.4},
                 {"t": "e", "v": 1.1}, {"t": "f", "v": 1.05}, {"t": "g", "v": 0.8}, {"t": "h", "v": 0.4},
                 {"t": "i", "v": 0.37}, {"t": "j", "v": 0.17}],
        "encode": {"y": "v", "color": "t"}, "transform": [{"type": "stackY"}],
        "coordinate": {"type": "theta"},
        "labels": [{"text": "t", "position": "spider"}],
        "legend": false}"#;
    let (c, text) = render(spec, 100, 30);
    let view = &c.plan().unwrap().views[0];
    let ((ox, _), _) = view.coord.center();
    let mut left: Vec<_> = view
        .labels
        .iter()
        .filter(|l| l.show && f64::from(l.x) < ox)
        .collect();
    left.sort_by_key(|l| l.y);
    let order: String = left.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(order, "jihgfedcb", "{text}");
}

fn transposed_letters(n: u8) -> String {
    format!(
        r#"{{"type": "interval", "data": {}, "encode": {{"x": "k", "y": "v"}},
             "coordinate": {{"transform": [{{"type": "transpose"}}]}}, "legend": false}}"#,
        letters(n)
    )
}

#[test]
fn more_categories_than_rows_scroll_instead_of_sharing_rows() {
    // 26 个类别、绘图区不到 20 行：前若干个类别一行一个（标签逐行可见），配一条竖向滚动条。
    let (c, text) = render(&transposed_letters(26), 40, 20);
    let plan = c.plan().unwrap();
    let view = &plan.views[0];
    let rows = view.plot.3 as usize;
    for i in 0..rows {
        let label = format!("{} ┤", (b'A' + i as u8) as char);
        assert!(text.contains(&label), "{label}\n{text}");
    }
    let hidden = format!("{} ┤", (b'A' + rows as u8) as char);
    assert!(!text.contains(&hidden), "{text}");
    let w = view.widgets.first().expect("自动滚动条");
    assert!(w.vertical && !w.slider && w.channel == "x");
    assert!(w.window.0 < 1e-9 && (w.window.1 - rows as f64 / 26.0).abs() < 1e-9);
    // 每个可见类别正好一行。
    let mut seen = std::collections::HashSet::new();
    for e in plan.elements.iter().filter(|e| !e.bbox.1.is_nan()) {
        assert!(
            seen.insert(e.bbox.1.floor() as i64),
            "两个条在同一行: {text}"
        );
    }
}

#[test]
fn scrolled_category_viewport_starts_at_the_state_window() {
    let mut c = Chart::from_json(&transposed_letters(26)).unwrap();
    let mut state = ChartState::default();
    state.viewport_x.insert(0, (0.5, 1.0));
    let text = c.render(40, 20, &state, Instant::now()).to_plain();
    assert!(text.contains("N ┤") && !text.contains("A ┤"), "{text}");
}

#[test]
fn squeeze_overflow_keeps_every_category_in_the_plot() {
    let spec = transposed_letters(26).replace(
        r#""legend": false"#,
        r#""legend": false, "terminal": {"overflow": "squeeze"}"#,
    );
    let (c, _) = render(&spec, 40, 20);
    let plan = c.plan().unwrap();
    assert!(plan.views[0].widgets.is_empty());
    assert_eq!(plan.elements.len(), 26);
}

#[test]
fn rows_freed_by_band_snapping_center_the_chart_and_keep_bottom_legend_attached() {
    // 10 个无间距的热力行在 25 行里只能每行 2 格：空出来的行平分到上下，底部图例紧贴坐标轴。
    let mut rows = Vec::new();
    for y in 0..10 {
        for x in 0..4 {
            rows.push(format!(r#"{{"x": {x}, "y": {y}, "v": {}}}"#, (x + y) % 3));
        }
    }
    let spec = format!(
        r#"{{"type": "cell", "data": [{}], "encode": {{"x": "x", "y": "y", "color": "v"}},
             "legend": {{"color": {{"position": "bottom"}}}}}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 40, 30);
    let view = &c.plan().unwrap().views[0];
    assert_eq!(view.rect, (0, 0, 40, 30), "视图区域不变");
    let lines: Vec<&str> = text.lines().collect();
    let blank = |l: &&&str| l.trim().is_empty();
    let lead = lines.iter().take_while(blank).count();
    let trail = lines.iter().rev().take_while(blank).count();
    assert!(
        lead > 0 && lead.abs_diff(trail) <= 1,
        "{lead} {trail}\n{text}"
    );
    let legend = view.legends[0].rect.1;
    let axis_bottom = (view.plot.1 + view.plot.3) as i32 + 2;
    assert!(
        legend <= axis_bottom + 1,
        "图例不悬空: {legend} {axis_bottom}\n{text}"
    );
}

#[test]
fn facet_rows_split_the_remainder_evenly_around_the_grid() {
    assert_eq!(super::split_weighted(20, &[1.0, 1.0, 1.0]), vec![6, 6, 6]);
    let spec = r#"{"type": "facetRect", "encode": {"y": "g"},
        "data": [{"g": "a", "x": 1, "y": 1}, {"g": "b", "x": 2, "y": 2}, {"g": "c", "x": 3, "y": 3}],
        "children": [{"type": "point", "encode": {"x": "x", "y": "y"}}]}"#;
    let (c, text) = render(spec, 60, 29);
    let lines: Vec<&str> = text.lines().collect();
    let trail = lines
        .iter()
        .rev()
        .take_while(|l| l.trim().is_empty())
        .count();
    assert!(trail <= 1, "{text}");
    let plots: Vec<f64> = c
        .plan()
        .unwrap()
        .views
        .iter()
        .skip(1)
        .map(|v| v.plot.3)
        .collect();
    assert!(plots.iter().all(|h| *h == plots[0]), "{plots:?}");
}

#[test]
fn title_align_right_and_subtitle_fill_are_applied() {
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 1}], "encode": {"x": "k", "y": "v"},
        "title": {"title": "Sales", "subtitle": "by genre", "align": "right", "subtitleFill": "red"}}"#;
    let mut c = Chart::from_json(spec).unwrap();
    let raster = c.render(40, 12, &ChartState::default(), Instant::now());
    let text = raster.to_plain();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].trim_end().ends_with("Sales"), "{text}");
    let right = lines[0].trim_end().chars().count();
    assert_eq!(lines[1].trim_end().chars().count(), right, "{text}");
    let cell = raster.cell(right as u16 - 1, 1);
    assert_eq!(cell.fg, crate::color::Rgb::parse("red"));
}

#[test]
fn line_labels_stay_inside_the_plot_and_dodge_up_from_the_x_axis() {
    // 最低点的标签（下方）和最左边点的标签不压坐标轴。
    let rows: Vec<String> = (0..6)
        .flat_map(|i| {
            [
                format!(r#"{{"x": {i}, "y": {}, "s": "a"}}"#, 1 + i % 2),
                format!(r#"{{"x": {i}, "y": {}, "s": "b"}}"#, 1 + (i + 1) % 2),
            ]
        })
        .collect();
    let spec = format!(
        r#"{{"type": "line", "data": [{}], "encode": {{"x": "x", "y": "y", "series": "s"}},
             "labels": [{{"text": "y", "dy": 20, "transform": [{{"type": "overlapDodgeY"}}]}},
                        {{"text": "s", "dx": -40, "selector": "first"}}], "legend": false}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 50, 14);
    let view = &c.plan().unwrap().views[0];
    let (px, py, _, ph) = view.plot;
    for l in view.labels.iter().filter(|l| l.show) {
        assert!(l.x >= px as i32, "{l:?}\n{text}");
        assert!(l.y >= py as i32 && l.y < (py + ph) as i32, "{l:?}\n{text}");
    }
}

#[test]
fn labels_use_padding_where_no_axis_is_drawn_and_scrollbar_stays_clear() {
    // 名字在右、数值在左（`axis: false` + `terminal.padding` 留边）；类别比行数多，自动出现竖向滚动条。
    let rows: Vec<String> = (0..30)
        .map(|i| format!(r#"{{"k": "item{i:02}", "v": {}}}"#, 100 - i))
        .collect();
    let spec = format!(
        r#"{{"type": "interval", "data": [{}],
        "encode": {{"x": "k", "y": "v"}},
        "coordinate": {{"transform": [{{"type": "transpose"}}]}},
        "labels": [{{"text": "v", "position": "left"}}, {{"text": "k", "position": "right"}}],
        "axis": false, "legend": false,
        "terminal": {{"padding": [0, 12, 0, 6], "bandStep": 1}}}}"#,
        rows.join(",")
    );
    let (_, text) = render(&spec, 50, 8);
    let first = text.lines().next().unwrap();
    // 数值在留边里，和条之间隔一格。
    assert!(first.trim_start().starts_with("100 █"), "{text}");
    // 名字完整，滚动条在名字后面。
    let name_end = first.find("item00").expect("name") + "item00".len();
    let bar_col = first
        .find('┃')
        .or_else(|| first.find('▄'))
        .or_else(|| first.find('│'));
    assert!(bar_col.is_some_and(|c| c > name_end), "{text}");
}

#[test]
fn polar_category_labels_use_the_room_beside_the_circle() {
    let spec = r#"{
      "type": "line",
      "coordinate": {"type": "polar"},
      "data": [
        {"k": "Research and Development", "v": 3},
        {"k": "Customer Support", "v": 5},
        {"k": "Administration", "v": 4},
        {"k": "Marketing Operations", "v": 2}
      ],
      "encode": {"x": "k", "y": "v"}
    }"#;
    let (_, wide) = render(spec, 160, 30);
    assert!(wide.contains("Research and Development"), "{wide}");
    assert!(wide.contains("Marketing Operations"), "{wide}");
    let (_, narrow) = render(spec, 40, 20);
    assert!(!narrow.contains("Research and Development"));
}

const LEGEND_BARS: &str = r#"{"type": "interval",
  "data": [{"g": "Aa", "v": 3}, {"g": "Bb", "v": 5}],
  "encode": {"x": "g", "y": "v", "color": "g"}, "legend": {"color": LEGEND}}"#;

#[test]
fn legend_layout_justify_content_aligns_the_items() {
    let spec = |legend: &str| LEGEND_BARS.replace("LEGEND", legend);
    let (_, start) = render(
        &spec(r#"{"layout": {"justifyContent": "flex-start"}}"#),
        60,
        12,
    );
    assert!(start.lines().next().unwrap().starts_with("■ Aa"), "{start}");
    let (_, end) = render(
        &spec(r#"{"layout": {"justifyContent": "flex-end"}}"#),
        60,
        12,
    );
    assert!(end.lines().next().unwrap().trim_end().ends_with("■ Bb"));
    assert!(end.lines().next().unwrap().trim_end().chars().count() >= 59);
}

#[test]
fn legend_item_value_text_follows_the_label() {
    let spec = LEGEND_BARS.replace("LEGEND", r#"{"itemValueText": {"expr": "[10, 20][i]"}}"#);
    let (_, text) = render(&spec, 60, 12);
    let first = text.lines().next().unwrap();
    assert!(
        first.contains("■ Aa 10") && first.contains("■ Bb 20"),
        "{first}"
    );
}

#[test]
fn legend_position_center_lists_items_in_the_middle() {
    let spec = r#"{"type": "interval", "coordinate": {"type": "theta", "innerRadius": 0.5},
      "data": [{"g": "Aa", "v": 3}, {"g": "Bb", "v": 5}],
      "transform": [{"type": "stackY"}],
      "encode": {"y": "v", "color": "g"}, "legend": {"color": {"position": "center"}}}"#;
    let (_, text) = render(spec, 60, 20);
    let lines: Vec<&str> = text.lines().collect();
    let row_a = lines.iter().position(|l| l.contains("■ Aa")).expect("Aa");
    let row_b = lines.iter().position(|l| l.contains("■ Bb")).expect("Bb");
    assert_eq!(row_b, row_a + 1, "{text}");
    assert!((7..=12).contains(&row_a), "{text}");
    let col = lines[row_a].split("■ Aa").next().unwrap().chars().count();
    assert!((20..=36).contains(&col), "{text}");
}

#[test]
fn view_style_of_a_composite_view_is_its_area_style() {
    let spec = r##"{"type": "view", "style": {"mainStroke": "#5B8FF9"}, "axis": false,
      "children": [{"type": "point", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}],
                    "encode": {"x": "x", "y": "y"}}]}"##;
    let (_, text) = render(spec, 40, 12);
    assert!(text.contains('┌') && text.contains('┘'), "{text}");
}

#[test]
fn axis_arrays_honour_tick_method_and_label_formatter() {
    let axis = r#"{"tickMethod": {"expr": "[0, 7]"},
                   "labelFormatter": {"expr": "{'0': 'start', '7': 'seven'}[d]"}}"#;
    let spec = format!(
        r#"{{"type": "line", "data": [{{"x": 0, "y": 1}}, {{"x": 10, "y": 3}}],
            "encode": {{"x": "x", "y": "y"}},
            "axis": {{"x": [{axis}, {axis}]}}}}"#
    );
    let (_, text) = render(&spec, 60, 14);
    assert!(text.contains("seven") && text.contains("start"), "{text}");
    assert!(!text.contains("10"), "{text}");
}

#[test]
fn vertical_x_labels_are_thinned_by_one_column_each() {
    let spec = r#"{"type": "interval",
      "data": [{"k": "Alpha", "v": 1}, {"k": "Bravo", "v": 2}, {"k": "Charlie", "v": 3},
               {"k": "Delta", "v": 4}, {"k": "Echo", "v": 5}, {"k": "Foxtrot", "v": 6}],
      "encode": {"x": "k", "y": "v"},
      "axis": {"x": {"labelTransform": "rotate(90)", "title": false}}}"#;
    let (_, text) = render(spec, 30, 24);
    let row = text
        .lines()
        .find(|l| l.contains('A') && l.contains('B'))
        .unwrap_or_else(|| panic!("{text}"));
    for c in ['A', 'B', 'C', 'D', 'E', 'F'] {
        assert!(row.contains(c), "{text}");
    }
}

#[test]
fn facet_cells_that_cannot_show_every_category_say_so() {
    let rows: Vec<String> = (0..10)
        .flat_map(|i| {
            ["A", "B"]
                .iter()
                .map(move |f| format!(r#"{{"k": "c{i}", "v": {i}, "f": "{f}"}}"#))
        })
        .collect();
    let spec = format!(
        r#"{{"type": "facetRect", "data": [{}], "encode": {{"y": "f"}},
            "children": [{{"type": "point", "encode": {{"x": "v", "y": "k"}}}}]}}"#,
        rows.join(",")
    );
    let (_, text) = render(&spec, 50, 12);
    assert!(text.contains("/10 ↓"), "{text}");
}

#[test]
fn chart_index_normalizes_to_the_first_x_before_the_pointer_arrives() {
    let spec = r#"{"type": "line",
      "data": [{"x": 1, "y": 10, "s": "a"}, {"x": 2, "y": 40, "s": "a"},
               {"x": 1, "y": 200, "s": "b"}, {"x": 2, "y": 100, "s": "b"}],
      "encode": {"x": "x", "y": "y", "color": "s"},
      "interaction": {"chartIndex": true}, "legend": false}"#;
    let (_, text) = render(spec, 40, 16);
    // 两条线都从 1 出发：y 轴是比值（含 1），不是原始数值（200）。
    assert!(
        text.lines().any(|l| l.trim_start().starts_with("1 ┤")),
        "{text}"
    );
    assert!(!text.contains("200"), "{text}");
}

#[test]
fn overflow_hide_hides_labels_on_bars_thinner_than_half_a_row() {
    let spec = r#"{"type": "interval",
      "data": [{"k": "a", "v": 100}, {"k": "b", "v": 0.5}],
      "encode": {"x": "k", "y": "v"},
      "labels": [{"text": "v", "position": "inside", "transform": [{"type": "overflowHide"}]}]}"#;
    let (_, text) = render(spec, 40, 20);
    assert!(text.contains("100"), "{text}");
    assert!(!text.contains("0.5"), "{text}");
}

#[test]
fn null_facet_gets_a_title() {
    let spec = r#"{"type": "facetRect",
      "data": [{"s": "M", "x": 1, "y": 1}, {"s": null, "x": 2, "y": 2}],
      "encode": {"x": "s"},
      "children": [{"type": "point", "encode": {"x": "x", "y": "y"}}]}"#;
    let (_, text) = render(spec, 60, 12);
    assert!(text.contains("null"), "{text}");
}

#[test]
fn hidden_y_axis_does_not_nice_the_domain() {
    let spec = r#"{"type": "line", "data": [192, 983, 430, 264],
      "encode": {"x": {"expr": "i"}, "y": {"expr": "d"}}, "axis": false}"#;
    let (_, text) = render(spec, 40, 12);
    let lines: Vec<&str> = text.lines().collect();
    // 最低点贴着最后一行、最高点贴着第一行：没有取整留下的空行。
    assert!(
        lines.first().is_some_and(|l| !l.trim().is_empty()),
        "{text}"
    );
    assert!(lines.last().is_some_and(|l| !l.trim().is_empty()), "{text}");
}

#[test]
fn per_row_opacity_callbacks_and_rgba_colours_reach_elements() {
    // `fillOpacity` 回调、逐行拼出的 `rgba(…, a)` 按行求值；`opacity` 与 `fillOpacity` 相乘（G2）。
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 1, "o": 0.2}, {"k": "b", "v": 2, "o": 0.6}],
        "encode": {"x": "k", "y": "v"},
        "style": {"fillOpacity": {"expr": "d.o"}, "opacity": 0.5}}"#;
    let (c, _) = render(spec, 30, 10);
    let ops: Vec<f64> = c
        .plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| e.opacity)
        .collect();
    assert_eq!(ops.len(), 2);
    assert!(
        (ops[0] - 0.1).abs() < 1e-9 && (ops[1] - 0.3).abs() < 1e-9,
        "{ops:?}"
    );
    let spec = r#"{"type": "point", "data": [{"x": 1, "a": 0.25}, {"x": 2, "a": 0.75}],
        "encode": {"x": "x", "y": "x", "shape": "point"},
        "style": {"fill": {"expr": "'rgba(255,0,0,' + d.a + ')'"}}}"#;
    let (c, _) = render(spec, 30, 10);
    let ops: Vec<f64> = c
        .plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| e.opacity)
        .collect();
    assert_eq!(ops, vec![0.25, 0.75]);
}

#[test]
fn scale_mapped_colours_are_not_contrast_adjusted() {
    // 比例尺映射的彩色（色带、分类色板）不调整，否则和图例对不上、压缩色带。
    let spec = r##"{"type": "point", "data": [{"x": 1, "c": "a"}, {"x": 2, "c": "b"}],
        "encode": {"x": "x", "y": "x", "color": "c"},
        "scale": {"color": {"range": ["#1a237e", "#ffeb3b"]}}}"##;
    let (c, _) = render(spec, 30, 10);
    assert_eq!(
        c.plan().unwrap().elements[0].color,
        crate::color::Rgb(0x1a, 0x23, 0x7e)
    );
}

#[test]
fn translucent_dark_text_stays_readable_after_dimming() {
    // category-outlier：`#2C3542` + opacity 0.65 的文字；背景未知时弱化之后对比度仍 ≥ 3。
    let spec = r##"{"type": "text", "data": [{"x": 1, "t": "93.51"}],
        "encode": {"x": "x", "y": "x", "text": "t"}, "style": {"fill": "#2C3542", "opacity": 0.65}}"##;
    let (c, _) = render(spec, 30, 10);
    let e = &c.plan().unwrap().elements[0];
    let (seen, dim) = e.color.unknown_backdrop(e.opacity);
    let seen = if dim {
        crate::raster::dim_bg(seen)
    } else {
        seen
    };
    assert!(
        seen.contrast(crate::raster::ASSUMED_DARK) >= 3.0,
        "{:?}",
        e.color
    );
}

#[test]
fn label_word_wrap_breaks_long_text_into_rows() {
    // G2 标签 `wordWrap` + `wordWrapWidth`（px）：长标签按宽度折成几行（时间轴的作品名）。
    let spec = r#"{"type": "point", "data": [{"x": 1, "t": "Prelude to the Afternoon of a Faun"}],
        "encode": {"x": "x", "y": 1}, "axis": false,
        "labels": [{"text": "t", "wordWrap": true, "wordWrapWidth": 96}]}"#;
    let (c, text) = render(spec, 60, 16);
    let labels: Vec<_> = c.plan().unwrap().views[0]
        .labels
        .iter()
        .filter(|l| l.show)
        .collect();
    assert!(labels.len() >= 3, "{text}");
    assert!(labels.iter().all(|l| l.width <= 12), "{text}");
    let joined: Vec<&str> = labels.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(joined.join(" "), "Prelude to the Afternoon of a Faun");
}

#[test]
fn center_legend_fits_inside_the_donut_hole() {
    // legend.position 'center'（stacked-rose）：小尺寸下图例收进内圈空洞，标签截短，不压住环。
    let spec = r#"{"type": "interval", "coordinate": {"type": "polar", "innerRadius": 0.4},
        "data": [{"s": "a", "g": "Under 5 Years", "v": 3}, {"s": "b", "g": "Under 5 Years", "v": 4},
                 {"s": "a", "g": "65 Years and Over", "v": 2}, {"s": "b", "g": "65 Years and Over", "v": 5},
                 {"s": "a", "g": "18 to 24 Years", "v": 2}, {"s": "b", "g": "18 to 24 Years", "v": 1}],
        "transform": [{"type": "stackY"}], "encode": {"x": "s", "y": "v", "color": "g"},
        "legend": {"color": {"position": "center"}}, "axis": false}"#;
    let (c, text) = render(spec, 60, 20);
    let view = &c.plan().unwrap().views[0];
    let ((cx, cy), _) = view.coord.center();
    let hole = view.coord.inner_radius();
    let lg = &view.legends[0];
    assert_eq!(lg.items.len(), 3, "{text}");
    for it in &lg.items {
        for x in [it.x, it.x + it.width] {
            let dx = f64::from(x) - cx;
            let dy = (f64::from(it.y) + 0.5 - cy) / view.coord.aspect;
            assert!(dx.hypot(dy) <= hole + 0.5, "{it:?}\n{text}");
        }
    }
}

#[test]
fn pack_with_more_units_than_cells_draws_subpixel_dots() {
    // 300 个单位放进 20×8 格：单位比一格小，点画成子像素（盲文）点，不再一格一个 `○` 互相盖住。
    let rows: Vec<String> = (0..300).map(|i| format!(r#"{{"i": {i}}}"#)).collect();
    let spec = format!(
        r#"{{"type": "point", "data": [{}], "transform": [{{"type": "pack"}}], "legend": false}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 20, 8);
    let plan = c.plan().unwrap();
    assert!(plan.elements.iter().all(|e| e.packed.is_some()), "{text}");
    assert!(!text.contains('○'), "{text}");
    let braille = text
        .chars()
        .filter(|ch| ('\u{2801}'..='\u{28ff}').contains(ch))
        .count();
    assert!(braille >= 100, "{text}");
    // 放得下时照旧一格一个字形。
    let few = spec.replace(&rows[100..].join(","), "").replace(",]", "]");
    let (c, text) = render(&few, 20, 8);
    assert!(
        c.plan()
            .unwrap()
            .elements
            .iter()
            .all(|e| e.packed.is_none())
    );
    assert!(text.contains('○'), "{text}");
}

#[test]
fn share_data_packs_every_facet_with_the_same_unit_size() {
    // facetRect `shareData`（G2 dataDomain）：各分面按最多的那格排网格，单位一样大。
    let mut rows = Vec::new();
    for i in 0..40 {
        rows.push(format!(r#"{{"g": "a", "i": {i}}}"#));
    }
    for i in 0..10 {
        rows.push(format!(r#"{{"g": "b", "i": {i}}}"#));
    }
    let spec = |share: bool| {
        format!(
            r#"{{"type": "facetRect", "data": [{}], "encode": {{"x": "g"}}, "shareData": {share},
                "children": [{{"type": "point", "transform": [{{"type": "pack"}}]}}]}}"#,
            rows.join(",")
        )
    };
    let spacing = |share: bool| -> Vec<f64> {
        let (c, _) = render(&spec(share), 80, 20);
        let plan = c.plan().unwrap();
        let mut out = Vec::new();
        for v in 0..plan.views.len() {
            let mut xs: Vec<f64> = plan
                .elements
                .iter()
                .filter(|e| e.view == v)
                .map(|e| e.points[0].0)
                .collect();
            if xs.is_empty() {
                continue;
            }
            xs.sort_by(f64::total_cmp);
            xs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            let step = xs
                .windows(2)
                .map(|w| w[1] - w[0])
                .fold(f64::INFINITY, f64::min);
            out.push(step);
        }
        out
    };
    let shared = spacing(true);
    assert_eq!(shared.len(), 2);
    assert!((shared[0] - shared[1]).abs() < 1e-6, "{shared:?}");
    let own = spacing(false);
    assert!((own[0] - own[1]).abs() > 1e-6, "{own:?}");
}

#[test]
fn partition_levels_snap_to_whole_rows_so_labels_stay_in_their_level() {
    // 5 层平分 12 行是每层 2.4 行：层边界落在格子中间，整格的标签跨进相邻那层。
    // 改成每层 2 整行、从底边往上排。
    let spec = r#"{"type": "partition",
        "data": {"value": {"name": "root", "children": [
            {"name": "a", "children": [{"name": "a1", "children": [{"name": "a11", "children": [{"name": "a111", "value": 3}]}]}]},
            {"name": "b", "value": 2}]}},
        "encode": {"value": "value"}, "labels": [{"text": "name", "position": "left"}]}"#;
    let (c, text) = render(spec, 60, 14);
    let view = &c.plan().unwrap().views[0];
    let plan = c.plan().unwrap();
    let mut rows = Vec::new();
    for el in &plan.elements {
        for &p in &el.norm {
            let y = view.coord.map(p).1;
            assert!((y - y.round()).abs() < 1e-6, "{y}\n{text}");
            rows.push(y.round() as i32);
        }
    }
    rows.sort_unstable();
    rows.dedup();
    let steps: Vec<i32> = rows.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(steps.windows(2).all(|w| w[0] == w[1]), "{rows:?}\n{text}");
}

#[test]
fn inset_shrinks_the_mark_area_but_not_the_axes() {
    // G2 `inset`（px）：坐标轴留在绘图区边上，图形映射到往里缩进的区域。
    let spec = |inset: &str| {
        format!(
            r#"{{"type": "point", "data": [{{"x": 0, "y": 0}}, {{"x": 10, "y": 10}}],
                "encode": {{"x": "x", "y": "y"}} {inset}}}"#
        )
    };
    let (plain, _) = render(&spec(""), 40, 14);
    let (inset, text) = render(&spec(r#", "inset": 16"#), 40, 14);
    let (a, b) = (
        &plain.plan().unwrap().views[0],
        &inset.plan().unwrap().views[0],
    );
    assert_eq!(a.plot, b.plot, "{text}");
    assert_eq!(b.coord.x - b.plot.0, 2.0, "{text}");
    assert_eq!(b.coord.y - b.plot.1, 1.0, "{text}");
    assert_eq!(b.coord.width, b.plot.2 - 4.0, "{text}");
}

#[test]
fn explicit_grid_on_a_discrete_y_axis_is_drawn() {
    // point-aggregated：y 是点比例尺、`grid: true`——每个类别一条网格线。
    let spec = r#"{"type": "point", "data": [{"x": 1, "d": "a"}, {"x": 5, "d": "b"}, {"x": 9, "d": "c"}],
        "encode": {"x": "x", "y": "d"}, "scale": {"y": {"type": "point"}},
        "axis": {"y": {"grid": true}}}"#;
    let (c, _) = render(spec, 40, 14);
    let view = &c.plan().unwrap().views[0];
    assert!(view.axes.iter().any(|a| a.position == "left" && a.grid));
    let spec = spec.replace(r#""axis": {"y": {"grid": true}}"#, r#""legend": false"#);
    let (c, _) = render(&spec, 40, 14);
    let view = &c.plan().unwrap().views[0];
    assert!(!view.axes.iter().any(|a| a.position == "left" && a.grid));
}

#[test]
fn view_stroke_frame_is_not_cut_by_tick_labels() {
    // rect-frame：`plotStroke` 的框占视图最外圈；内容往里收一格，y 轴标签不压在框线上。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 100}, {"x": 9, "y": 1300}],
        "encode": {"x": "x", "y": "y"}, "viewStyle": {"plotStroke": "red"}}"#;
    let (_, text) = render(spec, 40, 14);
    let lines: Vec<Vec<char>> = text.lines().map(|l| l.chars().collect()).collect();
    for (y, line) in lines.iter().enumerate().take(13).skip(1) {
        assert_eq!(line.first(), Some(&'│'), "row {y}\n{text}");
    }
    assert!(
        lines[0].iter().skip(1).take(30).all(|&c| c == '─'),
        "{text}"
    );
}

#[test]
fn thinned_vertical_ticks_are_evenly_spaced_and_labelled_exactly() {
    // expr__base__expr 在矮的高度下：刻度 5M、15M、25M（步长 10M、不从 0 起）不能按 10M 的
    // 精度写成 "20M"、"30M"；竖轴按步长隐藏，留下的刻度等距。
    let spec = r#"{"type": "line", "data": [{"x": "a", "y": 5938752}, {"x": "b", "y": 21183639}],
        "encode": {"x": "x", "y": "y"}, "scale": {"y": {"domain": [5000000, 25000000]}}}"#;
    let (c, text) = render(spec, 60, 7);
    let view = &c.plan().unwrap().views[0];
    let left = view.axes.iter().find(|a| a.position == "left").unwrap();
    let shown: Vec<&crate::model::Tick> = left.ticks.iter().filter(|t| t.show).collect();
    for t in &shown {
        let v = t.value.as_f64().unwrap();
        assert_eq!(t.label, format!("{}M", v / 1e6), "{text}");
    }
    let steps: Vec<f64> = shown
        .windows(2)
        .map(|w| w[1].value.as_f64().unwrap() - w[0].value.as_f64().unwrap())
        .collect();
    assert!(
        steps.windows(2).all(|w| (w[0] - w[1]).abs() < 1.0),
        "{steps:?}\n{text}"
    );
}

fn slider_spec(extra: &str) -> String {
    let data: Vec<String> = (0..50)
        .map(|i| format!(r#"{{"x": {}, "y": {}}}"#, i as f64 * 2039.7, i % 7))
        .collect();
    format!(
        r#"{{"type": "line", "data": [{}], "encode": {{"x": "x", "y": "y"}},
             "slider": {{"x": {{"values": [0.4813, 0.9137]{extra}}}}}}}"#,
        data.join(",")
    )
}

fn slider_labels(spec: &str) -> (String, String) {
    let (c, _) = render(spec, 80, 24);
    let plan = c.plan().unwrap();
    plan.views[0]
        .widgets
        .iter()
        .find(|w| w.slider)
        .and_then(|w| w.labels.clone())
        .expect("slider labels")
}

#[test]
fn slider_labels_round_to_tick_precision() {
    // 视口端点落在刻度之间：手柄文字按刻度间隔取精度，没有 `48539.82176108565` 这样的浮点长尾。
    let (a, b) = slider_labels(&slider_spec(""));
    for label in [&a, &b] {
        assert!(!label.contains('.'), "{label}");
        assert!(label.parse::<f64>().is_ok(), "{label}");
    }
    // labelFormatter 优先。
    let (a, _) = slider_labels(&slider_spec(r#", "labelFormatter": ".1f""#));
    assert!(
        a.contains('.') && a.split('.').nth(1) == Some(&a[a.len() - 1..]),
        "{a}"
    );
}
