//! 浏览交互探针：脚本化的 egui 事件序列逐帧喂给 `eguidiagram::view::show`，每一步出一张 PNG，
//! 并把视图状态写进 `steps.txt`。不开窗口（离屏渲染）。
//!
//! ```sh
//! cd crates/eguidiagram && cargo run --release --features offscreen --example browse_probe -- \
//!   a.mmd --out ~/.cache/gsdv-work/mermaid-r3/probe-gui/a [--size 720x620] [--bench]
//! ```
//!
//! 页面：标题 + 一段文字 + 图（在外层 ScrollArea 里，验证未聚焦时滚轮滚页面）+ 一段文字。
//! 步骤：初始 → 未聚焦滚轮 → 点击聚焦 → 方向键 → 滚轮 → Ctrl+滚轮缩放 → 拖动 → `0` / `1` / `+` / `-`
//! → 小地图点击 → 双击 → 向下滚过表头 → 空闲 2 秒（小地图淡出）→ 指针靠近右下角（小地图重现）。`--bench`：再跑 200 帧平移 / 缩放，打印每帧耗时的中位数与 p95。

use egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, vec2,
};
use eguidiagram::cpu_anim::CpuAnim;
use eguidiagram::offscreen::Offscreen;
use eguidiagram::view::{Browse, Options, show};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

/// 一个按键按下 + 松开。
///
/// 示例：`key(Key::ArrowRight)` -> 两个事件。
fn key(k: Key) -> Vec<Event> {
    [true, false]
        .into_iter()
        .map(|pressed| Event::Key {
            key: k,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        })
        .collect()
}

/// 指针移到 `p` 并按下 / 松开左键。
///
/// 示例：`button(p, true)` -> `[PointerMoved(p), PointerButton { pressed: true, .. }]`。
fn button(p: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(p),
        Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

/// 在 `p` 处滚轮 `dy` 点（带修饰键）。
///
/// 示例：`wheel(p, -120.0, Modifiers::NONE)` -> 向下滚 120 点。
fn wheel(p: Pos2, dy: f32, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(p),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Wheel,
            modifiers,
        },
    ]
}

/// 探针状态：离屏渲染器、浏览状态、页面滚动位置。
struct Probe {
    /// 渲染器。
    off: Offscreen,
    /// 外观。
    style: eguidiagram::Style,
    /// 图。
    geom: Arc<vizshape::geom::Geometry>,
    /// 浏览状态（宿主持有）。
    state: Browse,
    /// 动画（宿主持有）。
    anim: CpuAnim,
    /// 窗口尺寸。
    size: (f32, f32),
    /// 时间（秒）。
    time: f64,
    /// 图在屏幕上的矩形（上一帧）。
    rect: egui::Rect,
    /// 外层页面的滚动位置（上一帧）。
    page_y: f32,
}

impl Probe {
    /// 跑一帧：事件喂进去，返回图像。
    ///
    /// 示例：`p.frame(key(Key::ArrowRight))` -> 这一帧的图。
    fn frame(&mut self, events: Vec<Event>) -> eguidiagram::offscreen::Image {
        self.time += 0.05;
        let (geom, style) = (&self.geom, &self.style);
        let (state, anim) = (&mut self.state, &mut self.anim);
        let mut rect = self.rect;
        let mut page_y = self.page_y;
        let img = self.off.run(self.size, events, self.time, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let out = egui::ScrollArea::vertical()
                    .id_salt("page")
                    .show(ui, |ui| {
                        ui.heading("Browse probe");
                        ui.label("Text above the diagram. The wheel scrolls this page until the diagram is focused.");
                        rect = show(ui, geom, style, state, anim, &Options::default()).rect;
                        for i in 0..12 {
                            ui.label(format!("Text below the diagram, line {i}."));
                        }
                    });
                page_y = out.state.clamped_offset().y;
            });
        });
        self.rect = rect;
        self.page_y = page_y;
        img
    }

    /// 一步：事件帧 + 几帧空闲（让平滑滚动走完），返回最后一帧。
    ///
    /// 示例：`p.step(wheel(..))` -> 滚动结束后的图。
    fn step(&mut self, events: Vec<Event>) -> eguidiagram::offscreen::Image {
        let mut img = self.frame(events);
        for _ in 0..8 {
            img = self.frame(Vec::new());
        }
        img
    }
}

/// 入口：解析参数、排版、跑脚本步骤并保存每步 PNG。示例：`browse_probe a.mmd --out d` -> `d/00-initial.png` …
fn main() {
    let mut args = std::env::args().skip(1);
    let mut file = None;
    let mut out = PathBuf::from("browse-probe");
    let mut size = (720.0f32, 620.0f32);
    let mut bench = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().unwrap_or_default().into(),
            "--size" => {
                let v = args.next().unwrap_or_default();
                if let Some((w, h)) = v.split_once('x') {
                    size = (w.parse().unwrap_or(720.0), h.parse().unwrap_or(420.0));
                }
            }
            "--bench" => bench = true,
            _ => file = Some(a),
        }
    }
    let Some(file) = file else {
        eprintln!("usage: browse_probe <file.mmd> [--out dir] [--size WxH] [--bench]");
        std::process::exit(2);
    };
    let src = std::fs::read_to_string(&file).expect("read input");
    let (off, style) = Offscreen::with_mermaid_fonts();
    off.ctx.set_visuals(egui::Visuals::light());
    let parsed = mermaid::parse(&src).expect("parse");
    let geom = eguidiagram::layout::layout(&parsed, Some(&off.ctx), &style).expect("layout");
    std::fs::create_dir_all(&out).expect("out dir");
    let mut p = Probe {
        off,
        style,
        geom: Arc::new(geom),
        state: Browse::default(),
        anim: CpuAnim::default(),
        size,
        time: 0.0,
        rect: egui::Rect::NOTHING,
        page_y: 0.0,
    };
    let mut log = String::new();
    let save = |p: &Probe, name: &str, img: eguidiagram::offscreen::Image, log: &mut String| {
        img.save_png(&out.join(format!("{name}.png"))).expect("png");
        let v = p.state.view.unwrap_or_default();
        let _ = writeln!(
            log,
            "{name}: scale {:.3} x {:.1} y {:.1} mode {:?} page_y {:.1}",
            v.scale, v.x, v.y, v.mode, p.page_y
        );
    };
    let img = p.step(Vec::new());
    save(&p, "00-initial", img, &mut log);
    let c = p.rect.center();
    let img = p.step(wheel(c, -120.0, Modifiers::NONE));
    save(&p, "01-wheel-unfocused-scrolls-page", img, &mut log);
    // 页面滚回顶部（仍未聚焦），后面的帧里图完整可见。
    let c = p.rect.center();
    p.step(wheel(c, 400.0, Modifiers::NONE));
    let c = p.rect.center();
    // 焦点只经右上角的 `keys` 徽标取得：先把指针移到图上（徽标出现），再按徽标。
    p.step(vec![Event::PointerMoved(c)]);
    let badge = p.rect.right_top() + egui::vec2(-14.0, 15.0);
    let mut ev = button(badge, true);
    ev.extend(button(badge, false));
    let img = p.step(ev);
    save(&p, "02-click-focus", img, &mut log);
    let mut ev = key(Key::ArrowRight);
    ev.extend(key(Key::ArrowRight));
    ev.extend(key(Key::ArrowDown));
    let img = p.step(ev);
    save(&p, "03-keys-right2-down1", img, &mut log);
    let img = p.step(wheel(c, -160.0, Modifiers::NONE));
    save(&p, "04-wheel-focused-pans", img, &mut log);
    let img = p.step(vec![Event::PointerMoved(c), Event::Zoom(1.5)]);
    save(&p, "05-ctrl-wheel-zoom-in-at-cursor", img, &mut log);
    let mut ev = button(c, true);
    ev.push(Event::PointerMoved(c + vec2(-30.0, -10.0)));
    p.frame(ev);
    p.frame(vec![Event::PointerMoved(c + vec2(-120.0, -60.0))]);
    let img = p.step(button(c + vec2(-120.0, -60.0), false));
    save(&p, "06-drag-pans", img, &mut log);
    let img = p.step(key(Key::Num0));
    save(&p, "07-key0-fit-width", img, &mut log);
    let img = p.step(key(Key::Num1));
    save(&p, "08-key1-actual", img, &mut log);
    let img = p.step(key(Key::Plus));
    save(&p, "09-plus", img, &mut log);
    let img = p.step(key(Key::Minus));
    save(&p, "10-minus", img, &mut log);
    // 小地图：按当前视图算出它的位置，点缩略图右下四分之一处（跳到图的右下部分）；滚动条点竖条
    //（没有就横条）的四分之三处。
    let opts = Options::default();
    let view = p.state.view.unwrap_or_default();
    let size = (p.rect.width(), p.rect.height());
    let gutters = eguidiagram::view::bar_gutters(&p.geom, &p.style, &opts, &view, size);
    let fr = eguidiagram::view::frame(
        &p.geom,
        &p.style,
        &opts,
        (size.0 - gutters.0, size.1 - gutters.1),
    );
    let m = match eguidiagram::view::minimap_layout(&view, &fr, &opts, gutters) {
        Some(mm) => {
            let b = match mm {
                vizcomp::minimap::Minimap::Bars(bars) => bars
                    .vertical
                    .or(bars.horizontal)
                    .map_or(mm.bounds(), |bar| bar.track),
                vizcomp::minimap::Minimap::Thumbnail(t) => t.rect,
            };
            p.rect.min + vec2((b.x + b.w * 0.75) as f32, (b.y + b.h * 0.75) as f32)
        }
        None => p.rect.right_bottom() - vec2(48.0, 28.0),
    };
    let mut ev = button(m, true);
    ev.extend(button(m, false));
    let img = p.step(ev);
    save(&p, "11-minimap-click", img, &mut log);
    let mut ev = button(c, true);
    ev.extend(button(c, false));
    ev.extend(button(c, true));
    ev.extend(button(c, false));
    let img = p.step(ev);
    save(&p, "12-double-click-toggle", img, &mut log);
    let mut ev = key(Key::ArrowDown);
    for _ in 0..12 {
        ev.extend(key(Key::ArrowDown));
    }
    let img = p.step(ev);
    save(&p, "13-scrolled-down-frozen-header", img, &mut log);
    // 小地图自动隐藏：指针留在图中间、2 秒不操作 -> 淡出；指针移到右下角附近 -> 重新出现。
    p.frame(vec![Event::PointerMoved(c)]);
    let mut img = p.step(Vec::new());
    for _ in 0..40 {
        img = p.frame(Vec::new());
    }
    save(&p, "14-idle-minimap-hidden", img, &mut log);
    let img = p.step(vec![Event::PointerMoved(
        p.rect.right_bottom() - vec2(20.0, 20.0),
    )]);
    save(&p, "15-pointer-near-minimap", img, &mut log);
    std::fs::write(out.join("steps.txt"), &log).expect("steps");
    print!("{log}");
    if bench {
        let mut times = Vec::new();
        for i in 0..200 {
            let ev = match i % 4 {
                0 => key(Key::ArrowRight),
                1 => key(Key::ArrowDown),
                2 => vec![Event::PointerMoved(c), Event::Zoom(1.1)],
                _ => vec![Event::PointerMoved(c), Event::Zoom(1.0 / 1.1)],
            };
            let t = std::time::Instant::now();
            // 只量 egui 一帧（输入 + 布局 + 生成形状 + 细分），不含软件光栅。
            p.time += 0.05;
            let (geom, style) = (&p.geom, &p.style);
            let (state, anim) = (&mut p.state, &mut p.anim);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(p.size.0, p.size.1),
                )),
                time: Some(p.time),
                events: ev,
                ..Default::default()
            };
            let out = p.off.ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show(ui, geom, style, state, anim, &Options::default());
                });
            });
            let _ = p.off.ctx.tessellate(out.shapes, 1.0);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "frame ms: median {:.3} p95 {:.3} max {:.3} ({} prims)",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1],
            p.geom.prims.len()
        );
    }
}
