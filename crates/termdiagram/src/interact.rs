//! 终端里的图交互（`docs/g6-design.md` §9.7）：在 [`crate::view`] 的浏览（方向键 / 拖动平移、小地图）之上，
//! 终端里说得通的那部分 G6 behaviors——单击选中、Tab 在节点间移动光标、空格 / 回车选中、`c` 折叠 / 展开、
//! Esc 清空、鼠标悬停高亮；legend 插件的图例项同样可悬停 / 单击（`trigger`），Tab 在节点之后也经过图例项
//! （光标停在项上等同悬停，空格等同单击）。状态机与命中索引与 GUI 共用（`vizcomp::graph`、`vizcomp::graph_index`）；这里只做
//! 输入映射（[`GraphBrowse::apply`]）与按状态给字符格上色（[`decorate`]）。
//!
//! 拖元素在终端里不开（格子粗、没有平滑位移）；按住拖动总是平移画布。
//!
//! 示例：`gb.apply(&grid, &geom, (80, 24), GraphInput::Click(10, 3, false), &opts)` -> 选中光标下的节点，
//! `decorate(&mut out, gb.offset(), &geom, &gb.state)` 给它加粗、铺底色。

use crate::grid::{Cell, Grid, attr};
use crate::view::{self, Browse, Input, Key, Options};
use vizcomp::graph::{self, Action, Behaviors, Elem, Event, GraphKey, Mods, State};
use vizcomp::graph_index::GraphIndex;
use vizcomp::pan_zoom::{self, Nav};
use vizshape::geom::{Geometry, Prim};
use vizshape::style::Rgb;

/// 终端里的图输入（坐标是视口内的格）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphInput {
    /// 交给浏览（方向键、翻页、滚轮、拖动平移）。
    View(Input),
    /// 鼠标移动（悬停）。
    Move(u16, u16),
    /// 指针离开图（清掉悬停；悬停触发的图例恢复）。
    Leave,
    /// 单击（`shift`：多选修饰键）。
    Click(u16, u16, bool),
    /// 双击（折叠 / 展开；在图例项上按单击）。
    DoubleClick(u16, u16),
    /// 图操作键：Tab / Shift+Tab / 空格 / `c` / Esc。
    Key(GraphKey),
}

/// 宿主持有的终端图浏览状态。
#[derive(Debug, Clone)]
pub struct GraphBrowse {
    /// 浏览（视图）。
    pub browse: Browse,
    /// 交互状态。
    pub state: State,
    /// 行为（终端里不拖元素）。
    pub behaviors: Behaviors,
    /// 命中索引（字符格坐标）。
    pub index: GraphIndex,
}

impl GraphBrowse {
    /// 新状态：按字符格几何建命中索引；`trees`：树节点可折叠。
    ///
    /// 示例：`GraphBrowse::new(&grid, &geom, (80, 24), Behaviors::browse(), false)`。
    pub fn new(
        grid: &Grid,
        geom: &Geometry,
        viewport: (u16, u16),
        behaviors: Behaviors,
        trees: bool,
    ) -> GraphBrowse {
        let start = pan_zoom::start_point(geom);
        GraphBrowse {
            browse: Browse::new(grid, viewport, start),
            state: State::default(),
            behaviors: Behaviors {
                drag_element: None,
                ..behaviors
            },
            index: GraphIndex::of(geom, trees),
        }
    }

    /// 视口左上角在画布上的格（[`decorate`] 用）。示例：`view.x = 12.4` -> `(12, ..)`。
    pub fn offset(&self) -> (i64, i64) {
        (
            self.browse.view.x.round() as i64,
            self.browse.view.y.round() as i64,
        )
    }

    /// 视口格 → 画布上的格中心。示例：视口 `(3, 2)`、偏移 `(10, 5)` -> `(13.5, 7.5)`。
    fn content(&self, x: u16, y: u16) -> (f64, f64) {
        let (ox, oy) = self.offset();
        (
            (ox + i64::from(x)) as f64 + 0.5,
            (oy + i64::from(y)) as f64 + 0.5,
        )
    }

    /// 处理一个输入，返回（需要重画, 宿主要处理的动作：`ToggleCollapse`、`Select`）。
    ///
    /// 示例：Tab -> 光标到第一个节点、悬停高亮它与邻居，返回 `(true, [])`。
    pub fn apply(
        &mut self,
        grid: &Grid,
        viewport: (u16, u16),
        ev: GraphInput,
        opts: &Options,
    ) -> (bool, Vec<Action>) {
        let mut redraw = false;
        let mut out = Vec::new();
        let events: Vec<Event> = match ev {
            GraphInput::View(i) => return (self.browse.apply(grid, viewport, i, opts), out),
            GraphInput::Move(x, y) => {
                let at = self.content(x, y);
                vec![Event::Move {
                    at,
                    hit: self.index.hit(at, 0.6),
                }]
            }
            GraphInput::Click(x, y, shift) => {
                let at = self.content(x, y);
                let hit = self.index.hit(at, 0.6);
                vec![
                    Event::Press {
                        at,
                        hit,
                        mods: Mods {
                            shift,
                            ..Mods::default()
                        },
                    },
                    Event::Release { at, hit },
                ]
            }
            GraphInput::DoubleClick(x, y) => {
                let at = self.content(x, y);
                match self.index.hit(at, 0.6) {
                    // 图例项只认单击（G6 legend 的 `click`）：宿主合成的双击在图例项上仍是一次单击。
                    hit @ Some(Elem::Legend(_)) => vec![
                        Event::Press {
                            at,
                            hit,
                            mods: Mods::default(),
                        },
                        Event::Release { at, hit },
                    ],
                    hit => vec![Event::DoubleClick { hit }],
                }
            }
            GraphInput::Key(k) => vec![Event::Key(k)],
            GraphInput::Leave => vec![Event::Leave],
        };
        for e in events {
            for a in graph::handle(&self.state, &self.index, &self.behaviors, e) {
                redraw |= self.state.apply(&a);
                match &a {
                    Action::Focus(el) => {
                        if let Some((x, y)) = graph::Topology::center(&self.index, *el) {
                            let fr = view::frame(grid, viewport);
                            redraw |= self.browse.view.apply(pan_zoom::handle(
                                &self.browse.view,
                                &fr,
                                Nav::Center { x, y },
                            ));
                        }
                    }
                    Action::ToggleCollapse(_) | Action::Select(_) => out.push(a.clone()),
                    _ => {}
                }
            }
        }
        // 键盘光标离开视口时把它带进来（终端里没有指针，光标就是焦点）。
        if matches!(ev, GraphInput::Key(GraphKey::Next | GraphKey::Prev))
            && let Some(c) = self.state.cursor
            && let Some((x, y)) = graph::Topology::center(&self.index, c)
        {
            let v = self.browse.view;
            let inside = x >= v.x
                && y >= v.y
                && x < v.x + f64::from(viewport.0)
                && y < v.y + f64::from(viewport.1);
            if !inside {
                let fr = view::frame(grid, viewport);
                redraw |= self
                    .browse
                    .view
                    .apply(pan_zoom::handle(&v, &fr, Nav::Center { x, y }));
            }
        }
        (redraw, out)
    }
}

/// 终端按键 → 图操作（其余交给浏览）。示例：`Key::Char('c')` -> `Some(Collapse)`；`Key::Left` -> `None`。
pub fn graph_key(k: Key, shift: bool) -> Option<GraphKey> {
    Some(match k {
        Key::Char('\t') if shift => GraphKey::Prev,
        Key::Char('\t') => GraphKey::Next,
        Key::Char(' ') | Key::Char('\n') => GraphKey::Toggle,
        Key::Char('c') => GraphKey::Collapse,
        Key::Char('\u{1b}') => GraphKey::Clear,
        _ => return None,
    })
}

/// 选中的底色。
const SELECTED_BG: Rgb = Rgb(0xDB, 0xEA, 0xFE);
/// 强调色（active 的字、边）。
const ACCENT: Rgb = Rgb(0x25, 0x63, 0xEB);

/// 按交互状态给视口字符格上色：选中的元素（框与标签）加粗、铺浅蓝底；active（悬停与邻居）加粗、字用强调色；
/// 有激活集合且 `dim_others` 时其余元素弱化；有被点 / 悬停的图例项时其余图例项弱化；键盘光标所在元素（含图例项）
/// 加下划线。边按折线经过的格子上色。
/// `offset` 是视口左上角在画布上的格（[`GraphBrowse::offset`]）。
///
/// 示例：选中节点 2 -> 节点 2 的框与标签格 `attrs` 含 `BOLD`、`bg == SELECTED_BG`。
pub fn decorate(out: &mut Grid, offset: (i64, i64), geom: &Geometry, state: &State) {
    let (w, h) = (out.width() as i64, out.height() as i64);
    let mut touch = |x: i64, y: i64, f: &dyn Fn(&mut Cell)| {
        let (vx, vy) = (x - offset.0, y - offset.1);
        if vx < 0 || vy < 0 || vx >= w || vy >= h {
            return;
        }
        let mut c = out.cell(vx as usize, vy as usize);
        f(&mut c);
        out.set(vx, vy, c);
    };
    let dim = state.dim_others && !state.active.is_empty();
    for p in &geom.prims {
        let Some(e) = GraphIndex::elem(p.role()) else {
            continue;
        };
        let selected = state.selected.contains(&e);
        let active = state.active.contains(&e);
        let cursor = state.cursor == Some(e);
        // 图例项只看图例状态：有被点 / 悬停的项时其余项弱化（G6 legend 的 0.5 透明度）。
        let faded = match e {
            Elem::Legend(k) => graph::legend_dimmed(&state.legend, k),
            _ => dim && !active && !selected,
        };
        if !(selected || active || cursor || faded) {
            continue;
        }
        let style = |c: &mut Cell| {
            if selected {
                c.attrs |= attr::BOLD;
                c.bg = Some(SELECTED_BG);
            } else if active {
                c.attrs |= attr::BOLD;
                if c.ch != ' ' {
                    c.fg = Some(ACCENT);
                }
            } else if faded {
                c.attrs |= attr::DIM;
            }
            if cursor && c.ch != ' ' {
                c.attrs |= attr::UNDERLINE;
            }
        };
        match p {
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                // 选中的 combo 只给边框上色（铺满底色会盖住里面的成员）。
                let frame_only = matches!(e, Elem::Combo(_)) && matches!(p, Prim::Shape { .. });
                let (x0, y0) = (rect.x.floor() as i64, rect.y.floor() as i64);
                let (x1, y1) = (rect.right().ceil() as i64, rect.bottom().ceil() as i64);
                for y in y0..y1 {
                    for x in x0..x1 {
                        if frame_only && x != x0 && x != x1 - 1 && y != y0 && y != y1 - 1 {
                            continue;
                        }
                        touch(x, y, &style);
                    }
                }
            }
            // hull 是装饰，没有元素号（上面已跳过），这里只为穷尽。
            Prim::Polygon { .. } => {}
            Prim::Path { points, .. } => {
                for wnd in points.windows(2) {
                    let (a, b) = (wnd[0], wnd[1]);
                    let n =
                        ((b.x - a.x).abs().max((b.y - a.y).abs()).ceil() as usize).clamp(1, 4096);
                    for k in 0..=n {
                        let t = k as f64 / n as f64;
                        let x = (a.x + (b.x - a.x) * t).floor() as i64;
                        let y = (a.y + (b.y - a.y) * t).floor() as i64;
                        touch(x, y, &style);
                    }
                }
            }
        }
    }
}
