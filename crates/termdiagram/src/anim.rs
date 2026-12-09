//! 宿主用的示意图动画状态：当前（目标）几何 + 可选的进行中过渡 + 循环动效，按终端帧出视口画面。
//!
//! ```text
//! set_geometry(new, cause, now) ──tween──▶ Run { Tween, Transition }
//! paint(now, view, ..) ──frame_into(t)──▶ 插值几何 ──draw_window(视口, Fx)──▶ 视口 Grid
//! next_frame(now, visible) ──▶ uiloop wake_at（None = 不再唤醒）
//! ```
//!
//! - 过渡：`vizshape::tween`（字符格不展平曲线）。位置按格取整（[`crate::render`] 的 `CellRect` / 折线取整），
//!   透明度按 [`crate::fx`] 的规则（颜色向背景混合、很淡不画、文字低于 0.5 不画）。打断时用
//!   [`Tween::snapshot`] 续接：新过渡从当前帧出发。
//! - 浏览与交互（命中、选中、光标、小地图、`decorate`）在过渡中都按**目标**几何（[`Animator::target`] /
//!   [`Animator::grid`]）：过渡只是画面，坐标系一开始就是终点的，按键与点击不会因为动画中途而错位。
//! - 每帧只画视口（[`crate::render::draw_window`]，外接框不碰视口的图元跳过）；没有任何动画时直接从目标
//!   画布裁视口（与 [`crate::view::paint`] 相同的开销）。
//! - 时钟：`vizcomp::anim_clock`。过渡没结束时按 `TWEEN_INTERVAL` 请求下一帧，有循环动效且可见时按
//!   `LOOP_INTERVAL`，否则 `None`；实际帧率由 uiloop 的上限决定。循环相位来自进程级 `loop_ms`，所有图同相。
//!
//! 示例：
//! ```ignore
//! let mut a = Animator::new(geom, theme);
//! a.enter(now);                                    // 首次显示（motion.initial_enter 时播 enter）
//! a.set_geometry(new_geom, Cause::Data, now);      // 同一块重写
//! let out = a.paint(now, &view, (80, 24), None, &opts);
//! decorate(&mut out, offset, a.target(), &state);  // 交互上色按目标几何
//! loop_.wake_at(a.next_frame(now, visible));
//! ```

use crate::fx::{Fx, LoopIndex, Loops};
use crate::grid::Grid;
use crate::render::{self, Theme};
use crate::view::{self, Options};
use std::time::Instant;
use vizcomp::anim_clock::{self, Transition};
use vizcomp::pan_zoom::View;
use vizshape::geom::{Geometry, Role};
use vizshape::tween::{self, Cause, Tween, TweenOpts};

/// 一次进行中的过渡。
#[derive(Debug, Clone)]
struct Run {
    /// 规范化后的起止几何与轨道。
    tween: Tween,
    /// 开始时刻与总时长。
    clock: Transition,
}

/// 宿主持有的动画状态（每个图块一个）。
#[derive(Debug, Clone)]
pub struct Animator {
    /// 配色。
    theme: Theme,
    /// 目标几何（浏览、交互、命中都按它）。
    target: Geometry,
    /// 目标几何的整张静态画布（小地图、浏览的画布尺寸、没有动画时裁视口）。
    grid: Grid,
    /// 目标几何的流动与循环动效查找表。
    index: LoopIndex,
    /// 进行中的过渡。
    run: Option<Run>,
    /// 插值几何的复用缓冲。
    frame: Geometry,
    /// 每个图元透明度的复用缓冲。
    alpha: Vec<f32>,
}

/// 过渡的规范化选项：字符格总是画正交折线 / 盲文，不展平曲线（后台建过渡时用同一份）。
pub const TERM_TWEEN: TweenOpts = TweenOpts {
    flatten_curves: false,
    corner_radius: vizshape::curve::ROUNDED_RADIUS,
};

impl Animator {
    /// 静态地包装一份字符格几何（不播 enter；要播时再调 [`Animator::enter`]）。会画一次整张目标画布。
    ///
    /// 示例：`Animator::new(geom, Theme::default()).transitioning(now)` -> `false`。
    pub fn new(geom: Geometry, theme: Theme) -> Animator {
        let grid = render::draw(&geom, &theme);
        let index = LoopIndex::of(&geom);
        Animator {
            theme,
            target: geom,
            grid,
            index,
            run: None,
            frame: Geometry::default(),
            alpha: Vec::new(),
        }
    }

    /// 首次显示：几何的 `motion.initial_enter` 为真时从空几何播 enter（G6 默认播、mermaid 不播）。
    /// 返回是否开始了过渡。
    ///
    /// 示例：G6 图 -> `true`，`paint` 的第一帧里元素正在淡入；mermaid 图 -> `false`。
    pub fn enter(&mut self, now: Instant) -> bool {
        let empty = Geometry {
            width: self.target.width,
            height: self.target.height,
            ..Geometry::default()
        };
        self.run = tween::tween(&empty, &self.target, Cause::Initial, TERM_TWEEN).map(|tw| Run {
            clock: Transition::new(now, tw.total),
            tween: tw,
        });
        self.run.is_some()
    }

    /// 换成新几何（同一档排版）：从当前画面（进行中的过渡用 `snapshot` 续接）过渡到 `geom`。`cause` 决定阶段：
    /// 同一块重写 `Data`、重排 `Layout`、折叠 `Collapse { target }`（`target` 是 `geom` 里的 Role）、展开
    /// `Expand { target }`（旧几何里的 Role，见 [`role_of`]）。几何没有 `motion` 或没有差异时直接替换。
    /// 返回是否开始了过渡。
    ///
    /// 建过渡在调用线程上做（5000 节点 / 10000 边约 30 ms）；大图想放到后台时用 [`Animator::current`] +
    /// `vizshape::tween::tween(.., TERM_TWEEN)` + [`Animator::set_tween`]。
    ///
    /// 示例：mermaid 块加了一个节点 -> `set_geometry(new, Cause::Data, now) == true`，新节点 300 ms 淡入。
    pub fn set_geometry(&mut self, geom: Geometry, cause: Cause, now: Instant) -> bool {
        // 没有进行中的过渡时直接借目标几何（大图省一次整份拷贝）。
        let tw = match &self.run {
            Some(run) if !run.clock.done(now) => {
                let from = run.tween.snapshot(run.clock.elapsed_ms(now));
                tween::tween(&from, &geom, cause, TERM_TWEEN)
            }
            _ => tween::tween(&self.target, &geom, cause, TERM_TWEEN),
        };
        self.set_tween(geom, tw, now)
    }

    /// 当前画面的几何：过渡中是 `snapshot`（去掉退场与还很淡的图元），否则是目标几何。后台建过渡时作 `from`。
    ///
    /// 示例：过渡一半时 -> 节点在新旧位置之间；没有过渡 -> `target().clone()`。
    pub fn current(&self, now: Instant) -> Geometry {
        match &self.run {
            Some(run) if !run.clock.done(now) => run.tween.snapshot(run.clock.elapsed_ms(now)),
            _ => self.target.clone(),
        }
    }

    /// 换成新几何，过渡由调用方建好（`tween(&animator.current(t), &geom, cause, TERM_TWEEN)`，可在后台线程）；
    /// `None` 直接替换。过渡从 `now` 开始计时。返回是否开始了过渡。
    ///
    /// 示例：后台建好 `tw` 后经 AppEvent 回到 UI 线程 -> `set_tween(geom, tw, now)`。
    pub fn set_tween(&mut self, geom: Geometry, tw: Option<Tween>, now: Instant) -> bool {
        self.run = tw.map(|tw| Run {
            clock: Transition::new(now, tw.total),
            tween: tw,
        });
        self.grid = render::draw(&geom, &self.theme);
        self.index = LoopIndex::of(&geom);
        self.target = geom;
        self.run.is_some()
    }

    /// 换配色（重画目标画布；进行中的过渡继续）。示例：`set_theme(dark)`。
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.grid = render::draw(&self.target, &self.theme);
    }

    /// 目标几何：浏览、命中索引（`GraphBrowse::new` / `GraphIndex::of`）、`decorate` 都用它。
    pub fn target(&self) -> &Geometry {
        &self.target
    }

    /// 目标几何的整张静态画布：`Browse` / `GraphBrowse` 的画布尺寸、小地图都用它。
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// 进行中的过渡（结束了也可能还在，直到下一次 `paint` / `settle`）。
    pub fn transition(&self) -> Option<&Transition> {
        self.run.as_ref().map(|r| &r.clock)
    }

    /// `now` 时过渡是否还没结束。示例：`total 400`，开始后 100 ms -> `true`。
    pub fn transitioning(&self, now: Instant) -> bool {
        self.run.as_ref().is_some_and(|r| !r.clock.done(now))
    }

    /// 是否有循环动效（边流动、呼吸、涟漪）。示例：没有 flows / pulses -> `false`。
    pub fn looping(&self) -> bool {
        !self.index.is_empty()
    }

    /// 下一帧的唤醒时间（交给 uiloop `wake_at`）：过渡中 16 ms 后；否则有循环动效且 `visible` 时 33 ms 后；
    /// 否则 `None`（闲时零开销）。`visible = false`（块滚出视口、面板收起）时总是 `None`。
    ///
    /// 示例：只有流动、`visible = false` -> `None`；过渡中、可见 -> `Some(now + 16ms)`。
    pub fn next_frame(&self, now: Instant, visible: bool) -> Option<Instant> {
        anim_clock::next_frame(now, self.transition(), self.looping(), visible)
    }

    /// 丢掉已结束的过渡（之后的帧直接用目标几何）。返回是否丢掉了。示例：过渡结束后 -> `true`。
    pub fn settle(&mut self, now: Instant) -> bool {
        if self.run.as_ref().is_some_and(|r| r.clock.done(now)) {
            self.run = None;
            return true;
        }
        false
    }

    /// 画 `now` 时刻内容的一个窗口：左上角在内容的 `origin` 格、`size` 列 × 行（返回的画布左上角 `(0, 0)`）。
    /// 过渡中画插值几何（带透明度），否则画目标几何；有循环动效时按循环时间画流动与节点动效；什么动画都
    /// 没有时从目标画布裁出来。
    ///
    /// 示例：过渡中点 `draw_window(now, (0, 0), (120, 40))` -> 节点在新旧位置之间。
    pub fn draw_window(&mut self, now: Instant, origin: (i64, i64), size: (u16, u16)) -> Grid {
        self.settle(now);
        let loops = (!self.index.is_empty()).then(|| Loops {
            t_ms: anim_clock::loop_ms(now),
            index: &self.index,
        });
        match &self.run {
            Some(run) => {
                run.tween
                    .frame_into(run.clock.elapsed_ms(now), &mut self.frame, &mut self.alpha);
                let fx = Fx {
                    alpha: Some(&self.alpha),
                    loops,
                };
                render::draw_window(&self.frame, &self.theme, origin, size, &fx)
            }
            None if loops.is_some() => {
                let fx = Fx { alpha: None, loops };
                render::draw_window(&self.target, &self.theme, origin, size, &fx)
            }
            None => {
                let mut out = Grid::new(usize::from(size.0), usize::from(size.1));
                out.blit(
                    &self.grid,
                    origin,
                    (i64::from(size.0), i64::from(size.1)),
                    (0, 0),
                );
                out
            }
        }
    }

    /// [`crate::view::paint`] 的动画版：视口与冻结表头按 `now` 的帧现画，小地图按目标画布。之后宿主照常
    /// `interact::decorate(&mut out, offset, animator.target(), &state)`。
    ///
    /// 示例：`a.paint(now, &gb.browse.view, (80, 24), header_rows(a.target()), &opts)` -> 80×24 的视口画面。
    pub fn paint(
        &mut self,
        now: Instant,
        view: &View,
        viewport: (u16, u16),
        header: Option<(usize, usize)>,
        opts: &Options,
    ) -> Grid {
        self.settle(now);
        if self.run.is_none() && self.index.is_empty() {
            return view::paint(&self.grid, view, viewport, header, opts);
        }
        // 借用拆开：小地图读目标画布，窗口回调要 `&mut self` 的缓冲。走到这里一定有动画，
        // `draw_window` 不会走裁目标画布的分支，暂时拿走画布是安全的。
        let grid = std::mem::take(&mut self.grid);
        let out = view::paint_with(&grid, view, viewport, header, opts, |o, s| {
            self.draw_window(now, o, s)
        });
        self.grid = grid;
        out
    }
}

/// 元素 id → 几何里的 Role（折叠 / 展开的 `Cause` 目标）：先找节点（含画成节点的已折叠 combo），再找 combo /
/// 子图。
///
/// 示例：`keys.nodes = ["a", "b"]` -> `role_of(&geom, "b") == Some(Role::Node(1))`；不存在 -> `None`。
pub fn role_of(geom: &Geometry, id: &str) -> Option<Role> {
    let find = |ids: &[std::sync::Arc<str>]| ids.iter().position(|k| &**k == id);
    find(&geom.keys.nodes)
        .map(Role::Node)
        .or_else(|| find(&geom.keys.clusters).map(Role::Cluster))
}

#[cfg(test)]
#[path = "anim_test.rs"]
mod tests;
