//! termchart `examples/custom_effects.rs` 的像素版：同一组 spec 与注册的自定义图形（G 图形树、
//! 闭包、slider handleIconShape、图例 itemMarker、框选遮罩……）用 eguichart 画成 PNG。
//!
//! `cargo run --release -p eguichart --features offscreen --example custom_effects -- [输出目录] [名字]`

#[allow(dead_code)]
#[path = "../../termchart/examples/custom_effects.rs"]
mod effects;

use eguichart::Chart;
use eguichart::offscreen::Offscreen;
use std::time::Instant;
use termchart::ChartState;

fn main() {
    effects::register_shapes();
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "/tmp/eg-effects".into());
    let only = args.next();
    std::fs::create_dir_all(&out).expect("输出目录");
    let mut off = Offscreen::with_system_fonts();
    let (w, h) = (640u32, 400u32);
    for (name, spec) in effects::specs() {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let mut chart = Chart::from_json(&spec).unwrap_or_else(|e| panic!("{name}: {e}"));
        for (src, c) in [
            ("logo:douyin", (20, 20, 20)),
            ("logo:kuaishou", (255, 102, 0)),
            ("logo:wechat", (7, 193, 96)),
            ("logo:chrome", (66, 133, 244)),
        ] {
            let _ = chart
                .core_mut()
                .provide_image_rgba(src, 8, 8, effects::logo(c));
        }
        let mut state = ChartState::default();
        if name == "focus-context" {
            // 框选中的样子：遮罩 + 两端手柄（像素坐标）。
            let (w, h) = (w as u16, h as u16);
            state.brush = Some(((w * 3 / 10, h / 2), (w * 6 / 10, h / 2)));
        }
        let img = off.render(&mut chart, w, h, &state, Instant::now(), 1.0);
        let path = std::path::Path::new(&out).join(format!("{name}.png"));
        img.save_png(&path).expect("png");
        println!("{name}");
    }
}
