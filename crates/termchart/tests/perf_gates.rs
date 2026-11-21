//! 性能关卡（仅 release 检查耗时）：数字来自 `cargo run --release -p termchart --example bench`
//! 在 160×48 画布上的实测，上限约为实测 p99 的 3 倍，防止回退。
//!
//! 运行：`cargo test -p termchart --release --test perf_gates`

#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

#[path = "../examples/support/iperf3.rs"]
mod iperf3;
#[path = "../examples/support/ps.rs"]
mod ps;

use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Column, Input, Opt, Table, Value};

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
    assert!(p < Duration::from_millis(4), "流式追加 + 渲染 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn hover_rerender_stays_under_1500us() {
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
    assert!(p < Duration::from_micros(1500), "悬停重绘 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn top20_replace_and_render_stays_under_4ms() {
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
    assert!(p < Duration::from_millis(4), "Top 20 更新 p99 {p:?}");
}

#[cfg(not(debug_assertions))]
#[test]
fn million_point_line_layout_and_render_stays_under_60ms() {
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
