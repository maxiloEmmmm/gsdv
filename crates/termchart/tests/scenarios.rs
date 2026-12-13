//! 场景验收（无终端、可重复）：iperf3 多流实时折线、实时 Top 20 柱状图。
//! 使用示例程序里同一份"使用者代码"（`examples/support`），保证示例与测试一致。

#[path = "../examples/support/iperf3.rs"]
mod iperf3;
#[path = "../examples/support/ps.rs"]
mod ps;

use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Input, Opt, Table, Value};

fn chart(spec: &str) -> Chart {
    Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()))
}

const IPERF_SPEC: &str = r#"{
  "type": "line",
  "encode": {"x": "t", "y": "mbps", "color": "stream"},
  "scale": {"y": {"zero": true}},
  "axis": {"x": {"title": "seconds"}, "y": {"title": "Mbit/s"}}
}"#;

fn push(c: &mut Chart, line: &str) {
    let samples = iperf3::parse_line(line, false);
    c.push_rows(samples.into_iter().map(|s| {
        vec![
            ("t", Value::Num(s.t)),
            ("stream", Value::from(s.stream)),
            ("mbps", Value::Num(s.mbps)),
        ]
    }));
}

#[test]
fn iperf3_fixture_parses_every_interval_and_stream() {
    let text = include_str!("fixtures/iperf3.jsonl");
    let samples: Vec<_> = text
        .lines()
        .flat_map(|l| iperf3::parse_line(l, true))
        .collect();
    // 30 个区间 × (4 个流 + 合计)；start / end 事件被忽略。
    assert_eq!(samples.len(), 30 * 5);
    assert_eq!(samples[0].stream, "#5");
    assert!(samples.iter().all(|s| s.mbps > 0.0));
}

#[test]
fn iperf3_streams_become_one_line_each_with_legend() {
    let mut c = chart(IPERF_SPEC);
    for line in include_str!("fixtures/iperf3.jsonl").lines() {
        push(&mut c, line);
    }
    let text = c
        .render(100, 26, &ChartState::default(), Instant::now())
        .to_plain();
    for stream in ["#5", "#7", "#9", "#11"] {
        assert!(text.contains(stream), "图例缺少 {stream}:\n{text}");
    }
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements.len(), 4, "每个流一个折线图元");
    assert!(plan.elements.iter().all(|e| e.series.len() == 30));
    // 不同流颜色不同。
    let colors: std::collections::HashSet<_> = plan.elements.iter().map(|e| e.color).collect();
    assert_eq!(colors.len(), 4);
}

#[test]
fn iperf3_window_keeps_last_60_seconds_while_streaming() {
    let mut c = chart(IPERF_SPEC);
    c.set_x_window("t", Some(60.0));
    for second in 1..=200 {
        push(&mut c, &iperf3::demo_line(second, 4));
        c.render(100, 26, &ChartState::default(), Instant::now());
    }
    let plan = c.plan().unwrap();
    for e in &plan.elements {
        assert!(
            e.series.len() <= 61,
            "窗口外的点应被丢弃：{}",
            e.series.len()
        );
    }
    let ticks: Vec<&str> = plan.views[0]
        .axes
        .iter()
        .find(|a| a.position == "bottom")
        .unwrap()
        .ticks
        .iter()
        .map(|t| t.label.as_str())
        .collect();
    assert!(
        ticks.iter().all(|t| t.parse::<f64>().unwrap() >= 140.0),
        "x 轴跟随窗口：{ticks:?}"
    );
}

#[test]
fn iperf3_hover_shows_all_streams_at_that_time() {
    let mut c = chart(IPERF_SPEC);
    for line in include_str!("fixtures/iperf3.jsonl").lines() {
        push(&mut c, line);
    }
    let mut state = ChartState::default();
    c.render(100, 26, &state, Instant::now());
    for action in c.handle(&state, Input::Move(50, 12)) {
        state.apply(action);
    }
    let tip = c.tooltip(&state).expect("悬停应出现 tooltip");
    assert_eq!(tip.body.items.len(), 4, "{tip:?}");
    assert!(
        tip.body
            .items
            .iter()
            .all(|i| i.value.parse::<f64>().is_ok())
    );
    let text = c.render(100, 26, &state, Instant::now()).to_plain();
    assert!(text.contains('╭') && text.contains("#11"), "{text}");
}

const TOP_SPEC: &str = r#"{
  "type": "interval",
  "encode": {"x": "name", "y": "cpu", "color": "name"},
  "transform": [{"type": "groupX", "y": "sum"}, {"type": "sortX", "by": "y", "reverse": true, "slice": 20}],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [{"text": "cpu", "formatter": ".1f"}],
  "legend": false
}"#;

fn top_table(rows: &[(String, f64)]) -> Table {
    Table::from_rows(
        rows.iter()
            .map(|(n, c)| vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]),
    )
}

#[test]
fn top20_keeps_twenty_sorted_bars_aligned_with_labels() {
    let mut c = chart(TOP_SPEC);
    c.set_data(top_table(&ps::demo(3)));
    let raster = c
        .render(90, 26, &ChartState::default(), Instant::now())
        .clone();
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements.len(), 20, "只保留前 20");
    let mut cpus: Vec<(f64, String)> = ps::demo(3).into_iter().map(|(n, c)| (c, n)).collect();
    cpus.sort_by(|a, b| b.0.total_cmp(&a.0));
    // 每个进程名所在行都有柱子（对齐修复的回归测试）。
    for (_, name) in cpus.iter().take(20) {
        let row = (0..raster.height())
            .find(|&y| {
                raster
                    .row_text(y)
                    .trim_start()
                    .starts_with(&format!("{name} ┤"))
            })
            .unwrap_or_else(|| panic!("找不到 {name}"));
        assert!(
            raster.row_text(row).contains('█')
                || raster.row_text(row).contains('▏')
                || raster.row_text(row).contains('▌'),
            "{name} 行没有柱子:\n{}",
            raster.to_plain()
        );
    }
    // 第一行是最大的。
    let first = (0..raster.height())
        .find(|&y| raster.row_text(y).contains('┤'))
        .unwrap();
    assert!(raster.row_text(first).contains(&cpus[0].1));
}

#[test]
fn top20_colors_stay_stable_when_ranking_changes() {
    let mut c = chart(TOP_SPEC);
    let mut seen: std::collections::HashMap<String, termchart::color::Rgb> = Default::default();
    for tick in 0..12 {
        c.set_data(top_table(&ps::demo(tick)));
        c.render(90, 26, &ChartState::default(), Instant::now());
        for e in &c.plan().unwrap().elements {
            let name = e.x_value.to_string();
            if let Some(old) = seen.insert(name.clone(), e.color) {
                assert_eq!(old, e.color, "{name} 在第 {tick} 次更新时换了颜色");
            }
        }
    }
}

#[test]
fn top20_update_animates_bars_to_new_rank() {
    let mut c = chart(TOP_SPEC);
    c.set_animate_updates(true);
    let t0 = Instant::now();
    c.set_data(top_table(&ps::demo(0)));
    c.render(90, 26, &ChartState::default(), t0);
    c.set_data(top_table(&ps::demo(5)));
    c.render(90, 26, &ChartState::default(), t0);
    let next = c.next_frame(t0).expect("数据更新后应有动画帧");
    assert!(next <= t0 + Duration::from_millis(20));
    // 动画结束后不再请求帧。
    c.render(90, 26, &ChartState::default(), t0 + Duration::from_secs(2));
    assert!(c.next_frame(t0 + Duration::from_secs(2)).is_none());
}

#[test]
fn ps_output_parser_sums_by_command_name() {
    let rows = ps::parse(
        "  1.5 /usr/bin/zsh\n 0,5 /bin/zsh\n12.0 /Applications/X.app/Contents/MacOS/X\n bad line\n",
    );
    assert_eq!(
        rows,
        vec![("zsh".to_string(), 2.0), ("X".to_string(), 12.0)]
    );
}

#[test]
fn forked_prepare_on_another_thread_matches_in_place_append() {
    let rows = |from: u32, to: u32| -> Vec<Vec<(&'static str, Value)>> {
        (from..to)
            .map(|t| {
                vec![
                    ("t", Value::Num(f64::from(t))),
                    ("mbps", Value::Num(f64::from(t % 7))),
                    ("stream", Value::from(if t % 2 == 0 { "a" } else { "b" })),
                ]
            })
            .collect()
    };
    let mut in_place = chart(IPERF_SPEC);
    let mut forked = chart(IPERF_SPEC);
    for c in [&mut in_place, &mut forked] {
        c.set_window(Some(20));
        c.push_rows(rows(0, 15));
        c.prepare().unwrap();
    }
    in_place.push_rows(rows(15, 30));
    in_place.prepare().unwrap();

    let before = forked.prepare().unwrap().clone();
    let mut fork = forked.fork().expect("没有关键帧");
    let fork = std::thread::spawn(move || {
        fork.push_rows(rows(15, 30));
        fork.prepare().unwrap();
        fork
    })
    .join()
    .unwrap();
    // 副本在后台工作时，原图表的数据与 prepare 结果都不受影响。
    assert!(std::sync::Arc::ptr_eq(&before, forked.prepare().unwrap()));
    forked.adopt_prepared(fork);
    assert!(!std::sync::Arc::ptr_eq(&before, forked.prepare().unwrap()));

    let state = ChartState::default();
    let now = Instant::now();
    assert_eq!(
        forked.render(60, 16, &state, now).to_plain(),
        in_place.render(60, 16, &state, now).to_plain()
    );
}

/// 时间线 spec：点 + 居中的 text mark，`data` 与文字的 `style` 由调用方给。
/// 例：`timeline_spec("[]", "{}")` -> 三条泳道、x 轴 1975–2019 的空时间线。
fn timeline_spec(data: &str, text_style: &str) -> String {
    format!(
        r#"{{"type": "view", "title": "TeX 字体相关的时间线", "height": 288, "width": 1040,
  "data": {data},
  "encode": {{"x": "year", "y": "lane", "color": "lane"}},
  "scale": {{"x": {{"domainMin": 1975, "domainMax": 2019}},
             "y": {{"domain": ["TeX 本家", "通用字形格式", "数学字体新路线"]}}}},
  "axis": {{"x": {{"title": "年份", "labelFormatter": "d"}}, "y": {{"title": null}}}},
  "legend": false,
  "children": [
    {{"type": "point", "encode": {{"size": 6}}}},
    {{"type": "text", "encode": {{"text": "event"}}, "style": {text_style}}}]}}"#
    )
}

#[test]
fn timeline_text_near_axes_stays_whole_and_keeps_axis_labels() {
    let lanes = ["TeX 本家", "通用字形格式", "数学字体新路线"];
    // y 轴每个类别标签那一行：`┤` 左边只有标签本身（文字没有写进坐标轴的列）。
    let axis_intact = |text: &str| {
        for lane in lanes {
            let line = text
                .lines()
                .find(|l| l.contains('┤') && l.contains(lane))
                .unwrap_or_else(|| panic!("y 轴标签 {lane} 被盖掉:\n{text}"));
            assert_eq!(
                line.split('┤').next().unwrap().trim(),
                lane,
                "y 轴标签那一行混进了文字:\n{text}"
            );
        }
    };
    // 用户报告的原 spec：1977 年的居中文字越过绘图区左边，曾把 "TeX 本家┤" 盖成 "TeX 本家n┤th"。
    let reported = timeline_spec(
        r#"[
    {"year": 1977, "lane": "TeX 本家", "event": "Knuth 开始写 TeX", "dy": -14},
    {"year": 1979, "lane": "TeX 本家", "event": "METAFONT 初版", "dy": 14},
    {"year": 1982, "lane": "TeX 本家", "event": "TeX82：TFM / DVI", "dy": -14},
    {"year": 1986, "lane": "TeX 本家", "event": "CM 定稿（卷 E）", "dy": 14},
    {"year": 1984, "lane": "通用字形格式", "event": "PostScript + Type1", "dy": -14},
    {"year": 1990, "lane": "通用字形格式", "event": "Type1 规范公开", "dy": 14},
    {"year": 2016, "lane": "数学字体新路线", "event": "STIX Two", "dy": 14}]"#,
        r#"{"dy": {"expr": "d.dy"}, "fontSize": 11, "textAlign": "center"}"#,
    );
    // 预览（80 列）与 TUI Live Panel（约 130 列）两种宽度。
    for w in [80, 130] {
        let text = chart(&reported)
            .render(w, 18, &ChartState::default(), Instant::now())
            .to_plain();
        axis_intact(&text);
        // 逐行的 `dy: {expr: "d.dy"}`（±14px）把同一泳道的事件错开到泳道上一行 / 下一行。
        let rows: Vec<&str> = text.lines().collect();
        let row_of = |pat: &str| {
            rows.iter()
                .position(|l| l.contains(pat))
                .unwrap_or_else(|| panic!("{pat} 不完整:\n{text}"))
        };
        let lane_row = |lane: &str| row_of(&format!("{lane} ┤"));
        let (tex, fonts) = (lane_row("TeX 本家"), lane_row("通用字形格式"));
        assert_eq!(row_of("Kn"), tex - 1, "dy -14 应在泳道上一行:\n{text}");
        assert_eq!(row_of("METAFONT"), tex + 1, "dy 14 应在泳道下一行:\n{text}");
        // 错开之后，泳道上下两行的相邻事件不再互相盖掉。
        assert_eq!(row_of("PostScript + Type1"), fonts - 1, "{text}");
        assert_eq!(row_of("Type1 规范公开"), fonts + 1, "{text}");
        if w == 130 {
            assert_eq!(row_of("METAFONT 初版"), tex + 1, "{text}");
            assert_eq!(row_of("CM 定稿（卷 E）"), tex + 1, "{text}");
        }
    }
    // 单独的文字：左边那条整块挪进绘图区；往下偏移到 x 轴上的那条收回绘图区最后一行。
    let alone = timeline_spec(
        r#"[{"year": 1976, "lane": "TeX 本家", "event": "Knuth 开始写 TeX"},
    {"year": 2000, "lane": "数学字体新路线", "event": "STIX Two 数学字体"}]"#,
        r#"{"dy": 80, "textAlign": "center"}"#,
    );
    for w in [80, 130] {
        let text = chart(&alone)
            .render(w, 18, &ChartState::default(), Instant::now())
            .to_plain();
        axis_intact(&text);
        let rows: Vec<&str> = text.lines().collect();
        let axis_row = rows
            .iter()
            .position(|l| l.contains('└'))
            .unwrap_or_else(|| panic!("x 轴线被盖掉:\n{text}"));
        assert!(
            rows[axis_row].trim_start().starts_with("└┬"),
            "x 轴线被盖掉:\n{text}"
        );
        assert!(
            rows[axis_row + 1].contains("1975"),
            "x 轴刻度被盖掉:\n{text}"
        );
        // 文字左端贴着绘图区左边（y 轴线那一列的右边）。
        let col = |line: &str, pat: &str| {
            unicode_width::UnicodeWidthStr::width(&line[..line.find(pat).unwrap()])
        };
        let knuth = rows
            .iter()
            .find(|l| l.contains("Knuth 开始写 TeX"))
            .unwrap_or_else(|| panic!("文字不完整:\n{text}"));
        assert_eq!(
            col(knuth, "Knuth"),
            col(rows[axis_row], "└") + 1,
            "文字没贴着绘图区左边:\n{text}"
        );
        let stix = rows
            .iter()
            .position(|l| l.contains("STIX Two 数学字体"))
            .unwrap_or_else(|| panic!("文字不完整:\n{text}"));
        assert_eq!(stix + 1, axis_row, "文字应收回到 x 轴上一行:\n{text}");
    }
}
