//! 宿主浅色 / 深色背景下的图表对照（gsdv 注入 `theme: {type: "gsdv", background}` 的方式）：
//! `cargo run --release -p eguichart --features offscreen --example theme_modes -- <输出目录>`
//!
//! 折线、面积、带标签的柱、带图例的环图各画在 gsdv 浅色（#FFFFFF）与深色（#0B1016）底上，
//! 输出 `<name>-light.png` / `<name>-dark.png`。

use egui::Color32;
use eguichart::Chart;
use eguichart::offscreen::{Offscreen, render_spec};

const CHARTS: [(&str, &str); 7] = [
    (
        "line",
        r#"{"type":"line","data":[{"t":0,"v":20,"k":"p50"},{"t":1,"v":24,"k":"p50"},{"t":2,"v":22,"k":"p50"},{"t":3,"v":27,"k":"p50"},
        {"t":0,"v":40,"k":"p95"},{"t":1,"v":46,"k":"p95"},{"t":2,"v":43,"k":"p95"},{"t":3,"v":50,"k":"p95"},
        {"t":0,"v":60,"k":"p99"},{"t":1,"v":71,"k":"p99"},{"t":2,"v":64,"k":"p99"},{"t":3,"v":75,"k":"p99"}],
        "encode":{"x":"t","y":"v","color":"k"},"axis":{"x":{"title":"seconds"},"y":{"title":"latency ms"}}}"#,
    ),
    (
        "area",
        r#"{"type":"area","data":[{"h":0,"v":10},{"h":5,"v":300},{"h":10,"v":1500},{"h":15,"v":1700},{"h":20,"v":1900},{"h":23,"v":1100}],
        "encode":{"x":"h","y":"v"},"style":{"fillOpacity":0.4},"axis":{"x":{"title":"yesterday (hour)"}}}"#,
    ),
    (
        "bars",
        r#"{"type":"interval","data":[{"p":"/api/search","n":290},{"p":"/api/orders","n":289},{"p":"/api/users","n":232},{"p":"/api/cart","n":167},{"p":"/api/pay","n":85}],
        "encode":{"x":"p","y":"n","color":"p"},"coordinate":{"transform":[{"type":"transpose"}]},
        "labels":[{"text":"n","position":"inside"}],"legend":false}"#,
    ),
    (
        "donut",
        r#"{"type":"interval","data":[{"c":"2xx","n":920},{"c":"3xx","n":40},{"c":"4xx","n":30},{"c":"5xx","n":10}],
        "encode":{"y":"n","color":"c"},"transform":[{"type":"stackY"}],
        "coordinate":{"type":"theta","innerRadius":0.6},"labels":[{"text":"c","position":"outside"}]}"#,
    ),
    (
        "gauge",
        r#"{"type":"gauge","data":{"value":{"target":120,"total":400,"name":"score"}},"legend":false}"#,
    ),
    (
        "liquid",
        r#"{"type":"liquid","data":0.42,"style":{"outlineBorder":4,"outlineDistance":8}}"#,
    ),
    (
        "bubbles",
        r#"{"type":"point","data":[{"x":1,"y":2,"s":10,"c":"a"},{"x":2,"y":4,"s":40,"c":"b"},{"x":3,"y":3,"s":90,"c":"a"}],
        "encode":{"x":"x","y":"y","size":"s","color":"c"},"legend":{"color":{"layout":{"justifyContent":"center"}}}}"#,
    ),
];

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/eg-theme".into());
    std::fs::create_dir_all(&out).expect("输出目录");
    let mut off = Offscreen::with_system_fonts();
    for (mode, bg) in [("light", "#FFFFFF"), ("dark", "#0B1016")] {
        off.clear = Color32::from_hex(bg).expect("hex");
        for (name, spec) in CHARTS {
            let mut v: serde_json::Value = serde_json::from_str(spec).expect("spec");
            v["theme"] = serde_json::json!({"type": "gsdv", "background": bg});
            let mut chart = Chart::from_json(&v.to_string()).expect("chart");
            let img = render_spec(&mut off, &mut chart, 480, 300, 1.0);
            let path = std::path::Path::new(&out).join(format!("{name}-{mode}.png"));
            img.save_png(&path).expect("png");
        }
    }
    println!("wrote {out}");
}
