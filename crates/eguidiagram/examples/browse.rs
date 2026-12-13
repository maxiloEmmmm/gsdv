//! 浏览演示（开窗口手动试）：一个或几个 mermaid 文件，每个放进 `eguidiagram::view::show`，外层可滚动。
//!
//! ```sh
//! cd crates/eguidiagram && cargo run --release --features demo --example browse -- a.mmd [b.mmd …]
//! ```
//!
//! 点右上角 `keys` 徽标取得焦点；拖动 / 滚轮（有焦点时）平移，Ctrl/Cmd + 滚轮以指针为中心缩放，方向键平移，`+` / `-`
//! 缩放，`0` 适应宽度，`1` 原尺寸，双击在两者间切换，点小地图跳转。

use eguidiagram::cpu_anim::CpuAnim;
use eguidiagram::view::{Browse, Options, show};
use std::sync::Arc;

/// 演示窗口：每个文件一张图与它的浏览状态。
struct Demo {
    /// `(文件名, 布局结果或错误, 浏览状态, 动画)`。
    items: Vec<(
        String,
        Result<Arc<vizshape::geom::Geometry>, String>,
        Browse,
        CpuAnim,
    )>,
    /// 外观。
    style: eguidiagram::Style,
    /// 源码（第一帧按 egui 字体布局）。
    sources: Vec<(String, String)>,
}

impl eframe::App for Demo {
    /// 每帧：第一次按 egui 字体排版各文件，之后每张图一个浏览控件。示例：两个文件 -> 两个标题 + 两张图。
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.items.is_empty() {
            for (name, src) in &self.sources {
                let geom = mermaid::parse(src)
                    .and_then(|p| eguidiagram::layout::layout(&p, Some(ui.ctx()), &self.style))
                    .map(Arc::new)
                    .map_err(|e| e.to_string());
                self.items
                    .push((name.clone(), geom, Browse::default(), CpuAnim::default()));
            }
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label("Click the keys badge (top right) to focus a diagram. Drag / wheel pan, Ctrl+wheel zoom, arrows, + - 0 1, double-click, minimap.");
                for (name, geom, state, anim) in &mut self.items {
                    ui.heading(name.as_str());
                    match geom {
                        Ok(g) => {
                            show(ui, g, &self.style, state, anim, &Options::default());
                        }
                        Err(e) => {
                            ui.colored_label(egui::Color32::RED, e.as_str());
                        }
                    }
                    ui.add_space(16.0);
                }
            });
        });
    }
}

/// 入口：命令行参数是 mermaid 文件。示例：`browse a.mmd b.mmd` -> 一个窗口两张图。
fn main() -> eframe::Result {
    let sources: Vec<(String, String)> = std::env::args()
        .skip(1)
        .map(|f| {
            let src = std::fs::read_to_string(&f).unwrap_or_else(|e| format!("%% {e}"));
            (f, src)
        })
        .collect();
    eframe::run_native(
        "eguidiagram browse",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(Demo {
                items: Vec::new(),
                style: eguidiagram::Style::mermaid(),
                sources,
            }))
        }),
    )
}
