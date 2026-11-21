//! 把 JSON spec 渲染到终端：`cargo run -p termchart --example render -- spec.json [宽] [高] [--plain] [--hover x,y]`。
//! spec 为 `-` 时从标准输入读取。

use std::io::Read;
use termchart::{Chart, ChartState, color::ColorDepth};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().map(String::as_str).unwrap_or("-");
    let mut text = String::new();
    if path == "-" {
        std::io::stdin()
            .read_to_string(&mut text)
            .expect("读取标准输入");
    } else {
        text = std::fs::read_to_string(path).expect("读取 spec 文件");
    }
    let nums: Vec<u16> = args.iter().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (w, h) = (
        nums.first().copied().unwrap_or(80),
        nums.get(1).copied().unwrap_or(24),
    );
    let plain = args.iter().any(|a| a == "--plain");
    let mut state = ChartState::default();
    if let Some(i) = args.iter().position(|a| a == "--hover")
        && let Some((x, y)) = args.get(i + 1).and_then(|p| p.split_once(','))
    {
        state.pointer = Some((x.parse().unwrap_or(0), y.parse().unwrap_or(0)));
    }
    let mut chart = match Chart::from_json(&text) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let now = std::time::Instant::now();
    // 先渲染一次得到命中表（tooltip 依赖它），再带状态渲染。
    chart.render(w, h, &ChartState::default(), now);
    let raster = chart.render(w, h, &state, now);
    if plain {
        print!("{}", raster.to_plain());
    } else {
        print!("{}", raster.to_ansi(ColorDepth::TrueColor));
    }
}
