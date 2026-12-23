//! 终端浏览：在画好的 [`Grid`] 上开一个视口，按键 / 滚轮 / 拖动平移，可选角上的小地图与时序图的
//! 冻结表头。
//!
//! 分工同 egui 后端：状态机是 `vizcomp::pan_zoom`（终端没有缩放，[`frame`] 把缩放范围定成 1），
//! 小地图布局是 `vizcomp::minimap`（按格算）；这里只把终端输入映射成 [`Nav`]（[`input`]）、把视口
//! 画成一张视口大小的 [`Grid`]（[`paint`]）。
//!
//! | 输入 | 效果 |
//! |---|---|
//! | ← → ↑ ↓ / `h` `j` `k` `l` | 平移（横向一次 `key_cols` 列，纵向 `key_rows` 行） |
//! | PageUp / PageDown | 纵向翻一屏 |
//! | Home / End | 回到左上 / 跳到底部 |
//! | 滚轮 | 纵向 `wheel_rows` 行；Shift + 滚轮横向 `wheel_cols` 列 |
//! | 鼠标拖动 | 平移（内容跟着指针）；在小地图上按下 / 拖动 = 跳到那里 |
//!
//! 示例：`let mut b = Browse::new(&grid, (80, 24), pan_zoom::start_point(&geom));` → `b.apply(&grid, (80, 24), Input::Key(Key::Down), &opts)`
//! → `paint(&grid, &b.view, (80, 24), header_rows(&geom), &opts)` 得到 80×24 的视口画面。

use crate::grid::{Cell, Grid};
use vizcomp::minimap::{self, Minimap};
use vizcomp::pan_zoom::{self, Frame, Nav, View};
use vizshape::geom::{Geometry, Prim, Role};
use vizshape::style::Rgb;

/// 终端浏览选项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// 方向键横向一次平移的列数。
    pub key_cols: u16,
    /// 方向键纵向一次平移的行数。
    pub key_rows: u16,
    /// 滚轮一格的行数。
    pub wheel_rows: u16,
    /// Shift + 滚轮一格的列数。
    pub wheel_cols: u16,
    /// 图比视口大时在角上画小地图。
    pub minimap: bool,
    /// 小地图选项（格）。
    pub minimap_options: minimap::Options,
    /// 时序图：参与者行滚出顶部时钉在视口顶部。
    pub frozen_header: bool,
}

impl Default for Options {
    /// 默认：方向键 4 列 / 2 行、滚轮 3 行 / 8 列、24×8 格小地图（关闭）、冻结表头打开。
    /// 示例：`Options::default().minimap` -> `false`。
    fn default() -> Self {
        let mut m = minimap::Options {
            max_w: 24.0,
            max_h: 8.0,
            margin: 1.0,
            min_side: 3.0,
            min_ratio: 1.5,
            bar_width: 1.0,
            bar_margin: 0.0,
            ..minimap::Options::default()
        };
        m.colors.item = Rgb(120, 130, 150);
        Options {
            key_cols: 4,
            key_rows: 2,
            wheel_rows: 3,
            wheel_cols: 8,
            minimap: false,
            minimap_options: m,
            frozen_header: true,
        }
    }
}

/// 终端里的 G6 `minimap` 插件：沿用格子小地图（`base`），按插件改尺寸、角与写明的颜色。
///
/// - 尺寸：一格按 10×20 px 换算（G6 默认 240×160 正好是终端默认的 24×8 格），至少 4×2 格。
/// - 角：`position` 的横向比例 < 0.5 靠左、否则靠右，纵向同理（终端小地图只放四个角）。
/// - 颜色：只用写明的 `containerStyle` 底色 / 边框色与 `maskStyle` 边框色（可见区域）；G6 的默认样式是给像素
///   画的（`#ddd` 的遮罩边在终端里几乎看不见），没写时保留终端配色。终端没有半透明，带 alpha 的颜色按不透明用。
///
/// 示例：默认插件 -> 24×8 格、右下角、终端配色；`size [480, 160]`、`position "left-top"` -> 48×8 格、左上角。
pub fn g6_minimap_options(
    base: &minimap::Options,
    p: &vizcomp::minimap_plugin::Plugin,
) -> minimap::Options {
    let (x, y) = p.placement;
    let corner = match (x < 0.5, y < 0.5) {
        (true, true) => minimap::Corner::TopLeft,
        (true, false) => minimap::Corner::BottomLeft,
        (false, true) => minimap::Corner::TopRight,
        (false, false) => minimap::Corner::BottomRight,
    };
    let mut colors = base.colors;
    if let Some(s) = p.container {
        if let Some((c, _)) = s.background {
            colors.background = c;
        }
        if let Some((_, (c, _))) = s.border {
            colors.border = c;
        }
    }
    if let Some((_, (c, _))) = p.mask.and_then(|s| s.border) {
        colors.window = c;
    }
    minimap::Options {
        max_w: (p.size.0 / 10.0).round().max(4.0),
        max_h: (p.size.1 / 20.0).round().max(2.0),
        corner,
        colors,
        ..*base
    }
}

/// 终端按键（宿主从自己的终端库映射过来）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// ←
    Left,
    /// →
    Right,
    /// ↑
    Up,
    /// ↓
    Down,
    /// PageUp
    PageUp,
    /// PageDown
    PageDown,
    /// Home
    Home,
    /// End
    End,
    /// 字符键（`h` `j` `k` `l`）。
    Char(char),
}

/// 终端输入（坐标是视口内的格，左上角 `(0, 0)`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// 按键。
    Key(Key),
    /// 滚轮：`down` 向下，`shift` 按着 Shift（横向）。
    Wheel {
        /// 是否向下（向右）。
        down: bool,
        /// 是否横向。
        shift: bool,
    },
    /// 左键按下。
    Press(u16, u16),
    /// 拖动到。
    Drag(u16, u16),
    /// 松开。
    Release,
}

/// 宿主持有的终端浏览状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Browse {
    /// 视图（缩放恒为 1）。
    pub view: View,
    /// 拖动中的上一格（`None` = 没在拖）。
    drag: Option<(u16, u16)>,
    /// 这次拖动从小地图开始。
    minimap_drag: bool,
}

/// 视口里这张图的帧（终端：缩放固定 1，没有可读下限）。
///
/// 示例：画布 200×60、视口 80×24 -> `Frame { content: (200, 60), viewport: (80, 24), min_scale: 1, .. }`。
pub fn frame(grid: &Grid, viewport: (u16, u16)) -> Frame {
    Frame {
        content: (grid.width() as f64, grid.height() as f64),
        viewport: (f64::from(viewport.0), f64::from(viewport.1)),
        min_scale: 1.0,
        max_scale: 1.0,
        readable: 1.0,
        whole: false,
    }
}

impl Browse {
    /// 初始状态：左上角（图比视口窄时居中）；`start`（图的起点，`vizcomp::pan_zoom::start_point`）不在
    /// 视口里时横向以它为中心。
    ///
    /// 示例：画布 40×10、视口 80×24 -> `view.x = -20`。
    pub fn new(grid: &Grid, viewport: (u16, u16), start: Option<(f64, f64)>) -> Browse {
        Browse {
            view: View::initial_at(&frame(grid, viewport), start),
            drag: None,
            minimap_drag: false,
        }
    }

    /// 处理一个输入：映射成操作、迁移、应用。返回视图是否变了（变了才需要重画）；`false` 时宿主可以
    /// 把输入交给别处（比如滚动外层页面）。
    ///
    /// 示例：画布 200×60、视口 80×24、`Input::Key(Key::Char('j'))` -> `true`，`view.y` 加 2。
    pub fn apply(&mut self, grid: &Grid, viewport: (u16, u16), ev: Input, opts: &Options) -> bool {
        let fr = frame(grid, viewport);
        let map = opts
            .minimap
            .then(|| minimap::layout(&self.view, &fr, &opts.minimap_options))
            .flatten();
        let mut changed = false;
        for nav in input(self, ev, map.as_ref(), viewport.1, opts) {
            changed |= self.view.apply(pan_zoom::handle(&self.view, &fr, nav));
        }
        match ev {
            Input::Press(x, y) => {
                self.minimap_drag = map
                    .as_ref()
                    .is_some_and(|m| m.contains((f64::from(x) + 0.5, f64::from(y) + 0.5)));
                self.drag = Some((x, y));
            }
            Input::Drag(x, y) => self.drag = Some((x, y)),
            Input::Release => {
                self.drag = None;
                self.minimap_drag = false;
            }
            _ => {}
        }
        changed
    }

    /// 这次按下按在小地图上（松开前）：宿主据此不把这次单击当成点图里的元素（小地图盖在图上，像 G6 的
    /// minimap 那样，点它不到图）。示例：按在缩略图上 -> `true`；松开后 -> `false`。
    pub fn pressed_on_minimap(&self) -> bool {
        self.minimap_drag
    }

    /// 视口尺寸或画布变了：按模式重新夹住位置。
    ///
    /// 示例：视口从 80 列变成 200 列、画布 120 列 -> 图改为居中。
    pub fn resize(&mut self, grid: &Grid, viewport: (u16, u16)) -> bool {
        let fr = frame(grid, viewport);
        self.view
            .apply(pan_zoom::handle(&self.view, &fr, Nav::Resize))
    }
}

/// 终端输入 -> 浏览操作（纯映射，不改状态）。`rows` 是视口行数（翻页用）。
///
/// 示例：`Input::Wheel { down: true, shift: true }` -> `[Nav::Scroll { dx: 8, dy: 0 }]`；
/// 拖动从 `(10, 5)` 到 `(7, 5)` -> `[Nav::Drag { dx: -3, dy: 0 }]`（内容左移，看右边）。
pub fn input(
    state: &Browse,
    ev: Input,
    map: Option<&Minimap>,
    rows: u16,
    opts: &Options,
) -> Vec<Nav> {
    let page = (f64::from(rows) * 0.9).floor().max(1.0);
    let (kc, kr) = (f64::from(opts.key_cols), f64::from(opts.key_rows));
    let scroll = |dx: f64, dy: f64| vec![Nav::Scroll { dx, dy }];
    // 格子中心（小地图按格子中心命中）。
    let mid = |x: u16, y: u16| (f64::from(x) + 0.5, f64::from(y) + 0.5);
    match ev {
        Input::Key(k) => match k {
            Key::Left | Key::Char('h') => scroll(-kc, 0.0),
            Key::Right | Key::Char('l') => scroll(kc, 0.0),
            Key::Up | Key::Char('k') => scroll(0.0, -kr),
            Key::Down | Key::Char('j') => scroll(0.0, kr),
            // 翻页：视口高度的约 90%（留一点上下文）。
            Key::PageUp => scroll(0.0, -page),
            Key::PageDown => scroll(0.0, page),
            Key::Home => vec![Nav::Center { x: 0.0, y: 0.0 }],
            Key::End => vec![Nav::Scroll { dx: 0.0, dy: 1e9 }],
            Key::Char(_) => Vec::new(),
        },
        Input::Wheel { down, shift } => {
            let s = if down { 1.0 } else { -1.0 };
            if shift {
                scroll(s * f64::from(opts.wheel_cols), 0.0)
            } else {
                scroll(0.0, s * f64::from(opts.wheel_rows))
            }
        }
        Input::Press(x, y) => match map {
            Some(m) if m.contains(mid(x, y)) => {
                let (cx, cy) = m.to_content(mid(x, y));
                vec![Nav::Center { x: cx, y: cy }]
            }
            _ => Vec::new(),
        },
        Input::Drag(x, y) => match (map, state.minimap_drag, state.drag) {
            (Some(m), true, _) => {
                let (cx, cy) = m.to_content(mid(x, y));
                vec![Nav::Center { x: cx, y: cy }]
            }
            (_, false, Some((px, py))) => vec![Nav::Drag {
                dx: f64::from(x) - f64::from(px),
                dy: f64::from(y) - f64::from(py),
            }],
            _ => Vec::new(),
        },
        Input::Release => Vec::new(),
    }
}

/// 时序图顶部参与者行的行区间 `[起, 止)`（格）；不是时序图返回 `None`。
///
/// 示例：参与者框占第 0..3 行 -> `Some((0, 3))`。
pub fn header_rows(geom: &Geometry) -> Option<(usize, usize)> {
    let mut band: Option<(f64, f64)> = None;
    for p in &geom.prims {
        if let Prim::Shape { rect, role, .. } | Prim::Text { rect, role, .. } = p
            && matches!(role, Role::Participant { top: true, .. })
        {
            band = Some(match band {
                Some((a, b)) => (a.min(rect.y), b.max(rect.bottom())),
                None => (rect.y, rect.bottom()),
            });
        }
    }
    band.map(|(a, b)| (a.floor().max(0.0) as usize, b.ceil().max(0.0) as usize))
}

/// 把视口画成一张 `viewport` 大小的画布：可见部分、冻结表头（滚过时钉在顶部，下面一条细线）、小地图。
///
/// 为什么冻结表头复制的是画好的行：终端画布里参与者框就是那几行字符，按当前横向偏移把它们复制到
/// 视口顶部即可，与内容逐格对齐，不需要重新布局。
///
/// 示例：画布 200×60、视口 80×24、`view.y = 30`、表头 `(0, 3)` -> 第 0..3 行是参与者，第 3 行起是
/// 画布第 33 行之后的内容。
pub fn paint(
    grid: &Grid,
    view: &View,
    viewport: (u16, u16),
    header: Option<(usize, usize)>,
    opts: &Options,
) -> Grid {
    paint_with(grid, view, viewport, header, opts, |origin, size| {
        let mut out = Grid::new(usize::from(size.0), usize::from(size.1));
        out.blit(grid, origin, (i64::from(size.0), i64::from(size.1)), (0, 0));
        out
    })
}

/// 同 [`paint`]，但视口与冻结表头的内容由 `window(左上角的内容格, 列 × 行)` 给出（动画帧按窗口现画，
/// 见 [`crate::anim::Animator::paint`]）；`grid` 只用来定画布尺寸与画小地图。
///
/// 示例：`paint_with(&grid, &view, (80, 24), None, &opts, |o, s| draw_window(&geom, &theme, o, s, &fx))`。
pub fn paint_with(
    grid: &Grid,
    view: &View,
    viewport: (u16, u16),
    header: Option<(usize, usize)>,
    opts: &Options,
    mut window: impl FnMut((i64, i64), (u16, u16)) -> Grid,
) -> Grid {
    let (vw, vh) = (i64::from(viewport.0), i64::from(viewport.1));
    let (x, y) = (view.x.round() as i64, view.y.round() as i64);
    let mut out = window((x, y), viewport);
    if opts.frozen_header
        && let Some((h0, h1)) = header
        && let Some(_) = pan_zoom::frozen_offset(view, (h0 as f64, h1 as f64))
    {
        let rows = (h1 - h0) as i64;
        if rows + 2 < vh {
            let band = window((x, h0 as i64), (viewport.0, rows as u16));
            out.blit(&band, (0, 0), (vw, rows), (0, 0));
            // 表头下的分隔线（上八分之一块，不会与点线消息 `┄` 混淆），提示下面是滚动过的内容。
            for cx in 0..vw {
                out.set(
                    cx,
                    rows,
                    Cell {
                        ch: '▔',
                        fg: Some(Rgb(150, 150, 150)),
                        ..Cell::default()
                    },
                );
            }
        }
    }
    if opts.minimap
        && let Some(m) = minimap::layout(view, &frame(grid, viewport), &opts.minimap_options)
    {
        draw_minimap(&mut out, &m, grid);
    }
    out
}

/// 按格画小地图：缩略图（[`draw_thumbnail`]）或贴边滚动条（[`draw_bars`]）。
///
/// 为什么内容字形优先：终端没有半透明，小地图直接覆盖会挡住视口右下角的消息 / 节点；这里只在空格上
/// 画小地图的字形，有字的格保留原字，只把底色染成小地图的颜色——位置仍看得出，内容照样能读。
///
/// 示例：缩略图 `(56, 15, 20, 6)` -> 视口右下角 20×6 格；只有竖条 -> 最右一列。
fn draw_minimap(out: &mut Grid, m: &Minimap, grid: &Grid) {
    match m {
        Minimap::Thumbnail(t) => draw_thumbnail(out, t, grid),
        Minimap::Bars(b) => draw_bars(out, b),
    }
}

/// 在 `(x, y)` 画小地图的一格：视口这一格是空的就画 `ch`（前景 `fg`），有字就保留原字；底色都换成 `bg`。
///
/// 示例：视口 `(79, 3)` 是空格、`ch = '▐'` -> 画 `▐`；是 `│` -> 仍是 `│`，底色变 `bg`。
fn overlay(out: &mut Grid, (x, y): (i64, i64), ch: char, fg: Rgb, bg: Rgb) {
    if x < 0 || y < 0 || x as usize >= out.width() || y as usize >= out.height() {
        return;
    }
    let under = out.cell(x as usize, y as usize);
    let blank = under.ch == ' ' || under.ch == crate::grid::CONTINUATION;
    out.set(
        x,
        y,
        if blank {
            Cell {
                ch,
                fg: Some(fg),
                bg: Some(bg),
                attrs: 0,
            }
        } else {
            Cell {
                bg: Some(bg),
                ..under
            }
        },
    );
}

/// 缩略图：底（点）、有内容的格（`▪`）、可见区域（底色高亮，字形换成实心，纯文本里也看得出）。
/// 节点框是字符，没有单独的矩形列表，内容块按画布采样。
///
/// 示例：缩略图 `(56, 15, 20, 6)` -> 视口右下角 20×6 格的缩略图。
fn draw_thumbnail(out: &mut Grid, m: &minimap::Thumbnail, grid: &Grid) {
    let (bg, win) = (m.rect, m.window);
    let (x0, y0) = (bg.x.round() as i64, bg.y.round() as i64);
    let (w, h) = (bg.w.round() as i64, bg.h.round() as i64);
    let c = m.colors;
    let (wx0, wy0) = (win.x.floor() as i64, win.y.floor() as i64);
    let wx1 = (win.x + win.w).ceil().max(win.x.floor() + 1.0) as i64;
    let wy1 = (win.y + win.h).ceil().max(win.y.floor() + 1.0) as i64;
    let tint = c.window.mix(c.background, 0.7);
    for yy in 0..h {
        for xx in 0..w {
            let inside = (wx0..wx1).contains(&(x0 + xx)) && (wy0..wy1).contains(&(y0 + yy));
            // 这一格对应的画布区域里有没有字。
            let gx0 = (xx as f64 / m.kx).floor() as usize;
            let gx1 = (((xx + 1) as f64 / m.kx).ceil() as usize).max(gx0 + 1);
            let gy0 = (yy as f64 / m.ky).floor() as usize;
            let gy1 = (((yy + 1) as f64 / m.ky).ceil() as usize).max(gy0 + 1);
            let mut any = false;
            'scan: for gy in gy0..gy1.min(grid.height()) {
                for gx in gx0..gx1.min(grid.width()) {
                    let ch = grid.cell(gx, gy).ch;
                    if ch != ' ' && ch != crate::grid::CONTINUATION {
                        any = true;
                        break 'scan;
                    }
                }
            }
            let ch = match (inside, any) {
                (true, true) => '■',
                (true, false) => '□',
                (false, true) => '▪',
                (false, false) => '·',
            };
            let fg = if inside {
                c.window
            } else if any {
                c.item
            } else {
                c.border
            };
            let bg = if inside { tint } else { c.background };
            overlay(out, (x0 + xx, y0 + yy), ch, fg, bg);
        }
    }
}

/// 滚动条：竖条在最右一列（轨道 `▕`、滑块 `▐`），横条在最下一行（轨道 `▁`、滑块 `▄`）。
/// 用八分之一 / 半格块而不是 `│` `─`，免得和图里的线混淆。
///
/// 示例：视口 80×24、竖条轨道 `(79, 0, 1, 24)`、滑块 `(79, 0, 1, 3)` -> 第 79 列前 3 行 `▐`，其余 `▕`。
fn draw_bars(out: &mut Grid, b: &minimap::Bars) {
    let c = b.colors;
    let tint = c.window.mix(c.background, 0.6);
    // 一段 `[a, a + len)` 覆盖的格区间（至少一格）。
    let span = |a: f64, len: f64| {
        let s = a.floor() as i64;
        (s, ((a + len).ceil() as i64).max(s + 1))
    };
    if let Some(v) = b.vertical {
        let x = v.track.x.floor() as i64;
        let (t0, t1) = span(v.thumb.y, v.thumb.h);
        let (a, z) = span(v.track.y, v.track.h);
        for y in a..z {
            let (ch, fg, bg) = if (t0..t1).contains(&y) {
                ('▐', c.window, tint)
            } else {
                ('▕', c.border, c.background)
            };
            overlay(out, (x, y), ch, fg, bg);
        }
    }
    if let Some(hb) = b.horizontal {
        let y = hb.track.y.floor() as i64;
        let (t0, t1) = span(hb.thumb.x, hb.thumb.w);
        let (a, z) = span(hb.track.x, hb.track.w);
        for x in a..z {
            let (ch, fg, bg) = if (t0..t1).contains(&x) {
                ('▄', c.window, tint)
            } else {
                ('▁', c.border, c.background)
            };
            overlay(out, (x, y), ch, fg, bg);
        }
    }
}
