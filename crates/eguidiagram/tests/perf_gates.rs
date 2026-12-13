//! 浏览性能关卡（只在 release 下断言）：
//!
//! ```sh
//! cd crates/eguidiagram && cargo test --release --test perf_gates -- --nocapture
//! ```
//!
//! 200 个节点（树 + 跨层边 + 回边 + 子图）的 flowchart 与 300 条消息的时序图，放进 720×480 的
//! `eguidiagram::view::show`，脚本化地平移 / 缩放 / 滚动 160 帧：一帧（输入 + 迁移 + 生成形状 + 细分，
//! 不含 GPU）中位数 < 4ms、p95 < 12ms。布局只在第一帧之前做一次（宿主缓存几何）。

#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use egui::{Event, Key, Modifiers, Pos2, vec2};
use eguidiagram::view::{Browse, Options, show};
use std::time::Instant;

/// 确定性的伪随机数（线性同余）。
struct Lcg(u64);

impl Lcg {
    /// `0..n` 里的下一个数。示例：`Lcg(7).next(10)` -> 固定的某个 `0..10`。
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

/// 200 个节点：分层的树、带标签的边、菱形、跨层边与回边、4 个子图（与 diagram 的布局关卡同构）。
///
/// 示例：`flowchart_200()` -> 以 `flowchart TD` 开头、约 270 行的源码。
fn flowchart_200() -> String {
    let mut rng = Lcg(7);
    let mut s = String::from("flowchart TD\n");
    for i in 1..200u64 {
        let parent = rng.next(i);
        if i % 7 == 0 {
            s.push_str(&format!("  n{parent} -->|step {i}| n{i}[Node {i}]\n"));
        } else if i % 11 == 0 {
            s.push_str(&format!("  n{parent} -.-> n{i}{{Check {i}}}\n"));
        } else {
            s.push_str(&format!("  n{parent} --> n{i}(Task {i})\n"));
        }
    }
    for _ in 0..60 {
        let (a, b) = (rng.next(200), rng.next(200));
        s.push_str(&format!("  n{a} --> n{b}\n"));
    }
    for g in 0..4u64 {
        s.push_str(&format!("  subgraph g{g} [Group {g}]\n"));
        for k in 0..8u64 {
            s.push_str(&format!("    n{}\n", 20 + g * 40 + k));
        }
        s.push_str("  end\n");
    }
    s
}

/// 300 条消息、6 个参与者的时序图。
///
/// 示例：`sequence_300()` -> 以 `sequenceDiagram` 开头。
fn sequence_300() -> String {
    let mut s = String::from("sequenceDiagram\n");
    for i in 0..300 {
        let (a, b) = (i % 6, (i * 5 + 1) % 6);
        s.push_str(&format!("  P{a}->>P{b}: message {i}\n"));
    }
    s
}

/// 按键按下事件。示例：`press(Key::ArrowDown)` -> 一个 `Event::Key`。
fn press(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// 跑 160 帧浏览，返回每帧毫秒数（已排序）。
///
/// 示例：`frames(&flowchart_200())` -> 160 个数。
fn frames(src: &str) -> Vec<f64> {
    let ctx = egui::Context::default();
    // 字体在第一帧之后才可用（布局要量字）。
    let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
    let style = eguidiagram::Style::mermaid();
    let geom = std::sync::Arc::new(
        eguidiagram::layout::layout(&mermaid::parse(src).unwrap(), Some(&ctx), &style).unwrap(),
    );
    let mut state = Browse::default();
    let mut anim = eguidiagram::cpu_anim::CpuAnim::default();
    let size = vec2(720.0, 560.0);
    let center = Pos2::new(360.0, 280.0);
    let mut times = Vec::new();
    for i in 0..170 {
        let events = match i {
            0 => Vec::new(),
            // 点一下取得焦点。
            1 => vec![
                Event::PointerMoved(center),
                Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            2 => vec![Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            _ => match i % 5 {
                0 => vec![press(Key::ArrowRight)],
                1 => vec![press(Key::ArrowDown)],
                2 => vec![Event::Zoom(1.1)],
                3 => vec![Event::Zoom(1.0 / 1.1)],
                _ => vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -40.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: Modifiers::NONE,
                }],
            },
        };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(f64::from(i) * 0.016),
            events,
            ..Default::default()
        };
        let t = Instant::now();
        let out = ctx.run_ui(raw, |ui| {
            show(
                ui,
                &geom,
                &style,
                &mut state,
                &mut anim,
                &Options::default(),
            );
        });
        let _ = ctx.tessellate(out.shapes, 1.0);
        if i >= 10 {
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    times
}

#[cfg(not(debug_assertions))]
#[test]
fn browsing_200_node_flowchart_and_300_message_sequence_stays_under_frame_budget() {
    for (name, src) in [
        ("flowchart 200", flowchart_200()),
        ("sequence 300", sequence_300()),
    ] {
        let t = frames(&src);
        let (med, p95) = (t[t.len() / 2], t[t.len() * 95 / 100]);
        eprintln!(
            "{name}: browse frame median {med:.3}ms p95 {p95:.3}ms max {:.3}ms",
            t[t.len() - 1]
        );
        assert!(med < 4.0, "{name} median {med}ms");
        assert!(p95 < 12.0, "{name} p95 {p95}ms");
    }
}
