//! 性能关卡（仅 release 检查耗时）：数字来自 `cargo run --release -p termchart --example bench`
//! 在 160×48 画布上的实测，上限约为实测 p99 的 3 倍，防止回退。
//!
//! 运行：`cargo test -p termchart --release --test perf_gates`
//!
//! 关卡量的是延迟：测试框架默认并行跑测试，百万点的关卡会和别的关卡抢 CPU。每个关卡先拿 [`serial`] 的锁，
//! 整个文件里同一时刻只跑一个，默认的 `cargo test` 也不用 `--test-threads=1`。

#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/iperf3.rs"]
mod iperf3;
#[path = "../examples/support/ps.rs"]
mod ps;

use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Column, Input, Opt, Table, Value};

/// 关卡之间互斥（见模块文档）。
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 拿到串行锁（前一个关卡 panic 留下的毒化不影响后面的关卡）。
///
/// 示例：`let _serial = serial();` 放在关卡开头，持有到关卡结束。
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

const W: u16 = 160;
const H: u16 = 48;

fn chart(spec: &str) -> Chart {
    Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()))
}

fn p99(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[((v.len() - 1) as f64 * 0.99) as usize]
}

#[cfg(not(debug_assertions))]
#[test]
fn streaming_append_and_render_stays_under_4ms() {
    let _serial = serial();
    let mut c = chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"}}"#);
    c.set_x_window("t", Some(60.0));
    let mut samples = Vec::new();
    for second in 1..=300 {
        let line = iperf3::demo_line(second, 4);
        let t = Instant::now();
        let rows = iperf3::parse_line(&line, true);
        c.push_rows(rows.into_iter().map(|s| {
            vec![
                ("t", Value::Num(s.t)),
                ("stream", Value::from(s.stream)),
                ("mbps", Value::Num(s.mbps)),
            ]
        }));
        c.render(W, H, &ChartState::default(), Instant::now());
        if second > 60 {
            samples.push(t.elapsed());
        }
    }
    let p = p99(samples);
    eprintln!("流式追加 + 渲染 p99 {p:?}");
    assert!(p < Duration::from_millis(4), "流式追加 + 渲染 p99 {p:?}");
}

/// 悬停：移动指针 + 重绘。安静机器（load < 3）实测 p99 0.29–0.42 ms，上限取约 3 倍。
#[cfg(not(debug_assertions))]
#[test]
fn hover_rerender_stays_under_1200us() {
    let _serial = serial();
    let mut c = chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"}}"#);
    for second in 1..=60 {
        let rows = iperf3::parse_line(&iperf3::demo_line(second, 4), true);
        c.push_rows(rows.into_iter().map(|s| {
            vec![
                ("t", Value::Num(s.t)),
                ("stream", Value::from(s.stream)),
                ("mbps", Value::Num(s.mbps)),
            ]
        }));
    }
    let mut state = ChartState::default();
    c.render(W, H, &state, Instant::now());
    let mut samples = Vec::new();
    for i in 0..300u16 {
        let t = Instant::now();
        for a in c.handle(&state, Input::Move(10 + i % 140, 20)) {
            state.apply(a);
        }
        c.render(W, H, &state, Instant::now());
        samples.push(t.elapsed());
    }
    let p = p99(samples);
    eprintln!("悬停重绘 p99 {p:?}");
    assert!(p < Duration::from_micros(1200), "悬停重绘 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn top20_replace_and_render_stays_under_4ms() {
    let _serial = serial();
    let mut c = chart(
        r#"{"type":"interval","encode":{"x":"name","y":"cpu","color":"name"},
        "transform":[{"type":"groupX","y":"sum"},{"type":"sortX","by":"y","reverse":true,"slice":20}],
        "coordinate":{"transform":[{"type":"transpose"}]},"labels":[{"text":"cpu","formatter":".1f"}],"legend":false}"#,
    );
    let mut samples = Vec::new();
    for tick in 0..200 {
        let mut rows = ps::demo(tick);
        rows.extend((0..275).map(|i| (format!("proc{i}"), (i % 13) as f64 * 0.1)));
        let table = Table::from_rows(
            rows.iter()
                .map(|(n, c)| vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]),
        );
        let t = Instant::now();
        c.set_data(table);
        c.render(W, H, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    let p = p99(samples);
    eprintln!("Top 20 更新 p99 {p:?}");
    assert!(p < Duration::from_millis(4), "Top 20 更新 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn million_point_line_layout_and_render_stays_under_60ms() {
    let _serial = serial();
    let n = 1_000_000;
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    table.set_column(
        "y",
        Column::Num((0..n).map(|i| ((i as f64) * 0.001).sin() * 100.0).collect()),
    );
    let mut c = chart(r#"{"type":"line","encode":{"x":"x","y":"y"}}"#);
    c.set_data(table);
    c.prepare().unwrap();
    let mut samples = Vec::new();
    for i in 0..10 {
        let t = Instant::now();
        c.render(W - (i % 2), H, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    let p = p99(samples);
    eprintln!("100 万点 layout + render p99 {p:?}");
    assert!(
        p < Duration::from_millis(60),
        "100 万点 layout + render p99 {p:?}"
    );
    // 降采样后的点数与宽度成正比，而不是与数据量成正比。
    let points = c.plan().unwrap().elements[0].points.len();
    assert!(points < usize::from(W) * 2 * 4 + 8, "{points}");
}

#[test]
fn line_point_count_is_bounded_by_width_in_any_profile() {
    let _serial = serial();
    let n = 200_000;
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    table.set_column("y", Column::Num((0..n).map(|i| (i % 100) as f64).collect()));
    let mut c = chart(r#"{"type":"line","encode":{"x":"x","y":"y"}}"#);
    c.set_data(table);
    c.render(80, 20, &ChartState::default(), Instant::now());
    let points = c.plan().unwrap().elements[0].points.len();
    assert!(points <= 80 * 2 * 4 + 8, "{points}");
}

/// M4 金字塔：100 万点建一次（O(n)），之后每次缩放 / 平移只查询 O(桶数 · log n)，
/// 结果与重新扫描的 `m4` 逐行相同。实测（Intel 笔记本，release，1920 桶）：全范围 m4 扫描 p99 约 7 ms，
/// 金字塔查询 p99 约 1.7 ms（单独测中位数约 0.75 ms，内存延迟为主）；10% 窗口 0.74 ms 对 0.37 ms。
/// 建立约 21 ms。
#[cfg(not(debug_assertions))]
#[test]
fn m4_pyramid_query_on_million_points_stays_under_5ms() {
    let _serial = serial();
    use termchart::stat::{M4Pyramid, m4};
    let n = 1_000_000u32;
    let rows: Vec<u32> = (0..n).collect();
    let xs: Vec<f64> = (0..n).map(|i| f64::from(i) * 0.5).collect();
    let ys: Vec<f64> = (0..n)
        .map(|i| (f64::from(i) * 0.001).sin() * 100.0 + f64::from((i * 7919) % 41))
        .collect();
    let (x, y) = (|r: u32| xs[r as usize], |r: u32| ys[r as usize]);
    let t = Instant::now();
    let pyramid = M4Pyramid::new(&rows, x, y).expect("有序");
    let build = t.elapsed();
    let buckets = 1920;
    // 全范围与 10% 的缩放窗口。
    for (x0, x1) in [(f64::NEG_INFINITY, f64::INFINITY), (200_000.0, 250_000.0)] {
        let sub: Vec<u32> = rows
            .iter()
            .copied()
            .filter(|&r| x(r) >= x0 && x(r) <= x1)
            .collect();
        let mut scan = Vec::new();
        let mut query = Vec::new();
        let mut expected = Vec::new();
        let mut got = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            expected = m4(&sub, x, y, buckets);
            scan.push(t.elapsed());
            let t = Instant::now();
            got = pyramid.query(x0, x1, buckets);
            query.push(t.elapsed());
        }
        assert_eq!(got, expected);
        let (scan, query) = (p99(scan), p99(query));
        eprintln!(
            "M4 [{x0}, {x1}] {} 行：m4 扫描 p99 {scan:?}，金字塔查询 p99 {query:?}（建立 {build:?}）",
            sub.len()
        );
        assert!(query < Duration::from_millis(5), "金字塔查询 p99 {query:?}");
    }
}

/// 内联行数据的 spec 文本（`{"x":…,"y":…,"c":"a"}` 行；30 万行约 11 MB）。
fn row_spec(rows: usize) -> String {
    let mut s = String::from(r#"{"type":"point","encode":{"x":"x","y":"y","color":"c"},"data":["#);
    for i in 0..rows {
        if i > 0 {
            s.push(',');
        }
        let x = (i as f64 * 0.618_033_988_7).fract() * 100.0;
        let y = (i * 7919 % 100_000) as f64 / 1000.0 - 50.0;
        s.push_str(&format!(
            r#"{{"x":{x:.3},"y":{y},"c":"{}"}}"#,
            ["a", "b", "c", "d"][i % 4]
        ));
    }
    s.push_str("]}");
    s
}

/// 打开带 30 万点图表的文档：spec 文本 → prepare 完成（gsdv 后台构建图表的主要耗时）。
/// 实测约 130 ms（`termchart::json` 解析并直接建列式表 ~100 ms，prepare ~25 ms；旧路径经
/// `serde_json::Value` 与行对象约 900 ms），取 3 次的最小值。
#[cfg(not(debug_assertions))]
#[test]
fn json_spec_with_300k_rows_parses_and_prepares_under_400ms() {
    let _serial = serial();
    let text = row_spec(300_000);
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        let chart = Chart::from_json(&text).expect("合法 spec");
        best = best.min(t.elapsed());
        assert!(matches!(chart.spec().get("data"), Opt::Table(t) if t.len() == 300_000));
        drop(chart);
    }
    eprintln!("30 万行 JSON spec → prepare：{best:?}");
    assert!(
        best < Duration::from_millis(400),
        "30 万行 JSON spec → prepare {best:?}"
    );
}
