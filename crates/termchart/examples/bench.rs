//! 性能测量：`cargo run --release -p termchart --example bench`。
//! 输出各场景每次更新 + 渲染的耗时（中位数 / p99），用来设定 `tests/perf_gates.rs` 的上限。

#[path = "support/iperf3.rs"]
mod iperf3;
#[path = "support/ps.rs"]
#[allow(dead_code)] // bench 只用 demo 数据，不解析真实 ps 输出。
mod ps;

use std::time::{Duration, Instant};
use termchart::{Chart, ChartState, Column, Input, Opt, Table, Value};

fn chart(spec: &str) -> Chart {
    Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()))
}

fn report(name: &str, mut samples: Vec<Duration>) {
    samples.sort();
    let p = |q: f64| samples[((samples.len() - 1) as f64 * q) as usize];
    println!(
        "{name:<44} p50 {:>9.3}ms  p99 {:>9.3}ms  (n={})",
        p(0.5).as_secs_f64() * 1e3,
        p(0.99).as_secs_f64() * 1e3,
        samples.len()
    );
}

fn main() {
    let (w, h) = (160u16, 48u16);
    // 1. iperf3：4 个流 + 合计，60 秒窗口，每秒一个区间。
    let mut c = chart(r#"{"type":"line","encode":{"x":"t","y":"mbps","color":"stream"}}"#);
    c.set_x_window("t", Some(60.0));
    let mut samples = Vec::new();
    for second in 1..=400 {
        let line = iperf3::demo_line(second, 4);
        let t = Instant::now();
        let s = iperf3::parse_line(&line, true);
        c.push_rows(s.into_iter().map(|s| {
            vec![
                ("t", Value::Num(s.t)),
                ("stream", Value::from(s.stream)),
                ("mbps", Value::Num(s.mbps)),
            ]
        }));
        c.render(w, h, &ChartState::default(), Instant::now());
        if second > 100 {
            samples.push(t.elapsed());
        }
    }
    report("iperf3: 追加 1 个区间(5 行) + 渲染", samples);

    // 2. 悬停：只有交互状态变化（布局缓存命中）。
    let mut state = ChartState::default();
    let mut samples = Vec::new();
    for i in 0..400u16 {
        let t = Instant::now();
        for a in c.handle(&state, Input::Move(10 + i % 140, 20)) {
            state.apply(a);
        }
        c.render(w, h, &state, Instant::now());
        samples.push(t.elapsed());
    }
    report("iperf3: 悬停移动（tooltip + 十字线）", samples);

    // 3. Top 20：300 个进程整体替换 + groupX + sortX + 渲染。
    let mut c = chart(
        r#"{"type":"interval","encode":{"x":"name","y":"cpu","color":"name"},
        "transform":[{"type":"groupX","y":"sum"},{"type":"sortX","by":"y","reverse":true,"slice":20}],
        "coordinate":{"transform":[{"type":"transpose"}]},"labels":[{"text":"cpu","formatter":".1f"}],"legend":false}"#,
    );
    let mut samples = Vec::new();
    for tick in 0..300 {
        let mut rows = ps::demo(tick);
        for i in 0..275 {
            rows.push((format!("proc{i}"), (i % 13) as f64 * 0.1));
        }
        let table = Table::from_rows(
            rows.iter()
                .map(|(n, c)| vec![("name", Value::from(n.as_str())), ("cpu", Value::Num(*c))]),
        );
        let t = Instant::now();
        c.set_data(table);
        c.render(w, h, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    report("top20: 替换 300 行 + 汇总排序 + 渲染", samples);

    // 4. 大数据：100 万点折线（自动 M4 降采样）。
    let n = 1_000_000;
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..n).map(|i| i as f64).collect()));
    table.set_column(
        "y",
        Column::Num(
            (0..n)
                .map(|i| ((i as f64) * 0.001).sin() * 100.0 + (i % 97) as f64)
                .collect(),
        ),
    );
    let mut c = chart(r#"{"type":"line","encode":{"x":"x","y":"y"}}"#);
    let t = Instant::now();
    c.set_data(table);
    c.prepare().unwrap();
    let prep = t.elapsed();
    let mut samples = Vec::new();
    for i in 0..20 {
        let t = Instant::now();
        // 尺寸变化强制重新布局。
        c.render(w - (i % 2), h, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    println!(
        "{:<44} {:>9.3}ms",
        "1M 点折线: prepare（一次）",
        prep.as_secs_f64() * 1e3
    );
    report("1M 点折线: layout + render", samples);
    let mut layout_only = Vec::new();
    let mut render_only = Vec::new();
    for i in 0..20 {
        let t = Instant::now();
        c.layout(w - 2 - (i % 2), h, &ChartState::default());
        layout_only.push(t.elapsed());
        let t = Instant::now();
        c.render(w - 2 - (i % 2), h, &ChartState::default(), Instant::now());
        render_only.push(t.elapsed());
    }
    report("1M 点折线: 仅 layout", layout_only);
    report("1M 点折线: 仅 render（布局已缓存）", render_only);

    // 5. 表达式样式的散点：每个图元按行求 fill / opacity / stroke 表达式（布局热路径）。
    let rows: Vec<String> = (0..5000)
        .map(|i| format!(r#"{{"x":{},"y":{},"v":{}}}"#, i % 97, (i * 37) % 89, i % 10))
        .collect();
    let mut c = chart(&format!(
        r#"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y"}},
            "style":{{"fill":"d.v > 5 ? 'red' : 'steelblue'","fillOpacity":"d.v / 10",
                      "stroke":"d.v % 2 === 0 ? '#333' : '#999'"}}}}"#,
        rows.join(",")
    ));
    let mut samples = Vec::new();
    for i in 0..30 {
        let t = Instant::now();
        c.render(w - (i % 2), h, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    report("5k 点表达式样式: layout + render", samples);
    let mut samples = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        c.render(w, h, &ChartState::default(), Instant::now());
        samples.push(t.elapsed());
    }
    report("5k 点表达式样式: 仅 render（布局已缓存）", samples);

    // 6. enter 动画进行中的帧：2000 根柱，每帧插值 + 渲染。
    let rows: Vec<String> = (0..2000)
        .map(|i| format!(r#"{{"k":"c{i}","v":{}}}"#, (i * 13) % 50 + 1))
        .collect();
    let mut c = chart(&format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"k","y":"v"}},
            "animate":{{"enter":{{"duration":1000000}}}}}}"#,
        rows.join(",")
    ));
    let t0 = Instant::now();
    c.animate_enter(t0);
    let mut samples = Vec::new();
    for i in 0..200 {
        let t = Instant::now();
        c.render(w, h, &ChartState::default(), t0 + Duration::from_millis(i));
        samples.push(t.elapsed());
    }
    report("2000 柱 enter 动画帧", samples);
}
