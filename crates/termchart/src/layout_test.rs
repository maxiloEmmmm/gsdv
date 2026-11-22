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
