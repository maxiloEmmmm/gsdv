//! 示意图动画的宿主侧时间线（GPU 与 CPU 画家共用）：宿主每帧照旧给 `Arc<Geometry>`，[`Animator`] 发现几何换了
//! （`Arc` 不同）就按"原因"（[`Cause`]，默认 `Data`）在后台建过渡（最新者胜），建好之前继续显示旧几何（拖动松手
//! 后保持被拖元素的位移，[`Hold`]），建好后从"当前显示的那一帧"过渡到新几何；过渡中又来新几何时冻结在当前帧、
//! 从这一帧接着过渡。几何的 `motion` 为 `None` 时不做过渡（直接换）。
//!
//! 画法：[`Animator::frame`] 给出这一帧画什么（静止几何或过渡的某个时刻）；CPU 画家用 [`frame_shapes`]
//! （`Tween::frame_into` + 透明度、流动按相位切虚线、静止时画循环动效），GPU 画家用后台同时编好的场景
//! （`gpu::host`，附加数据 `X`）。
//!
//! 示例：
//! ```text
//! 帧 1：update(g1) -> 显示 g1
//! 宿主拖动松开：set_cause(Layout)、hold([Node(3)], (40, 0))      -> 节点 3 留在落点
//! 帧 k：update(g2)（重排的几何）-> 后台 tween(g1 + 节点 3 在落点, g2, Layout)，期间仍显示 g1 + 保持
//! 帧 k+2：后台好了 -> 过渡开始；frame() == Tween { ms: 0.. }；total 之后 -> 显示 g2
//! ```

use crate::interact::{Look, restyle};
use crate::paint::{Emit, Transform, shapes_with};
use crate::style::Style;
use egui::{Painter, Shape};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;
use vizcomp::anim_clock::{self, Transition};
use vizcomp::graph::Elem;
use vizcomp::graph_index::GraphIndex;
use vizshape::geom::{Geometry, Prim, Role};
use vizshape::tween::{Cause, Tween, TweenOpts};

/// 拖动松手后保持的位移：宿主的重排几何到达之前，被拖的元素留在落点（内容单位）。
#[derive(Debug, Clone, PartialEq)]
pub struct Hold {
    /// 被拖的元素（combo 连同后代）。
    pub elems: Vec<Elem>,
    /// 平移（内容单位）。
    pub offset: (f64, f64),
}

impl Hold {
    /// 这个图元属于被拖的元素。示例：`elems [Node(3)]`：`Node(3)` 的文字 -> `true`；`Edge(0)` -> `false`。
    pub fn covers(&self, role: Role) -> bool {
        GraphIndex::elem(role).is_some_and(|e| self.elems.contains(&e))
    }

    /// 几何里被拖的元素平移到落点（过渡的起点）。示例：节点 3 在 (0,0)、`offset (40, 0)` -> 节点 3 在 (40,0)。
    pub fn apply(&self, geom: &Geometry) -> Geometry {
        let mut g = geom.clone();
        let (dx, dy) = self.offset;
        for p in &mut g.prims {
            if !self.covers(p.role()) {
                continue;
            }
            match p {
                Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                    rect.x += dx;
                    rect.y += dy;
                }
                Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                    for q in points {
                        q.x += dx;
                        q.y += dy;
                    }
                }
            }
        }
        g
    }
}

/// 正在显示的内容。
#[derive(Debug, Clone)]
pub enum Shown {
    /// 静止的几何（可能带拖动保持）。
    Still {
        /// 几何。
        geom: Arc<Geometry>,
        /// 拖动松手后保持的位移。
        hold: Option<Hold>,
    },
    /// 过渡。
    Tween {
        /// 过渡。
        tween: Arc<Tween>,
        /// 时钟。
        clock: Transition,
        /// 冻结的时刻（毫秒；过渡中又来新几何、新过渡还在后台建）。
        frozen: Option<f32>,
        /// 过渡的目标（结束后显示它）。
        target: Arc<Geometry>,
    },
}

/// 这一帧画什么。
#[derive(Debug, Clone, Copy)]
pub enum Frame<'a> {
    /// 还没有任何几何。
    Empty,
    /// 静止的几何。
    Still {
        /// 几何。
        geom: &'a Arc<Geometry>,
        /// 拖动保持。
        hold: Option<&'a Hold>,
    },
    /// 过渡在 `ms` 毫秒处。
    Tween {
        /// 过渡。
        tween: &'a Arc<Tween>,
        /// 过渡开始后的毫秒数（≤ total）。
        ms: f32,
    },
}

/// 过渡的起点从哪来。
#[derive(Debug, Clone)]
pub enum From {
    /// 空几何（首次显示的 enter）。
    Empty,
    /// 静止的几何（带拖动保持时先把被拖的元素放到落点）。
    Still(Arc<Geometry>, Option<Hold>),
    /// 进行中的过渡在某个时刻（毫秒）的那一帧。
    Tween(Arc<Tween>, f32),
}

/// 一次后台构建的输入：从哪来、到哪去、原因。
#[derive(Debug, Clone)]
pub struct Plan {
    /// 起点。
    pub from: From,
    /// 目标几何（宿主给的）。
    pub to: Arc<Geometry>,
    /// 原因（折叠 / 展开的目标是起点几何里的 Role，[`Plan::tween`] 按 keys 对到终点）。
    pub cause: Cause,
}

impl Plan {
    /// 起点几何。示例：`From::Still(g, Some(hold))` -> `hold.apply(&g)`。
    pub fn from_geometry(&self) -> Geometry {
        match &self.from {
            From::Empty => Geometry::default(),
            From::Still(g, None) => (**g).clone(),
            From::Still(g, Some(h)) => h.apply(g),
            From::Tween(tw, ms) => tw.snapshot(*ms),
        }
    }

    /// 建过渡（后台；可能几十毫秒）：`None` = 不过渡（没有动效或没有差异）。
    ///
    /// 示例：`Plan { from: Still(g1), to: g2, cause: Layout }.tween(opts)` -> `Some(Tween { .. })`。
    pub fn tween(&self, opts: TweenOpts) -> Option<Tween> {
        let from = self.from_geometry();
        let cause = resolve(self.cause, &from, &self.to);
        vizshape::tween::tween(&from, &self.to, cause, opts)
    }
}

/// 折叠的目标是起点几何里的 Role：按 keys 换成终点几何里的同一个元素（没有 keys 时下标不变）。
///
/// 示例：起点 `nodes ["a", "b"]`、终点 `nodes ["b"]`，`Collapse { target: Node(1) }` -> `Collapse { target: Node(0) }`。
pub fn resolve(cause: Cause, from: &Geometry, to: &Geometry) -> Cause {
    let Cause::Collapse { target } = cause else {
        return cause;
    };
    let Some(id) = from.keys.of(target) else {
        return cause;
    };
    let find = |ids: &[Arc<str>]| ids.iter().position(|k| &**k == id);
    let mapped = match target {
        Role::Node(_) => find(&to.keys.nodes).map(Role::Node),
        Role::Cluster(_) => find(&to.keys.clusters).map(Role::Cluster),
        _ => None,
    };
    Cause::Collapse {
        target: mapped.unwrap_or(target),
    }
}

/// 一次后台构建的结果。
pub struct Built<X> {
    /// 目标几何（按 `Arc` 认是不是最新的）。
    pub target: Arc<Geometry>,
    /// 过渡（`None` = 直接换成目标）。
    pub tween: Option<Arc<Tween>>,
    /// 画家的附加数据（GPU：过渡场景与目标的静止场景）。
    pub extra: X,
}

/// 宿主侧的动画时间线（每张图一个，跨帧保留）。`X` 是画家随过渡一起在后台建好的附加数据。
pub struct Animator<X> {
    /// 正在显示的。
    shown: Option<Shown>,
    /// 宿主最近给的几何。
    target: Option<Arc<Geometry>>,
    /// 下一次换几何的原因。
    cause: Cause,
    /// 在跑的后台构建。
    job: Option<mpsc::Receiver<Built<X>>>,
    /// [`Animator::wait`] 等到、还没换入的结果。
    ready: Option<Built<X>>,
    /// 在跑的构建开始后宿主又给了新几何：跑完再按最新的开一次。
    stale: bool,
    /// 后台构建次数（探针、测试）。
    pub builds: u64,
}

impl<X> Default for Animator<X> {
    /// 空时间线。示例：`Animator::<()>::default().frame(now)` -> `Frame::Empty`。
    fn default() -> Self {
        Animator {
            shown: None,
            target: None,
            cause: Cause::Data,
            job: None,
            ready: None,
            stale: false,
            builds: 0,
        }
    }
}

impl<X> Animator<X> {
    /// 下一次换几何的原因（宿主在换几何之前设；用一次后回到 `Data`）。
    ///
    /// 示例：拖动松开 -> `set_cause(Cause::Layout)`；折叠 combo 2 -> `set_cause(Collapse { target: Cluster(2) })`。
    pub fn set_cause(&mut self, cause: Cause) {
        self.cause = cause;
    }

    /// 拖动松开：被拖的元素留在落点，直到宿主的重排几何到达并开始过渡（之后的过渡从落点开始）。
    ///
    /// 示例：`hold(Hold { elems: vec![Node(3)], offset: (40.0, 0.0) })` -> `frame()` 的静止几何带着这份保持。
    pub fn hold(&mut self, hold: Hold) {
        if let Some(Shown::Still { hold: h, .. }) = &mut self.shown {
            *h = Some(hold);
        }
    }

    /// 正在显示的。示例：第一次 `update` 之后 -> `Some(Shown::Still { .. })`。
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// 有后台构建在跑（建好之前继续显示旧几何）。示例：刚换几何 -> `true`。
    pub fn building(&self) -> bool {
        self.job.is_some()
    }

    /// 等在跑的构建完成（测试、探针）；结果在下一次 [`Animator::update`] 换入。示例：`update(g2)` 后 `wait()`。
    pub fn wait(&mut self) {
        if let Some(rx) = &self.job {
            match rx.recv() {
                Ok(b) => self.ready = Some(b),
                Err(_) => self.job = None,
            }
        }
    }

    /// 每帧：宿主当前的几何。收下建好的过渡（返回它的附加数据，调用方换入自己的场景），过渡结束时换成目标，
    /// 几何换了就开后台构建（`spawn` 在新线程里跑 [`Plan`] 并把 [`Built`] 送回；已有在跑的就等它跑完再开）。
    ///
    /// 示例：第一次（没有 `motion`）-> 直接显示、不 `spawn`；之后换几何 -> `spawn` 一次，期间 `frame()` 仍是旧几何。
    pub fn update(
        &mut self,
        geom: &Arc<Geometry>,
        now: Instant,
        spawn: &mut dyn FnMut(Plan) -> mpsc::Receiver<Built<X>>,
    ) -> Option<X> {
        let mut extra = None;
        let got = match (self.ready.take(), &self.job) {
            (Some(b), _) => Ok(b),
            (None, Some(rx)) => rx.try_recv(),
            (None, None) => Err(mpsc::TryRecvError::Empty),
        };
        {
            match got {
                Ok(b) => {
                    self.job = None;
                    // 构建期间又来了新几何：这份结果作废（最新者胜），下面按最新的重开。
                    if self
                        .target
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &b.target))
                    {
                        self.shown = Some(match b.tween {
                            Some(tw) => Shown::Tween {
                                clock: Transition::new(now, tw.total),
                                tween: tw,
                                frozen: None,
                                target: b.target,
                            },
                            None => Shown::Still {
                                geom: b.target,
                                hold: None,
                            },
                        });
                        extra = Some(b.extra);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    // 构建失败（线程 panic）：直接换成目标。
                    self.job = None;
                    if let Some(t) = &self.target {
                        self.shown = Some(Shown::Still {
                            geom: t.clone(),
                            hold: None,
                        });
                    }
                }
            }
        }
        if let Some(Shown::Tween {
            clock,
            frozen: None,
            target,
            ..
        }) = &self.shown
            && clock.done(now)
        {
            self.shown = Some(Shown::Still {
                geom: target.clone(),
                hold: None,
            });
        }
        if !self.target.as_ref().is_some_and(|t| Arc::ptr_eq(t, geom)) {
            self.target = Some(geom.clone());
            self.stale = true;
        }
        if self.stale && self.job.is_none() {
            self.stale = false;
            self.start(now, spawn);
        }
        extra
    }

    /// 按当前显示与目标开一次构建（或直接换）。示例：`motion == None` -> 直接 `Still(目标)`。
    fn start(&mut self, now: Instant, spawn: &mut dyn FnMut(Plan) -> mpsc::Receiver<Built<X>>) {
        let Some(to) = self.target.clone() else {
            return;
        };
        let cause = std::mem::replace(&mut self.cause, Cause::Data);
        let from = match &mut self.shown {
            None => match &to.motion {
                Some(m) if m.initial_enter => (From::Empty, Cause::Initial),
                _ => {
                    self.shown = Some(Shown::Still {
                        geom: to,
                        hold: None,
                    });
                    return;
                }
            },
            Some(_) if to.motion.is_none() => {
                self.shown = Some(Shown::Still {
                    geom: to,
                    hold: None,
                });
                return;
            }
            Some(Shown::Still { geom, hold }) => (From::Still(geom.clone(), hold.clone()), cause),
            Some(Shown::Tween {
                tween,
                clock,
                frozen,
                ..
            }) => {
                // 过渡中又来新几何：冻结在这一帧，新过渡从这一帧开始。
                let ms = frozen.unwrap_or_else(|| clock.elapsed_ms(now).min(tween.total));
                *frozen = Some(ms);
                (From::Tween(tween.clone(), ms), cause)
            }
        };
        self.builds += 1;
        self.job = Some(spawn(Plan {
            from: from.0,
            to,
            cause: from.1,
        }));
    }

    /// 这一帧画什么。示例：过渡开始后 250 ms -> `Frame::Tween { ms: 250.0, .. }`。
    pub fn frame(&self, now: Instant) -> Frame<'_> {
        match &self.shown {
            None => Frame::Empty,
            Some(Shown::Still { geom, hold }) => Frame::Still {
                geom,
                hold: hold.as_ref(),
            },
            Some(Shown::Tween {
                tween,
                clock,
                frozen,
                ..
            }) => Frame::Tween {
                tween,
                ms: frozen.unwrap_or_else(|| clock.elapsed_ms(now).min(tween.total)),
            },
        }
    }

    /// 进行中（没冻结）的过渡。示例：过渡中 -> `Some(&Transition { .. })`；冻结或静止 -> `None`。
    pub fn transition(&self) -> Option<&Transition> {
        match &self.shown {
            Some(Shown::Tween {
                clock,
                frozen: None,
                ..
            }) => Some(clock),
            _ => None,
        }
    }

    /// 正在显示的目标几何有循环动效（流动或呼吸 / 涟漪）。示例：几何有 `flows` -> `true`。
    pub fn looping(&self) -> bool {
        match &self.shown {
            Some(Shown::Still { geom, .. }) => looping(geom),
            Some(Shown::Tween { target, .. }) => looping(target),
            None => false,
        }
    }

    /// 下一帧的唤醒时间（`vizcomp::anim_clock::next_frame`）：过渡中 16 ms；有循环且可见 33 ms；否则 `None`。
    ///
    /// 示例：静止、没有流动 -> `None`（闲时不重绘）。
    pub fn next_frame(&self, now: Instant, visible: bool) -> Option<Instant> {
        anim_clock::next_frame(now, self.transition(), self.looping(), visible)
    }
}

/// 矢量后端的规范化选项（曲线展平：GPU 编译要两边结构一致，CPU 降级路径用同一份，两边画得一样）。
///
/// 示例：`vector_opts().flatten_curves -> true`。
pub fn vector_opts() -> TweenOpts {
    TweenOpts {
        flatten_curves: true,
        ..TweenOpts::default()
    }
}

/// CPU 画家的后台构建：新线程里建 tween（[`vector_opts`]），好了请求重画。
///
/// 示例：`animator.update(&geom, now, &mut spawn_tween(ctx))`。
pub fn spawn_tween(ctx: &egui::Context) -> impl FnMut(Plan) -> mpsc::Receiver<Built<()>> + use<> {
    let ctx = ctx.clone();
    move |plan: Plan| {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tween = plan.tween(vector_opts()).map(Arc::new);
            let built = Built {
                target: plan.to,
                tween,
                extra: (),
            };
            if tx.send(built).is_ok() {
                ctx.request_repaint();
            }
        });
        rx
    }
}

/// 几何有循环动效（流动的边或节点的呼吸 / 涟漪）。示例：`flows` 非空 -> `true`。
pub fn looping(geom: &Geometry) -> bool {
    !geom.flows.is_empty() || !geom.pulses.is_empty()
}

/// CPU 帧的复用缓冲（过渡的插值几何与透明度）。
#[derive(Debug, Default)]
pub struct Scratch {
    /// 插值几何。
    geom: Geometry,
    /// 每个图元的透明度。
    alpha: Vec<f32>,
}

/// CPU 画一帧的形状（追加到 `out`）：静止几何（拖动保持的元素平移到落点）或过渡在 `ms` 处的插值几何（按图元
/// 透明度淡入淡出）；流动的边按循环时间 `loop_ms` 切虚线。`starts` 收到每个图元的形状起点（同
/// [`crate::paint::shapes_into`] 的 `mark`，最后一个是结尾）。返回这一帧画的几何（交互按它找元素）。
/// 循环动效的环另由 [`pulse_shapes`] 给出，调用方改完外观后用 [`insert_pulses`] 插进去（环不属于任何图元）。
///
/// 示例：`Frame::Tween { ms: total / 2 }` -> 节点在起止位置之间、新出现的元素半透明。
#[allow(clippy::too_many_arguments)]
pub fn frame_shapes<'a>(
    painter: &Painter,
    frame: Frame<'a>,
    tf: Transform,
    style: &Style,
    loop_ms: f32,
    scratch: &'a mut Scratch,
    out: &mut Vec<Shape>,
    starts: &mut Vec<usize>,
) -> Option<&'a Geometry> {
    let mut emit = Emit::cpu(loop_ms / 1000.0);
    match frame {
        Frame::Empty => None,
        Frame::Still { geom, hold } => {
            shapes_with(painter, geom, tf, style, &mut emit, out, &mut |_, at| {
                starts.push(at)
            });
            if let Some(h) = hold {
                let v = egui::vec2(h.offset.0 as f32, h.offset.1 as f32) * tf.scale;
                for (i, p) in geom.prims.iter().enumerate() {
                    if h.covers(p.role())
                        && let (Some(&a), Some(&b)) = (starts.get(i), starts.get(i + 1))
                    {
                        for s in &mut out[a..b] {
                            s.translate(v);
                        }
                    }
                }
            }
            Some(&**geom)
        }
        Frame::Tween { tween, ms } => {
            tween.frame_into(ms, &mut scratch.geom, &mut scratch.alpha);
            emit.flows = Some(&tween.to.flows);
            shapes_with(
                painter,
                &scratch.geom,
                tf,
                style,
                &mut emit,
                out,
                &mut |_, at| starts.push(at),
            );
            for (i, a) in scratch.alpha.iter().enumerate() {
                if *a >= 1.0 {
                    continue;
                }
                let (Some(&x), Some(&y)) = (starts.get(i), starts.get(i + 1)) else {
                    break;
                };
                let look = Look {
                    fill_k: a.max(0.0),
                    stroke_k: a.max(0.0),
                    stroke: None,
                    width: None,
                };
                for s in &mut out[x..y] {
                    restyle(s, &look, tf.scale);
                }
            }
            Some(&scratch.geom)
        }
    }
}

/// CPU：静止帧里循环动效的环（循环时间 `loop_ms`；拖动保持的节点，环也平移）。过渡中不画环。
///
/// 示例：一个呼吸节点 -> 一个环形状；`Frame::Tween` -> 空。
pub fn pulse_shapes(frame: Frame<'_>, style: &Style, tf: Transform, loop_ms: f32) -> Vec<Shape> {
    let Frame::Still { geom, hold } = frame else {
        return Vec::new();
    };
    if geom.pulses.is_empty() {
        return Vec::new();
    }
    let pal = style.palette_for(geom);
    let mut rings = Vec::new();
    for p in crate::pulse::pulsing(geom, &pal) {
        let at = rings.len();
        crate::pulse::shapes_at(
            std::slice::from_ref(&p),
            loop_ms,
            tf.origin,
            tf.scale,
            &mut rings,
        );
        if let Some(h) = hold
            && h.elems.contains(&Elem::Node(p.node))
        {
            let v = egui::vec2(h.offset.0 as f32, h.offset.1 as f32) * tf.scale;
            for s in &mut rings[at..] {
                s.translate(v);
            }
        }
    }
    rings
}

/// 把环插在第一个节点图元的形状之前（节点盖住环的内侧，环在边之上）。`starts` 是 [`frame_shapes`] 给的起点，
/// 之后不再有效。
///
/// 示例：节点从第 5 个形状开始 -> `out[5..5 + n]` 是环。
pub fn insert_pulses(geom: &Geometry, starts: &[usize], out: &mut Vec<Shape>, rings: Vec<Shape>) {
    if rings.is_empty() {
        return;
    }
    let at = geom
        .prims
        .iter()
        .position(|p| matches!(p.role(), Role::Node(_)))
        .and_then(|i| starts.get(i).copied())
        .unwrap_or(out.len())
        .min(out.len());
    out.splice(at..at, rings);
}

/// [`paint_frame`] 的外观回调：这一帧的几何、每个图元的形状起点、形状。
pub type Decorate<'a> = dyn FnMut(&Geometry, &[usize], &mut Vec<Shape>) + 'a;

/// CPU 画一整帧：[`frame_shapes`] → `decorate`（宿主按交互状态改外观、平移拖动中的元素；拿到这帧的几何与
/// 每个图元的形状起点）→ 插入循环动效的环。返回形状（宿主 `painter.extend`）。
///
/// 示例：`paint_frame(p, animator.frame(now), tf, &style, loop_ms, &mut scratch, &mut |_, _, _| {})` -> 这一帧的形状。
#[allow(clippy::too_many_arguments)]
pub fn paint_frame(
    painter: &Painter,
    frame: Frame<'_>,
    tf: Transform,
    style: &Style,
    loop_ms: f32,
    scratch: &mut Scratch,
    decorate: &mut Decorate<'_>,
) -> Vec<Shape> {
    let mut out = Vec::new();
    let mut starts = Vec::new();
    if let Some(g) = frame_shapes(
        painter,
        frame,
        tf,
        style,
        loop_ms,
        scratch,
        &mut out,
        &mut starts,
    ) {
        decorate(g, &starts, &mut out);
        insert_pulses(
            g,
            &starts,
            &mut out,
            pulse_shapes(frame, style, tf, loop_ms),
        );
    }
    out
}

#[cfg(test)]
#[path = "motion_test.rs"]
mod tests;
