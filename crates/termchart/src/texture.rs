//! 纹理填充：渐变（G 的 `l(angle) 0:#fff 1:#000`、`r(x, y, r) …`、CSS `linear-gradient(...)` /
//! `radial-gradient(...)`）与图案（G pattern：`{image, repetition, transform}`，`image` 是
//! `@antv/g-pattern` 的 `dots` / `lines` / `squares` 或任意 G 图形树）。
//!
//! 与 G 一样，纹理坐标相对图元自己的包围盒（像素空间：横向一格约 8px、纵向一行约 16px）。
//! 终端里逐子像素采样：渐变每个子像素（或每格，见 [`Texture::per_cell`]）取插值后的颜色，
//! 图案每个子像素判断落在图案的前景、背景还是空白上。

use crate::color::Rgb;
use crate::opts::Opt;

/// 每格的像素宽、高（与 px 单位换算一致）。
pub const CELL_PX: (f64, f64) = (8.0, 16.0);

/// 渐变色标。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// 位置（0..=1）。
    pub offset: f64,
    /// 颜色。
    pub color: Rgb,
    /// 不透明度（0..=1）。
    pub alpha: f64,
}

/// 纹理。
#[derive(Debug, Clone, PartialEq)]
pub enum Texture {
    /// 线性渐变：`angle` 为度（0 从左到右、90 从上到下，与 G 相同）。
    Linear {
        /// 方向角（度）。
        angle: f64,
        /// 色标。
        stops: Vec<Stop>,
    },
    /// 径向渐变：圆心为包围盒内的比例位置，半径为 px（`None` 取到最远角的距离，G 的默认）。
    Radial {
        /// 圆心 x（0..=1）。
        cx: f64,
        /// 圆心 y（0..=1）。
        cy: f64,
        /// 半径（px）。
        r: Option<f64>,
        /// 色标。
        stops: Vec<Stop>,
    },
    /// 图案。
    Pattern(Pattern),
}

/// 图案里的一个图形（图案单元坐标，px）。
#[derive(Debug, Clone, PartialEq)]
pub enum PatternShape {
    /// 圆。
    Circle {
        /// 圆心。
        cx: f64,
        /// 圆心。
        cy: f64,
        /// 半径。
        r: f64,
        /// 填充。
        fill: Option<(Rgb, f64)>,
        /// 描边（颜色、不透明度、线宽）。
        stroke: Option<(Rgb, f64, f64)>,
    },
    /// 矩形。
    Rect {
        /// 左上角。
        x: f64,
        /// 左上角。
        y: f64,
        /// 宽。
        w: f64,
        /// 高。
        h: f64,
        /// 填充。
        fill: Option<(Rgb, f64)>,
        /// 描边。
        stroke: Option<(Rgb, f64, f64)>,
    },
    /// 折线段（SVG path 折线化后的线段），只描边。
    Path {
        /// 线段。
        segments: Vec<((f64, f64), (f64, f64))>,
        /// 描边（颜色、不透明度、线宽）。
        stroke: (Rgb, f64, f64),
    },
}

/// 图案：一个重复的单元。
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    /// 单元宽（px）。
    pub width: f64,
    /// 单元高（px）。
    pub height: f64,
    /// 单元背景。
    pub background: Option<(Rgb, f64)>,
    /// 单元里的图形（后面的在上层）。
    pub shapes: Vec<PatternShape>,
    /// 旋转（弧度，G `transform: 'rotate(30deg)'`）。
    pub rotate: f64,
    /// 横向重复（`repeat` / `repeat-x`）。
    pub repeat_x: bool,
    /// 纵向重复（`repeat` / `repeat-y`）。
    pub repeat_y: bool,
}

/// 一次采样的结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// 颜色。
    pub color: Rgb,
    /// 不透明度（0..=1）。
    pub alpha: f64,
    /// 图案前景（点、线）而不是背景。
    pub foreground: bool,
}

impl Texture {
    /// 由 style 的 `fill` / `stroke` 值解析：渐变字符串或图案对象。
    pub fn from_opt(o: &Opt) -> Option<Texture> {
        match o {
            Opt::Str(s) => Texture::parse(s),
            Opt::Obj(_) => Pattern::from_opt(o).map(Texture::Pattern),
            _ => None,
        }
    }

    /// 解析渐变字符串；普通颜色返回 `None`。
    pub fn parse(text: &str) -> Option<Texture> {
        let s = text.trim();
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("linear-gradient(") || lower.starts_with("radial-gradient(") {
            return parse_css(s);
        }
        let (kind, rest) = (lower.chars().next()?, s.get(1..)?.trim_start());
        if !matches!(kind, 'l' | 'r') || !rest.starts_with('(') {
            return None;
        }
        let close = rest.find(')')?;
        let args: Vec<f64> = rest[1..close]
            .split(',')
            .filter_map(|a| a.trim().parse().ok())
            .collect();
        // G2 的仪表盘示例写成 `l(0):0:#a 1:#b`（角度后多一个冒号），G 的正则同样接受。
        let stops = legacy_stops(rest[close + 1..].trim_start().trim_start_matches(':'));
        if stops.is_empty() {
            return None;
        }
        match kind {
            'l' => Some(Texture::Linear {
                angle: *args.first()?,
                stops,
            }),
            // G 的旧格式 `r(x, y, r)` 忽略参数：圆心在中央、半径到最远的角。
            _ => Some(Texture::Radial {
                cx: 0.5,
                cy: 0.5,
                r: None,
                stops,
            }),
        }
    }

    /// 代表色（图例、tooltip、文字等只能用一种颜色的地方）：渐变取最后一个色标，图案取前景色。
    pub fn representative(&self) -> Option<Rgb> {
        match self {
            Texture::Linear { stops, .. } | Texture::Radial { stops, .. } => {
                stops.last().map(|s| s.color)
            }
            Texture::Pattern(p) => p
                .shapes
                .iter()
                .find_map(|s| match s {
                    PatternShape::Circle { fill, stroke, .. }
                    | PatternShape::Rect { fill, stroke, .. } => {
                        fill.map(|f| f.0).or(stroke.map(|s| s.0))
                    }
                    PatternShape::Path { stroke, .. } => Some(stroke.0),
                })
                .or(p.background.map(|b| b.0)),
        }
    }

    /// 渐变的颜色在一格内也会变化，但一格最多两种颜色（盲文、八分块的前景只有一种）：
    /// 逐子像素取色时，格子边缘相近的几种颜色会被两色量化丢掉一部分，出锯齿。
    /// 所以渐变按格采样（整格一种颜色），只有半块（上下两个像素正好是前景、背景两种颜色）逐像素。
    /// 图案总是逐子像素采样（纹理本身就是子像素的点阵）。
    pub fn per_cell(&self, resolution: crate::canvas::Resolution) -> bool {
        use crate::canvas::Resolution as R;
        !matches!(self, Texture::Pattern(_)) && !matches!(resolution, R::HalfBlock | R::Cell)
    }

    /// rough.js 的填充样式（G 的 rough 渲染器插件：`style.fillStyle`）：`hachure`（-41° 斜线）、
    /// `cross-hatch`（交叉斜线）、`zigzag`（双向斜线，间距加倍）、`dots`、`dashed`、`zigzag-line`；
    /// `solid` 返回 `None`。线距按 rough.js 默认（线宽 × 4），至少 8px（两个盲文子像素），
    /// 否则斜线挤成实心。
    pub fn rough(fill_style: &str, color: Rgb, line_width: f64) -> Option<Texture> {
        let lw = line_width.max(1.0);
        let gap = (lw * 4.0).max(8.0);
        let stroke = (color, 1.0, (lw / 2.0).max(1.0));
        let lines = |s: f64, cross: bool| {
            let mut segments = vec![((0.0, 0.0), (s, 0.0))];
            if cross {
                segments.push(((0.0, 0.0), (0.0, s)));
            }
            vec![PatternShape::Path { segments, stroke }]
        };
        let (side, shapes) = match fill_style {
            "solid" | "" => return None,
            "cross-hatch" => (gap, lines(gap, true)),
            "zigzag" => (gap * 1.5, lines(gap * 1.5, true)),
            "dots" => (
                gap,
                vec![PatternShape::Circle {
                    cx: gap / 2.0,
                    cy: gap / 2.0,
                    r: lw.max(1.5),
                    fill: Some((color, 1.0)),
                    stroke: None,
                }],
            ),
            "dashed" => (
                gap,
                vec![PatternShape::Path {
                    segments: vec![((0.0, 0.0), (gap * 0.6, 0.0))],
                    stroke,
                }],
            ),
            "zigzag-line" => (
                gap,
                lines(gap, false)
                    .into_iter()
                    .map(|s| match s {
                        PatternShape::Path { segments, stroke } => PatternShape::Path {
                            segments,
                            stroke: (stroke.0, stroke.1, stroke.2 * 2.0),
                        },
                        other => other,
                    })
                    .collect(),
            ),
            _ => (gap, lines(gap, false)),
        };
        Some(Texture::Pattern(Pattern {
            width: side,
            height: side,
            background: None,
            shapes,
            rotate: (-41f64).to_radians(),
            repeat_x: true,
            repeat_y: true,
        }))
    }

    /// 有半透明的颜色。
    pub fn translucent(&self) -> bool {
        match self {
            Texture::Linear { stops, .. } | Texture::Radial { stops, .. } => {
                stops.iter().any(|s| s.alpha < 0.999)
            }
            Texture::Pattern(p) => p.background.is_some_and(|b| b.1 < 0.999),
        }
    }

    /// 是否是图案。
    pub fn is_pattern(&self) -> bool {
        matches!(self, Texture::Pattern(_))
    }

    /// 在 `(x, y)`（px）采样；`bbox` 为图元包围盒（px：x0, y0, x1, y1），`pixel` 为一个子像素的
    /// 大小（px，图案的细线、小点至少画一个子像素）。
    pub fn sample(
        &self,
        x: f64,
        y: f64,
        bbox: (f64, f64, f64, f64),
        pixel: (f64, f64),
    ) -> Option<Sample> {
        let (w, h) = ((bbox.2 - bbox.0).max(0.0), (bbox.3 - bbox.1).max(0.0));
        match self {
            Texture::Linear { angle, stops } => {
                let rad = angle.to_radians();
                let (c, s) = (rad.cos(), rad.sin());
                let len = (w * c).abs() + (h * s).abs();
                if len <= 1e-9 {
                    return Some(at(stops, 1.0));
                }
                let (mx, my) = (bbox.0 + w / 2.0, bbox.1 + h / 2.0);
                let t = ((x - mx) * c + (y - my) * s) / len + 0.5;
                Some(at(stops, t))
            }
            Texture::Radial { cx, cy, r, stops } => {
                let (ox, oy) = (bbox.0 + cx * w, bbox.1 + cy * h);
                let far = r.unwrap_or_else(|| {
                    [
                        (bbox.0, bbox.1),
                        (bbox.2, bbox.1),
                        (bbox.0, bbox.3),
                        (bbox.2, bbox.3),
                    ]
                    .iter()
                    .map(|&(px, py)| (px - ox).hypot(py - oy))
                    .fold(0.0, f64::max)
                });
                if far <= 1e-9 {
                    return Some(at(stops, 1.0));
                }
                Some(at(stops, (x - ox).hypot(y - oy) / far))
            }
            Texture::Pattern(p) => p.sample(x - bbox.0, y - bbox.1, pixel),
        }
    }
}

/// 色标插值（`t` 超出范围时取两端）。
fn at(stops: &[Stop], t: f64) -> Sample {
    let pick = |s: &Stop| Sample {
        color: s.color,
        alpha: s.alpha,
        foreground: false,
    };
    let t = if t.is_finite() { t } else { 0.0 };
    let Some(first) = stops.first() else {
        return Sample {
            color: Rgb(0, 0, 0),
            alpha: 0.0,
            foreground: false,
        };
    };
    if t <= first.offset {
        return pick(first);
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.offset {
            let span = b.offset - a.offset;
            let k = if span <= 1e-12 {
                1.0
            } else {
                (t - a.offset) / span
            };
            return Sample {
                color: a.color.lerp(b.color, k),
                alpha: a.alpha + (b.alpha - a.alpha) * k,
                foreground: false,
            };
        }
    }
    pick(stops.last().unwrap_or(first))
}

/// 颜色与不透明度（`rgba(…)`、`#rrggbbaa`）。
fn color_alpha(text: &str) -> Option<(Rgb, f64)> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("transparent") || t.eq_ignore_ascii_case("none") {
        return None;
    }
    Some((Rgb::parse(t)?, Rgb::parse_alpha(t).unwrap_or(1.0)))
}

/// G 旧格式的色标：`0:#fff 0.5:rgba(1, 2, 3, 0.5) 1:#000`。
fn legacy_stops(text: &str) -> Vec<Stop> {
    let mut stops = Vec::new();
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        // 偏移量。
        while i < bytes.len() && bytes[i].is_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != ':' && !bytes[i].is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != ':' {
            break;
        }
        let offset: Option<f64> = bytes[start..i].iter().collect::<String>().parse().ok();
        i += 1;
        // 颜色：到下一个顶层空白为止（括号内的空白不算）。
        let cstart = i;
        let mut depth = 0;
        while i < bytes.len() && (depth > 0 || !bytes[i].is_whitespace()) {
            match bytes[i] {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        let color: String = bytes[cstart..i].iter().collect();
        if let (Some(offset), Some((color, alpha))) = (offset, color_alpha(&color)) {
            stops.push(Stop {
                offset: offset.clamp(0.0, 1.0),
                color,
                alpha,
            });
        }
    }
    stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    stops
}

/// 按顶层逗号切分。
fn split_top(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0i32, 0);
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out
}

/// CSS `linear-gradient(...)` / `radial-gradient(...)`（G 的解析：角度直接当作 G 的角度，
/// 方位关键字换算成"起点方向 - 90°"）。
fn parse_css(s: &str) -> Option<Texture> {
    let open = s.find('(')?;
    let body = s[open + 1..].trim_end().strip_suffix(')')?;
    let linear = s[..open].eq_ignore_ascii_case("linear-gradient");
    let parts = split_top(body);
    let mut first = 0;
    let mut angle = 0.0;
    let (mut cx, mut cy) = (0.5, 0.5);
    let head = parts.first()?.to_ascii_lowercase();
    if linear {
        if let Some(deg) = head.strip_suffix("deg") {
            angle = deg.trim().parse().ok()?;
            first = 1;
        } else if let Some(side) = head.strip_prefix("to ") {
            // G 的 SideOrCornerToDegMap（关键字是起点方向）。
            angle = match side.trim() {
                "left" => 180.0,
                "top" => -90.0,
                "bottom" => 90.0,
                "right" => 0.0,
                "left top" | "top left" => 225.0,
                "left bottom" | "bottom left" => 135.0,
                "right top" | "top right" => -45.0,
                _ => 45.0,
            };
            first = 1;
        }
    } else if head.starts_with("circle") || head.contains(" at ") || head.starts_with("at ") {
        if let Some((_, pos)) = head.split_once("at ") {
            let mut it = pos.split_whitespace();
            let axis = |v: Option<&str>| -> Option<f64> {
                Some(match v? {
                    "left" | "top" => 0.0,
                    "right" | "bottom" => 1.0,
                    "center" => 0.5,
                    p => p.strip_suffix('%')?.parse::<f64>().ok()? / 100.0,
                })
            };
            cx = axis(it.next()).unwrap_or(0.5);
            cy = axis(it.next()).unwrap_or(0.5);
        }
        first = 1;
    }
    let raw: Vec<(Option<f64>, Rgb, f64)> = parts[first..]
        .iter()
        .filter_map(|p| {
            // `color 30%` 或 `color`；颜色本身可能含空格（`rgb(1, 2, 3)`）。
            let (color, pos) = match p.rfind(|c: char| c.is_whitespace()) {
                Some(i) if p[i..].trim().ends_with('%') && !p[i..].contains(')') => (
                    &p[..i],
                    p[i..].trim().strip_suffix('%')?.parse::<f64>().ok(),
                ),
                _ => (*p, None),
            };
            let (c, a) = color_alpha(color)?;
            Some((pos.map(|v| v / 100.0), c, a))
        })
        .collect();
    if raw.is_empty() {
        return None;
    }
    // 没写位置的色标在相邻两个位置之间均分（G `spaceColorStops`）。
    let n = raw.len();
    let mut offsets: Vec<Option<f64>> = raw.iter().map(|r| r.0).collect();
    if offsets[n - 1].is_none() {
        offsets[n - 1] = Some(1.0);
    }
    if n > 1 && offsets[0].is_none() {
        offsets[0] = Some(0.0);
    }
    let mut prev = 0;
    for i in 1..n {
        if let Some(o) = offsets[i] {
            let p = offsets[prev].unwrap_or(0.0);
            for j in prev + 1..i {
                offsets[j] = Some(p + (o - p) * (j - prev) as f64 / (i - prev) as f64);
            }
            prev = i;
        }
    }
    let stops = raw
        .iter()
        .zip(offsets)
        .map(|(r, o)| Stop {
            offset: o.unwrap_or(1.0),
            color: r.1,
            alpha: r.2,
        })
        .collect();
    Some(if linear {
        Texture::Linear { angle, stops }
    } else {
        Texture::Radial {
            cx,
            cy,
            r: None,
            stops,
        }
    })
}

fn fill_of(style: &Opt, key: &str, opacity_key: &str) -> Option<(Rgb, f64)> {
    let (c, a) = color_alpha(style.get(key).str()?)?;
    let o = style.get(opacity_key).num().unwrap_or(1.0) * style.get("opacity").num().unwrap_or(1.0);
    Some((c, a * o))
}

fn stroke_of(style: &Opt) -> Option<(Rgb, f64, f64)> {
    let (c, a) = fill_of(style, "stroke", "strokeOpacity")?;
    let lw = style.get("lineWidth").num().unwrap_or(1.0);
    (lw > 0.0).then_some((c, a, lw))
}

impl Pattern {
    /// 由 G 的图案对象（`{image, repetition, transform}`）或直接的图形树解析。
    ///
    /// `image` 可以是：`{type: 'dots' | 'lines' | 'squares', ...}`（`@antv/g-pattern` 的函数名与参数）；
    /// G 图形树 `{type: 'rect', style: {width, height, fill}, children: [{type: 'circle' | 'rect' | 'path', style}]}`。
    pub fn from_opt(o: &Opt) -> Option<Pattern> {
        let image = o.get("image");
        let tree = if image.is_null() { o } else { image };
        let mut pattern = Pattern::from_image(tree)?;
        if let Some(t) = o.get("transform").str()
            && let Some(rest) = t.trim().strip_prefix("rotate(")
        {
            let v = rest.trim_end_matches(')').trim();
            pattern.rotate = if let Some(d) = v.strip_suffix("deg") {
                d.trim().parse::<f64>().unwrap_or(0.0).to_radians()
            } else if let Some(r) = v.strip_suffix("rad") {
                r.trim().parse().unwrap_or(0.0)
            } else {
                v.parse::<f64>().unwrap_or(0.0).to_radians()
            };
        }
        match o.get("repetition").str() {
            Some("repeat-x") => pattern.repeat_y = false,
            Some("repeat-y") => pattern.repeat_x = false,
            Some("no-repeat") => {
                pattern.repeat_x = false;
                pattern.repeat_y = false;
            }
            _ => {}
        }
        Some(pattern)
    }

    fn from_image(tree: &Opt) -> Option<Pattern> {
        let kind = tree.get("type").str().unwrap_or("rect");
        let cfg = |k: &str| tree.get(k).num();
        match kind {
            // @antv/g-pattern：dots / squares 的单元是 (size + padding)，交错时两倍、放两个。
            "dots" | "squares" => {
                let dots = kind == "dots";
                let size = cfg("size").unwrap_or(6.0);
                let padding = cfg("padding").unwrap_or(if dots { 2.0 } else { 1.0 });
                let stagger = tree.get("isStagger").bool().unwrap_or(true);
                let unit = if stagger {
                    (size + padding) * 2.0
                } else {
                    size + padding
                };
                let centers: Vec<(f64, f64)> = if stagger {
                    vec![
                        (unit / 4.0, unit / 4.0),
                        (unit * 3.0 / 4.0, unit * 3.0 / 4.0),
                    ]
                } else {
                    vec![(unit / 2.0, unit / 2.0)]
                };
                let opacity = cfg("opacity").unwrap_or(1.0);
                let fill = color_alpha(tree.get("fill").str().unwrap_or("#fff"))
                    .map(|(c, a)| (c, a * cfg("fillOpacity").unwrap_or(1.0) * opacity));
                let stroke = stroke_of(tree).filter(|_| cfg("lineWidth").unwrap_or(0.0) > 0.0);
                let shapes = centers
                    .into_iter()
                    .map(|(cx, cy)| {
                        if dots {
                            PatternShape::Circle {
                                cx,
                                cy,
                                r: size / 2.0,
                                fill,
                                stroke,
                            }
                        } else {
                            PatternShape::Rect {
                                x: cx - size / 2.0,
                                y: cy - size / 2.0,
                                w: size,
                                h: size,
                                fill,
                                stroke,
                            }
                        }
                    })
                    .collect();
                Some(Pattern {
                    width: unit,
                    height: unit,
                    background: background_of(tree),
                    shapes,
                    rotate: 0.0,
                    repeat_x: true,
                    repeat_y: true,
                })
            }
            "lines" => {
                let spacing = cfg("spacing").unwrap_or(5.0);
                let lw = cfg("lineWidth").unwrap_or(2.0);
                let side = if spacing + lw > 0.0 {
                    spacing + lw
                } else {
                    1.0
                };
                let opacity = cfg("opacity").unwrap_or(1.0);
                let stroke = color_alpha(tree.get("stroke").str().unwrap_or("#fff"))
                    .map(|(c, a)| (c, a * cfg("strokeOpacity").unwrap_or(1.0) * opacity, lw))?;
                Some(Pattern {
                    width: side,
                    height: side,
                    background: background_of(tree),
                    shapes: vec![PatternShape::Path {
                        segments: vec![((0.0, 0.0), (side, 0.0)), ((0.0, side), (side, side))],
                        stroke,
                    }],
                    rotate: 0.0,
                    repeat_x: true,
                    repeat_y: true,
                })
            }
            _ => {
                // G 图形树：根是单元（rect 的宽高与填充），子图形画在单元里。
                let style = tree.get("style");
                let width = style.get("width").num().filter(|v| *v > 0.0)?;
                let height = style.get("height").num().filter(|v| *v > 0.0)?;
                let mut shapes = Vec::new();
                collect_shapes(tree.get("children"), (0.0, 0.0), &mut shapes);
                Some(Pattern {
                    width,
                    height,
                    background: fill_of(style, "fill", "fillOpacity"),
                    shapes,
                    rotate: 0.0,
                    repeat_x: true,
                    repeat_y: true,
                })
            }
        }
    }

    /// 在单元坐标（相对图元包围盒左上角，px）采样。
    pub fn sample(&self, x: f64, y: f64, pixel: (f64, f64)) -> Option<Sample> {
        let (s, c) = (-self.rotate).sin_cos();
        let (u, v) = (x * c - y * s, x * s + y * c);
        let wrap = |p: f64, size: f64, repeat: bool| -> Option<f64> {
            if repeat {
                Some(p.rem_euclid(size))
            } else {
                (0.0..size).contains(&p).then_some(p)
            }
        };
        let u = wrap(u, self.width, self.repeat_x)?;
        let v = wrap(v, self.height, self.repeat_y)?;
        // 至少一个子像素：比子像素还细的线、小点按子像素中心取样会整个消失。
        let min_half = 0.5 * pixel.0.min(pixel.1);
        for shape in self.shapes.iter().rev() {
            // 跨单元边界的图形（lines 的上下两条线）：在相邻单元的位置上也判断一次。
            for (ox, oy) in [
                (0.0, 0.0),
                (self.width, 0.0),
                (-self.width, 0.0),
                (0.0, self.height),
                (0.0, -self.height),
            ] {
                if let Some(hit) = shape_hit(shape, u + ox, v + oy, min_half) {
                    return Some(hit);
                }
            }
        }
        self.background.map(|(color, alpha)| Sample {
            color,
            alpha,
            foreground: false,
        })
    }
}

fn background_of(cfg: &Opt) -> Option<(Rgb, f64)> {
    let (c, a) = color_alpha(cfg.get("backgroundColor").str()?)?;
    Some((c, a * cfg.get("backgroundOpacity").num().unwrap_or(1.0)))
}

fn collect_shapes(children: &Opt, origin: (f64, f64), out: &mut Vec<PatternShape>) {
    for child in children.arr() {
        let style = child.get("style");
        let num = |k: &str| style.get(k).num().unwrap_or(0.0);
        let fill = fill_of(style, "fill", "fillOpacity");
        let stroke = stroke_of(style);
        match child.get("type").str().unwrap_or("") {
            "circle" => out.push(PatternShape::Circle {
                cx: origin.0 + num("cx"),
                cy: origin.1 + num("cy"),
                r: num("r"),
                fill,
                stroke,
            }),
            "rect" => out.push(PatternShape::Rect {
                x: origin.0 + num("x"),
                y: origin.1 + num("y"),
                w: num("width"),
                h: num("height"),
                fill,
                stroke,
            }),
            "path" | "line" | "polyline" => {
                let Some(stroke) = stroke else { continue };
                let mut segments = Vec::new();
                if let Some(d) = style.get("d").str().or_else(|| style.get("path").str()) {
                    for sub in crate::mark::svgpath::parse(d) {
                        for w in sub.points.windows(2) {
                            segments.push((
                                (origin.0 + w[0].0, origin.1 + w[0].1),
                                (origin.0 + w[1].0, origin.1 + w[1].1),
                            ));
                        }
                    }
                } else {
                    segments.push((
                        (origin.0 + num("x1"), origin.1 + num("y1")),
                        (origin.0 + num("x2"), origin.1 + num("y2")),
                    ));
                }
                out.push(PatternShape::Path { segments, stroke });
            }
            _ => {}
        }
        collect_shapes(child.get("children"), origin, out);
    }
}

fn shape_hit(shape: &PatternShape, x: f64, y: f64, min_half: f64) -> Option<Sample> {
    let fg = |(color, alpha): (Rgb, f64)| Sample {
        color,
        alpha,
        foreground: true,
    };
    match shape {
        PatternShape::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
        } => {
            let d = (x - cx).hypot(y - cy);
            if let Some((c, a, lw)) = stroke
                && (d - r).abs() <= (lw / 2.0).max(min_half)
            {
                return Some(fg((*c, *a)));
            }
            if d <= r.max(min_half) {
                return fill.map(fg);
            }
            None
        }
        PatternShape::Rect {
            x: rx,
            y: ry,
            w,
            h,
            fill,
            stroke,
        } => {
            let inside = |grow: f64| {
                x >= rx - grow && x <= rx + w + grow && y >= ry - grow && y <= ry + h + grow
            };
            if let Some((c, a, lw)) = stroke {
                let half = (lw / 2.0).max(min_half);
                if inside(half) && !inside(-half) {
                    return Some(fg((*c, *a)));
                }
            }
            // 比子像素还小的方块按中心扩到半个子像素。
            let grow = ((min_half * 2.0 - w.min(*h)) / 2.0).max(0.0);
            if inside(grow) {
                return fill.map(fg);
            }
            None
        }
        PatternShape::Path { segments, stroke } => {
            let half = (stroke.2 / 2.0).max(min_half);
            segments
                .iter()
                .any(|&(a, b)| segment_distance((x, y), a, b) <= half)
                .then(|| fg((stroke.0, stroke.1)))
        }
    }
}

fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

#[cfg(test)]
#[path = "texture_test.rs"]
mod tests;
