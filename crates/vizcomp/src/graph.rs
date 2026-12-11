//! 图交互（G6 behaviors）的状态机：宿主持有 [`State`]，画家把输入映射成 [`Event`]（已命中测试，坐标是内容
//! 坐标），[`handle`] 是纯函数，给出 [`Action`]，宿主 [`State::apply`] 并对需要重建的动作（拖动结束、折叠、
//! 聚焦、平移画布）做自己的事。设计见 `docs/g6-design.md` §9.7。
//!
//! | G6 behavior | 这里 |
//! |---|---|
//! | `drag-canvas` / `zoom-canvas` / `scroll-canvas` | [`Behaviors::canvas`] 过滤 `pan_zoom::Nav`；空白处拖动出 [`Action::Pan`] |
//! | `drag-element` / `drag-element-force` | 按住元素拖动：[`Action::DragStart`] / [`Action::DragMove`] / [`Action::DragEnd`]（`relayout` = force） |
//! | `click-select` | 单击选中（`multiple` + 修饰键多选，`degree` 邻居一起选），点空白清空 |
//! | `hover-activate` | 悬停的元素与 `degree` 邻居 active，其余 inactive（`inactiveState` 时） |
//! | `collapse-expand` | 双击（或单击）可折叠的元素：[`Action::ToggleCollapse`] |
//! | `focus-element` | 单击元素后居中：[`Action::Focus`] |
//! | `brush-select` / `lasso-select` | 修饰键 + 空白处拖动：框 / 套索，松开时选中中心在区域里的元素 |
//! | `legend` 插件（`trigger`） | 悬停图例项（`hover`，默认）：该类元素 active；单击（`click`）：切换该类元素选中；其余图例项变淡 |
//!
//! 键盘（终端与 GUI 共用）：[`GraphKey`] 在节点与图例项间移动光标（光标停在图例项上等同悬停它）、选中（图例项上
//! 等同单击它）、折叠、清空。
//!
//! 示例：`handle(&state, &topo, &behaviors, Event::Release { .. })`（按下与松开在同一节点上、没移动）
//! -> `[Action::Press(None), Action::Select({Node(3)})]`。

use std::collections::{BTreeSet, VecDeque};

/// 内容坐标的点。
pub type Pt = (f64, f64);

/// 图里的一个元素（宿主的稳定下标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Elem {
    /// 节点。
    Node(usize),
    /// 边。
    Edge(usize),
    /// combo / 子图。
    Combo(usize),
    /// 图例的一项（G6 `legend` 插件的分类，几何里的 `Role::Legend`）：不是图元素，只能悬停、单击、当键盘光标。
    Legend(usize),
}

/// 图的拓扑与几何（画家从图模型建，状态机只读）。
pub trait Topology {
    /// 相邻：节点 → 关联的边与对端节点；边 → 两端；combo → 连到它的边与对端。
    fn adjacent(&self, e: Elem) -> Vec<Elem>;
    /// combo 的全部后代（节点、子 combo）：拖 combo 时一起平移。
    fn descendants(&self, combo: usize) -> Vec<Elem>;
    /// 可以折叠 / 展开（combo，或有子节点的树节点）。
    fn collapsible(&self, e: Elem) -> bool;
    /// 全部元素（框选、键盘光标）。
    fn elements(&self) -> Vec<Elem>;
    /// 元素中心（内容坐标；框选判据、聚焦）。
    fn center(&self, e: Elem) -> Option<Pt>;
    /// 图例项数（键盘光标在节点之后经过它们）。默认没有图例。示例：三个分类 -> `3`。
    fn legend_len(&self) -> usize {
        0
    }
    /// 图例第 `item` 项的元素（G6 legend 的 `fieldMap`）。默认没有。示例：分类 `core` -> `[Node(1), Node(2)]`。
    fn legend(&self, item: usize) -> Vec<Elem> {
        let _ = item;
        Vec::new()
    }
}

/// 修饰键。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    /// Shift。
    pub shift: bool,
    /// Ctrl / Cmd。
    pub ctrl: bool,
    /// Alt / Option。
    pub alt: bool,
}

/// 行为的触发修饰键（G6 `trigger`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Modifier {
    /// Shift（G6 click-select / brush-select 默认）。
    #[default]
    Shift,
    /// Ctrl / Cmd。
    Ctrl,
    /// Alt。
    Alt,
    /// 不需要修饰键。
    None,
}

impl Modifier {
    /// 修饰键是否按着（`None` 恒为真）。示例：`Shift.held(Mods { shift: true, .. })` -> `true`。
    pub fn held(self, m: Mods) -> bool {
        match self {
            Modifier::Shift => m.shift,
            Modifier::Ctrl => m.ctrl,
            Modifier::Alt => m.alt,
            Modifier::None => true,
        }
    }

    /// G6 的键名 → 修饰键。示例：`"shift"` -> `Some(Shift)`；`"control"` -> `Some(Ctrl)`；`"x"` -> `None`。
    pub fn parse(s: &str) -> Option<Modifier> {
        Some(match s.to_ascii_lowercase().as_str() {
            "shift" => Modifier::Shift,
            "control" | "ctrl" | "meta" | "cmd" => Modifier::Ctrl,
            "alt" | "option" => Modifier::Alt,
            _ => return None,
        })
    }
}

/// `drag-element`（`drag-element-force`）选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragElement {
    /// 拖完重跑布局（`drag-element-force`）。
    pub force: bool,
    /// combo 能拖（连同后代）。
    pub combos: bool,
}

/// `click-select` 选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickSelect {
    /// 多选（`multiple`）。
    pub multiple: bool,
    /// 多选的修饰键（`trigger`，默认 Shift）。
    pub trigger: Modifier,
    /// 邻居度数（`degree`，0 = 只选自己）。
    pub degree: u32,
    /// 有选中时其余元素画成 inactive（`unselectedState`）。
    pub unselected: bool,
}

/// `hover-activate` 选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoverActivate {
    /// 邻居度数（`degree`，默认 0）。
    pub degree: u32,
    /// 其余元素置 inactive（`inactiveState`）。
    pub inactive: bool,
}

/// `brush-select` / `lasso-select` 选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrushSelect {
    /// 修饰键（`trigger`，默认 Shift）。
    pub trigger: Modifier,
    /// 并入已有选中（`mode: union`）；否则替换（`default`）。
    pub union: bool,
}

/// 图例插件的触发方式（G6 `legend` 的 `trigger`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendTrigger {
    /// 悬停图例项：该类元素 active，移开恢复（G6 默认）。
    #[default]
    Hover,
    /// 单击图例项：切换该类元素选中（可以选多项）。
    Click,
}

/// 图例项的外观状态（G6 legend `updateElement`）：有被点 / 悬停的项时，其余项变淡。
///
/// 示例：`legend_dimmed(&{1}, 0)` -> `true`；`legend_dimmed(&{}, 0)` -> `false`。
pub fn legend_dimmed(items: &BTreeSet<usize>, item: usize) -> bool {
    !items.is_empty() && !items.contains(&item)
}

/// 启用的行为（G6 `behaviors` 数组）。默认什么都不开（G6 没写 behaviors 时也不交互）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Behaviors {
    /// `drag-canvas`。
    pub drag_canvas: bool,
    /// `zoom-canvas`。
    pub zoom_canvas: bool,
    /// `scroll-canvas`。
    pub scroll_canvas: bool,
    /// `drag-element` / `drag-element-force`。
    pub drag_element: Option<DragElement>,
    /// `click-select`。
    pub click_select: Option<ClickSelect>,
    /// `hover-activate`。
    pub hover_activate: Option<HoverActivate>,
    /// `collapse-expand`：双击（`true`）或单击触发。
    pub collapse_expand: Option<bool>,
    /// `focus-element`。
    pub focus_element: bool,
    /// `brush-select`。
    pub brush_select: Option<BrushSelect>,
    /// `lasso-select`。
    pub lasso_select: Option<BrushSelect>,
    /// `legend` 插件的交互（`None` = 没有图例或图例不交互）。
    pub legend: Option<LegendTrigger>,
}

impl Behaviors {
    /// 浏览的默认集合（没写 behaviors 的图仍可浏览）：拖动 / 缩放 / 滚动画布、单选、悬停高亮、双击折叠。
    ///
    /// 示例：`Behaviors::browse().drag_canvas` -> `true`；`.drag_element` -> `None`。
    pub fn browse() -> Behaviors {
        Behaviors {
            drag_canvas: true,
            zoom_canvas: true,
            scroll_canvas: true,
            click_select: Some(ClickSelect {
                multiple: false,
                trigger: Modifier::Shift,
                degree: 0,
                unselected: false,
            }),
            hover_activate: Some(HoverActivate {
                degree: 1,
                inactive: false,
            }),
            collapse_expand: Some(true),
            ..Behaviors::default()
        }
    }

    /// 画布类操作是否启用：拖动 → `drag_canvas`，缩放 → `zoom_canvas`，滚动 → `scroll_canvas`，其余（适应、
    /// 跳转、改尺寸）总是允许。
    ///
    /// 示例：只开 `zoom_canvas` 时 `canvas(&Nav::Drag { .. })` -> `false`、`canvas(&Nav::Zoom { .. })` -> `true`。
    pub fn canvas(&self, nav: &crate::pan_zoom::Nav) -> bool {
        use crate::pan_zoom::Nav;
        match nav {
            Nav::Drag { .. } => self.drag_canvas,
            Nav::Zoom { .. } | Nav::ZoomStep { .. } => self.zoom_canvas,
            Nav::Scroll { .. } => self.scroll_canvas,
            _ => true,
        }
    }
}

/// 拖动 / 框选开始前的按下。
#[derive(Debug, Clone, PartialEq)]
pub struct Press {
    /// 按下的位置。
    pub at: Pt,
    /// 按在哪个元素上。
    pub hit: Option<Elem>,
    /// 修饰键。
    pub mods: Mods,
    /// 已经开始的手势。
    pub gesture: Gesture,
    /// 上一次的位置（画布平移按增量）。
    pub last: Pt,
}

/// 按下之后的手势。
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    /// 还没超过拖动阈值（松开算单击）。
    Pending,
    /// 拖元素。
    Drag,
    /// 平移画布。
    Pan,
    /// 框选（矩形）。
    Brush,
    /// 套索（点列）。
    Lasso,
}

/// 框选区域。
#[derive(Debug, Clone, PartialEq)]
pub enum Region {
    /// 两个对角点。
    Rect(Pt, Pt),
    /// 套索多边形。
    Lasso(Vec<Pt>),
}

impl Region {
    /// 点在区域里（套索按奇偶规则）。示例：`Rect((0,0), (10,10)).contains((5, 5))` -> `true`。
    pub fn contains(&self, p: Pt) -> bool {
        match self {
            Region::Rect(a, b) => {
                let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
                let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
                p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1
            }
            Region::Lasso(pts) => {
                let mut inside = false;
                let n = pts.len();
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + n - 1) % n]);
                    if (a.1 > p.1) != (b.1 > p.1)
                        && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                    {
                        inside = !inside;
                    }
                }
                inside
            }
        }
    }
}

/// 拖动中的元素与平移。
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    /// 一起动的元素（combo 连同后代）。
    pub elems: Vec<Elem>,
    /// 平移（内容单位）。
    pub offset: Pt,
}

/// 宿主持有的交互状态。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    /// 选中的元素。
    pub selected: BTreeSet<Elem>,
    /// 悬停的元素。
    pub hover: Option<Elem>,
    /// active 的元素（悬停的与它的邻居）。
    pub active: BTreeSet<Elem>,
    /// 其余元素是否 inactive（`hover-activate` 的 `inactiveState`）。
    pub dim_others: bool,
    /// 折叠的元素。
    pub collapsed: BTreeSet<Elem>,
    /// 按下中的手势。
    pub press: Option<Press>,
    /// 拖动中的元素。
    pub drag: Option<Drag>,
    /// 框选中的区域。
    pub region: Option<Region>,
    /// 键盘光标（终端选中 / 折叠的对象）。
    pub cursor: Option<Elem>,
    /// 被点（`click`）或悬停（`hover`）的图例项（G6 legend 的 `selectedItems`）：非空时其余图例项变淡。
    pub legend: BTreeSet<usize>,
}

/// 画家给状态机的输入（坐标是内容坐标，命中已做好）。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 主键按下。
    Press {
        /// 位置。
        at: Pt,
        /// 命中的元素。
        hit: Option<Elem>,
        /// 修饰键。
        mods: Mods,
    },
    /// 指针移动（按着或没按着）。
    Move {
        /// 位置。
        at: Pt,
        /// 命中的元素。
        hit: Option<Elem>,
    },
    /// 主键松开。
    Release {
        /// 位置。
        at: Pt,
        /// 命中的元素。
        hit: Option<Elem>,
    },
    /// 双击。
    DoubleClick {
        /// 命中的元素。
        hit: Option<Elem>,
    },
    /// 指针离开图。
    Leave,
    /// 键盘。
    Key(GraphKey),
}

/// 键盘操作（终端与 GUI 共用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphKey {
    /// 光标移到下一个节点（Tab）。
    Next,
    /// 上一个节点（Shift + Tab）。
    Prev,
    /// 选中 / 取消选中光标（Space / Enter）。
    Toggle,
    /// 折叠 / 展开光标（`c`）。
    Collapse,
    /// 清空选中与光标（Esc）。
    Clear,
}

/// 状态机的输出。
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// 设置按下中的手势。
    Press(Option<Press>),
    /// 选中集合换成这些。
    Select(BTreeSet<Elem>),
    /// 悬停与 active 集合。
    Activate {
        /// 悬停的元素。
        hover: Option<Elem>,
        /// active 的元素。
        active: BTreeSet<Elem>,
        /// 其余元素 inactive。
        dim: bool,
    },
    /// 开始拖这些元素。
    DragStart(Vec<Elem>),
    /// 拖动平移到 `offset`（内容单位，相对按下处）。
    DragMove(Pt),
    /// 拖完：宿主按平移重建几何（`relayout` 时重跑布局）。
    DragEnd {
        /// 元素。
        elems: Vec<Elem>,
        /// 平移。
        offset: Pt,
        /// 重跑布局（`drag-element-force`）。
        relayout: bool,
    },
    /// 平移画布（内容单位，宿主换成 `pan_zoom::Nav::Drag`）。
    Pan(Pt),
    /// 框选区域（`None` 清掉）。
    Region(Option<Region>),
    /// 折叠 / 展开：宿主重新布局。
    ToggleCollapse(Elem),
    /// 把元素移到视口中央。
    Focus(Elem),
    /// 键盘光标。
    Cursor(Option<Elem>),
    /// 被点 / 悬停的图例项换成这些。
    Legend(BTreeSet<usize>),
}

/// 拖动阈值（内容单位）：按下后移动超过它才算拖动，否则松开算单击。
pub const DRAG_THRESHOLD: f64 = 3.0;

/// `e` 的 `degree` 度邻域（含自己与沿途的边）。示例：链 a–b–c、`degree 1`、从 b 出发 -> `{b, a, c, ab, bc}`。
pub fn neighborhood(topo: &dyn Topology, e: Elem, degree: u32) -> BTreeSet<Elem> {
    let mut out = BTreeSet::from([e]);
    let mut queue = VecDeque::from([(e, 0u32)]);
    while let Some((x, d)) = queue.pop_front() {
        if d >= degree {
            continue;
        }
        for y in topo.adjacent(x) {
            // 边算半步：经过边的节点仍在同一度数里（G6 getElementNthDegreeIds：一度 = 相邻的节点与连接的边）。
            let nd = if matches!(y, Elem::Edge(_)) { d } else { d + 1 };
            if out.insert(y) {
                queue.push_back((y, nd));
            }
        }
    }
    out
}

/// 一个事件 → 动作（纯函数，不改状态）。示例见模块文档。
pub fn handle(state: &State, topo: &dyn Topology, b: &Behaviors, ev: Event) -> Vec<Action> {
    let mut out = Vec::new();
    match ev {
        Event::Press { at, hit, mods } => {
            out.push(Action::Press(Some(Press {
                at,
                hit,
                mods,
                gesture: Gesture::Pending,
                last: at,
            })));
        }
        Event::Move { at, hit } => {
            if let Some(p) = &state.press {
                moved(state, topo, b, p, at, &mut out);
            } else {
                hover(state, topo, b, hit, &mut out);
            }
        }
        Event::Release { at, hit } => {
            let Some(p) = &state.press else {
                return out;
            };
            out.push(Action::Press(None));
            match p.gesture {
                Gesture::Pending => click(state, topo, b, p.hit.or(hit), p.mods, &mut out),
                Gesture::Drag => {
                    if let Some(d) = &state.drag {
                        out.push(Action::DragEnd {
                            elems: d.elems.clone(),
                            offset: (at.0 - p.at.0, at.1 - p.at.1),
                            relayout: b.drag_element.is_some_and(|d| d.force),
                        });
                    }
                }
                Gesture::Pan => {}
                Gesture::Brush | Gesture::Lasso => {
                    if let Some(r) = &state.region {
                        let union = if p.gesture == Gesture::Brush {
                            b.brush_select.is_some_and(|s| s.union)
                        } else {
                            b.lasso_select.is_some_and(|s| s.union)
                        };
                        let mut sel = if union {
                            state.selected.clone()
                        } else {
                            BTreeSet::new()
                        };
                        for e in topo.elements() {
                            if !matches!(e, Elem::Edge(_))
                                && topo.center(e).is_some_and(|c| r.contains(c))
                            {
                                sel.insert(e);
                            }
                        }
                        // 两端都选中的边一起选中（G6 brush-select 默认选中区域内的节点、边、combo）。
                        for e in topo.elements() {
                            if let Elem::Edge(_) = e {
                                let ends = topo.adjacent(e);
                                if !ends.is_empty() && ends.iter().all(|x| sel.contains(x)) {
                                    sel.insert(e);
                                }
                            }
                        }
                        out.push(Action::Select(sel));
                    }
                    out.push(Action::Region(None));
                }
            }
        }
        Event::DoubleClick { hit } => {
            if b.collapse_expand == Some(true)
                && let Some(e) = hit
                && topo.collapsible(e)
            {
                out.push(Action::ToggleCollapse(e));
            }
        }
        Event::Leave => {
            if state.hover.is_some() || !state.active.is_empty() {
                out.push(Action::Activate {
                    hover: None,
                    active: BTreeSet::new(),
                    dim: false,
                });
            }
            // 悬停触发的图例：指针离开图（也就离开了图例项）时恢复。
            if b.legend == Some(LegendTrigger::Hover) && !state.legend.is_empty() {
                out.push(Action::Legend(BTreeSet::new()));
            }
        }
        Event::Key(k) => key(state, topo, b, k, &mut out),
    }
    out
}

/// 按着移动：过阈值后决定手势（元素上 → 拖元素；修饰键 → 框选 / 套索；空白 → 平移画布），之后按手势更新。
///
/// 示例：按在节点 3 上、移动 10 -> `[DragStart([Node(3)]), DragMove((10, 0)), Press(..Drag..)]`。
fn moved(
    state: &State,
    topo: &dyn Topology,
    b: &Behaviors,
    p: &Press,
    at: Pt,
    out: &mut Vec<Action>,
) {
    let mut p = p.clone();
    if p.gesture == Gesture::Pending {
        let d = (at.0 - p.at.0).hypot(at.1 - p.at.1);
        if d < DRAG_THRESHOLD {
            return;
        }
        p.gesture = match p.hit {
            Some(e) if drag_elems(topo, b, e).is_some() => {
                let elems = drag_elems(topo, b, e).unwrap_or_default();
                out.push(Action::DragStart(elems));
                Gesture::Drag
            }
            _ if b.brush_select.is_some_and(|s| s.trigger.held(p.mods)) => Gesture::Brush,
            _ if b.lasso_select.is_some_and(|s| s.trigger.held(p.mods)) => Gesture::Lasso,
            None if b.drag_canvas => Gesture::Pan,
            // 拖不动的元素上按着拖：G6 的 drag-canvas 也只在画布上触发，什么都不做。
            _ => Gesture::Pan,
        };
    }
    match p.gesture {
        Gesture::Drag => out.push(Action::DragMove((at.0 - p.at.0, at.1 - p.at.1))),
        Gesture::Pan => {
            if b.drag_canvas && p.hit.is_none() {
                out.push(Action::Pan((at.0 - p.last.0, at.1 - p.last.1)));
            }
        }
        Gesture::Brush => out.push(Action::Region(Some(Region::Rect(p.at, at)))),
        Gesture::Lasso => {
            let mut pts = match &state.region {
                Some(Region::Lasso(v)) => v.clone(),
                _ => vec![p.at],
            };
            pts.push(at);
            out.push(Action::Region(Some(Region::Lasso(pts))));
        }
        Gesture::Pending => {}
    }
    p.last = at;
    out.push(Action::Press(Some(p)));
}

/// 能拖的元素集合：节点自己；combo 连同后代（`combos` 开时）；边不能拖。
///
/// 示例：`Combo(0)`（含节点 1、2）-> `Some([Combo(0), Node(1), Node(2)])`。
fn drag_elems(topo: &dyn Topology, b: &Behaviors, e: Elem) -> Option<Vec<Elem>> {
    let d = b.drag_element?;
    match e {
        Elem::Node(_) => Some(vec![e]),
        Elem::Combo(c) if d.combos => {
            let mut v = vec![e];
            v.extend(topo.descendants(c));
            Some(v)
        }
        _ => None,
    }
}

/// 悬停：`hover-activate` 时悬停元素与邻居 active。图例项：悬停触发时该类元素 active、图例只留这一项
/// （G6 legend `mouseenter`），移开时恢复（`mouseleave`）；单击触发时悬停图例项不改元素状态。
///
/// 示例：悬停节点 2、`degree 1` -> `Activate { hover: Some(Node(2)), active: {2 与邻居} }`；
/// 悬停图例项 0（成员节点 1、3，`trigger: hover`）-> `[Legend({0}), Activate { active: {Node(1), Node(3)} }]`。
fn hover(
    state: &State,
    topo: &dyn Topology,
    b: &Behaviors,
    hit: Option<Elem>,
    out: &mut Vec<Action>,
) {
    if state.hover == hit {
        return;
    }
    let legend_hover = b.legend == Some(LegendTrigger::Hover);
    if legend_hover {
        let items: BTreeSet<usize> = match hit {
            Some(Elem::Legend(i)) => BTreeSet::from([i]),
            _ => BTreeSet::new(),
        };
        if items != state.legend {
            out.push(Action::Legend(items));
        }
    }
    let (active, dim) = match (b.hover_activate, hit) {
        (_, Some(Elem::Legend(i))) if legend_hover => (topo.legend(i).into_iter().collect(), false),
        (_, Some(Elem::Legend(_))) => (BTreeSet::new(), false),
        (Some(h), Some(e)) => (neighborhood(topo, e, h.degree), h.inactive),
        _ => (BTreeSet::new(), false),
    };
    out.push(Action::Activate {
        hover: hit,
        active,
        dim,
    });
}

/// 单击图例项（G6 legend `click`，只在 `trigger: click` 时）：切换这一项；选中的项的元素并入选中集合，
/// 取消时从选中集合里去掉。光标移到这一项。
///
/// 示例：点图例项 0（成员节点 1、3）-> `[Legend({0}), Select({Node(1), Node(3)}), Cursor(Some(Legend(0)))]`；
/// 再点一次 -> `[Legend({}), Select({}), ..]`。
fn legend_click(
    state: &State,
    topo: &dyn Topology,
    b: &Behaviors,
    item: usize,
    out: &mut Vec<Action>,
) {
    if b.legend == Some(LegendTrigger::Click) {
        let mut items = state.legend.clone();
        let mut sel = state.selected.clone();
        let members = topo.legend(item);
        if items.remove(&item) {
            for m in &members {
                sel.remove(m);
            }
        } else {
            items.insert(item);
            sel.extend(members);
        }
        out.push(Action::Legend(items));
        out.push(Action::Select(sel));
    }
    out.push(Action::Cursor(Some(Elem::Legend(item))));
}

/// 单击：选中（多选修饰键时切换）、聚焦、单击触发的折叠；点空白清空选中。
///
/// 示例：单选模式点节点 1 -> `[Select({Node(1)})]`；Shift + 点已选的节点 1（多选）-> 取消它。
fn click(
    state: &State,
    topo: &dyn Topology,
    b: &Behaviors,
    hit: Option<Elem>,
    mods: Mods,
    out: &mut Vec<Action>,
) {
    if let Some(Elem::Legend(i)) = hit {
        legend_click(state, topo, b, i, out);
        return;
    }
    if let Some(cs) = b.click_select {
        match hit {
            Some(e) => {
                let group = neighborhood(topo, e, cs.degree);
                let multi = cs.multiple && cs.trigger.held(mods);
                let sel = if multi {
                    let mut s = state.selected.clone();
                    if s.contains(&e) {
                        for g in &group {
                            s.remove(g);
                        }
                    } else {
                        s.extend(group);
                    }
                    s
                } else if state.selected.contains(&e) && state.selected.len() == group.len() {
                    // 再点一次已选的元素：取消（G6 click-select 的切换）。
                    BTreeSet::new()
                } else {
                    group
                };
                out.push(Action::Select(sel));
            }
            None if !state.selected.is_empty() => out.push(Action::Select(BTreeSet::new())),
            None => {}
        }
    }
    if let Some(e) = hit {
        if b.focus_element {
            out.push(Action::Focus(e));
        }
        if b.collapse_expand == Some(false) && topo.collapsible(e) {
            out.push(Action::ToggleCollapse(e));
        }
        out.push(Action::Cursor(Some(e)));
    }
}

/// 键盘：光标在节点（按元素序）与之后的图例项间移动，空格选中 / 取消（图例项上是单击它），`c` 折叠，
/// Esc 清空（含图例）。
///
/// 示例：没有光标时 `Next` -> 光标到第一个节点并悬停高亮；最后一个节点之后 `Next` -> 第一个图例项。
fn key(state: &State, topo: &dyn Topology, b: &Behaviors, k: GraphKey, out: &mut Vec<Action>) {
    match k {
        GraphKey::Next | GraphKey::Prev => {
            let nodes: Vec<Elem> = topo
                .elements()
                .into_iter()
                .filter(|e| !matches!(e, Elem::Edge(_)))
                .chain((0..topo.legend_len()).map(Elem::Legend))
                .collect();
            if nodes.is_empty() {
                return;
            }
            let n = nodes.len();
            let i = state
                .cursor
                .and_then(|c| nodes.iter().position(|x| *x == c))
                .map_or(if k == GraphKey::Next { 0 } else { n - 1 }, |i| {
                    if k == GraphKey::Next {
                        (i + 1) % n
                    } else {
                        (i + n - 1) % n
                    }
                });
            let e = nodes[i];
            out.push(Action::Cursor(Some(e)));
            hover(state, topo, b, Some(e), out);
            if b.focus_element && !matches!(e, Elem::Legend(_)) {
                out.push(Action::Focus(e));
            }
        }
        GraphKey::Toggle => {
            if let Some(e) = state.cursor {
                click(state, topo, b, Some(e), Mods::default(), out);
            }
        }
        GraphKey::Collapse => {
            if let Some(e) = state.cursor
                && b.collapse_expand.is_some()
                && topo.collapsible(e)
            {
                out.push(Action::ToggleCollapse(e));
            }
        }
        GraphKey::Clear => {
            if !state.selected.is_empty() {
                out.push(Action::Select(BTreeSet::new()));
            }
            if !state.legend.is_empty() {
                out.push(Action::Legend(BTreeSet::new()));
            }
            if state.cursor.is_some() {
                out.push(Action::Cursor(None));
                hover(state, topo, b, None, out);
            }
        }
    }
}

impl State {
    /// 应用一个动作，返回状态是否变了（画家据此重写状态 buffer）。`DragEnd` 清掉拖动（宿主重建几何），
    /// `ToggleCollapse` 切换折叠集合；`Pan` / `Focus` 不改这里的状态（宿主改视图）。
    ///
    /// 示例：`apply(&Select({Node(1)}))` -> `true`，再来一次 -> `false`。
    pub fn apply(&mut self, a: &Action) -> bool {
        match a {
            Action::Press(p) => {
                let changed = self.press != *p;
                self.press = p.clone();
                changed
            }
            Action::Select(s) => {
                let changed = self.selected != *s;
                self.selected = s.clone();
                changed
            }
            Action::Activate { hover, active, dim } => {
                let changed =
                    self.hover != *hover || self.active != *active || self.dim_others != *dim;
                self.hover = *hover;
                self.active = active.clone();
                self.dim_others = *dim;
                changed
            }
            Action::DragStart(elems) => {
                self.drag = Some(Drag {
                    elems: elems.clone(),
                    offset: (0.0, 0.0),
                });
                true
            }
            Action::DragMove(o) => match &mut self.drag {
                Some(d) if d.offset != *o => {
                    d.offset = *o;
                    true
                }
                _ => false,
            },
            Action::DragEnd { .. } => self.drag.take().is_some(),
            Action::Region(r) => {
                let changed = self.region != *r;
                self.region = r.clone();
                changed
            }
            Action::ToggleCollapse(e) => {
                if !self.collapsed.remove(e) {
                    self.collapsed.insert(*e);
                }
                true
            }
            Action::Cursor(c) => {
                let changed = self.cursor != *c;
                self.cursor = *c;
                changed
            }
            Action::Legend(items) => {
                let changed = self.legend != *items;
                self.legend = items.clone();
                changed
            }
            Action::Pan(_) | Action::Focus(_) => false,
        }
    }
}
