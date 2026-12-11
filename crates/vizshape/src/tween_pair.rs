//! [`crate::tween::tween`] 的实现：配对、规范化成结构相同的一对几何、每个图元的轨道。
//!
//! 流程：
//! 1. 两边建元素表（[`crate::tween_elem::Elems`]），按元素键配对元素；同一元素内按"同变体第几个"配对图元。
//! 2. 配上的图元结构对得上 → 插值（`Pair`），对不上 → 交叉淡化（`Fade`：旧图元作幽灵插在新图元前面）；
//!    只在 `to` 里的 → 进场；只在 `from` 里的 → 配上元素里的消失图元（幽灵）或退场元素。
//! 3. 按 `to` 的顺序输出，幽灵与退场图元插到各自的位置（退场：同 Role 种类最后一个图元之后）；
//!    退场元素的 Role 下标重编号到目标几何的元素数之后。
//! 4. `from` 侧 = 终点图元按动效列出的属性取起点值（没列的属性就是终点值），折线点数对齐。
//!
//! 示例：节点 `a` 移动、`b` 新增、`c` 删除 -> `to` = [a, b, c(重编号)]，轨道 = [平移, 淡入, 淡出]。

use crate::curve;
use crate::geom::{Curve, Geometry, Point, Prim, Role};
use crate::motion::{Ease, Effect, Fields, Motion, Part, Stage};
use crate::tween::{Cause, Track, Tween, TweenOpts};
use crate::tween_elem::{
    Class, ElemKey, Elems, KINDS, SPACES, Space, class, index, is_label, key_of, kind, reindex,
    variant,
};
use crate::tween_morph::{
    MOVES, cross, cross_points, morph_pair, points_mut, set_role, squeeze, squeeze_params,
    take_rect, take_style,
};
use std::collections::HashMap;
use std::sync::Arc;

/// "没有"的下标。
const NONE: u32 = u32::MAX;

/// `to` 里一个图元的来路。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Link {
    /// 新图元（元素新增，或配上的元素里多出来的图元）。
    New,
    /// 与 `from` 的图元配对插值。
    Pair(u32),
    /// 与 `from` 的图元结构不同：交叉淡化。
    Fade(u32),
}

/// 一个只在 `from` 里的图元怎么离开。
#[derive(Debug, Clone, Copy, PartialEq)]
enum Leave {
    /// 交叉淡化的旧图元（新图元是 `to` 的这个下标）。
    Fade(u32),
    /// 配上的元素里消失的图元（随元素平移、淡出）。
    Ghost,
    /// 退场元素的图元。
    Exit,
}

/// 一个图元（或一组）的动画：合并后的属性与时序。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Anim {
    /// 插值的属性。
    fields: Fields,
    /// 延迟（毫秒）。
    delay: f32,
    /// 时长（毫秒）。
    duration: f32,
    /// 缓动。
    ease: Ease,
}

/// 一次规范化的上下文。
struct Ctx<'a> {
    /// 起点几何（`Initial` 时是空几何）。
    from: &'a Geometry,
    /// 终点几何。
    to: &'a Geometry,
    /// 起点元素表。
    fe: Elems<'a>,
    /// 终点元素表。
    te: Elems<'a>,
    /// 动效配置。
    motion: &'a Motion,
    /// 原因。
    cause: Cause,
    /// 选项。
    opts: TweenOpts,
    /// 折叠收进 / 展开出自的位置。
    target: Option<Point>,
    /// 退场元素的下标重编号：`(空间, 旧下标)` → 新下标。
    renum: HashMap<(Space, usize), usize>,
    /// 每个下标空间下一个空闲下标（从目标几何的元素数开始）。
    next: [usize; SPACES],
    /// 输出：起点图元。
    out_from: Vec<Prim>,
    /// 输出：终点图元。
    out_to: Vec<Prim>,
    /// 输出：轨道。
    tracks: Vec<Track>,
    /// 新编号的边的曲线（非展平模式下与 `to.curve` 不同时写进 `edge_curves`）。
    new_curves: Vec<(usize, Curve)>,
    /// 新编号元素的 id：`(空间, 新下标, id)`。
    new_ids: Vec<(Space, usize, Arc<str>)>,
}

/// 建过渡。示例：见 [`crate::tween::tween`]。
pub(crate) fn build(
    from: &Geometry,
    to: &Geometry,
    cause: Cause,
    opts: TweenOpts,
) -> Option<Tween> {
    let motion = to.motion.as_deref()?;
    let empty = Geometry::default();
    let from = match cause {
        Cause::Initial if !motion.initial_enter => return None,
        Cause::Initial => &empty,
        _ => from,
    };
    let ids = !from.keys.is_empty() && !to.keys.is_empty();
    let fe = Elems::of(from, ids);
    let te = Elems::of(to, ids);
    let target = match cause {
        Cause::Collapse { target } => te
            .map
            .get(&key_of(target, &to.keys, ids))
            .map(|&e| te.center(e)),
        Cause::Expand { target } => fe
            .map
            .get(&key_of(target, &from.keys, ids))
            .map(|&e| fe.center(e)),
        _ => None,
    };
    let mut cx = Ctx {
        from,
        to,
        fe,
        te,
        motion,
        cause,
        opts,
        target,
        renum: HashMap::new(),
        next: counts(to),
        out_from: Vec::with_capacity(to.prims.len() + 16),
        out_to: Vec::with_capacity(to.prims.len() + 16),
        tracks: Vec::with_capacity(to.prims.len() + 16),
        new_curves: Vec::new(),
        new_ids: Vec::new(),
    };
    let (links, to_of_from) = cx.link();
    let inserts = cx.leaves(&links, &to_of_from);
    // 按 `to` 的顺序输出，插入项按槽位（2t = t 之前，2t + 1 = t 之后）穿插。
    let mut k = 0;
    for (t, &link) in links.iter().enumerate() {
        while k < inserts.len() && inserts[k].0 <= 2 * t as u32 {
            cx.emit_leave(inserts[k].1, inserts[k].2);
            k += 1;
        }
        cx.emit_to(t as u32, link);
        while k < inserts.len() && inserts[k].0 <= 2 * t as u32 + 1 {
            cx.emit_leave(inserts[k].1, inserts[k].2);
            k += 1;
        }
    }
    for &(_, f, leave) in &inserts[k..] {
        cx.emit_leave(f, leave);
    }
    cx.finish()
}

/// 目标几何每个下标空间的元素数（最大下标 + 1，与 keys 长度取大）：退场元素从这里往后编号。
///
/// 示例：节点 `Node(0)`、`Node(4)`，keys.nodes 3 个 -> 节点空间 5。
fn counts(to: &Geometry) -> [usize; SPACES] {
    let mut n = [0usize; SPACES];
    for p in &to.prims {
        if let Some((s, i)) = index(p.role()) {
            n[s as usize] = n[s as usize].max(i + 1);
        }
    }
    n[Space::Node as usize] = n[Space::Node as usize].max(to.keys.nodes.len());
    n[Space::Edge as usize] = n[Space::Edge as usize].max(to.keys.edges.len());
    n[Space::Cluster as usize] = n[Space::Cluster as usize].max(to.keys.clusters.len());
    n
}

/// 边的曲线：单条边的设置优先，否则整张图的（与 eguidiagram `edge_curve` 相同）。
///
/// 示例：`edge_curves [(1, Step)]`：`Edge(1)` -> `Step`、`Edge(0)` -> `geom.curve`。
fn edge_curve(geom: &Geometry, role: Role) -> Curve {
    match role {
        Role::Edge(i) => geom
            .edge_curves
            .iter()
            .find(|(e, _)| *e == i)
            .map_or(geom.curve, |c| c.1),
        _ => geom.curve,
    }
}

impl<'a> Ctx<'a> {
    /// 配对：每个 `to` 图元的来路，以及每个 `from` 图元配到的 `to` 下标（`NONE` = 没配上）。
    ///
    /// 示例：`from [a 形状, a 文字]`、`to [a 形状, a 文字(内容变了)]` -> `[Pair(0), Fade(1)]`、`[0, 1]`。
    fn link(&self) -> (Vec<Link>, Vec<u32>) {
        let mut links = vec![Link::New; self.to.prims.len()];
        let mut to_of_from = vec![NONE; self.from.prims.len()];
        for et in 0..self.te.bbox.len() as u32 {
            let tps = self.te.prims_of(et);
            let key = self.key_of_to(tps[0]);
            let Some(&ef) = self.fe.map.get(&key) else {
                continue;
            };
            let fps = self.fe.prims_of(ef);
            // 每种变体一个游标：to 里第 j 个该变体的图元配 from 里第 j 个。
            let mut cursor = [0usize; 4];
            for &t in tps {
                let tp = &self.to.prims[t as usize];
                let v = variant(tp);
                let c = &mut cursor[v];
                while *c < fps.len() && variant(&self.from.prims[fps[*c] as usize]) != v {
                    *c += 1;
                }
                if *c == fps.len() {
                    continue;
                }
                let f = fps[*c];
                *c += 1;
                let fp = &self.from.prims[f as usize];
                links[t as usize] = if self.compatible(fp, tp) {
                    Link::Pair(f)
                } else {
                    Link::Fade(f)
                };
                to_of_from[f as usize] = t;
            }
        }
        (links, to_of_from)
    }

    /// `to` 图元所在元素的键。示例：`Node(0)` 且 keys `["a"]` -> `Id(Node, "a")`。
    fn key_of_to(&self, t: u32) -> ElemKey<'a> {
        let ids = !self.from.keys.is_empty() && !self.to.keys.is_empty();
        key_of(self.to.prims[t as usize].role(), &self.to.keys, ids)
    }

    /// 两个同元素、同变体的图元能否直接插值（点数之外的结构相同；非展平模式下边的曲线也要相同，
    /// 贝塞尔边点数不同不能插点）。
    ///
    /// 示例：文字内容不同 -> `false`；形状 `Rect` 对 `Rect`、位置不同 -> `true`。
    fn compatible(&self, a: &Prim, b: &Prim) -> bool {
        match (a, b) {
            (
                Prim::Shape {
                    kind: ka,
                    paint: pa,
                    ..
                },
                Prim::Shape {
                    kind: kb,
                    paint: pb,
                    ..
                },
            ) => ka == kb && pa.no_fill == pb.no_fill && pa.dashed == pb.dashed,
            (
                Prim::Path {
                    points: qa,
                    stroke: sa,
                    start: s0,
                    end: e0,
                    role: ra,
                },
                Prim::Path {
                    points: qb,
                    stroke: sb,
                    start: s1,
                    end: e1,
                    role: rb,
                },
            ) => {
                if sa.kind != sb.kind || s0 != s1 || e0 != e1 {
                    return false;
                }
                if self.opts.flatten_curves || !matches!(rb, Role::Edge(_)) {
                    return true;
                }
                let (ca, cb) = (edge_curve(self.from, *ra), edge_curve(self.to, *rb));
                ca == cb && (cb != Curve::Bezier || qa.len() == qb.len())
            }
            (
                Prim::Text {
                    label: la,
                    align: aa,
                    font: fa,
                    background: ba,
                    ..
                },
                Prim::Text {
                    label: lb,
                    align: ab,
                    font: fb,
                    background: bb,
                    ..
                },
            ) => la == lb && aa == ab && fa == fb && ba == bb,
            (Prim::Polygon { paint: pa, .. }, Prim::Polygon { paint: pb, .. }) => {
                pa.no_fill == pb.no_fill && pa.dashed == pb.dashed
            }
            _ => false,
        }
    }

    /// 只在 `from` 里的图元：怎么离开、插在哪个槽位（2t = `to` 第 t 个之前，2t + 1 = 之后），按槽位排好。
    ///
    /// 示例：`from [a, c]`、`to [a, b]`（c 是节点）-> `[(3, 1, Exit)]`（插在最后一个节点 b 之后）。
    fn leaves(&self, links: &[Link], to_of_from: &[u32]) -> Vec<(u32, u32, Leave)> {
        let mut out = Vec::new();
        for (t, link) in links.iter().enumerate() {
            if let Link::Fade(f) = *link {
                out.push((2 * t as u32, f, Leave::Fade(t as u32)));
            }
        }
        // 每种 Role 种类在 `to` 里的最后一个图元。
        let mut last = [NONE; KINDS];
        for (t, p) in self.to.prims.iter().enumerate() {
            last[kind(p.role()) as usize] = t as u32;
        }
        // `from` 里 f 之前最近一个配上的图元在 `to` 里的下标（退场的兜底位置）。
        let mut prev = NONE;
        for (f, &t) in to_of_from.iter().enumerate() {
            if t != NONE {
                prev = t;
                continue;
            }
            let ef = self.fe.elem[f];
            let fp = &self.from.prims[f];
            let paired = self.elem_pair_of_from(ef);
            let slot = if let Some(et) = paired {
                // 配上的元素里消失的图元：跟在同元素前一个配上图元之后，否则在元素第一个图元之前。
                let mut anchor = NONE;
                for &g in self.fe.prims_of(ef) {
                    if g as usize >= f {
                        break;
                    }
                    if to_of_from[g as usize] != NONE {
                        anchor = to_of_from[g as usize];
                    }
                }
                if anchor != NONE {
                    2 * anchor + 1
                } else {
                    2 * self.te.prims_of(et)[0]
                }
            } else {
                let l = last[kind(fp.role()) as usize];
                if l != NONE {
                    2 * l + 1
                } else if prev != NONE {
                    2 * prev + 1
                } else {
                    0
                }
            };
            let leave = if paired.is_some() {
                Leave::Ghost
            } else {
                Leave::Exit
            };
            out.push((slot, f as u32, leave));
        }
        out.sort_unstable_by_key(|&(slot, f, _)| (slot, f));
        out
    }

    /// `from` 元素配到的 `to` 元素。示例：两边都有节点 `a` -> `Some(a 在 to 里的元素号)`。
    fn elem_pair_of_from(&self, ef: u32) -> Option<u32> {
        let fp = self.fe.prims_of(ef)[0];
        let ids = !self.from.keys.is_empty() && !self.to.keys.is_empty();
        let key = key_of(self.from.prims[fp as usize].role(), &self.from.keys, ids);
        self.te.map.get(&key).copied()
    }

    /// 配上的图元、元素都在两边时用的阶段。示例：`Data` -> `Update`；`Layout` -> `Translate`。
    fn kept_stage(&self) -> Stage {
        match self.cause {
            Cause::Initial | Cause::Data => Stage::Update,
            Cause::Layout => Stage::Translate,
            Cause::Collapse { .. } => Stage::Collapse,
            Cause::Expand { .. } => Stage::Expand,
        }
    }

    /// 新元素的阶段与收放目标。示例：`Expand` -> `(Expand, 目标位置)`；`Data` -> `(Enter, None)`。
    fn enter_stage(&self) -> (Stage, Option<Point>) {
        match self.cause {
            Cause::Expand { .. } => (Stage::Expand, self.target),
            _ => (Stage::Enter, None),
        }
    }

    /// 退场元素的阶段与收放目标。示例：`Collapse` -> `(Collapse, 目标位置)`；`Data` -> `(Exit, None)`。
    fn exit_stage(&self) -> (Stage, Option<Point>) {
        match self.cause {
            Cause::Collapse { .. } => (Stage::Collapse, self.target),
            _ => (Stage::Exit, None),
        }
    }

    /// 图元在某阶段的动画：按类别取动效，作用部分对得上的合并（属性取并集，延迟取最小、结束取最大、
    /// 缓动取第一条）；阶段关闭或没有对得上的动效时 `None`。标签部分的 `fill` 是文字色。
    ///
    /// 示例：边 update `[all(PATH), key(STROKE)]`：折线 -> `PATH | STROKE`；边标签 -> `PATH`。
    fn anim(&self, p: &Prim, stage: Stage) -> Option<Anim> {
        let set = match class(p.role()) {
            Class::Node => &self.motion.node,
            Class::Edge => &self.motion.edge,
            Class::Combo => &self.motion.combo,
        };
        let label = is_label(p);
        let mut out: Option<Anim> = None;
        for e in set.get(stage)? {
            let Effect {
                fields,
                part,
                timing,
            } = *e;
            let mut fields = match part {
                Part::All => fields,
                Part::Key if !label => fields,
                Part::Label if label => fields,
                _ => continue,
            };
            if part == Part::Label && fields.contains(Fields::FILL) {
                fields |= Fields::TEXT;
            }
            let (d, end) = (
                timing.delay.max(0.0),
                timing.delay.max(0.0) + timing.duration.max(0.0),
            );
            out = Some(match out {
                None => Anim {
                    fields,
                    delay: d,
                    duration: end - d,
                    ease: timing.ease,
                },
                Some(a) => {
                    let delay = a.delay.min(d);
                    Anim {
                        fields: a.fields | fields,
                        delay,
                        duration: (a.delay + a.duration).max(end) - delay,
                        ease: a.ease,
                    }
                }
            });
        }
        out
    }

    /// 输出用的图元副本：展平模式下边的折线按它的曲线展平。
    ///
    /// 示例：`Basis` 边 `[(0,0), (0,50), (80,50)]` -> 展平后的 19 个点。
    fn prim_out(&self, geom: &Geometry, i: u32) -> Prim {
        let mut p = geom.prims[i as usize].clone();
        if self.opts.flatten_curves
            && let Prim::Path { points, role, .. } = &mut p
            && matches!(role, Role::Edge(_))
        {
            *points = curve::flatten(points, edge_curve(geom, *role), self.opts.corner_radius);
        }
        p
    }

    /// 追加一个输出图元与轨道；起止相同且不透明时轨道时长为 0（不参与总时长）。
    ///
    /// 示例：`push(a, a.clone(), Some(anim), [1, 1], false)` -> 零时长轨道。
    fn push(&mut self, a: Prim, b: Prim, anim: Option<Anim>, alpha: [f32; 2], leaving: bool) {
        let still = alpha == [1.0, 1.0] && a == b;
        let track = match anim {
            Some(an) if !still => Track {
                delay: an.delay,
                duration: an.duration,
                ease: an.ease,
                alpha,
                fields: an.fields,
                leaving,
            },
            _ => Track {
                delay: 0.0,
                duration: 0.0,
                ease: Ease::Linear,
                alpha: [1.0, 1.0],
                fields: Fields::NONE,
                leaving,
            },
        };
        self.out_from.push(a);
        self.out_to.push(b);
        self.tracks.push(track);
    }

    /// 输出 `to` 的第 `t` 个图元（配对插值、交叉淡化的新图元、或新图元）。
    ///
    /// 示例：`Pair(f)`、节点平移 -> 起点在旧位置、终点在新位置。
    fn emit_to(&mut self, t: u32, link: Link) {
        let to = self.to;
        let tp = &to.prims[t as usize];
        match link {
            Link::Pair(f) => {
                let stage = self.kept_stage();
                let anim = self.anim(tp, stage);
                let b = self.prim_out(self.to, t);
                let Some(an) = anim else {
                    return self.push(b.clone(), b, None, [1.0, 1.0], false);
                };
                let src = self.prim_out(self.from, f);
                let (a, b) = morph_pair(&b, &src, an.fields);
                self.push(a, b, anim, [1.0, 1.0], false);
            }
            Link::Fade(f) => {
                let anim = self.anim(tp, self.kept_stage());
                let b = self.prim_out(self.to, t);
                let Some(an) = anim else {
                    return self.push(b.clone(), b, None, [1.0, 1.0], false);
                };
                let src = self.prim_out(self.from, f);
                // 新图元：从旧图元的位置 / 点出发淡入。
                let (_, a, b) = cross(&src, &b, an.fields);
                self.push(a, b, anim, [0.0, 1.0], false);
            }
            Link::New => {
                let et = self.te.elem[t as usize];
                let b = self.prim_out(self.to, t);
                if let Some(ef) = self.fe.map.get(&self.key_of_to(t)).copied() {
                    // 配上的元素里多出来的图元：随元素平移、淡入。
                    let Some(an) = self.anim(tp, self.kept_stage()) else {
                        return self.push(b.clone(), b, None, [1.0, 1.0], false);
                    };
                    let mut a = b.clone();
                    if an.fields.intersects(MOVES) {
                        let (ct, cf) = (self.te.center(et), self.fe.center(ef));
                        squeeze(&mut a, ct, cf, 1.0);
                    }
                    return self.push(a, b, Some(an), [0.0, 1.0], false);
                }
                let (stage, target) = self.enter_stage();
                let Some(an) = self.anim(tp, stage) else {
                    return self.push(b.clone(), b, None, [1.0, 1.0], false);
                };
                let mut a = b.clone();
                let e = self.te.center(et);
                let (dst, s) = squeeze_params(e, target, an.fields);
                squeeze(&mut a, e, dst, s);
                let alpha = if an.fields.contains(Fields::OPACITY) {
                    [0.0, 1.0]
                } else {
                    [1.0, 1.0]
                };
                self.push(a, b, Some(an), alpha, false);
            }
        }
    }

    /// 输出一个只在 `from` 里的图元（交叉淡化的旧图元、元素里消失的图元、退场元素）；阶段关闭时丢掉。
    ///
    /// 示例：`Exit`、淡出 -> 起点 = 旧图元、终点 = 同位置，透明度 1 → 0，Role 重编号。
    fn emit_leave(&mut self, f: u32, leave: Leave) {
        let (from, to) = (self.from, self.to);
        let fp = &from.prims[f as usize];
        let a = self.prim_out(self.from, f);
        match leave {
            Leave::Fade(t) => {
                let tp = &to.prims[t as usize];
                let Some(an) = self.anim(tp, self.kept_stage()) else {
                    return;
                };
                let b = self.prim_out(self.to, t);
                let (ghost_from, _, _) = cross(&a, &b, an.fields);
                let mut ghost_to = ghost_from.clone();
                if let (Some(gp), Some(bp)) =
                    (points_mut(&mut ghost_to), cross_points(&a, &b, an.fields))
                {
                    *gp = bp;
                } else {
                    take_rect(&mut ghost_to, &b, an.fields);
                }
                take_style(&mut ghost_to, &b, an.fields);
                let mut role = tp.role();
                // 非展平模式下边的曲线是按边下标的：曲线不同的旧折线换一个新边号，带上自己的曲线。
                if !self.opts.flatten_curves
                    && let Role::Edge(_) = role
                    && matches!(ghost_from, Prim::Path { .. })
                    && edge_curve(self.from, fp.role()) != edge_curve(self.to, role)
                {
                    let i = self.fresh(Space::Edge);
                    self.new_curves.push((i, edge_curve(self.from, fp.role())));
                    role = Role::Edge(i);
                }
                let (mut ga, mut gb) = (ghost_from, ghost_to);
                set_role(&mut ga, role);
                set_role(&mut gb, role);
                self.push(ga, gb, Some(an), [1.0, 0.0], true);
            }
            Leave::Ghost => {
                let ef = self.fe.elem[f as usize];
                let Some(et) = self.elem_pair_of_from(ef) else {
                    return;
                };
                let Some(an) = self.anim(fp, self.kept_stage()) else {
                    return;
                };
                let role = self.to.prims[self.te.prims_of(et)[0] as usize].role();
                let mut b = a.clone();
                if an.fields.intersects(MOVES) {
                    squeeze(&mut b, self.fe.center(ef), self.te.center(et), 1.0);
                }
                let (mut a, mut b) = (a, b);
                set_role(&mut a, role);
                set_role(&mut b, role);
                self.push(a, b, Some(an), [1.0, 0.0], true);
            }
            Leave::Exit => {
                let (stage, target) = self.exit_stage();
                let Some(an) = self.anim(fp, stage) else {
                    return;
                };
                let ef = self.fe.elem[f as usize];
                let e = self.fe.center(ef);
                let mut b = a.clone();
                let (dst, s) = squeeze_params(e, target, an.fields);
                squeeze(&mut b, e, dst, s);
                let role = self.renumber(fp.role());
                let (mut a, mut b) = (a, b);
                set_role(&mut a, role);
                set_role(&mut b, role);
                let alpha = if an.fields.contains(Fields::OPACITY) {
                    [1.0, 0.0]
                } else {
                    [1.0, 1.0]
                };
                self.push(a, b, Some(an), alpha, true);
            }
        }
    }

    /// 一个下标空间里的新下标。示例：目标有 3 条边 -> 第一次 `fresh(Edge) == 3`。
    fn fresh(&mut self, s: Space) -> usize {
        let i = self.next[s as usize];
        self.next[s as usize] += 1;
        i
    }

    /// 退场元素的 Role 重编号到目标几何的元素数之后（同一个旧下标总是同一个新下标；带上它的 id 与曲线）。
    ///
    /// 示例：目标 2 个节点，退场 `Node(5)` -> `Node(2)`；它的边标签与边共用新下标。
    fn renumber(&mut self, role: Role) -> Role {
        let Some((s, i)) = index(role) else {
            return role;
        };
        if let Some(&n) = self.renum.get(&(s, i)) {
            return reindex(role, n);
        }
        let n = self.fresh(s);
        self.renum.insert((s, i), n);
        let keys = &self.from.keys;
        let id = match s {
            Space::Node => keys.nodes.get(i),
            Space::Edge => keys.edges.get(i),
            Space::Cluster => keys.clusters.get(i),
            _ => None,
        };
        if let Some(id) = id {
            self.new_ids.push((s, n, id.clone()));
        }
        if s == Space::Edge && !self.opts.flatten_curves {
            self.new_curves
                .push((n, edge_curve(self.from, Role::Edge(i))));
        }
        reindex(role, n)
    }

    /// 收尾：拼两份几何（曲线、keys、流动、循环动效、尺寸），没有差异时 `None`。
    ///
    /// 示例：两边完全相同 -> `None`。
    fn finish(self) -> Option<Tween> {
        let total = self
            .tracks
            .iter()
            .map(|t| t.delay + t.duration)
            .fold(0.0f32, f32::max);
        let moving = self
            .tracks
            .iter()
            .any(|t| t.duration > 0.0 && t.alpha != [1.0, 1.0])
            || self.out_from != self.out_to;
        if total <= 0.0 || !moving {
            return None;
        }
        let to = self.to;
        let (curve, edge_curves) = if self.opts.flatten_curves {
            (Curve::Linear, Vec::new())
        } else {
            let mut ec = to.edge_curves.clone();
            ec.extend(self.new_curves.iter().copied().filter(|c| c.1 != to.curve));
            (to.curve, ec)
        };
        let mut keys = to.keys.clone();
        for (s, i, id) in &self.new_ids {
            let list = match s {
                Space::Node => &mut keys.nodes,
                Space::Edge => &mut keys.edges,
                Space::Cluster => &mut keys.clusters,
                _ => continue,
            };
            if list.len() <= *i {
                list.resize(*i + 1, Arc::from(""));
            }
            list[*i] = id.clone();
        }
        // 流动 / 循环动效：起点用旧几何的（按配对或重编号换下标），终点用新几何的 + 退场元素的。
        let remap = |s: Space, i: usize| -> Option<usize> {
            if let Some(&n) = self.renum.get(&(s, i)) {
                return Some(n);
            }
            let role = match s {
                Space::Node => Role::Node(i),
                _ => Role::Edge(i),
            };
            let ids = !self.from.keys.is_empty() && !to.keys.is_empty();
            let key = key_of(role, &self.from.keys, ids);
            let et = *self.te.map.get(&key)?;
            index(to.prims[self.te.prims_of(et)[0] as usize].role()).map(|(_, n)| n)
        };
        let flows_from: Vec<_> = self
            .from
            .flows
            .iter()
            .filter_map(|&(i, f)| Some((remap(Space::Edge, i)?, f)))
            .collect();
        let pulses_from: Vec<_> = self
            .from
            .pulses
            .iter()
            .filter_map(|&(i, p)| Some((remap(Space::Node, i)?, p)))
            .collect();
        let mut flows_to = to.flows.clone();
        flows_to.extend(
            self.from
                .flows
                .iter()
                .filter_map(|&(i, f)| Some((*self.renum.get(&(Space::Edge, i))?, f))),
        );
        let mut pulses_to = to.pulses.clone();
        pulses_to.extend(
            self.from
                .pulses
                .iter()
                .filter_map(|&(i, p)| Some((*self.renum.get(&(Space::Node, i))?, p))),
        );
        let (w0, h0) = if self.from.prims.is_empty() {
            (to.width, to.height)
        } else {
            (self.from.width, self.from.height)
        };
        let base = |prims: Vec<Prim>, w: f64, h: f64, flows, pulses| Geometry {
            width: w,
            height: h,
            prims,
            curve,
            edge_curves: edge_curves.clone(),
            theme: to.theme.clone(),
            theme_variables: to.theme_variables.clone(),
            keys: keys.clone(),
            flows,
            pulses,
            motion: to.motion.clone(),
            legend: to.legend.clone(),
        };
        let from = base(self.out_from, w0, h0, flows_from, pulses_from);
        let to_g = base(self.out_to, to.width, to.height, flows_to, pulses_to);
        debug_assert!(crate::tween_frame::same_structure(&from, &to_g));
        Some(Tween {
            from,
            to: to_g,
            tracks: self.tracks,
            total,
        })
    }
}

#[cfg(test)]
#[path = "tween_pair_test.rs"]
mod tests;
