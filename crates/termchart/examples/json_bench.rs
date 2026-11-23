//! JSON spec 解析耗时：`cargo run --release -p termchart --example json_bench -- 300000`
use std::time::Instant;
use termchart::{Chart, Opt};

fn spec(rows: usize) -> String {
    let mut s = String::from(r#"{"type":"point","encode":{"x":"x","y":"y","color":"c"},"data":["#);
    let mut seed = 12345u64;
    for i in 0..rows {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = (seed >> 11) as f64 / (1u64 << 53) as f64 * 100.0;
        let y = ((seed >> 7) % 100000) as f64 / 1000.0 - 50.0;
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            r#"{{"x":{x:.3},"y":{y},"c":"{}"}}"#,
            ["a", "b", "c", "d"][i % 4]
        ));
    }
    s.push_str("]}");
    s
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let rows: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(300_000);
    let text = spec(rows);
    eprintln!("rows {rows}, {:.1} MB", text.len() as f64 / 1e6);
    if std::env::args().nth(2).as_deref() == Some("loop") {
        for _ in 0..40 {
            drop(termchart::json::parse(&text).unwrap());
        }
        return;
    }
    for _ in 0..3 {
        let t = Instant::now();
        let _: serde::de::IgnoredAny = serde_json::from_str(&text).unwrap();
        println!("floor: IgnoredAny {:.0} ms", ms(t));
        let t = Instant::now();
        let opt = termchart::json::parse(&text).unwrap();
        let a = ms(t);
        let t = Instant::now();
        let mut chart = Chart::new(opt);
        chart.prepare().unwrap();
        let d = ms(t);
        let t = Instant::now();
        drop(chart);
        let e = ms(t);
        println!(
            "new: parse {a:.0} prepare {d:.0} dropChart {e:.0} total {:.0} ms",
            a + d + e
        );
    }
    if std::env::args().nth(2).as_deref() == Some("new") {
        return;
    }
    for _ in 0..2 {
        let t = Instant::now();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let a = ms(t);
        let t = Instant::now();
        let opt = Opt::from_json(&value);
        let b = ms(t);
        let t = Instant::now();
        let table = termchart::opts::table_of(opt.get("data"));
        println!("old: table_of(Arr) {:.0} ms", ms(t));
        drop(table);
        let t = Instant::now();
        drop(value);
        let c = ms(t);
        let t = Instant::now();
        let mut chart = Chart::new(opt);
        chart.prepare().unwrap();
        let d = ms(t);
        let t = Instant::now();
        drop(chart);
        let e = ms(t);
        println!(
            "old: serde {a:.0} conv {b:.0} dropValue {c:.0} prepare {d:.0} dropChart {e:.0} total {:.0} ms",
            a + b + c + d + e
        );
    }
}
