//! 终端图交互探针（`docs/g6-design.md` §9.7）：G6 文件 → `TermDiagram` 字符格 → `termdiagram::interact`，按脚本喂
//! 输入（悬停、单击、Tab / 空格、`c` 折叠、方向键平移），每步出一帧文字快照。宿主一侧的折叠：带覆盖重新解析、重排。
//!
//! ```sh
//! cd crates/termdiagram
//! cargo run --release --example graph_tui -- [--g6 DIR] [--out DIR] [--size 100x30]
//! ```
//!
//! 每步 `<out>/<场景>/NN-<步骤>.txt`：上半是视口文字，下半是状态掩码（`S` 选中、`A` active、`.` 弱化、`_` 光标，
//! 其余空格）；同名 `.ansi` 是带颜色与粗体的 ANSI（`cat` 着看）。

use diagram::Diagram;
use diagram::term::TermDiagram;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use termdiagram::grid::{Grid, attr};
use termdiagram::interact::{GraphBrowse, GraphInput, decorate};
use termdiagram::view::{Input, Key, Options, paint};
use vizcomp::graph::{Action, Behaviors, Elem, GraphKey, Topology};
use vizshape::geom::Geometry;

/// 一个场景。
struct Probe {
    /// 源码。
    src: String,
    /// 折叠覆盖。
    overrides: g6::Overrides,
    /// 字符格。
    grid: Grid,
    /// 字符格几何。
    geom: Geometry,
    /// 交互状态。
    gb: GraphBrowse,
    /// 视口。
    size: (u16, u16),
    /// 输出目录。
    out: PathBuf,
    /// 步数。
    n: usize,
    /// 节点 id（按下标，宿主把折叠动作换成 id）。
    ids: Vec<String>,
    /// combo id。
    combo_ids: Vec<String>,
    /// 树节点可折叠。
    trees: bool,
}

/// 解析（带覆盖）并在终端排版：返回字符格、几何、节点与 combo 的 id。
///
/// 示例：`layout(src, &Overrides::default(), 100)` -> 第一个放得下 100 列的排版。
fn layout(
    src: &str,
    ov: &g6::Overrides,
    width: usize,
) -> Option<(Grid, Geometry, Vec<String>, Vec<String>)> {
    let parsed = g6::parse_state(src, &g6::Limits::default(), ov).ok()?;
    let (ids, combos) = match &parsed.diagram {
        Diagram::Network(n) => (
            n.nodes.iter().map(|x| x.id.clone()).collect(),
            n.combos.iter().map(|x| x.id.clone()).collect(),
        ),
        _ => (Vec::new(), Vec::new()),
    };
    let mut d = TermDiagram::new(parsed);
    let (grid, attempt) = {
        let r = d.render(width).ok()?;
        (r.grid.clone(), r.attempt)
    };
    let geom = d.geometry(attempt).ok()?.clone();
    Some((grid, geom, ids, combos))
}

impl Probe {
    /// 新场景。示例：`Probe::new(src, out, (100, 30), false)`。
    fn new(src: String, out: PathBuf, size: (u16, u16), trees: bool) -> Option<Probe> {
        let ov = g6::Overrides::default();
        let (grid, geom, ids, combo_ids) = layout(&src, &ov, usize::from(size.0))?;
        let ix = g6::interaction(&src);
        let b = if ix.has_behaviors {
            ix.behaviors
        } else {
            Behaviors::browse()
        };
        let mut gb = GraphBrowse::new(&grid, &geom, size, b, trees);
        // 画成节点的（已折叠）combo：可展开。
        gb.index.folded = ids
            .iter()
            .enumerate()
            .filter(|(_, x)| combo_ids.contains(*x))
            .map(|(i, _)| i)
            .collect();
        let _ = std::fs::create_dir_all(&out);
        Some(Probe {
            src,
            overrides: ov,
            grid,
            geom,
            gb,
            size,
            out,
            n: 0,
            ids,
            combo_ids,
            trees,
        })
    }

    /// 宿主处理折叠：按 id 记覆盖、重新解析排版、重建交互状态（下标变了）。示例：`ToggleCollapse(Node(1))`。
    fn host(&mut self, actions: &[Action]) -> String {
        let mut note = String::new();
        for a in actions {
            let Action::ToggleCollapse(e) = a else {
                continue;
            };
            let (id, next) = match e {
                Elem::Combo(c) => (self.combo_ids.get(*c).cloned(), true),
                Elem::Node(i) => {
                    let id = self.ids.get(*i).cloned();
                    let is_combo = id.as_ref().is_some_and(|x| self.combo_ids.contains(x));
                    let folded = id
                        .as_ref()
                        .and_then(|x| self.overrides.collapsed.get(x).copied())
                        .unwrap_or(false);
                    (id, !is_combo && !folded)
                }
                Elem::Edge(_) => (None, false),
            };
            let Some(id) = id else { continue };
            self.overrides.collapsed.insert(id.clone(), next);
            if let Some((g, geom, ids, combos)) =
                layout(&self.src, &self.overrides, usize::from(self.size.0))
            {
                self.grid = g;
                self.geom = geom;
                self.ids = ids;
                self.combo_ids = combos;
                let b = self.gb.behaviors;
                let view = self.gb.browse;
                self.gb = GraphBrowse::new(&self.grid, &self.geom, self.size, b, self.trees);
                self.gb.browse = view;
                self.gb.browse.resize(&self.grid, self.size);
                self.gb.index.folded = self
                    .ids
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| self.overrides.get_folded(x) || self.combo_ids.contains(x))
                    .map(|(i, _)| i)
                    .collect();
            }
            let _ = write!(
                note,
                " host: {} `{id}` -> relayout",
                if next { "collapse" } else { "expand" }
            );
        }
        note
    }

    /// 一步：输入、宿主处理、出一帧。示例：`p.step("tab", GraphInput::Key(GraphKey::Next))`。
    fn step(&mut self, name: &str, ev: Option<GraphInput>) {
        let mut note = String::new();
        if let Some(ev) = ev {
            let (_, actions) = self
                .gb
                .apply(&self.grid, self.size, ev, &Options::default());
            note = self.host(&actions);
        }
        let mut out = paint(
            &self.grid,
            &self.gb.browse.view,
            self.size,
            None,
            &Options::default(),
        );
        decorate(&mut out, self.gb.offset(), &self.geom, &self.gb.state);
        let mut text = out.to_plain();
        text.push_str("\n---- state mask (S selected, A active, . dim, _ cursor) ----\n");
        for y in 0..out.height() {
            let line: String = (0..out.width())
                .map(|x| {
                    let c = out.cell(x, y);
                    if c.bg.is_some() && c.attrs & attr::BOLD != 0 {
                        'S'
                    } else if c.attrs & attr::BOLD != 0 && c.ch != ' ' {
                        'A'
                    } else if c.attrs & attr::UNDERLINE != 0 {
                        '_'
                    } else if c.attrs & attr::DIM != 0 && c.ch != ' ' {
                        '.'
                    } else {
                        ' '
                    }
                })
                .collect();
            text.push_str(line.trim_end());
            text.push('\n');
        }
        let st = &self.gb.state;
        let _ = write!(
            text,
            "\nselected {:?}\nhover {:?} active {}\ncursor {:?}\nview ({:.0}, {:.0}){note}\n",
            st.selected,
            st.hover,
            st.active.len(),
            st.cursor,
            self.gb.browse.view.x,
            self.gb.browse.view.y
        );
        let base = self.out.join(format!("{:02}-{name}", self.n));
        let _ = std::fs::write(base.with_extension("txt"), text);
        let _ = std::fs::write(base.with_extension("ansi"), out.to_ansi());
        self.n += 1;
    }

    /// 元素中心的视口格。示例：`at(Node(0))` -> `(x, y)`。
    fn at(&self, e: Elem) -> (u16, u16) {
        let (x, y) = self.gb.index.center(e).unwrap_or((0.0, 0.0));
        let (ox, oy) = self.gb.offset();
        (
            (x.floor() as i64 - ox).clamp(0, i64::from(self.size.0) - 1) as u16,
            (y.floor() as i64 - oy).clamp(0, i64::from(self.size.1) - 1) as u16,
        )
    }
}

/// 折叠覆盖的小工具。
trait Folded {
    /// id 当前是否折叠。示例：`{a: true}.get_folded("a")` -> `true`。
    fn get_folded(&self, id: &str) -> bool;
}

impl Folded for g6::Overrides {
    fn get_folded(&self, id: &str) -> bool {
        self.collapsed.get(id).copied().unwrap_or(false)
    }
}

/// 读语料文件。示例：`load(dir, "behavior-select-click")`。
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
    let out = arg("--out").map_or(home.join(".cache/gsdv-work/g6-p4/shots/tui"), PathBuf::from);
    let size = arg("--size")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((100u16, 30u16));

    if let Some(mut p) = Probe::new(
        load(&dir, "behavior-select-click"),
        out.join("select"),
        size,
        false,
    ) {
        p.step("initial", None);
        let a = p.at(Elem::Node(0));
        p.step("hover-node0", Some(GraphInput::Move(a.0, a.1)));
        p.step("click-node0", Some(GraphInput::Click(a.0, a.1, false)));
        let b = p.at(Elem::Node(4));
        p.step("shift-click-node4", Some(GraphInput::Click(b.0, b.1, true)));
        p.step("esc-clear", Some(GraphInput::Key(GraphKey::Clear)));
    }
    if let Some(mut p) = Probe::new(
        load(&dir, "behavior-highlight-element-activate-relations"),
        out.join("hover"),
        size,
        false,
    ) {
        p.step("initial", None);
        let hub = (0..p.gb.index.nodes.len())
            .filter(|&i| {
                let (x, y) = p.gb.index.center(Elem::Node(i)).unwrap_or((-1.0, -1.0));
                x >= 0.0 && y >= 0.0 && x < f64::from(size.0) && y < f64::from(size.1)
            })
            .max_by_key(|&i| p.gb.index.adjacent(Elem::Node(i)).len())
            .unwrap_or(0);
        let a = p.at(Elem::Node(hub));
        p.step("hover-hub", Some(GraphInput::Move(a.0, a.1)));
        p.step("pan-right", Some(GraphInput::View(Input::Key(Key::Right))));
        p.step("pan-down", Some(GraphInput::View(Input::Key(Key::Down))));
    }
    let tree = {
        let s = load(&dir, "scene-case-tree-graph-indented-tree");
        if s.is_empty() {
            load(&dir, "layout-indented-right-side")
        } else {
            s
        }
    };
    if let Some(mut p) = Probe::new(tree, out.join("collapse-tree"), size, true) {
        p.gb.behaviors = Behaviors {
            drag_element: None,
            ..Behaviors::browse()
        };
        p.step("initial", None);
        p.step("tab", Some(GraphInput::Key(GraphKey::Next)));
        p.step("tab", Some(GraphInput::Key(GraphKey::Next)));
        p.step("space-select", Some(GraphInput::Key(GraphKey::Toggle)));
        p.step("c-collapse", Some(GraphInput::Key(GraphKey::Collapse)));
        // 折叠后光标丢了（重排）：Tab 回到同一个节点再展开。
        p.step("tab", Some(GraphInput::Key(GraphKey::Next)));
        p.step("tab", Some(GraphInput::Key(GraphKey::Next)));
        p.step("c-expand", Some(GraphInput::Key(GraphKey::Collapse)));
    }
    if let Some(mut p) = Probe::new(
        load(&dir, "behavior-combo-collapse-expand"),
        out.join("collapse-combo"),
        size,
        false,
    ) {
        p.step("initial", None);
        let c =
            p.gb.index
                .combos
                .iter()
                .position(|r| r.is_some())
                .unwrap_or(0);
        let r = p.gb.index.combos[c].unwrap_or_default();
        let (ox, oy) = p.gb.offset();
        let (x, y) = (
            (r.x as i64 - ox).max(0) as u16,
            (r.y as i64 - oy).max(0) as u16,
        );
        p.step("click-combo-collapse", Some(GraphInput::Click(x, y, false)));
        let i = p.ids.iter().position(|id| p.combo_ids.contains(id));
        if let Some(i) = i {
            let a = p.at(Elem::Node(i));
            p.step(
                "click-folded-expand",
                Some(GraphInput::Click(a.0, a.1, false)),
            );
        }
    }
    println!("tui frames in {}", out.display());
}
