//! sequenceDiagram 布局。
//!
//! 两遍：
//!
//! 1. 横向：按事件顺序模拟激活深度，收集"列 j 的生命线至少在列 i 右边 d"的约束（参与者框、
//!    消息标签、便签、自消息），从左到右取最长路径定每列的中心。
//! 2. 纵向：再按事件顺序自上而下排行并输出图元；片段框在 `end` 时按内容的横向范围加内边距
//!    闭合（内层先闭合，外层包住内层），激活条在取消激活或图结束时闭合。
//!
//! 字符格后端里生命线在格子中心（`k + 0.5`），框与文字的矩形都是整数；箭头端点落在生命线格 /
//! 激活条 / 框的边界上，所以箭头尖紧贴生命线而不盖住它。

use super::{BlockKind, Event, NotePlacement, ParticipantKind, Sequence};
use crate::LayoutOptions;
use crate::geom::{
    Align, Font, Geometry, LineKind, Marker, Paint, Point, Prim, Rect, Role, ShapeKind, Stroke,
    Symbol,
};
use crate::metrics::{LayoutMetrics, Size, Spacing};
use crate::text::{Label, Span, Wrap};

const EPS: f64 = 1e-6;

/// 正文字体（字号取自度量的主题角色）。
///
/// 示例：`normal(&PixelMetrics::new(16.0))` -> 16px 常规。
fn normal(m: &dyn LayoutMetrics) -> Font {
    Font::regular(m.fonts().normal)
}

/// 小字（片段条件、编号）。
///
/// 示例：`small(&PixelMetrics::new(16.0))` -> 13.76px 常规。
fn small(m: &dyn LayoutMetrics) -> Font {
    Font::regular(m.fonts().small)
}

struct Ctx<'a> {
    m: &'a dyn LayoutMetrics,
    s: Spacing,
    grid: bool,
    lh: f64,
    /// 生命线半宽（字符格里生命线占一格）。
    hw: f64,
    aw: f64,
    astep: f64,
    /// 标签左右留白。
    pad: f64,
    /// 便签与生命线的距离。
    gap1: f64,
    /// 整图的折行宽度（`sequence.wrap` 或终端排版档位）；`None` 不折行。
    wrap: Option<f64>,
    /// `wrap:` 前缀的折行宽度（mermaid `sequence.width` 150px 的同一档；字符格 24 列）。
    item_wrap: f64,
    /// 没有任何折行设置时，超长标签的兜底折行宽度（矢量后端 `3 × item_wrap`；字符格 `None`，终端排版档位自己会折）。
    long_wrap: Option<f64>,
}

impl Ctx<'_> {
    /// 一条消息 / 便签的折行宽度：`nowrap:` 不折；`wrap:` 按 `item_wrap`（整图档位更窄时取更窄的）；
    /// 没写前缀跟随整图。
    ///
    /// 为什么需要：mermaid 的 `wrap:` 只作用于这一条，整图仍不折行；以前只去掉前缀，一条长消息
    /// 就把两个参与者推开到几倍宽（语料 sequence/178：1270px 对 mermaid 的 450px）。
    ///
    /// 示例：`wrap = None, item_wrap = 150, long_wrap = Some(450)`：`Some(true)` -> `Some(150)`，`None` -> `Some(450)`；
    /// `wrap = Some(24)`（终端档位）：`Some(true)` -> `Some(24)`，`Some(false)` -> `None`。
    fn wrap_for(&self, flag: Option<bool>) -> Option<f64> {
        match flag {
            Some(false) => None,
            Some(true) => Some(self.wrap.map_or(self.item_wrap, |w| w.min(self.item_wrap))),
            // 有意偏离 mermaid：mermaid 默认不折行，一条 130 字的消息把图撑到 1270px；超过三倍参与者宽度的
            // 标签折成几行，图的宽度有上限，GUI 适应宽度时字不会缩得太小。
            None => self.wrap.or(self.long_wrap),
        }
    }

    /// 某个标签的折行宽度：同 [`Self::wrap_for`]，但标签里有显式换行（`<br>`）时，作者已经定了行尾——
    /// 换行处算行尾，只有比超长兜底宽度（`long_wrap`）还长的段才再折。
    ///
    /// 为什么需要：`wrap: true` 按 150px 折，带 `<br>` 的便签每段 ~200px 又被拆成两行，2 行变 4 行
    /// （语料 sequence/142；mermaid 遇到 `<br>` 完全不折）。保留超长段的兜底，单段也不会撑得过宽。
    /// 字符格没有 `long_wrap`，仍按终端档位折。
    ///
    /// 示例：`wrap = Some(150), long_wrap = Some(450)`：`"a<br>b"` -> `Some(450)`；`"a b"` -> `Some(150)`。
    fn wrap_for_label(&self, flag: Option<bool>, l: &Label) -> Option<f64> {
        let w = self.wrap_for(flag)?;
        Some(match self.long_wrap {
            Some(long) if l.lines.len() > 1 => w.max(long),
            _ => w,
        })
    }

    fn bar_right(&self, c: f64, depth: usize) -> f64 {
        if depth == 0 {
            c + self.hw
        } else {
            c - self.aw / 2.0 + (depth - 1) as f64 * self.astep + self.aw
        }
    }

    fn bar_left(&self, c: f64, depth: usize) -> f64 {
        if depth == 0 {
            c - self.hw
        } else {
            c - self.aw / 2.0
        }
    }

    fn label(&self, l: &Label, font: Font) -> (Label, Size) {
        self.label_wrapped(l, font, self.wrap)
    }

    /// 片段条件可以把框撑宽，折行宽度放宽一倍。
    fn cond_label(&self, l: &Label, font: Font) -> (Label, Size) {
        self.label_wrapped(l, font, self.wrap.map(|w| w * 2.0))
    }

    fn label_wrapped(&self, l: &Label, font: Font, wrap: Option<f64>) -> (Label, Size) {
        let l = match wrap {
            Some(w) if !l.is_empty() => {
                // 不把单词拆开：折行宽度至少是最长单词的宽度（但不超过两倍，长 URL 照样断）。
                let longest = l
                    .line_texts()
                    .iter()
                    .flat_map(|t| {
                        t.split_whitespace()
                            .map(|word| self.m.text_width(word, font))
                            .collect::<Vec<_>>()
                    })
                    .fold(0.0, f64::max);
                let w = w.max(longest.min(2.0 * w));
                l.wrapped(w, &|s| self.m.text_width(s, font))
            }
            _ => l.clone(),
        };
        if l.is_empty() {
            return (Label::default(), Size::new(0.0, 0.0));
        }
        let mut sz = self.m.label_size(&l, font);
        if self.grid {
            sz.w = sz.w.ceil();
            sz.h = sz.h.ceil();
        }
        (l, sz)
    }

    fn floor(&self, v: f64) -> f64 {
        if self.grid { (v + EPS).floor() } else { v }
    }

    fn ceil(&self, v: f64) -> f64 {
        if self.grid { (v - EPS).ceil() } else { v }
    }

    /// 向上取到格子中心。
    fn ceil_mid(&self, v: f64) -> f64 {
        if self.grid {
            (v - 0.5 - EPS).ceil() + 0.5
        } else {
            v
        }
    }

    /// 字符格里让宽度为奇数（中心落在格子中心）。
    fn odd(&self, w: f64) -> f64 {
        if self.grid && (w as i64) % 2 == 0 {
            w + 1.0
        } else {
            w
        }
    }

    /// 自动编号圆圈的宽度。
    fn badge_w(&self, num: &str) -> f64 {
        let tw = self.m.text_width(num, small(self.m));
        if self.grid {
            tw.ceil()
        } else {
            (tw + self.lh * 0.5).max(self.lh)
        }
    }
}

/// 参与者框的尺寸与内部排布。
struct PBox {
    kind: ShapeKind,
    label: Label,
    w: f64,
    h: f64,
    /// 小人类：图形高度（文字在图形下面）；节点形状为 0。
    fig_h: f64,
    /// 箭头连到框侧面时的宽度（小人类是图形宽度）。
    edge_w: f64,
    /// 列宽（相邻列的间距按它算；小人类参与者的列比图形宽）。
    col_w: f64,
    /// 节点形状的文字区域内边距：左、上、右、下。
    inset: (f64, f64, f64, f64),
    ts: Size,
}

fn shape_of(kind: ParticipantKind) -> ShapeKind {
    match kind {
        ParticipantKind::Participant => ShapeKind::Node(Symbol::Rect),
        ParticipantKind::Actor => ShapeKind::Actor,
        ParticipantKind::Boundary => ShapeKind::Boundary,
        ParticipantKind::Control => ShapeKind::Control,
        ParticipantKind::Entity => ShapeKind::Entity,
        ParticipantKind::Database => ShapeKind::Node(Symbol::Cylinder),
        ParticipantKind::Collections => ShapeKind::Node(Symbol::StackedRect),
        ParticipantKind::Queue => ShapeKind::Node(Symbol::HorizontalCylinder),
    }
}

fn participant_box(cx: &Ctx, label: &Label, kind: ParticipantKind) -> PBox {
    let (label, ts) = cx.label(label, normal(cx.m));
    let shape = shape_of(kind);
    match shape {
        ShapeKind::Node(ns) => {
            let tsz = Size::new(ts.w, ts.h.max(cx.lh));
            let nb = cx.m.node_box(ns, tsz);
            // mermaid 的普通参与者框至少 `sequence.width` × `height`；数据库等图形按自己的形状。
            let rect = ns == Symbol::Rect;
            let (min_w, min_h) = if rect {
                (cx.s.actor_min_w, cx.s.actor_min_h)
            } else {
                (0.0, 0.0)
            };
            let w = cx.odd(
                nb.size
                    .w
                    .max(tsz.w + 2.0 * cx.s.actor_pad_x)
                    .max(if cx.grid { 3.0 } else { min_w }),
            );
            let h = nb.size.h.max(tsz.h + 2.0 * cx.s.actor_pad_y).max(min_h);
            let right = (nb.size.w - nb.text_dx - nb.text.w).max(0.0);
            let bottom = (nb.size.h - nb.text_dy - nb.text.h).max(0.0);
            PBox {
                kind: shape,
                label,
                w,
                h,
                fig_h: 0.0,
                edge_w: w,
                col_w: w,
                inset: (nb.text_dx, nb.text_dy, right, bottom),
                ts,
            }
        }
        _ => {
            let (fig_w, fig_h) = if cx.grid {
                (3.0, 3.0)
            } else {
                ((2.0 * cx.lh).round(), (2.5 * cx.lh).round())
            };
            let w = cx.odd(ts.w.max(fig_w));
            PBox {
                kind: shape,
                label,
                w,
                h: fig_h + ts.h,
                fig_h,
                edge_w: fig_w,
                // mermaid 的小人类参与者也占一个 `sequence.width` 宽的列。
                col_w: if cx.grid { w } else { w.max(cx.s.actor_min_w) },
                inset: (0.0, 0.0, 0.0, 0.0),
                ts,
            }
        }
    }
}

/// 预先算好的 create / destroy 落点。
struct Anchors {
    /// 每个事件：`create` 没有紧跟的消息时，就在这里单独画框。
    create_now: Vec<bool>,
    /// 每条消息：在这一行画出框的参与者。
    creates_at: Vec<Vec<usize>>,
    /// 每个事件：`destroy` 没有紧跟的消息时，在这里结束生命线。
    destroy_now: Vec<bool>,
    /// 每条消息：在这一行结束生命线的参与者。
    destroys_at: Vec<Vec<usize>>,
}

fn anchors(seq: &Sequence) -> Anchors {
    let mut a = Anchors {
        create_now: vec![false; seq.events.len()],
        creates_at: vec![Vec::new(); seq.messages.len()],
        destroy_now: vec![false; seq.events.len()],
        destroys_at: vec![Vec::new(); seq.messages.len()],
    };
    let next_msg = |from: usize| -> Option<usize> {
        for ev in &seq.events[from..] {
            match ev {
                Event::Message(k) => return Some(*k),
                Event::Activate(_)
                | Event::Deactivate(_)
                | Event::Create(_)
                | Event::Destroy(_) => {}
                _ => return None,
            }
        }
        None
    };
    for (ei, ev) in seq.events.iter().enumerate() {
        match *ev {
            Event::Create(p) => match next_msg(ei + 1) {
                Some(k)
                    if (seq.messages[k].to == p || seq.messages[k].from == p)
                        && !a.creates_at[k].contains(&p) =>
                {
                    a.creates_at[k].push(p)
                }
                _ => a.create_now[ei] = true,
            },
            Event::Destroy(p) => match next_msg(ei + 1) {
                Some(k)
                    if (seq.messages[k].to == p || seq.messages[k].from == p)
                        && !a.destroys_at[k].contains(&p) =>
                {
                    a.destroys_at[k].push(p)
                }
                _ => a.destroy_now[ei] = true,
            },
            _ => {}
        }
    }
    a
}

/// 打开的片段。
struct OpenBlock {
    b: usize,
    y_top: f64,
    header_h: f64,
    min_x: f64,
    max_x: f64,
    /// 分段：(分隔线所在行的 y, 标签, 尺寸, 高度)。
    dividers: Vec<(f64, Label, Size, f64)>,
}

impl OpenBlock {
    fn include(&mut self, l: f64, r: f64) {
        self.min_x = self.min_x.min(l);
        self.max_x = self.max_x.max(r);
    }
}

#[derive(Default)]
struct Layers {
    /// `rect` 背景块（按片段下标排序后输出：外层先画）。
    bg: Vec<(usize, Prim)>,
    parts: Vec<Prim>,
    life: Vec<Prim>,
    frames: Vec<Prim>,
    acts: Vec<Prim>,
    arrows: Vec<Prim>,
    boxes: Vec<Prim>,
    texts: Vec<Prim>,
    /// 消息标签的外接框：生命线在这些地方断开，标签不被竖线穿过（[`lifeline_segments`]）。
    label_gaps: Vec<Rect>,
}

/// 一条生命线（`x`，从 `y0` 到 `y1`）在消息标签处断开后的各段，自上而下。
///
/// 为什么：标签没有底色，穿过多个参与者的消息（`G->>S: write chunk 4` 跨过 Auth）会被中间的生命线从字
/// 中间划过；mermaid 的标签读起来是干净的。只断生命线、不给标签铺底色：标签可能落在 `rect` 彩色背景块或
/// 激活条上，铺画布底色会留下一道色带。横向多留一点（像素 4、字符格 1 格），竖线不会贴着字；纵向只占
/// 标签本身的行，不碰下面的消息箭头。
///
/// 示例：`x = 100`、生命线 0..200、标签框 (60, 50, 80, 20) -> `[(0, 50), (70, 200)]`；
/// 标签不经过 x -> `[(0, 200)]`。
fn lifeline_segments(x: f64, y0: f64, y1: f64, gaps: &[Rect], grid: bool) -> Vec<(f64, f64)> {
    let pad = if grid { 1.0 } else { 4.0 };
    let mut cuts: Vec<(f64, f64)> = gaps
        .iter()
        .filter(|r| x > r.x - pad - EPS && x < r.right() + pad - EPS)
        .map(|r| (r.y, r.bottom()))
        .filter(|&(a, b)| b > y0 + EPS && a < y1 - EPS)
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    let mut at = y0;
    for (a, b) in cuts {
        if a > at + EPS {
            out.push((at, a));
        }
        at = at.max(b);
    }
    if y1 > at + EPS {
        out.push((at, y1));
    }
    out
}

fn text(rect: Rect, label: Label, align: Align, font: Font, role: Role) -> Prim {
    Prim::Text {
        rect,
        label,
        align,
        font,
        color: None,
        background: false,
        angle: 0.0,
        role,
    }
}

fn shape(rect: Rect, kind: ShapeKind, paint: Paint, role: Role) -> Prim {
    Prim::Shape {
        rect,
        kind,
        paint,
        role,
    }
}

/// 布局。
pub(super) fn layout(
    seq: &Sequence,
    m: &dyn LayoutMetrics,
    options: &LayoutOptions,
    config: &crate::config::Config,
) -> Geometry {
    let s = *m.spacing();
    let grid = s.grid;
    let lh = m.line_height(normal(m));
    let cx = Ctx {
        m,
        s,
        grid,
        lh,
        hw: if grid { 0.5 } else { 0.0 },
        aw: s.activation_w,
        astep: if grid {
            s.activation_w
        } else {
            s.activation_w / 2.0
        },
        pad: s.edge_label_pad_x,
        gap1: if grid { 1.0 } else { s.edge_label_pad_x },
        wrap: options.max_label_width,
        item_wrap: if grid { 24.0 } else { s.actor_min_w.max(80.0) },
        long_wrap: (!grid).then(|| 3.0 * s.actor_min_w.max(80.0)),
    };
    let n = seq.participants.len();
    if n == 0 {
        return Geometry::default();
    }
    let boxes: Vec<PBox> = seq
        .participants
        .iter()
        .map(|p| participant_box(&cx, &p.label, p.kind))
        .collect();
    let head_h = boxes.iter().map(|b| b.h).fold(0.0, f64::max);
    let anchors = anchors(seq);
    let gpad = s.frag_pad.max(if grid { 1.0 } else { 0.0 });

    // ---- 第一遍：横向约束 ----
    let msg_labels: Vec<(Label, Size)> = seq
        .messages
        .iter()
        .map(|msg| {
            cx.label_wrapped(
                &msg.label,
                normal(m),
                cx.wrap_for_label(msg.wrap, &msg.label),
            )
        })
        .collect();
    let note_labels: Vec<(Label, Size)> = seq
        .notes
        .iter()
        .map(|note| {
            cx.label_wrapped(
                &note.label,
                normal(m),
                cx.wrap_for_label(note.wrap, &note.label),
            )
        })
        .collect();
    let note_w = |k: usize| -> f64 {
        let w = note_labels[k].1.w + 2.0 * s.note_pad_x;
        let note = &seq.notes[k];
        if note.placement == NotePlacement::Over && note.a == note.b {
            cx.odd(w)
        } else {
            w
        }
    };
    let ov = cx.hw + cx.gap1;
    let min_arrow = if grid { 3.0 } else { 2.0 * s.arrow_tb.max(1.0) };
    let mut cons: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    let mut add = |i: usize, j: usize, d: f64| {
        if i != j {
            let (a, b) = if i < j { (i, j) } else { (j, i) };
            cons[b].push((a, d));
        }
    };
    {
        let mut depth = vec![0usize; n];
        for ev in &seq.events {
            match *ev {
                Event::Message(k) => {
                    let msg = &seq.messages[k];
                    let (from, to) = (msg.from, msg.to);
                    let ls = msg_labels[k].1;
                    let bw = msg.number.as_deref().map_or(0.0, |num| cx.badge_w(num));
                    let created = &anchors.creates_at[k];
                    if from != to {
                        let dto = depth[to] + usize::from(msg.activate);
                        let (l, dl, r, dr) = if from < to {
                            (from, depth[from], to, dto)
                        } else {
                            (to, dto, from, depth[from])
                        };
                        let off_l = if created.contains(&l) {
                            boxes[l].edge_w / 2.0
                        } else {
                            cx.bar_right(0.0, dl)
                        };
                        let off_r = if created.contains(&r) {
                            boxes[r].edge_w / 2.0
                        } else {
                            -cx.bar_left(0.0, dr)
                        };
                        // mermaid 在消息宽度之外还留一个 `actorMargin`（像素度量下）。
                        let margin = if grid { 0.0 } else { s.actor_gap };
                        let d = off_l + off_r + (ls.w + 2.0 * cx.pad + margin).max(min_arrow) + bw;
                        add(l, r, d);
                    } else if from + 1 < n {
                        let d0 = depth[from].max(depth[from] + usize::from(msg.activate));
                        let ext = cx.bar_right(0.0, d0)
                            + s.self_msg_w.max(ls.w + cx.pad + bw)
                            + cx.gap1
                            + cx.hw;
                        add(from, from + 1, ext);
                    }
                    if msg.activate {
                        depth[to] += 1;
                    }
                    if msg.deactivate {
                        depth[from] = depth[from].saturating_sub(1);
                    }
                }
                Event::Activate(i) => depth[i] += 1,
                Event::Deactivate(i) => depth[i] = depth[i].saturating_sub(1),
                Event::Note(k) => {
                    let note = &seq.notes[k];
                    let nw = note_w(k);
                    let a = note.a;
                    match note.placement {
                        NotePlacement::LeftOf => {
                            if a > 0 {
                                let off = -cx.bar_left(0.0, depth[a]);
                                add(a - 1, a, off + 2.0 * cx.gap1 + nw + cx.hw);
                            }
                        }
                        NotePlacement::RightOf => {
                            if a + 1 < n {
                                let off = cx.bar_right(0.0, depth[a]);
                                add(a, a + 1, off + 2.0 * cx.gap1 + nw + cx.hw);
                            }
                        }
                        NotePlacement::Over => {
                            let (l, r) = (note.a.min(note.b), note.a.max(note.b));
                            let (ext_l, ext_r) = if l == r {
                                (nw / 2.0, nw / 2.0)
                            } else {
                                add(l, r, nw - 2.0 * ov);
                                (ov, ov)
                            };
                            if l > 0 {
                                add(l - 1, l, ext_l + cx.gap1 + cx.hw);
                            }
                            if r + 1 < n {
                                add(r, r + 1, ext_r + cx.gap1 + cx.hw);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // 列中心：最长路径。
    let group_of = |i: usize| seq.participants[i].group;
    let mut c = vec![0.0f64; n];
    c[0] = boxes[0].col_w / 2.0 + if group_of(0).is_some() { gpad } else { 0.0 };
    for j in 1..n {
        let mut adj = boxes[j - 1].col_w / 2.0 + s.actor_gap + boxes[j].col_w / 2.0;
        if group_of(j - 1) != group_of(j) {
            adj += [group_of(j - 1), group_of(j)]
                .iter()
                .filter(|g| g.is_some())
                .count() as f64
                * gpad;
        }
        let mut v = c[j - 1] + adj;
        for &(i, d) in &cons[j] {
            v = v.max(c[i] + d);
        }
        c[j] = cx.ceil_mid(v);
    }
    // box 标题比成员宽时把成员两侧撑开。
    let title_inset = if grid { 1.0 } else { gpad };
    let group_titles: Vec<Option<(Label, Size)>> = seq
        .groups
        .iter()
        .map(|g| {
            g.title.as_ref().map(|t| {
                let (l, sz) = cx.cond_label(t, normal(m));
                if grid {
                    let w = sz.w + 2.0;
                    (pad_label(&l), Size::new(w, sz.h))
                } else {
                    (l, sz)
                }
            })
        })
        .collect();
    for (g, group) in seq.groups.iter().enumerate() {
        let Some(&first) = group.members.iter().min() else {
            continue;
        };
        let last = *group.members.iter().max().expect("非空");
        let Some((_, tsz)) = &group_titles[g] else {
            continue;
        };
        let span = (c[last] + boxes[last].w / 2.0) - (c[first] - boxes[first].w / 2.0) + 2.0 * gpad;
        let need = tsz.w + 2.0 * title_inset;
        if need > span + EPS {
            let e = cx.ceil((need - span) / 2.0);
            for (i, ci) in c.iter_mut().enumerate() {
                if i >= first {
                    *ci += e;
                }
                if i > last {
                    *ci += e;
                }
            }
        }
    }

    // ---- 第二遍：纵向 ----
    let mut out = Layers::default();
    let any_group = seq.groups.iter().any(|g| !g.members.is_empty());
    let title_h = group_titles
        .iter()
        .flatten()
        .map(|(_, sz)| sz.h)
        .fold(0.0, f64::max);
    let top_extra = if !any_group {
        0.0
    } else if grid {
        title_h.max(1.0)
    } else if title_h > 0.0 {
        title_h + gpad
    } else {
        gpad
    };
    let head_bottom = top_extra + head_h;
    let half = if grid { 0.5 } else { s.msg_line / 2.0 };
    let mut y = head_bottom + s.msg_gap;
    let mut anchor: Option<f64> = None;
    let mut stacks: Vec<Vec<f64>> = vec![Vec::new(); n];
    let mut life_start: Vec<f64> = vec![head_bottom; n];
    let mut life_end: Vec<Option<(f64, bool)>> = vec![None; n];
    let mut open: Vec<OpenBlock> = Vec::new();
    let frag_font = small(m);

    // 参与者框（`top` 为真时节点形状拉伸到统一高度、小人底对齐）。
    let draw_box = |out: &mut Layers, i: usize, y0: f64, top: bool| -> Rect {
        let b = &boxes[i];
        let x = c[i] - b.w / 2.0;
        let role = Role::Participant { index: i, top };
        if b.fig_h > 0.0 {
            let fy = if top { y0 + head_h - b.h } else { y0 };
            let r = Rect::new(x, fy, b.w, b.fig_h);
            out.parts.push(shape(r, b.kind, Paint::default(), role));
            if !b.label.is_empty() {
                out.texts.push(text(
                    Rect::new(x, fy + b.fig_h, b.w, b.ts.h),
                    b.label.clone(),
                    Align::Center,
                    normal(m),
                    role,
                ));
            }
            Rect::new(x, y0, b.w, head_h)
        } else {
            let r = Rect::new(x, y0, b.w, head_h);
            out.parts.push(shape(r, b.kind, Paint::default(), role));
            let (il, it, ir, ib) = b.inset;
            if !b.label.is_empty() {
                out.texts.push(text(
                    Rect::new(x + il, y0 + it, b.w - il - ir, head_h - it - ib),
                    b.label.clone(),
                    Align::Center,
                    normal(m),
                    role,
                ));
            }
            r
        }
    };

    let push_bar =
        |out: &mut Layers, open: &mut Vec<OpenBlock>, i: usize, k: usize, y0: f64, y1: f64| {
            let min_h = if grid { 1.0 } else { lh / 2.0 };
            let y1 = if y1 - y0 < min_h { y0 + min_h } else { y1 };
            let x = c[i] - cx.aw / 2.0 + k as f64 * cx.astep;
            let r = Rect::new(x, y0, cx.aw, y1 - y0);
            if let Some(ob) = open.last_mut() {
                ob.include(r.x, r.right());
            }
            out.acts.push(shape(
                r,
                ShapeKind::Activation,
                Paint::default(),
                Role::Activation(i),
            ));
        };

    for (ei, ev) in seq.events.iter().enumerate() {
        match *ev {
            Event::Message(k) => {
                let msg = &seq.messages[k];
                let (from, to) = (msg.from, msg.to);
                let created = &anchors.creates_at[k];
                let num_present = msg.number.is_some();
                let bw0 = msg.number.as_deref().map_or(0.0, |v| cx.badge_w(v));
                // 列定下来之后，跨多列的消息可以按实际空间重新折行（行数只会更少）。
                let (label, ls) = match cx.wrap_for_label(msg.wrap, &msg.label) {
                    Some(w) if from != to && !msg.label.is_empty() => {
                        let depths = (stacks[from].len() + stacks[to].len()) as f64;
                        let avail = (c[to] - c[from]).abs()
                            - 2.0 * (cx.hw + cx.pad)
                            - bw0
                            - depths * cx.astep.max(cx.aw);
                        if avail > w + EPS && !created.contains(&from) && !created.contains(&to) {
                            cx.label_wrapped(&msg.label, normal(m), Some(cx.floor(avail)))
                        } else {
                            msg_labels[k].clone()
                        }
                    }
                    _ => msg_labels[k].clone(),
                };
                let mut ya = y + ls.h + half;
                let mut bottom = ya + half;
                // 在这一行创建的参与者：框的竖直中心对着箭头。
                let mut new_boxes: Vec<(usize, f64)> = Vec::new();
                let box_top = |ya: f64| {
                    if grid {
                        (ya - 0.5).floor() - (head_h / 2.0).floor()
                    } else {
                        ya - head_h / 2.0
                    }
                };
                // 这条消息销毁的参与者：与 mermaid 一样，在箭头处画它的底部框，生命线到框为止。
                let destroyed = &anchors.destroys_at[k];
                if (!created.is_empty() || !destroyed.is_empty()) && box_top(ya) < y {
                    ya += y - box_top(ya);
                }
                for &p in created {
                    new_boxes.push((p, box_top(ya)));
                    bottom = bottom.max(box_top(ya) + head_h);
                }
                bottom = bottom.max(ya + half);
                let label_y = ya - half - ls.h;
                let d_from = stacks[from].len();
                let num = msg.number.as_deref();
                let bw = num.map_or(0.0, |v| cx.badge_w(v));
                let role = Role::Message(k);
                let stroke = Stroke {
                    kind: msg.line,
                    color: None,
                    width: None,
                };
                let mut ext_l = f64::INFINITY;
                let mut ext_r = f64::NEG_INFINITY;
                let mut badge: Option<Rect> = None;
                let act_y;
                if from != to {
                    let dir = if c[to] > c[from] { 1.0 } else { -1.0 };
                    let d_to = stacks[to].len() + usize::from(msg.activate);
                    let xs = if created.contains(&from) {
                        c[from] + dir * boxes[from].edge_w / 2.0
                    } else if dir > 0.0 {
                        cx.bar_right(c[from], d_from)
                    } else {
                        cx.bar_left(c[from], d_from)
                    };
                    let xe = if created.contains(&to) || destroyed.contains(&to) {
                        c[to] - dir * boxes[to].edge_w / 2.0
                    } else if dir > 0.0 {
                        cx.bar_left(c[to], d_to)
                    } else {
                        cx.bar_right(c[to], d_to)
                    };
                    // 中心连接：端点接到生命线中心，画一个小圆点（字符格里圆点就在生命线那一格，端点不动）。
                    let (xs, xe) = (
                        if msg.central.0 && !grid { c[from] } else { xs },
                        if msg.central.1 && !grid { c[to] } else { xe },
                    );
                    for (on, x) in [(msg.central.0, c[from]), (msg.central.1, c[to])] {
                        if on {
                            let d = if grid { 1.0 } else { 8.0 };
                            let r = if grid {
                                Rect::new((x - 0.5).floor(), (ya - 0.5).floor(), 1.0, 1.0)
                            } else {
                                Rect::new(x - d / 2.0, ya - d / 2.0, d, d)
                            };
                            out.boxes
                                .push(shape(r, ShapeKind::Junction, Paint::default(), role));
                        }
                    }
                    // 字符格里箭头尖画在生命线旁边那一格（不与生命线连成 `├◀`）。
                    let inward = if grid { 0.5 * dir } else { 0.0 };
                    let xs_draw = if msg.start != Marker::None {
                        // 编号盖住起点那几格时，起点箭头挪到编号外面。
                        let skip = if grid && num_present {
                            (bw0 - 1.0).max(0.0)
                        } else {
                            0.0
                        };
                        xs + inward + dir * skip
                    } else {
                        xs
                    };
                    let xe_draw = if msg.end != Marker::None {
                        xe - inward
                    } else {
                        xe
                    };
                    out.arrows.push(Prim::Path {
                        points: vec![Point::new(xs_draw, ya), Point::new(xe_draw, ya)],
                        stroke,
                        start: msg.start,
                        end: msg.end,
                        role,
                    });
                    let (mut l, mut r) = (xs.min(xe), xs.max(xe));
                    ext_l = ext_l.min(l).min(c[from].min(c[to]) - cx.hw);
                    ext_r = ext_r.max(r).max(c[from].max(c[to]) + cx.hw);
                    if num.is_some() {
                        let br = if grid {
                            if dir > 0.0 {
                                Rect::new(xs - 1.0, ya - 0.5, bw, 1.0)
                            } else {
                                Rect::new(xs + 1.0 - bw, ya - 0.5, bw, 1.0)
                            }
                        } else {
                            Rect::new(xs - bw / 2.0, ya - lh / 2.0, bw, lh)
                        };
                        if dir > 0.0 {
                            l = l.max(br.right());
                        } else {
                            r = r.min(br.x);
                        }
                        badge = Some(br);
                    }
                    if !label.is_empty() {
                        let x = cx.floor(l + ((r - l) - ls.w) / 2.0);
                        let rect = Rect::new(x, label_y, ls.w, ls.h);
                        ext_l = ext_l.min(rect.x);
                        ext_r = ext_r.max(rect.right());
                        out.label_gaps.push(rect);
                        out.texts
                            .push(text(rect, label, Align::Center, normal(m), role));
                    }
                    act_y = ya;
                } else {
                    let d0 = d_from;
                    let d1 = d_from + usize::from(msg.activate);
                    let x0 = cx.bar_right(c[from], d0);
                    let x1 = cx.bar_right(c[from], d1);
                    let lx = if grid {
                        x0.max(x1) + s.self_msg_w - 0.5
                    } else {
                        x0.max(x1) + s.self_msg_w
                    };
                    let y2 = ya + s.self_msg_h;
                    out.arrows.push(Prim::Path {
                        points: vec![
                            Point::new(x0, ya),
                            Point::new(lx, ya),
                            Point::new(lx, y2),
                            Point::new(
                                if grid && msg.end != Marker::None {
                                    x1 + 0.5
                                } else {
                                    x1
                                },
                                y2,
                            ),
                        ],
                        stroke,
                        start: msg.start,
                        end: msg.end,
                        role,
                    });
                    bottom = bottom.max(y2 + half);
                    ext_l = ext_l.min(c[from] - cx.hw);
                    ext_r = ext_r.max(lx + cx.hw);
                    let mut lx0 = x0 + cx.pad;
                    if num.is_some() {
                        let br = if grid {
                            Rect::new(x0 - 1.0, ya - 0.5, bw, 1.0)
                        } else {
                            Rect::new(x0 - bw / 2.0, ya - lh / 2.0, bw, lh)
                        };
                        lx0 = lx0.max(br.right() + cx.pad);
                        badge = Some(br);
                    }
                    if !label.is_empty() {
                        let rect = Rect::new(cx.ceil(lx0), label_y, ls.w, ls.h);
                        ext_r = ext_r.max(rect.right());
                        out.label_gaps.push(rect);
                        out.texts
                            .push(text(rect, label, Align::Left, normal(m), role));
                    }
                    act_y = y2;
                }
                if let (Some(br), Some(num)) = (badge, num) {
                    ext_l = ext_l.min(br.x);
                    ext_r = ext_r.max(br.right());
                    out.boxes
                        .push(shape(br, ShapeKind::NumberBadge, Paint::default(), role));
                    let font = Font::strong(m.fonts().small);
                    out.texts
                        .push(text(br, Label::plain(num), Align::Center, font, role));
                }
                for &(p, top) in &new_boxes {
                    let r = draw_box(&mut out, p, top, true);
                    ext_l = ext_l.min(r.x);
                    ext_r = ext_r.max(r.right());
                    life_start[p] = top + head_h;
                }
                for &p in &anchors.destroys_at[k] {
                    // 被它发出的消息销毁时框在消息下面，被接收时框正对箭头；标签伸进框的横向范围时
                    // 也放到下面，免得框压住标签。
                    let (bl, br) = (c[p] - boxes[p].w / 2.0, c[p] + boxes[p].w / 2.0);
                    let clash = out.texts.last().is_some_and(|t| match t {
                        Prim::Text { rect, role: r, .. } => {
                            *r == role && rect.x < br && rect.right() > bl
                        }
                        _ => false,
                    });
                    let top = if p == to && !clash {
                        box_top(ya)
                    } else if grid {
                        (ya + half).ceil()
                    } else {
                        ya + half
                    };
                    let r = draw_box(&mut out, p, top, false);
                    ext_l = ext_l.min(r.x);
                    ext_r = ext_r.max(r.right());
                    bottom = bottom.max(top + head_h);
                    life_end[p] = Some((top, false));
                }
                if let Some(ob) = open.last_mut() {
                    ob.include(ext_l, ext_r);
                }
                if msg.activate {
                    // 刚创建的参与者：激活条从框下面开始。
                    let start = new_boxes
                        .iter()
                        .find(|(p, _)| *p == to)
                        .map_or(act_y - half, |&(_, top)| top + head_h);
                    stacks[to].push(start);
                }
                if msg.deactivate
                    && let Some(start) = stacks[from].pop()
                {
                    let k = stacks[from].len();
                    push_bar(&mut out, &mut open, from, k, start, ya + half);
                }
                anchor = Some(act_y);
                y = bottom + s.msg_gap;
            }
            Event::Activate(i) => {
                let start = anchor.map_or(y, |a| a - half);
                stacks[i].push(start);
            }
            Event::Deactivate(i) => {
                if let Some(start) = stacks[i].pop() {
                    let end = anchor.map_or(y, |a| a + half);
                    let k = stacks[i].len();
                    push_bar(&mut out, &mut open, i, k, start, end);
                }
            }
            Event::Note(k) => {
                let note = &seq.notes[k];
                let (mut label, mut ls) = note_labels[k].clone();
                if let Some(w) = cx.wrap_for_label(note.wrap, &note.label)
                    && note.placement == NotePlacement::Over
                    && note.a != note.b
                {
                    // 跨多列的便签按实际跨度重新折行。
                    let span = (c[note.a] - c[note.b]).abs() + 2.0 * ov - 2.0 * s.note_pad_x;
                    if span > w + EPS {
                        (label, ls) =
                            cx.label_wrapped(&note.label, normal(m), Some(cx.floor(span)));
                    }
                }
                let mut nw =
                    (ls.w + 2.0 * s.note_pad_x).max(note_w(k).min(ls.w + 2.0 * s.note_pad_x));
                let nh = ls.h.max(if grid { 1.0 } else { lh }) + 2.0 * s.note_pad_y;
                let a = note.a;
                let x = match note.placement {
                    NotePlacement::LeftOf => cx.bar_left(c[a], stacks[a].len()) - cx.gap1 - nw,
                    NotePlacement::RightOf => cx.bar_right(c[a], stacks[a].len()) + cx.gap1,
                    NotePlacement::Over if note.a == note.b => c[a] - nw / 2.0,
                    NotePlacement::Over => {
                        let (l, r) = (c[note.a.min(note.b)] - ov, c[note.a.max(note.b)] + ov);
                        if nw <= r - l {
                            nw = r - l;
                            l
                        } else {
                            l - cx.floor((nw - (r - l)) / 2.0)
                        }
                    }
                };
                // 字符格：便签框落在整格上（跨列便签向两侧各扩半格，保持对称）。
                let x = if grid && x.fract().abs() > EPS {
                    if note.placement == NotePlacement::Over && note.a != note.b {
                        nw += 1.0;
                    }
                    x.floor()
                } else {
                    x
                };
                let rect = Rect::new(x, y, nw, nh);
                out.boxes.push(shape(
                    rect,
                    ShapeKind::Note,
                    Paint::default(),
                    Role::Note(k),
                ));
                if !label.is_empty() {
                    out.texts.push(text(
                        Rect::new(
                            x + s.note_pad_x,
                            y + s.note_pad_y,
                            nw - 2.0 * s.note_pad_x,
                            ls.h,
                        ),
                        label,
                        Align::Center,
                        normal(m),
                        Role::Note(k),
                    ));
                }
                if let Some(ob) = open.last_mut() {
                    ob.include(rect.x, rect.right());
                }
                anchor = None;
                y += nh + s.msg_gap;
            }
            Event::BlockStart(b) => {
                let block = &seq.blocks[b];
                let header_h = if block.kind == BlockKind::Rect {
                    s.msg_gap
                } else {
                    let (_, sz) = header_label(&cx, block.kind, &block.label, frag_font);
                    if grid {
                        sz.h.max(s.frag_header)
                    } else {
                        s.frag_header.max(sz.h + s.note_pad_y)
                    }
                };
                open.push(OpenBlock {
                    b,
                    y_top: y,
                    header_h,
                    min_x: f64::INFINITY,
                    max_x: f64::NEG_INFINITY,
                    dividers: Vec::new(),
                });
                anchor = None;
                y += header_h;
            }
            Event::BlockSection { block, section } => {
                let (l, sz) = section_label(&cx, &seq.blocks[block].sections[section], frag_font);
                let h = if grid {
                    sz.h.max(1.0)
                } else {
                    s.frag_header.max(sz.h + s.note_pad_y)
                };
                if let Some(ob) = open.iter_mut().rev().find(|o| o.b == block) {
                    ob.dividers.push((y, l, sz, h));
                }
                anchor = None;
                y += h;
            }
            Event::BlockEnd(b) => {
                let Some(pos) = open.iter().rposition(|o| o.b == b) else {
                    continue;
                };
                // 解析器保证块按栈闭合；防御起见把更内层的一起闭合。
                while open.len() > pos {
                    let ob = open.pop().expect("非空");
                    let bottom = close_block(&cx, seq, &c, &boxes, ob, y, &mut out, &mut open);
                    y = bottom + s.msg_gap;
                }
                anchor = None;
            }
            Event::Create(p) => {
                if anchors.create_now[ei] {
                    let r = draw_box(&mut out, p, y, true);
                    if let Some(ob) = open.last_mut() {
                        ob.include(r.x, r.right());
                    }
                    life_start[p] = y + head_h;
                    anchor = None;
                    y += head_h + s.msg_gap;
                }
            }
            Event::Destroy(p) => {
                if anchors.destroy_now[ei] {
                    let yy = anchor.unwrap_or(y + half);
                    life_end[p] = Some((yy, true));
                    if anchor.is_none() {
                        y += 2.0 * half + s.msg_gap;
                    }
                }
            }
        }
    }
    // 没闭合的块（解析器已经补了 end，这里只是防御）。
    while let Some(ob) = open.pop() {
        let bottom = close_block(&cx, seq, &c, &boxes, ob, y, &mut out, &mut open);
        y = bottom + s.msg_gap;
    }
    let y_end = (y - s.msg_gap).max(head_bottom);
    for (i, stack) in stacks.iter_mut().enumerate() {
        while let Some(start) = stack.pop() {
            let k = stack.len();
            let end = anchor.map_or(y_end, |a| a + half);
            push_bar(&mut out, &mut open, i, k, start, end.max(start));
        }
    }
    let y_bot = y_end + s.lifeline_tail;

    // 顶部框、生命线、底部框（`mirrorActors: false` 时没有底部框）。
    let mirror = config.mirror_actors.unwrap_or(true);
    for (i, p) in seq.participants.iter().enumerate() {
        if !p.created {
            draw_box(&mut out, i, top_extra, true);
        }
        let (end, cross) = life_end[i].unwrap_or((y_bot, false));
        if end > life_start[i] + EPS {
            let segments = lifeline_segments(c[i], life_start[i], end, &out.label_gaps, grid);
            let last = segments.len().saturating_sub(1);
            for (k, (y0, y1)) in segments.into_iter().enumerate() {
                out.life.push(Prim::Path {
                    points: vec![Point::new(c[i], y0), Point::new(c[i], y1)],
                    stroke: Stroke {
                        kind: LineKind::Solid,
                        color: None,
                        width: None,
                    },
                    start: Marker::None,
                    // 销毁的叉只画在最后一段的末端。
                    end: if cross && k == last {
                        Marker::Cross
                    } else {
                        Marker::None
                    },
                    role: Role::Lifeline(i),
                });
            }
        }
        if !p.destroyed && mirror {
            draw_box(&mut out, i, y_bot, false);
        }
    }
    let mut height = if mirror { y_bot + head_h } else { y_bot };

    // box 分组（最底层）。
    let mut group_prims = Vec::new();
    for (g, group) in seq.groups.iter().enumerate() {
        if group.members.is_empty() {
            continue;
        }
        let l = group
            .members
            .iter()
            .map(|&i| c[i] - boxes[i].col_w / 2.0)
            .fold(f64::INFINITY, f64::min)
            - gpad;
        let r = group
            .members
            .iter()
            .map(|&i| c[i] + boxes[i].col_w / 2.0)
            .fold(f64::NEG_INFINITY, f64::max)
            + gpad;
        let mut rect = Rect::new(
            l,
            0.0,
            r - l,
            y_bot + head_h + if grid { 1.0 } else { gpad },
        );
        if let Some((tl, tsz)) = &group_titles[g] {
            let need = tsz.w + 2.0 * title_inset;
            if need > rect.w {
                rect.x -= cx.floor((need - rect.w) / 2.0);
                rect.w = need;
            }
            let ty = if grid { 0.0 } else { gpad / 2.0 };
            out.texts.push(text(
                // mermaid 把 box 标题居中；字符格里靠左写在上边框上。
                Rect::new(
                    if grid {
                        rect.x + title_inset
                    } else {
                        rect.x + (rect.w - tsz.w) / 2.0
                    },
                    ty,
                    tsz.w,
                    tsz.h,
                ),
                tl.clone(),
                Align::Left,
                normal(m),
                Role::Group(g),
            ));
        }
        height = height.max(rect.bottom());
        group_prims.push(shape(
            rect,
            ShapeKind::Group,
            Paint {
                fill: group.fill,
                ..Paint::default()
            },
            Role::Group(g),
        ));
    }
    out.bg.sort_by_key(|(b, _)| *b);
    group_prims.extend(out.bg.drain(..).map(|(_, p)| p));

    let mut prims = group_prims;
    prims.append(&mut out.parts);
    prims.append(&mut out.life);
    prims.append(&mut out.frames);
    prims.append(&mut out.acts);
    prims.append(&mut out.arrows);
    prims.append(&mut out.boxes);
    prims.append(&mut out.texts);
    let mut geom = Geometry {
        width: 0.0,
        height,
        prims,
        ..Default::default()
    };
    // 平移到原点并定宽高。
    let (mut x0, mut x1, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, height);
    for p in &geom.prims {
        match p {
            Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                x0 = x0.min(rect.x);
                x1 = x1.max(rect.right());
                y1 = y1.max(rect.bottom());
            }
            Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                for pt in points {
                    x0 = x0.min(pt.x - cx.hw);
                    x1 = x1.max(pt.x + cx.hw);
                    y1 = y1.max(pt.y + cx.hw);
                }
            }
        }
    }
    let dx = -cx.floor(x0);
    geom.translate(dx, 0.0);
    geom.width = cx.ceil(x1 + dx);
    geom.height = cx.ceil(y1);
    geom
}

/// 终端里写在边框上的文字两侧留一格空白。
fn pad_label(l: &Label) -> Label {
    let mut l = l.clone();
    if let Some(first) = l.lines.first_mut() {
        first.insert(
            0,
            Span {
                text: " ".into(),
                ..Span::default()
            },
        );
    }
    if let Some(last) = l.lines.last_mut() {
        last.push(Span {
            text: " ".into(),
            ..Span::default()
        });
    }
    l
}

/// 片段左上角的 `loop [条件]`。
fn header_label(cx: &Ctx, kind: BlockKind, cond: &Label, font: Font) -> (Label, Size) {
    let (cond, _) = cx.cond_label(cond, font);
    let mut lines: Vec<Vec<Span>> = Vec::new();
    let kw = Span {
        text: kind.keyword().to_string(),
        bold: true,
        ..Span::default()
    };
    if cond.is_empty() {
        lines.push(vec![kw]);
    } else {
        let count = cond.lines.len();
        for (i, line) in cond.lines.iter().enumerate() {
            let mut out = Vec::new();
            if i == 0 {
                out.push(kw.clone());
                out.push(Span {
                    text: " [".into(),
                    ..Span::default()
                });
            }
            out.extend(line.iter().cloned());
            if i + 1 == count {
                out.push(Span {
                    text: "]".into(),
                    ..Span::default()
                });
            }
            lines.push(out);
        }
    }
    finish_frag_label(cx, Label { lines }, font)
}

/// `else` 等分段的 `[条件]`。
fn section_label(cx: &Ctx, cond: &Label, font: Font) -> (Label, Size) {
    let (cond, _) = cx.cond_label(cond, font);
    if cond.is_empty() {
        return (Label::default(), Size::new(0.0, 0.0));
    }
    let count = cond.lines.len();
    let lines = cond
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mut out = Vec::new();
            if i == 0 {
                out.push(Span {
                    text: "[".into(),
                    ..Span::default()
                });
            }
            out.extend(line.iter().cloned());
            if i + 1 == count {
                out.push(Span {
                    text: "]".into(),
                    ..Span::default()
                });
            }
            out
        })
        .collect();
    finish_frag_label(cx, Label { lines }, font)
}

fn finish_frag_label(cx: &Ctx, l: Label, font: Font) -> (Label, Size) {
    let l = if cx.s.cluster_title_on_border {
        pad_label(&l)
    } else {
        l
    };
    let mut sz = cx.m.label_size(&l, font);
    if cx.grid {
        sz.w = sz.w.ceil();
        sz.h = sz.h.ceil();
    }
    (l, sz)
}

/// 闭合片段：输出框、标题与分隔线，把范围并进外层；返回下边界。
#[allow(clippy::too_many_arguments)]
fn close_block(
    cx: &Ctx,
    seq: &Sequence,
    c: &[f64],
    boxes: &[PBox],
    ob: OpenBlock,
    y: f64,
    out: &mut Layers,
    open: &mut [OpenBlock],
) -> f64 {
    let s = &cx.s;
    let block = &seq.blocks[ob.b];
    let role = Role::Fragment(ob.b);
    let (mut l, mut r) = (ob.min_x, ob.max_x);
    if l > r {
        l = c[0] - boxes[0].w / 2.0;
        r = c[0] + boxes[0].w / 2.0;
    }
    let mut x = cx.floor(l - s.frag_pad);
    let mut right = cx.ceil(r + s.frag_pad);
    let inset = if cx.grid { 1.0 } else { s.frag_pad };
    let header = if block.kind == BlockKind::Rect {
        None
    } else {
        Some(header_label(cx, block.kind, &block.label, small(cx.m)))
    };
    let mut need = header.as_ref().map_or(0.0, |(_, sz)| sz.w + 2.0 * inset);
    for (_, _, sz, _) in &ob.dividers {
        need = need.max(sz.w + 2.0 * inset);
    }
    if right - x < need {
        x -= cx.floor((need - (right - x)) / 2.0);
        right = x + need;
    }
    let (bottom, next_y) = if block.kind == BlockKind::Rect {
        (y, y)
    } else if cx.grid {
        (y + 1.0, y + 1.0)
    } else {
        (y + s.frag_pad / 2.0, y + s.frag_pad / 2.0)
    };
    let rect = Rect::new(x, ob.y_top, right - x, bottom - ob.y_top);
    if block.kind == BlockKind::Rect {
        out.bg.push((
            ob.b,
            shape(
                rect,
                ShapeKind::Block,
                Paint {
                    fill: block.color,
                    ..Paint::default()
                },
                role,
            ),
        ));
    } else {
        out.frames
            .push(shape(rect, ShapeKind::Fragment, Paint::default(), role));
        if let Some((hl, hsz)) = header {
            let hy = if cx.grid {
                ob.y_top
            } else {
                ob.y_top + (ob.header_h - hsz.h) / 2.0
            };
            out.texts.push(text(
                Rect::new(x + inset, hy, hsz.w, hsz.h),
                hl,
                Align::Left,
                small(cx.m),
                role,
            ));
        }
        for (dy, dl, dsz, dh) in ob.dividers {
            let (lx, rx, ly) = if cx.grid {
                (x + 1.0, right - 1.0, dy + 0.5)
            } else {
                (x, right, dy)
            };
            out.frames.push(Prim::Path {
                points: vec![Point::new(lx, ly), Point::new(rx, ly)],
                stroke: Stroke {
                    kind: LineKind::Dotted,
                    color: None,
                    width: None,
                },
                start: Marker::None,
                end: Marker::None,
                role,
            });
            if !dl.is_empty() {
                let ty = if cx.grid { dy } else { dy + (dh - dsz.h) / 2.0 };
                out.texts.push(text(
                    Rect::new(x + inset, ty, dsz.w, dsz.h),
                    dl,
                    Align::Left,
                    small(cx.m),
                    role,
                ));
            }
        }
    }
    if let Some(parent) = open.last_mut() {
        parent.include(rect.x, rect.right());
    }
    next_y
}
