//! 图交互探针（G6 behaviors，`docs/g6-design.md` §9.7）：脚本化的 egui 事件序列逐帧喂给
//! `eguidiagram::graph_view::show_graph`，宿主一侧照常处理拖动结束（按新坐标重建）与折叠（带覆盖重新解析、
//! 布局）。每一步出一张拼图：左边是控件的 CPU 离屏帧（浏览 + 交互全貌），右边是同一视图、同一交互状态下
//! GPU 场景的离屏帧（状态经状态 buffer，不重建场景）。不开窗口。
//!
//! ```sh
//! cd crates/eguidiagram
//! cargo run --release --features gpu,offscreen --example graph_probe -- [--g6 DIR] [--out DIR] [--only NAME]
//! ```
//!
//! 输出：`<out>/<场景>/NN-<步骤>.png` 与 `<out>/<场景>/steps.txt`（每步的选中 / 悬停 / 折叠 / 拖动与宿主动作）。

use diagram::Diagram;
use diagram::network::Network;
use egui::{
    Event, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, vec2,
};
use eguidiagram::Style;
use eguidiagram::gpu::{ElemState, GpuScene, VizGpu, compile, offscreen, slot_styles};
use eguidiagram::graph_view::{GraphView, Plugins, elem_state, show_graph};
use eguidiagram::offscreen::{Image, Offscreen};
use eguidiagram::view::Options;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vizcomp::graph::{Action, Behaviors, Elem, Topology};
use vizshape::geom::Geometry;

/// 指针移到 `p`（带修饰键）、按下或松开左键。示例：`button(p, true, NONE)` -> 两个事件。
fn button(p: Pos2, pressed: bool, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::PointerMoved(p),
        Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        },
    ]
}

/// 修饰键变化事件（egui 从它更新 `modifiers`）。示例：`mods(SHIFT)` -> 一个事件。
fn mods(m: Modifiers) -> Event {
    Event::ModifiersChanged(m)
}

/// 一个探针场景的状态。
struct Probe {
    /// 渲染器（字体、CPU 离屏）。
    off: Offscreen,
    /// GPU（没有 adapter 时只出 CPU 帧）。
    gpu: Option<VizGpu>,
    /// 外观。
    style: Style,
    /// 窗口尺寸。
    size: (f32, f32),
    /// 时间（秒）。
    time: f64,
    /// 控件状态。
    gv: GraphView,
    /// G6 options 源码。
    src: String,
    /// 折叠覆盖。
    overrides: g6::Overrides,
    /// 当前的图模型。
    net: Network,
    /// 当前几何。
    geom: Arc<Geometry>,
    /// 控件在屏幕上的矩形（上一帧）。
    rect: egui::Rect,
    /// 输出目录。
    out: PathBuf,
    /// 步数。
    n: usize,
    /// steps.txt。
    log: String,
    /// 浏览选项。
    opts: Options,
}

impl Probe {
    /// 新场景：解析、布局、按 G6 的 behaviors / plugins 配控件。示例：`Probe::new(off, gpu, src, out)`。
    fn new(gpu: Option<VizGpu>, src: String, out: PathBuf, trees: bool) -> Probe {
        let mut off = Offscreen::new();
        off.scale = 2.0;
        let ix = g6::interaction(&src);
        let mut gv = GraphView::new(if ix.has_behaviors {
            ix.behaviors
        } else {
            Behaviors::browse()
        });
        gv.trees = trees;
        gv.plugins = Plugins {
            tooltip: ix.plugins.tooltip,
            grid_line: ix.plugins.grid_line.map(|g| {
                (
                    g.size as f32,
                    egui::Color32::from_rgb(g.stroke.0, g.stroke.1, g.stroke.2),
                    g.follow,
                )
            }),
            watermark: ix.plugins.watermark.clone(),
        };
        let net = match g6::parse(&src).map(|p| p.diagram) {
            Ok(Diagram::Network(n)) => n,
            _ => Network::default(),
        };
        let style = Style::default();
        let geom = Arc::new(lay(&net, &off.ctx, &style).unwrap_or_default());
        let _ = std::fs::create_dir_all(&out);
        let mut p = Probe {
            off,
            gpu,
            style,
            size: (720.0, 520.0),
            time: 1.0,
            gv,
            src,
            overrides: g6::Overrides::default(),
            net,
            geom,
            rect: egui::Rect::NOTHING,
            out,
            n: 0,
            log: String::new(),
            opts: Options {
                max_height: 500.0,
                minimap_hide_after: 0.0,
                ..Options::default()
            },
        };
        p.relayout();
        p
    }

    /// 重新解析（带折叠覆盖）并布局。示例：折叠 combo1 之后 -> combo1 画成节点。
    fn reparse(&mut self) {
        if let Ok(Diagram::Network(n)) =
            g6::parse_state(&self.src, &g6::Limits::default(), &self.overrides).map(|p| p.diagram)
        {
            self.net = n;
        }
        self.relayout();
    }

    /// 按当前模型布局，换几何（`Arc` 换了：GPU 缓存与命中索引重建）。
    fn relayout(&mut self) {
        if let Ok(g) = lay(&self.net, &self.off.ctx, &self.style) {
            self.geom = Arc::new(g);
        }
        // 折叠着的（树节点、画成节点的 combo）：命中索引里标成可展开。
        let net = &self.net;
        self.gv.folded = net
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                self.overrides.collapsed.get(&n.id) == Some(&true)
                    || net.combos.iter().any(|c| c.id == n.id)
            })
            .map(|(i, _)| i)
            .collect();
    }

    /// 宿主处理控件交上来的动作：拖完按新坐标重建（不重跑布局，force 则重跑），折叠带覆盖重新解析。
    ///
    /// 示例：`DragEnd { elems: [Node(2)], offset: (40, 20) }` -> 节点 2 的中心平移后按预设坐标重建。
    fn host(&mut self, actions: &[Action]) -> Vec<String> {
        let mut notes = Vec::new();
        for a in actions {
            match a {
                Action::DragEnd {
                    elems,
                    offset,
                    relayout,
                } => {
                    let ix = self.gv.index(&self.geom);
                    let centers: Vec<Option<(f64, f64)>> = (0..self.net.nodes.len())
                        .map(|i| {
                            let c = ix.center(Elem::Node(i))?;
                            Some(if elems.contains(&Elem::Node(i)) {
                                (c.0 + offset.0, c.1 + offset.1)
                            } else {
                                c
                            })
                        })
                        .collect();
                    self.net = self.net.with_centers(&centers, *relayout);
                    self.relayout();
                    notes.push(format!(
                        "host: rebuilt after drag {elems:?} by ({:.0}, {:.0})",
                        offset.0, offset.1
                    ));
                }
                Action::ToggleCollapse(e) => {
                    let id = match e {
                        Elem::Combo(c) => self.net.combos.get(*c).map(|c| c.id.clone()),
                        Elem::Node(i) => self.net.nodes.get(*i).map(|n| n.id.clone()),
                        Elem::Edge(_) => None,
                    };
                    if let Some(id) = id {
                        // combo：展开的 → 折叠；画成节点的 combo（已折叠）→ 展开；树节点：切换。
                        let is_combo = self.net.combos.iter().any(|c| c.id == id);
                        let next = match e {
                            Elem::Combo(_) => true,
                            _ if is_combo => false,
                            _ => !self.overrides.collapsed.get(&id).copied().unwrap_or(false),
                        };
                        self.overrides.collapsed.insert(id.clone(), next);
                        // 重新解析后下标会变：清掉按下标记的状态（宿主应按 id 迁移；探针从简）。
                        self.gv.state = vizcomp::graph::State::default();
                        self.reparse();
                        notes.push(format!(
                            "host: {} `{id}` -> relayout",
                            if next { "collapse" } else { "expand" }
                        ));
                    }
                }
                _ => {}
            }
        }
        notes
    }

    /// 跑一帧。示例：`p.frame(vec![])` -> (CPU 帧, 宿主动作)。
    fn frame(&mut self, events: Vec<Event>) -> (Image, Vec<Action>) {
        self.time += 0.05;
        let (geom, style, opts) = (self.geom.clone(), self.style.clone(), self.opts);
        let gv = &mut self.gv;
        let mut rect = self.rect;
        let mut actions = Vec::new();
        let img = self.off.run(self.size, events, self.time, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let r = show_graph(ui, &geom, &style, gv, &opts);
                rect = r.response.rect;
                actions = r.actions;
            });
        });
        self.rect = rect;
        (img, actions)
    }

    /// 内容点 → 屏幕（按上一帧的视图）。示例：节点中心 -> 指针要去的位置。
    fn screen(&self, p: (f64, f64)) -> Pos2 {
        let v = self.gv.browse.view.unwrap_or_default();
        let pad = f64::from(self.opts.pad);
        let s = v.scale;
        Pos2::new(
            self.rect.min.x + ((p.0 + pad - v.x) * s) as f32,
            self.rect.min.y + ((p.1 + pad - v.y) * s) as f32,
        )
    }

    /// 元素中心的屏幕位置。示例：`at(Node(0))` -> 节点 0 的中心。
    fn at(&mut self, e: Elem) -> Pos2 {
        let ix = self.gv.index(&self.geom);
        let c = ix.center(e).unwrap_or((0.0, 0.0));
        self.screen(c)
    }

    /// 一步：事件帧（宿主处理动作；有重建时再跑一帧）+ 保存拼图与状态。示例：`p.step("click", events)`。
    fn step(&mut self, name: &str, events: Vec<Event>) {
        let (mut img, actions) = self.frame(events);
        let notes = self.host(&actions);
        if !notes.is_empty() {
            img = self.frame(Vec::new()).0;
        }
        let gpu_img = self.gpu_frame();
        let shot = match &gpu_img {
            Some(g) => hstack(&[&img, g]),
            None => img,
        };
        let file = self.out.join(format!("{:02}-{name}.png", self.n));
        let _ = shot.save_png(&file);
        let st = &self.gv.state;
        let _ = writeln!(
            self.log,
            "{:02} {name}: selected {:?} hover {:?} active {} region {} drag {:?} actions {:?} {}",
            self.n,
            st.selected,
            st.hover,
            st.active.len(),
            st.region.is_some(),
            st.drag.as_ref().map(|d| (d.elems.len(), d.offset)),
            actions.iter().map(short).collect::<Vec<_>>(),
            notes.join("; ")
        );
        self.n += 1;
        let _ = std::fs::write(self.out.join("steps.txt"), &self.log);
    }

    /// 同一视图、同一交互状态下 GPU 场景的离屏帧（整个窗口大小，图在控件的位置）。
    fn gpu_frame(&mut self) -> Option<Image> {
        let gpu = self.gpu.as_ref()?;
        let v = self.gv.browse.view?;
        let s = v.scale as f32;
        let data = compile(&self.off.ctx, &self.geom, &self.style, s);
        let scene = GpuScene::upload(
            gpu,
            data,
            &slot_styles(
                false,
                s,
                self.gv.behaviors.click_select.is_some_and(|c| c.unselected),
            ),
        );
        let st: ElemState = elem_state(&self.gv.state, &scene.elements);
        let o = self.screen((0.0, 0.0));
        let (w, h, rgba) = offscreen::render(
            gpu,
            &scene,
            [self.size.0, self.size.1],
            self.off.scale,
            [o.x, o.y],
            s,
            egui::Color32::WHITE,
            &st,
        )
        .ok()?;
        Some(Image {
            width: w,
            height: h,
            rgba,
        })
    }
}

/// 动作的短写（steps.txt）。示例：`Select({Node(1)})` -> `"select 1"`。
fn short(a: &Action) -> String {
    match a {
        Action::Select(s) => format!("select {}", s.len()),
        Action::DragEnd { elems, .. } => format!("drag-end {}", elems.len()),
        Action::ToggleCollapse(e) => format!("toggle {e:?}"),
        other => format!("{other:?}").chars().take(30).collect(),
    }
}

/// 横向拼图。示例：两张 100×50 -> 200×50。
fn hstack(imgs: &[&Image]) -> Image {
    let w: u32 = imgs.iter().map(|i| i.width).sum::<u32>() + 8 * (imgs.len() as u32 - 1);
    let h = imgs.iter().map(|i| i.height).max().unwrap_or(1);
    let mut out = Image::filled(w, h, egui::Color32::from_gray(90));
    let mut x0 = 0;
    for img in imgs {
        for y in 0..img.height {
            for x in 0..img.width {
                let s = ((y * img.width + x) * 4) as usize;
                let d = ((y * w + x0 + x) * 4) as usize;
                out.rgba[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
            }
        }
        x0 += img.width + 8;
    }
    out
}

/// 读一个语料文件。示例：`load(dir, "behavior-select-click")` -> 源码。
fn load(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap_or_default()
}

fn main() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let dir = arg("--g6").map_or(home.join(".cache/gsdv-work/g6/site"), PathBuf::from);
    let out = arg("--out").map_or(home.join(".cache/gsdv-work/g6-p4/shots/gui"), PathBuf::from);
    let only = arg("--only");
    let gpu = VizGpu::headless().ok();
    if let Some(g) = &gpu {
        g.warm_up();
    }
    let run = |name: &str| only.as_deref().is_none_or(|o| o == name);
    let shift = Modifiers::SHIFT;
    let none = Modifiers::NONE;

    if run("select") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-select-click"),
            out.join("select"),
            false,
        );
        p.step("initial", vec![]);
        let a = p.at(Elem::Node(0));
        p.step("hover-node0", vec![Event::PointerMoved(a)]);
        p.step("press", button(a, true, none));
        p.step("click-node0-degree1", button(a, false, none));
        let b = p.at(Elem::Node(4));
        p.step("shift", vec![mods(shift)]);
        p.step("shift-press", button(b, true, shift));
        p.step("shift-click-node4-multi", button(b, false, shift));
        p.step("unshift", vec![mods(none)]);
        let blank = p.screen((-6.0, -6.0));
        p.step("press-blank", button(blank, true, none));
        p.step("click-blank-clears", button(blank, false, none));
    }
    if run("hover") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-highlight-element-activate-relations"),
            out.join("hover"),
            false,
        );
        p.step("initial", vec![]);
        // 度数最大的节点。
        let ix = p.gv.index(&p.geom);
        let r = p.rect.shrink(20.0);
        let hub = (0..ix.nodes.len())
            .filter(|&i| {
                ix.center(Elem::Node(i))
                    .is_some_and(|c| r.contains(p.screen(c)))
            })
            .max_by_key(|&i| ix.adjacent(Elem::Node(i)).len())
            .unwrap_or(0);
        let a = p.at(Elem::Node(hub));
        p.step("hover-hub", vec![Event::PointerMoved(a)]);
        p.step("leave", vec![Event::PointerGone]);
    }
    if run("drag") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-select-click"),
            out.join("drag"),
            false,
        );
        p.step("initial", vec![]);
        let a = p.at(Elem::Node(2));
        p.step("press-node2", button(a, true, none));
        for k in 1..=3 {
            p.step(
                &format!("drag-{k}"),
                vec![Event::PointerMoved(a + vec2(25.0, 12.0) * k as f32)],
            );
        }
        p.step("release-rebuild", button(a + vec2(75.0, 36.0), false, none));
    }
    if run("zoom") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "plugin-grid-line-basic"),
            out.join("zoom"),
            false,
        );
        p.gv.behaviors.zoom_canvas = true;
        p.step("initial", vec![]);
        let a = p.at(Elem::Node(0));
        for k in 0..2 {
            p.step(
                &format!("zoom-in-{k}"),
                vec![Event::PointerMoved(a), Event::Zoom(1.4)],
            );
        }
        let blank = p.rect.min + vec2(300.0, 300.0);
        p.step("press-blank", button(blank, true, none));
        p.step("pan-1", vec![Event::PointerMoved(blank - vec2(60.0, 40.0))]);
        p.step(
            "pan-2",
            vec![Event::PointerMoved(blank - vec2(120.0, 80.0))],
        );
        p.step("release", button(blank - vec2(120.0, 80.0), false, none));
        let w = vec![
            Event::PointerMoved(a),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, 120.0),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Wheel,
                modifiers: Modifiers::COMMAND,
            },
        ];
        p.step("cmd-wheel-zoom", w);
    }
    if run("collapse-combo") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-combo-collapse-expand"),
            out.join("collapse-combo"),
            false,
        );
        p.step("initial", vec![]);
        // 点在 combo 框里、但不在成员上：框的左上角往里 4px。
        let ix = p.gv.index(&p.geom);
        let r = ix
            .combos
            .iter()
            .flatten()
            .next()
            .copied()
            .unwrap_or_default();
        let c = p.screen((r.x + 4.0, r.y + 4.0));
        // 这个示例的 collapse-expand 是单击触发（combo2）。
        p.step("press", button(c, true, none));
        p.step("click-collapse", button(c, false, none));
        // 折叠后 combo 画成节点：找它（id 与 combo 相同的节点）。
        let i = p
            .net
            .nodes
            .iter()
            .position(|n| p.net.combos.iter().any(|c| c.id == n.id));
        if let Some(i) = i {
            let a = p.at(Elem::Node(i));
            p.time += 1.0;
            p.step("press", button(a, true, none));
            p.step("click-expand", button(a, false, none));
        }
    }
    if run("collapse-tree") {
        let mut src = load(&dir, "layout-compact-box-basic");
        // 树示例没写 behaviors：浏览默认（双击折叠）。
        if src.is_empty() {
            src = load(&dir, "scene-case-tree-graph-indented-tree");
        }
        let mut p = Probe::new(gpu.clone(), src, out.join("collapse-tree"), true);
        p.gv.behaviors = Behaviors::browse();
        p.step("initial", vec![]);
        // 有子节点、不是根的第一个节点。
        let ix = p.gv.index(&p.geom);
        let pick = (1..ix.nodes.len())
            .find(|&i| ix.collapsible(Elem::Node(i)))
            .unwrap_or(0);
        let a = p.at(Elem::Node(pick));
        p.step("press", button(a, true, none));
        p.step("click", button(a, false, none));
        p.step("press2", button(a, true, none));
        p.step("dblclick-collapse-subtree", button(a, false, none));
        let id = p.overrides.collapsed.keys().next().cloned();
        if let Some(id) = id {
            let i = p.net.nodes.iter().position(|n| n.id == id).unwrap_or(0);
            let a = p.at(Elem::Node(i));
            p.time += 1.0;
            p.step("press", button(a, true, none));
            p.step("click", button(a, false, none));
            p.step("press2", button(a, true, none));
            p.step("dblclick-expand", button(a, false, none));
        }
    }
    if run("brush") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-select-brush"),
            out.join("brush"),
            false,
        );
        p.step("initial", vec![]);
        let a = p.screen((-6.0, -6.0));
        p.step("press", button(a, true, none));
        p.step("brush-1", vec![Event::PointerMoved(a + vec2(120.0, 80.0))]);
        p.step("brush-2", vec![Event::PointerMoved(a + vec2(260.0, 200.0))]);
        p.step(
            "release-select",
            button(a + vec2(260.0, 200.0), false, none),
        );
    }
    if run("lasso") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-select-lasso"),
            out.join("lasso"),
            false,
        );
        p.step("initial", vec![]);
        let a = p.screen((-6.0, -6.0));
        p.step("shift", vec![mods(shift)]);
        p.step("press", button(a, true, shift));
        for (k, d) in [(300.0, 20.0), (320.0, 260.0), (20.0, 300.0)]
            .iter()
            .enumerate()
        {
            p.step(
                &format!("lasso-{k}"),
                vec![Event::PointerMoved(a + vec2(d.0, d.1))],
            );
        }
        p.step(
            "release-select",
            button(a + vec2(20.0, 300.0), false, shift),
        );
    }
    if run("focus") {
        let mut p = Probe::new(
            gpu.clone(),
            load(&dir, "behavior-focus-basic"),
            out.join("focus"),
            false,
        );
        p.opts.max_height = 200.0;
        p.step("initial", vec![]);
        let a = p.at(Elem::Node(2));
        p.step("press", button(a, true, none));
        p.step("click-focus", button(a, false, none));
    }
    println!("probe frames in {}", out.display());
}

/// 节点-边图 → 几何（egui 字形测量，同 `diagram::egui::layout`）。示例：两个节点 -> 两个节点的几何。
fn lay(
    net: &Network,
    ctx: &egui::Context,
    style: &Style,
) -> Result<Geometry, diagram::diag::Error> {
    let parsed = diagram::Parsed {
        diagram: Diagram::Network(net.clone()),
        title: None,
        warnings: Vec::new(),
        config: Default::default(),
    };
    diagram::egui::layout(&parsed, Some(ctx), style)
}
