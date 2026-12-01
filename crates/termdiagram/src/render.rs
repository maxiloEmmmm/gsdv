//! 终端渲染：把 [`Geometry`]（字符格单位）画进 [`Grid`]。
//!
//! 框线类形状（矩形、圆角、子图、片段）画进可合并的框线层，所以边接到节点边框处变成 `┬`、
//! 穿过子图边框处变成 `┼`；斜边形状（菱形、平行四边形、梯形）用 `╱╲` 近似；文字最后画，
//! 盖住线。

use crate::grid::{Grid, LineStyle, Pen, attr, dir};
use unicode_width::UnicodeWidthStr;
use vizshape::geom::{Align, Geometry, LineKind, Marker, Paint, Point, Prim, ShapeKind, Symbol};
use vizshape::style::Rgb;
use vizshape::text::Label;

/// 终端配色。文字默认用终端前景色，线条用中间调，深浅背景都看得清。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// 节点边框。
    pub node: Rgb,
    /// 边。
    pub edge: Rgb,
    /// 子图边框。
    pub cluster: Rgb,
    /// 子图标题。
    pub cluster_title: Rgb,
    /// 边标签文字。
    pub edge_label: Option<Rgb>,
    /// 正文文字（`None` 为终端默认前景色）。
    pub text: Option<Rgb>,
    /// 序列图：参与者边框。
    pub actor: Rgb,
    /// 序列图：生命线。
    pub lifeline: Rgb,
    /// 序列图：消息线。
    pub message: Rgb,
    /// 序列图：便签边框。
    pub note: Rgb,
    /// 序列图：激活条。
    pub activation: Rgb,
    /// 序列图：片段框与标签。
    pub fragment: Rgb,
    /// 序列图：自动编号底色。
    pub badge: Rgb,
    /// 终端背景色（已知时用来混合 `rect` 背景块，使其变淡）。
    pub background: Option<Rgb>,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme {
            node: Rgb(0x4f, 0x7f, 0xe6),
            edge: Rgb(0x8a, 0x94, 0xa6),
            cluster: Rgb(0x9a, 0xa4, 0xb2),
            cluster_title: Rgb(0x6b, 0x8c, 0xeb),
            edge_label: None,
            text: None,
            actor: Rgb(0x4f, 0x7f, 0xe6),
            lifeline: Rgb(0x7a, 0x84, 0x94),
            message: Rgb(0x8a, 0x94, 0xa6),
            note: Rgb(0xc9, 0xa2, 0x27),
            activation: Rgb(0x6b, 0x8c, 0xeb),
            fragment: Rgb(0x8b, 0x7f, 0xd6),
            badge: Rgb(0x25, 0x63, 0xeb),
            background: None,
        }
    }
}

/// 画布尺寸（字符格）。
pub fn grid_size(geom: &Geometry) -> (usize, usize) {
    (
        geom.width.ceil().max(0.0) as usize,
        geom.height.ceil().max(0.0) as usize,
    )
}

/// 把字符格单位的几何画进新画布。
pub fn draw(geom: &Geometry, theme: &Theme) -> Grid {
    let (w, h) = grid_size(geom);
    let mut g = Grid::new(w, h);
    // 四遍：先 hull 轮廓的底色，再所有形状（背景框在前），再线（这样线接到边框上能合并成 `┬`），最后文字。
    let pass = |p: &Prim| match p {
        Prim::Polygon { .. } => 0,
        Prim::Shape { .. } => 1,
        Prim::Path { .. } => 2,
        Prim::Text { .. } => 3,
    };
    // 节点标签所在的格子也不画盲文点：文字最后画、会盖住点，但词之间的空格与字旁的半格会留下点，
    // 斜线从标签中间穿过时读不清。
    for p in &geom.prims {
        if let Prim::Text {
            rect,
            role: vizshape::geom::Role::Node(_),
            ..
        } = p
        {
            let r = CellRect::from(rect);
            g.block(r.x, r.y, r.w, r.h);
        }
    }
    for prim in (0..4).flat_map(|k| geom.prims.iter().filter(move |p| pass(p) == k)) {
        match prim {
            Prim::Polygon { points, paint, .. } => {
                // 终端没有半透明：中心落在多边形里的格子铺填充色（已按画布预混），之后的形状与文字盖在上面。
                if let Some(fill) = paint.fill.filter(|_| !paint.no_fill) {
                    tint_polygon(&mut g, points, fill);
                }
            }
            Prim::Shape {
                rect,
                kind,
                paint,
                role,
            } => {
                let r = CellRect::from(rect);
                draw_shape(&mut g, r, *kind, paint, theme);
                // 节点框的内部不画盲文点：斜线边穿过别的节点时，框里的点像是连到了这个节点。
                // 只挡节点（combo / 子图的框里本来就有边经过）。
                if matches!(role, vizshape::geom::Role::Node(_)) {
                    g.block(r.x + 1, r.y + 1, r.w - 2, r.h - 2);
                }
            }
            Prim::Path {
                points,
                stroke,
                start,
                end,
                role,
            } => {
                if stroke.kind == LineKind::Invisible || points.len() < 2 {
                    continue;
                }
                let is_msg = matches!(role, vizshape::geom::Role::Message(_));
                let default = if is_msg {
                    theme.message
                } else if matches!(role, vizshape::geom::Role::Lifeline(_)) {
                    theme.lifeline
                } else if matches!(role, vizshape::geom::Role::Fragment(_)) {
                    theme.fragment
                } else {
                    theme.edge
                };
                let color = Some(stroke.color.unwrap_or(default));
                let style = match stroke.kind {
                    LineKind::Thick => LineStyle::Heavy,
                    LineKind::Dotted => LineStyle::Dashed,
                    _ if is_msg => LineStyle::Light,
                    _ => LineStyle::Round,
                };
                draw_path(&mut g, points, style, color, *start, *end);
            }
            Prim::Text {
                rect,
                label,
                align,
                font,
                color,
                background,
                role,
                // 终端画不了斜字：总是横排。
                angle: _,
            } => {
                let r = CellRect::from(rect);
                let fg = color.or(match role {
                    vizshape::geom::Role::Cluster(_) => Some(theme.cluster_title),
                    vizshape::geom::Role::EdgeLabel(_) => theme.edge_label,
                    vizshape::geom::Role::Fragment(_) => Some(theme.fragment),
                    _ => theme.text,
                });
                if *background {
                    for y in r.y..r.y + r.h {
                        for x in r.x..r.x + r.w {
                            let c = g.cell(x.max(0) as usize, y.max(0) as usize);
                            g.put(
                                x,
                                y,
                                ' ',
                                Pen {
                                    bg: c.bg,
                                    ..Pen::default()
                                },
                            );
                        }
                    }
                }
                // 文字落在填色背景上而又没指定颜色时，挑一个对比色。
                let center = g.cell(
                    (r.x + r.w / 2).max(0) as usize,
                    (r.y + r.h / 2).max(0) as usize,
                );
                let fg = match (fg, center.bg) {
                    (None, Some(bg)) => Some(contrast(bg)),
                    (fg, _) => fg,
                };
                let base = if font.bold { attr::BOLD } else { 0 };
                draw_label(&mut g, r, label, *align, fg, base);
            }
        }
    }
    g
}

/// 给中心落在多边形（奇偶规则）里的格子铺底色。顶点是格坐标；少于三个点不画。
///
/// 示例：三角形 `(0,0) (6,0) (0,6)` -> 左上角的若干格 `bg = fill`，右下角不变。
fn tint_polygon(g: &mut Grid, points: &[Point], fill: Rgb) {
    if points.len() < 3 {
        return;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
    }
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return;
    }
    let (gw, gh) = (g.width() as i64, g.height() as i64);
    let (cx0, cy0) = ((x0.floor() as i64).max(0), (y0.floor() as i64).max(0));
    let (cx1, cy1) = ((x1.ceil() as i64).min(gw), (y1.ceil() as i64).min(gh));
    let n = points.len();
    for y in cy0..cy1 {
        let py = y as f64 + 0.5;
        for x in cx0..cx1 {
            let px = x as f64 + 0.5;
            let mut inside = false;
            for i in 0..n {
                let (a, b) = (points[i], points[(i + n - 1) % n]);
                if (a.y > py) != (b.y > py) && px < (b.x - a.x) * (py - a.y) / (b.y - a.y) + a.x {
                    inside = !inside;
                }
            }
            if inside {
                g.tint(x, y, 1, 1, fill);
            }
        }
    }
}

/// 取整后的格子矩形。
#[derive(Debug, Clone, Copy)]
struct CellRect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
}

impl From<&vizshape::geom::Rect> for CellRect {
    fn from(r: &vizshape::geom::Rect) -> CellRect {
        let x = r.x.round() as i64;
        let y = r.y.round() as i64;
        CellRect {
            x,
            y,
            w: (r.right().round() as i64 - x).max(0),
            h: (r.bottom().round() as i64 - y).max(0),
        }
    }
}

impl CellRect {
    fn r(&self) -> i64 {
        self.x + self.w - 1
    }
    fn b(&self) -> i64 {
        self.y + self.h - 1
    }
}

fn pen(fg: Option<Rgb>) -> Pen {
    Pen {
        fg,
        ..Pen::default()
    }
}

/// 在填色背景上挑一个看得清的文字色。
fn contrast(bg: Rgb) -> Rgb {
    if bg.luma() > 0.55 {
        Rgb(0x1f, 0x29, 0x37)
    } else {
        Rgb(0xf3, 0xf4, 0xf6)
    }
}

fn draw_shape(g: &mut Grid, r: CellRect, kind: ShapeKind, paint: &Paint, theme: &Theme) {
    if r.w <= 0 || r.h <= 0 {
        return;
    }
    let default_stroke = match kind {
        ShapeKind::Cluster => theme.cluster,
        ShapeKind::Note => theme.note,
        ShapeKind::Activation => theme.activation,
        ShapeKind::Fragment | ShapeKind::Group => theme.fragment,
        ShapeKind::Actor | ShapeKind::Boundary | ShapeKind::Control | ShapeKind::Entity => {
            theme.actor
        }
        _ => theme.node,
    };
    let fg = Some(paint.stroke.unwrap_or(default_stroke));
    let line = if paint.dashed {
        LineStyle::Dashed
    } else if paint.stroke_width.is_some_and(|w| w >= 3.0) {
        LineStyle::Heavy
    } else {
        LineStyle::Light
    };
    // 显式填色：先铺背景。
    if let Some(fill) = paint.fill
        && !paint.no_fill
        && !matches!(kind, ShapeKind::Activation | ShapeKind::NumberBadge)
    {
        let fill = match (kind, theme.background) {
            (ShapeKind::Block | ShapeKind::Group, Some(bg)) => fill.mix(bg, 0.55),
            _ => fill,
        };
        fill_shape(g, r, kind, fill);
    }
    match kind {
        ShapeKind::Node(shape) => draw_node(g, r, shape, fg, line),
        ShapeKind::Cluster | ShapeKind::Fragment => g.frame(r.x, r.y, r.w, r.h, line, fg),
        ShapeKind::Group => {
            if paint.fill.is_none() {
                g.frame(r.x, r.y, r.w, r.h, LineStyle::Dashed, fg);
            }
        }
        ShapeKind::Block => {
            if paint.fill.is_none() {
                g.frame(r.x, r.y, r.w, r.h, LineStyle::Dashed, fg);
            }
        }
        ShapeKind::Note => {
            // 便签盖住下面的生命线与片段线（保留背景色）。
            for yy in r.y.max(0)..r.y + r.h {
                for xx in r.x.max(0)..r.x + r.w {
                    let bg = g.cell(xx as usize, yy as usize).bg;
                    g.fill(xx, yy, 1, 1, bg);
                }
            }
            g.frame(r.x, r.y, r.w, r.h, LineStyle::Light, fg);
            if r.w >= 3 && r.h >= 2 {
                g.put(r.r(), r.y, '╮', pen(fg));
            }
        }
        ShapeKind::Activation => {
            let color = paint.fill.unwrap_or(theme.activation);
            if r.w <= 2 {
                for y in r.y..r.y + r.h {
                    for x in r.x..r.x + r.w {
                        g.put(x, y, '█', pen(Some(color)));
                    }
                }
            } else {
                g.frame(r.x, r.y, r.w, r.h, LineStyle::Light, Some(color));
            }
        }
        ShapeKind::Junction => {
            g.put(r.x + r.w / 2, r.y + r.h / 2, '●', pen(fg));
        }
        ShapeKind::NumberBadge => {
            g.tint(r.x, r.y, r.w, r.h, paint.fill.unwrap_or(theme.badge));
        }
        ShapeKind::Actor => draw_actor(g, r, fg),
        ShapeKind::Boundary | ShapeKind::Control | ShapeKind::Entity => {
            let glyphs = match kind {
                ShapeKind::Boundary => "├○",
                ShapeKind::Control => "↻",
                _ => "○",
            };
            let w = UnicodeWidthStr::width(glyphs) as i64;
            let cx = r.x + (r.w - w) / 2;
            let cy = r.y + (r.h - 1) / 2;
            g.text(cx, cy, glyphs, pen(fg), r.x + r.w);
            if kind == ShapeKind::Entity && cy < r.b() {
                g.hline(cx - 1, cx + 1, cy + 1, LineStyle::Light, fg);
            }
        }
    }
}

fn fill_shape(g: &mut Grid, r: CellRect, kind: ShapeKind, fill: Rgb) {
    match kind {
        ShapeKind::Node(Symbol::Diamond | Symbol::Hexagon | Symbol::PointyHexagon) => {
            let half = (r.h - 1) / 2;
            for y in r.y..r.y + r.h {
                let ind = ((y - r.y) - half).abs().min(half);
                g.tint(r.x + ind, y, r.w - 2 * ind, 1, fill);
            }
        }
        _ => g.tint(r.x, r.y, r.w, r.h, fill),
    }
}

fn draw_actor(g: &mut Grid, r: CellRect, fg: Option<Rgb>) {
    let cx = r.x + (r.w - 1) / 2;
    let p = pen(fg);
    if r.h >= 3 {
        let top = r.y + (r.h - 3) / 2;
        g.put(cx, top, '○', p);
        g.put(cx - 1, top + 1, '╶', p);
        g.put(cx, top + 1, '┼', p);
        g.put(cx + 1, top + 1, '╴', p);
        g.put(cx - 1, top + 2, '╱', p);
        g.put(cx + 1, top + 2, '╲', p);
    } else {
        g.put(cx, r.y, '☺', p);
    }
}

fn draw_node(g: &mut Grid, r: CellRect, shape: Symbol, fg: Option<Rgb>, line: LineStyle) {
    use Symbol::*;
    let p = pen(fg);
    let (x, y, w, h, rr, b) = (r.x, r.y, r.w, r.h, r.r(), r.b());
    let round = if line == LineStyle::Light {
        LineStyle::Round
    } else {
        line
    };
    let small = w < 2 || h < 2;
    match shape {
        Text => {}
        SmallCircle | FilledCircle | FramedCircle | CrossCircle if small => {
            let ch = match shape {
                SmallCircle | FilledCircle => '●',
                FramedCircle => '◉',
                _ => '⊗',
            };
            g.put(x + (w - 1) / 2, y + (h - 1) / 2, ch, p);
        }
        Fork => {
            for xx in x..x + w {
                g.put(xx, y + (h - 1) / 2, '━', p);
            }
        }
        _ if small => g.put(x, y, '□', p),
        Rect | DividedRect | WindowPane | BowRect | Flag | Bolt | CurvedTrapezoid
        | NotchedPentagon | Hourglass | SlopedRect => {
            g.frame(x, y, w, h, line, fg);
            match shape {
                DividedRect | WindowPane if h >= 4 => g.hline(x, rr, y + 1, line, fg),
                _ => {}
            }
            if shape == WindowPane && w >= 4 {
                g.vline(x + 1, y, b, line, fg);
            }
            if shape == SlopedRect {
                g.put(x, y, '╱', p);
            }
        }
        Round | Cloud => g.frame(x, y, w, h, round, fg),
        Delay => {
            g.frame(x, y, w, h, line, fg);
            g.put(rr, y, '╮', p);
            g.put(rr, b, '╯', p);
        }
        NotchedRect => {
            g.frame(x, y, w, h, line, fg);
            g.put(x, y, '╱', p);
        }
        TaggedRect => {
            g.frame(x, y, w, h, line, fg);
            g.put(rr, b, '◢', p);
        }
        Stadium => {
            g.frame(x, y, w, h, round, fg);
            for yy in y + 1..b {
                g.put(x, yy, '(', p);
                g.put(rr, yy, ')', p);
            }
        }
        Circle | SmallCircle | FilledCircle | FramedCircle | CrossCircle | DoubleCircle
        | Ellipse | Donut | Star => {
            let inset = if shape == DoubleCircle { 2 } else { 1 };
            g.hline(x + inset, rr - inset, y, round, fg);
            g.hline(x + inset, rr - inset, b, round, fg);
            g.put(x + inset, y, '╭', p);
            g.put(rr - inset, y, '╮', p);
            g.put(x + inset, b, '╰', p);
            g.put(rr - inset, b, '╯', p);
            for yy in y + 1..b {
                g.put(x, yy, '(', p);
                g.put(rr, yy, ')', p);
                if shape == DoubleCircle {
                    g.put(x + 1, yy, '(', p);
                    g.put(rr - 1, yy, ')', p);
                }
            }
            // 星形 / 圆环在框里有空行时画一个代表字符（G6 的标签默认在框外，框里是空的）。
            if h >= 3 && w >= 3 {
                match shape {
                    Star => g.put(x + (w - 1) / 2, y + (h - 1) / 2, '★', p),
                    Donut => g.put(x + (w - 1) / 2, y + (h - 1) / 2, '◎', p),
                    _ => {}
                }
            }
        }
        Subroutine => {
            g.frame(x, y, w, h, line, fg);
            if w >= 4 {
                g.vline(x + 1, y, b, line, fg);
                g.vline(rr - 1, y, b, line, fg);
            }
        }
        LinedRect => {
            g.frame(x, y, w, h, line, fg);
            if w >= 3 {
                g.vline(x + 1, y, b, line, fg);
            }
        }
        Cylinder | LinedCylinder => {
            g.frame(x, y, w, h, round, fg);
            if h >= 3 {
                g.hline(x, rr, y + 1, LineStyle::Dashed, fg);
                g.put(x, y + 1, '├', p);
                g.put(rr, y + 1, '┤', p);
            }
            if shape == LinedCylinder && h >= 5 {
                g.hline(x + 1, rr - 1, y + 2, LineStyle::Dashed, fg);
            }
        }
        HorizontalCylinder => {
            g.frame(x, y, w, h, round, fg);
            if w >= 3 {
                g.vline(rr - 1, y, b, LineStyle::Dashed, fg);
                g.put(rr - 1, y, '┬', p);
                g.put(rr - 1, b, '┴', p);
            }
        }
        Document | LinedDocument | TaggedDocument => {
            g.frame(x, y, w, h, line, fg);
            for xx in x + 1..rr {
                g.put(xx, b, '~', p);
            }
            if shape == LinedDocument && w >= 3 {
                g.vline(x + 1, y, b - 1, line, fg);
            }
        }
        Documents | StackedRect => {
            // 后面一层向右上错开一格。
            g.frame(x + 1, y, w - 1, h - 1, line, fg);
            g.fill(x + 1, y + 1, w - 2, h - 2, None);
            g.frame(x, y + 1, w - 1, h - 1, line, fg);
        }
        Asymmetric => {
            g.hline(x, rr, y, line, fg);
            g.hline(x, rr, b, line, fg);
            g.vline(rr, y, b, line, fg);
            g.put(x, y, '╲', p);
            g.put(x, b, '╱', p);
            let mid = y + (h - 1) / 2;
            for yy in y + 1..b {
                g.put(x + 1, yy, if yy == mid { '>' } else { ' ' }, p);
            }
        }
        Diamond | Hexagon | Braces => draw_pointy(g, r, shape, fg, line),
        PointyHexagon => draw_pointy(g, r, Hexagon, fg, line),
        TriangleLeft | TriangleRight => {
            // 字符格画不出朝左 / 右的斜边：画框，里面有空间时放一个方向箭头。
            g.frame(x, y, w, h, line, fg);
            if h >= 3 && w >= 3 {
                let ch = if shape == TriangleLeft { '◀' } else { '▶' };
                g.put(x + (w - 1) / 2, y + (h - 1) / 2, ch, p);
            }
        }
        BraceLeft => {
            g.put(x, y, '╭', p);
            g.put(x, b, '╰', p);
            for yy in y + 1..b {
                g.put(x, yy, if yy == y + (h - 1) / 2 { '┤' } else { '│' }, p);
            }
        }
        BraceRight => {
            g.put(rr, y, '╮', p);
            g.put(rr, b, '╯', p);
            for yy in y + 1..b {
                g.put(rr, yy, if yy == y + (h - 1) / 2 { '├' } else { '│' }, p);
            }
        }
        LeanRight | LeanLeft | Trapezoid | TrapezoidTop | Triangle | FlippedTriangle => {
            draw_slanted(g, r, shape, fg, line)
        }
    }
}

/// 菱形（`<` `>` 尖角）与六边形（`{` `}`）：上下边向内缩，越靠近中间越宽。
fn draw_pointy(g: &mut Grid, r: CellRect, shape: Symbol, fg: Option<Rgb>, line: LineStyle) {
    let p = pen(fg);
    let half = (r.h - 1) / 2;
    let mid_odd = r.h % 2 == 1;
    for row in 0..r.h {
        let yy = r.y + row;
        let ind = if shape == Symbol::Diamond {
            (row - half).abs().min(half)
        } else if row == 0 || row == r.h - 1 {
            1
        } else {
            0
        };
        let (l, rr) = (r.x + ind, r.x + r.w - 1 - ind);
        if row == 0 || row == r.h - 1 {
            g.hline(l, rr, yy, line, fg);
            let (a, b) = if row == 0 {
                ('╱', '╲')
            } else {
                ('╲', '╱')
            };
            g.put(l, yy, a, p);
            g.put(rr, yy, b, p);
            continue;
        }
        let (a, b) = if shape == Symbol::Diamond {
            if mid_odd && row == half {
                ('<', '>')
            } else if row < half || (!mid_odd && row == half) {
                ('╱', '╲')
            } else {
                ('╲', '╱')
            }
        } else if r.h <= 3 || row == half {
            ('{', '}')
        } else {
            ('│', '│')
        };
        g.put(l, yy, a, p);
        g.put(rr, yy, b, p);
    }
}

/// 平行四边形与梯形：左右边用斜线，每行错开一格。
fn draw_slanted(g: &mut Grid, r: CellRect, shape: Symbol, fg: Option<Rgb>, line: LineStyle) {
    use Symbol::*;
    let p = pen(fg);
    let n = r.h - 1;
    for row in 0..r.h {
        let yy = r.y + row;
        let (l, lc, rr, rc) = match shape {
            LeanRight => (r.x + n - row, '╱', r.x + r.w - 1 - row, '╱'),
            LeanLeft => (r.x + row, '╲', r.x + r.w - 1 - n + row, '╲'),
            Trapezoid | Triangle => (r.x + n - row, '╱', r.x + r.w - 1 - n + row, '╲'),
            _ => (r.x + row, '╲', r.x + r.w - 1 - row, '╱'),
        };
        if row == 0 || row == r.h - 1 {
            g.hline(l, rr, yy, line, fg);
        }
        g.put(l, yy, lc, p);
        g.put(rr, yy, rc, p);
    }
}

fn draw_label(g: &mut Grid, r: CellRect, label: &Label, align: Align, fg: Option<Rgb>, base: u8) {
    let n = label.lines.len() as i64;
    if n == 0 || r.w <= 0 {
        return;
    }
    let top = r.y + ((r.h - n) / 2).max(0);
    for (i, line) in label.lines.iter().enumerate() {
        let yy = top + i as i64;
        if yy >= r.y + r.h.max(n) {
            break;
        }
        let lw: i64 = line
            .iter()
            .map(|s| UnicodeWidthStr::width(s.text.as_str()) as i64)
            .sum();
        let mut x = match align {
            Align::Left => r.x,
            Align::Center => r.x + ((r.w - lw) / 2).max(0),
            Align::Right => r.x + (r.w - lw).max(0),
        };
        let max_x = (r.x + r.w).max(x + lw.min(r.w));
        for span in line {
            let mut a = base;
            if span.bold {
                a |= attr::BOLD;
            }
            if span.italic {
                a |= attr::ITALIC;
            }
            let pen = Pen {
                fg: if span.code {
                    fg.or(Some(Rgb(0xd9, 0x77, 0x06)))
                } else {
                    fg
                },
                bg: None,
                attrs: a,
            };
            x = g.text(x, yy, &span.text, pen, max_x);
        }
    }
}

/// 一条折线经过的格子（按顺序），以及起点 / 终点是否落在格子边界上（接节点边框）。
fn path_cells(points: &[Point]) -> Vec<(i64, i64)> {
    let mut cells: Vec<(i64, i64)> = Vec::new();
    let push = |c: (i64, i64), cells: &mut Vec<(i64, i64)>| {
        if cells.last() != Some(&c) {
            // 斜线段：补成先横后竖，保证相邻格四连通。
            if let Some(&(px, py)) = cells.last()
                && px != c.0
                && py != c.1
            {
                cells.push((c.0, py));
            }
            cells.push(c);
        }
    };
    for seg in points.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let horizontal = (a.y - b.y).abs() < 1e-6;
        if horizontal {
            let y = (a.y - 0.5).round() as i64;
            let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
            let (c0, c1) = ((lo - 0.5).ceil() as i64, (hi - 0.5).floor() as i64);
            if c1 < c0 {
                continue;
            }
            let range: Vec<i64> = if a.x <= b.x {
                (c0..=c1).collect()
            } else {
                (c0..=c1).rev().collect()
            };
            for x in range {
                push((x, y), &mut cells);
            }
        } else {
            let x = (a.x - 0.5).round() as i64;
            let (lo, hi) = (a.y.min(b.y), a.y.max(b.y));
            let (c0, c1) = ((lo - 0.5).ceil() as i64, (hi - 0.5).floor() as i64);
            if c1 < c0 {
                continue;
            }
            let range: Vec<i64> = if a.y <= b.y {
                (c0..=c1).collect()
            } else {
                (c0..=c1).rev().collect()
            };
            for yy in range {
                push((x, yy), &mut cells);
            }
        }
    }
    cells
}

fn dir_between(a: (i64, i64), b: (i64, i64)) -> u8 {
    match (b.0 - a.0, b.1 - a.1) {
        (0, -1) => dir::N,
        (1, 0) => dir::E,
        (0, 1) => dir::S,
        (-1, 0) => dir::W,
        _ => 0,
    }
}

fn opposite(d: u8) -> u8 {
    match d {
        dir::N => dir::S,
        dir::S => dir::N,
        dir::E => dir::W,
        dir::W => dir::E,
        _ => 0,
    }
}

fn step(c: (i64, i64), d: u8) -> (i64, i64) {
    match d {
        dir::N => (c.0, c.1 - 1),
        dir::S => (c.0, c.1 + 1),
        dir::E => (c.0 + 1, c.1),
        dir::W => (c.0 - 1, c.1),
        _ => c,
    }
}

/// 端点外侧的方向：端点落在格子边界上（接节点边框）时，朝边界那一侧。
fn outward(point: Point, cell: (i64, i64)) -> u8 {
    let dx = point.x - (cell.0 as f64 + 0.5);
    let dy = point.y - (cell.1 as f64 + 0.5);
    if dx.abs() < 0.25 && dy.abs() > 0.25 {
        if dy < 0.0 { dir::N } else { dir::S }
    } else if dy.abs() < 0.25 && dx.abs() > 0.25 {
        if dx < 0.0 { dir::W } else { dir::E }
    } else {
        0
    }
}

fn draw_path(
    g: &mut Grid,
    points: &[Point],
    style: LineStyle,
    fg: Option<Rgb>,
    start: Marker,
    end: Marker,
) {
    // 有斜线段（G6 的直线 / 曲线边）时用盲文点画：框线字符只有横竖，斜线画成台阶后与相邻的线
    // 合成一片 `┼┬┴`，读不出走向；盲文每格 2×4 个点，斜线清楚，交叉处只是点重合。
    let diagonal = points
        .windows(2)
        .any(|s| (s[0].x - s[1].x).abs() > 1e-6 && (s[0].y - s[1].y).abs() > 1e-6);
    if diagonal {
        draw_braille_path(g, points, fg, start, end);
        return;
    }
    let cells = path_cells(points);
    if cells.is_empty() {
        return;
    }
    let n = cells.len();
    // 每格的方向位。
    for i in 0..n {
        let mut bits = 0;
        if i > 0 {
            bits |= dir_between(cells[i], cells[i - 1]);
        }
        if i + 1 < n {
            bits |= dir_between(cells[i], cells[i + 1]);
        }
        let first_dir = if n > 1 {
            dir_between(cells[0], cells[1])
        } else {
            axis_of(points)
        };
        if i == 0 {
            let out = outward(points[0], cells[0]);
            if start == Marker::None {
                connect_out(g, cells[0], out, style, fg);
                bits |= out;
            }
            if bits == 0 {
                bits = first_dir | opposite(first_dir);
            }
        }
        if i == n - 1 {
            let last_dir = if n > 1 {
                dir_between(cells[n - 1], cells[n - 2])
            } else {
                axis_of(points)
            };
            let out = outward(points[points.len() - 1], cells[n - 1]);
            if end == Marker::None {
                connect_out(g, cells[n - 1], out, style, fg);
                bits |= out;
            }
            if bits == 0 {
                bits = last_dir | opposite(last_dir);
            }
        }
        g.line_bits(cells[i].0, cells[i].1, bits, style, fg);
    }
    let p = pen(fg);
    let travel_end = travel(points, true);
    let travel_start = travel(points, false);
    if let Some(ch) = marker_glyph(end, travel_end) {
        g.put(cells[n - 1].0, cells[n - 1].1, ch, p);
    }
    if let Some(ch) = marker_glyph(start, travel_start) {
        g.put(cells[0].0, cells[0].1, ch, p);
    }
}

/// 盲文折线：每段按子格（每格 2×4）步进点点；端点标记放在端点外侧半格处，箭头按八个方向选字符。
///
/// 示例：`(0.5,0.5)` → `(10.5,5.5)` 的斜线 -> 一串盲文点；`end = Arrow` 时末端是 `↘`。
fn draw_braille_path(g: &mut Grid, points: &[Point], fg: Option<Rgb>, start: Marker, end: Marker) {
    for s in points.windows(2) {
        let (ax, ay, bx, by) = (s[0].x * 2.0, s[0].y * 4.0, s[1].x * 2.0, s[1].y * 4.0);
        let n = (bx - ax)
            .abs()
            .max((by - ay).abs())
            .ceil()
            .clamp(1.0, 1.0e6) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            g.dot(
                (ax + (bx - ax) * t).floor() as i64,
                (ay + (by - ay) * t).floor() as i64,
                fg,
            );
        }
    }
    let p = pen(fg);
    let n = points.len();
    for (marker, tip, prev, at_end) in [
        (end, points[n - 1], points[n - 2], true),
        (start, points[0], points[1], false),
    ] {
        if marker == Marker::None {
            continue;
        }
        let (dx, dy) = (tip.x - prev.x, tip.y - prev.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 {
            continue;
        }
        // 端点在节点边框上，往回退半格落到框外的格子里。
        let (cx, cy) = (tip.x - dx / len * 0.5, tip.y - dy / len * 0.5);
        let ch = match marker {
            Marker::Arrow | Marker::OpenArrow => {
                // 行高约是列宽的两倍：按屏幕上的角度选箭头。
                let a = (dy * 2.0).atan2(dx).to_degrees();
                ['→', '↘', '↓', '↙', '←', '↖', '↑', '↗']
                    [(((a + 360.0 + 22.5) % 360.0) / 45.0) as usize % 8]
            }
            other => match marker_glyph(other, travel(points, at_end)) {
                Some(c) => c,
                None => continue,
            },
        };
        g.put(cx.floor() as i64, cy.floor() as i64, ch, p);
    }
}

/// 单格折线的走向（取第一段）。
fn axis_of(points: &[Point]) -> u8 {
    let (a, b) = (points[0], points[points.len() - 1]);
    if (a.y - b.y).abs() > (a.x - b.x).abs() {
        dir::S
    } else {
        dir::E
    }
}

/// 端点贴着框线时，把框线那一格也接上（`┬` / `├`），返回本格朝外的方向位。
fn connect_out(g: &mut Grid, cell: (i64, i64), out: u8, style: LineStyle, fg: Option<Rgb>) -> u8 {
    if out == 0 {
        return 0;
    }
    let nb = step(cell, out);
    let bits = g.bits_at(nb.0, nb.1);
    // 只接到与走向垂直的框线上（横框线接竖线）。
    let perpendicular = match out {
        dir::N | dir::S => bits & (dir::E | dir::W) != 0,
        _ => bits & (dir::N | dir::S) != 0,
    };
    if perpendicular {
        let st = if style == LineStyle::Round {
            LineStyle::Light
        } else {
            style
        };
        let _ = fg;
        g.line_bits(nb.0, nb.1, opposite(out), st, None);
        return out;
    }
    0
}

/// 端点处的行进方向：`at_end` 为真时是最后一段朝终点的方向，否则是第一段朝起点的反方向。
fn travel(points: &[Point], at_end: bool) -> u8 {
    let n = points.len();
    let (a, b) = if at_end {
        (points[n - 2], points[n - 1])
    } else {
        (points[1], points[0])
    };
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 { dir::E } else { dir::W }
    } else if dy >= 0.0 {
        dir::S
    } else {
        dir::N
    }
}

fn marker_glyph(marker: Marker, travel: u8) -> Option<char> {
    Some(match marker {
        Marker::None => return None,
        Marker::Arrow => match travel {
            dir::N => '▲',
            dir::S => '▼',
            dir::W => '◀',
            _ => '▶',
        },
        Marker::OpenArrow => match travel {
            dir::N => '^',
            dir::S => 'v',
            dir::W => '<',
            _ => '>',
        },
        Marker::Cross => '×',
        Marker::Circle => '●',
        Marker::Diamond => '◆',
        Marker::Square => '■',
        Marker::HalfArrow { top } => match (travel, top) {
            (dir::N, _) => '▲',
            (dir::S, _) => '▼',
            (dir::W, true) => '◤',
            (dir::W, false) => '◣',
            (_, true) => '◥',
            (_, false) => '◢',
        },
        Marker::HalfStick { top } => match (travel, top) {
            (dir::N, _) => '^',
            (dir::S, _) => 'v',
            (dir::W, true) | (_, false) => '╱',
            _ => '╲',
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vizshape::geom::{Rect, Role, Stroke};

    #[test]
    fn edge_from_box_bottom_joins_border_and_ends_in_arrow() {
        let geom = Geometry {
            width: 7.0,
            height: 7.0,
            prims: vec![
                Prim::Shape {
                    rect: Rect::new(0.0, 0.0, 7.0, 3.0),
                    kind: ShapeKind::Node(Symbol::Rect),
                    paint: Paint::default(),
                    role: Role::Node(0),
                },
                Prim::Path {
                    points: vec![Point::new(3.5, 3.0), Point::new(3.5, 6.0)],
                    stroke: Stroke::default(),
                    start: Marker::None,
                    end: Marker::Arrow,
                    role: Role::Edge(0),
                },
            ],
            ..Default::default()
        };
        let g = draw(&geom, &Theme::default());
        assert_eq!(g.row_text(2), "└──┬──┘");
        assert_eq!(g.row_text(3), "   │");
        assert_eq!(g.row_text(5), "   ▼");
    }

    #[test]
    fn diamond_has_pointy_sides() {
        let geom = Geometry {
            width: 8.0,
            height: 3.0,
            prims: vec![Prim::Shape {
                rect: Rect::new(0.0, 0.0, 8.0, 3.0),
                kind: ShapeKind::Node(Symbol::Diamond),
                paint: Paint::default(),
                role: Role::Node(0),
            }],
            ..Default::default()
        };
        let g = draw(&geom, &Theme::default());
        assert_eq!(g.row_text(0), " ╱────╲");
        assert_eq!(g.row_text(1), "<      >");
        assert_eq!(g.row_text(2), " ╲────╱");
    }
}
