//! 与 G6 自己的测试快照（SVG）对照：我们的离屏渲染 vs 参考图。
//!
//! 语料与参考由 `crates/g6/tools/g6-examples/regen.sh` 生成（`tests/index.tsv` 里 `initial` 的快照：
//! options JSON + 快照 SVG 路径）。
//!
//! ```sh
//! cd crates/eguidiagram && cargo run --release --features offscreen --example compare_g6 -- \
//!   [--tests ~/.cache/gsdv-work/g6/tests] [--out ~/.cache/gsdv-work/g6-p3/compare] [--filter grid,dagre] [--all-shots]
//! ```
//!
//! 每个快照：G6 前端解析 → `eguidiagram::layout::layout` → 离屏 PNG；参考 SVG 用 resvg 光栅化，并从 SVG 里抽结构
//! （`class="key"` 的形状：填充的是节点 / combo（填充不透明度 < 0.05 的是 combo，G6 默认 0.04），不填充的路径是边；
//! `class="text"` / `"icon"` 的文字，宽度按字号估算）。打两种分：
//! - 容差分（结构）：`eguidiagram::compare::structure_score`——按外接框与文字中心对齐后，节点 / combo 框的 IoU、
//!   边的倒角距离、文字中心距离，平均误差 0..1，越小越好；
//! - 严格分（像素）：按墨迹对齐后的像素差（`pixel_scores`）。
//!
//! 按"布局 / 特性"分桶；还不支持的（交互、插件）标成 later，只列不评；P1 + P2（力导向族、MDS、组合布局）+ P3（树布局）在范围内。
//! 输出 `<out>/scores.tsv`、`<out>/report.md`、`<out>/shots/*.png`（参考 | 我们）。

use eguidiagram::Style;
use eguidiagram::compare::{
    SBox, SLine, SText, Structure, align_pair, ink_bounds, pixel_scores, resample, side_by_side,
    structure_score,
};
use eguidiagram::offscreen::{Image, Offscreen};
use resvg::{tiny_skia, usvg};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthChar;

/// 我们的图四周留白（px）。
const PAD: f32 = 8.0;

/// 一行结果。
#[derive(Debug, Clone, Default)]
struct Row {
    /// 快照名（`layouts/grid/sortby-default`）。
    name: String,
    /// 分桶。
    bucket: String,
    /// 在已支持的范围内（P1 + P2 + P3）。
    in_scope: bool,
    /// `ok` / `our-error` / `ref-error` / `panic`。
    status: String,
    /// 容差分（结构平均误差）。
    tolerant: f64,
    /// 严格分（像素）。
    strict: f64,
    /// 文字误差。
    text: f64,
    /// 框误差。
    boxes: f64,
    /// 线误差。
    lines: f64,
    /// 警告数。
    warnings: usize,
}

/// 快照名 → (分桶, 是否在已支持的范围内)。
///
/// 示例：`layouts/grid/sortby-id` -> `("layout:grid", true)`；`layouts/d3-force/default` ->
/// `("layout:d3-force", true)`；`layouts/mindmap/h` -> `("layout:mindmap", false)`；`elements/nodes/star/default` -> `("nodes", true)`。
fn bucket(name: &str) -> (String, bool) {
    let parts: Vec<&str> = name.split('/').collect();
    match parts.as_slice() {
        ["layouts", t, ..] => {
            let p1 = matches!(
                *t,
                "grid"
                    | "circular"
                    | "concentric"
                    | "radial-layout"
                    | "dagre"
                    | "d3-force"
                    | "d3-force-collision"
                    | "d3-force-lattice"
                    | "fruchterman"
                    | "mds"
                    | "pipeline"
                    | "combo-layout"
                    | "compact-box"
                    | "dendrogram"
                    | "indented"
                    | "mindmap"
                    | "fishbone"
                    | "snake"
            );
            (format!("layout:{t}"), p1)
        }
        ["elements", "nodes", ..] => ("nodes".into(), true),
        ["elements", "edges", ..] => ("edges".into(), true),
        ["elements", "combo" | "position-combo", ..] => ("combos".into(), true),
        ["elements", ..] => ("elements".into(), true),
        [first, ..] => (first.to_string(), false),
        [] => ("?".into(), false),
    }
}

/// 2D 仿射 `[a b c d e f]`：`(x, y) -> (a x + c y + e, b x + d y + f)`。
type Affine = [f64; 6];

/// 单位变换。
const IDENTITY: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// 复合：先 `child` 再 `parent`。示例：平移 (1,0) ∘ 平移 (0,2) -> 平移 (1,2)。
fn compose(p: &Affine, c: &Affine) -> Affine {
    [
        p[0] * c[0] + p[2] * c[1],
        p[1] * c[0] + p[3] * c[1],
        p[0] * c[2] + p[2] * c[3],
        p[1] * c[2] + p[3] * c[3],
        p[0] * c[4] + p[2] * c[5] + p[4],
        p[1] * c[4] + p[3] * c[5] + p[5],
    ]
}

/// 作用到点。示例：平移 (1,2) 作用到 (0,0) -> (1,2)。
fn apply(t: &Affine, x: f64, y: f64) -> [f64; 2] {
    [t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5]]
}

/// 一串数字（空白或逗号分隔，支持 `-` 紧跟与省略前导 0）。示例：`"1-2.5.5"` -> `[1, -2.5, 0.5]`。
fn numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<f64>| {
        if !cur.is_empty() {
            if let Ok(v) = cur.parse() {
                out.push(v);
            }
            cur.clear();
        }
    };
    let mut prev = ' ';
    for ch in s.chars() {
        match ch {
            '0'..='9' => cur.push(ch),
            '.' if cur.contains('.') && !cur.contains('e') => {
                flush(&mut cur, &mut out);
                cur.push('.');
            }
            '.' => cur.push('.'),
            '-' | '+' if prev == 'e' || prev == 'E' => cur.push(ch),
            '-' | '+' => {
                flush(&mut cur, &mut out);
                cur.push(ch);
            }
            'e' | 'E' => cur.push(ch),
            _ => flush(&mut cur, &mut out),
        }
        prev = ch;
    }
    flush(&mut cur, &mut out);
    out
}

/// `transform` 属性（`matrix(…)`、`translate(…)`、`scale(…)` 依次复合）。示例：`"translate(5 6)"` -> 平移。
fn transform(s: &str) -> Affine {
    let mut t = IDENTITY;
    for part in s.split(')') {
        let Some((name, args)) = part.split_once('(') else {
            continue;
        };
        let v = numbers(args);
        let m = match name.trim() {
            "matrix" if v.len() == 6 => [v[0], v[1], v[2], v[3], v[4], v[5]],
            "translate" => [
                1.0,
                0.0,
                0.0,
                1.0,
                v.first().copied().unwrap_or(0.0),
                v.get(1).copied().unwrap_or(0.0),
            ],
            "scale" => {
                let sx = v.first().copied().unwrap_or(1.0);
                [sx, 0.0, 0.0, v.get(1).copied().unwrap_or(sx), 0.0, 0.0]
            }
            _ => IDENTITY,
        };
        t = compose(&t, &m);
    }
    t
}

/// SVG 路径 → 折线（曲线每段采 8 个点，弧线取直线到终点）。示例：`"M0 0L10 0"` -> `[(0,0), (10,0)]`。
fn path_points(d: &str) -> Vec<Vec<[f64; 2]>> {
    let mut subpaths: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut pts: Vec<[f64; 2]> = Vec::new();
    let (mut x, mut y, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut last_ctrl: Option<[f64; 2]> = None;
    // 切成 (命令, 参数)。
    let mut cmds: Vec<(char, Vec<f64>)> = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = d.char_indices().collect();
    for (k, &(i, ch)) in chars.iter().enumerate() {
        if ch.is_ascii_alphabetic() && ch != 'e' && ch != 'E' {
            if k > 0
                && let Some(c) = d[start..i].chars().next()
            {
                cmds.push((c, numbers(&d[start + c.len_utf8()..i])));
            }
            start = i;
        }
    }
    if let Some(c) = d[start..].chars().next() {
        cmds.push((c, numbers(&d[start + c.len_utf8()..])));
    }
    let cubic =
        |pts: &mut Vec<[f64; 2]>, p0: [f64; 2], c1: [f64; 2], c2: [f64; 2], p3: [f64; 2]| {
            for k in 1..=8 {
                let t = k as f64 / 8.0;
                let u = 1.0 - t;
                pts.push([
                    u * u * u * p0[0]
                        + 3.0 * u * u * t * c1[0]
                        + 3.0 * u * t * t * c2[0]
                        + t * t * t * p3[0],
                    u * u * u * p0[1]
                        + 3.0 * u * u * t * c1[1]
                        + 3.0 * u * t * t * c2[1]
                        + t * t * t * p3[1],
                ]);
            }
        };
    for (c, a) in cmds {
        let rel = c.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match c.to_ascii_uppercase() {
            'M' => {
                if pts.len() > 1 {
                    subpaths.push(std::mem::take(&mut pts));
                }
                pts.clear();
                for (k, p) in a.chunks_exact(2).enumerate() {
                    let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
                    x = ox + p[0];
                    y = oy + p[1];
                    if k == 0 {
                        sx = x;
                        sy = y;
                    }
                    pts.push([x, y]);
                }
                last_ctrl = None;
            }
            'L' => {
                for p in a.chunks_exact(2) {
                    let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
                    x = ox + p[0];
                    y = oy + p[1];
                    pts.push([x, y]);
                }
                last_ctrl = None;
            }
            'H' => {
                for v in &a {
                    x = if rel { x + v } else { *v };
                    pts.push([x, y]);
                }
            }
            'V' => {
                for v in &a {
                    y = if rel { y + v } else { *v };
                    pts.push([x, y]);
                }
            }
            'C' => {
                for p in a.chunks_exact(6) {
                    let (ox, oy) = if rel { (x, y) } else { (ox, oy) };
                    let c1 = [ox + p[0], oy + p[1]];
                    let c2 = [ox + p[2], oy + p[3]];
                    let e = [ox + p[4], oy + p[5]];
                    cubic(&mut pts, [x, y], c1, c2, e);
                    last_ctrl = Some(c2);
                    x = e[0];
                    y = e[1];
                }
            }
            'S' => {
                for p in a.chunks_exact(4) {
                    let (ox, oy) = if rel { (x, y) } else { (ox, oy) };
                    let c1 = last_ctrl.map_or([x, y], |l| [2.0 * x - l[0], 2.0 * y - l[1]]);
                    let c2 = [ox + p[0], oy + p[1]];
                    let e = [ox + p[2], oy + p[3]];
                    cubic(&mut pts, [x, y], c1, c2, e);
                    last_ctrl = Some(c2);
                    x = e[0];
                    y = e[1];
                }
            }
            'Q' => {
                for p in a.chunks_exact(4) {
                    let (ox, oy) = if rel { (x, y) } else { (ox, oy) };
                    let q = [ox + p[0], oy + p[1]];
                    let e = [ox + p[2], oy + p[3]];
                    let c1 = [x + 2.0 / 3.0 * (q[0] - x), y + 2.0 / 3.0 * (q[1] - y)];
                    let c2 = [
                        e[0] + 2.0 / 3.0 * (q[0] - e[0]),
                        e[1] + 2.0 / 3.0 * (q[1] - e[1]),
                    ];
                    cubic(&mut pts, [x, y], c1, c2, e);
                    last_ctrl = None;
                    x = e[0];
                    y = e[1];
                }
            }
            'A' => {
                for p in a.chunks_exact(7) {
                    let (ox, oy) = if rel { (x, y) } else { (ox, oy) };
                    x = ox + p[5];
                    y = oy + p[6];
                    pts.push([x, y]);
                }
            }
            'Z' => {
                x = sx;
                y = sy;
                pts.push([x, y]);
            }
            _ => {}
        }
        let _ = (ox, oy);
    }
    if pts.len() > 1 {
        subpaths.push(pts);
    }
    subpaths
}

/// 标签属性表。
type Attrs = BTreeMap<String, String>;

/// 解析标签的属性（引号里可以有空格）。示例：`r="20" class="key"` -> `{r: 20, class: key}`。
fn attrs(s: &str) -> Attrs {
    let mut out = Attrs::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let k0 = i;
        while i < b.len() && b[i] != b'=' && !(b[i] as char).is_whitespace() && b[i] != b'/' {
            i += 1;
        }
        let key = s[k0..i].to_string();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let v0 = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                out.insert(key, s[v0..i.min(b.len())].to_string());
                i += 1;
            }
        } else if key.is_empty() {
            i += 1;
        }
    }
    out
}

/// 去掉 XML 实体。示例：`"a &amp; b"` -> `"a & b"`。
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// 属性里的数。示例：`{r: "20"}`、`"r"` -> 20。
fn num(a: &Attrs, k: &str) -> f64 {
    a.get(k)
        .and_then(|v| numbers(v).first().copied())
        .unwrap_or(0.0)
}

/// 点集的外接矩形 `[x, y, w, h]`。示例：`[(0,0), (2,3)]` -> `[0,0,2,3]`。
fn bbox(pts: &[[f64; 2]]) -> Option<[f64; 4]> {
    let first = pts.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0], first[1]);
    for p in pts {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// 从 G6 快照 SVG 抽结构。示例：一个 `r=20` 的 key 圆 + 一段文字 -> 一个 node 框、一个文字块。
fn svg_structure(svg: &str) -> Structure {
    let mut s = Structure::default();
    let mut stack: Vec<Affine> = vec![IDENTITY];
    let mut pending_text: Option<(Affine, Attrs)> = None;
    let mut i = 0;
    let bytes = svg.as_bytes();
    while let Some(off) = svg[i..].find('<') {
        let lt = i + off;
        let Some(gt_off) = svg[lt..].find('>') else {
            break;
        };
        let gt = lt + gt_off;
        let tag = &svg[lt + 1..gt];
        // 文字内容：`<text …>内容</text>`。
        if let Some((t, a)) = pending_text.take() {
            let content = unescape(svg[i..lt].trim());
            if !content.is_empty() {
                let fs = num(&a, "font-size").max(1.0);
                let w: f64 = content
                    .chars()
                    .map(|c| {
                        if c.width().unwrap_or(1) >= 2 {
                            fs
                        } else {
                            fs * 0.6
                        }
                    })
                    .sum();
                let h = fs * 1.25;
                let x = num(&a, "x") + num(&a, "dx");
                let y = num(&a, "y") + num(&a, "dy");
                let cx = match a.get("text-anchor").map(String::as_str) {
                    Some("middle") => x,
                    Some("end" | "right") => x - w / 2.0,
                    _ => x + w / 2.0,
                };
                let cy = match a.get("dominant-baseline").map(String::as_str) {
                    Some("central" | "middle") => y,
                    Some("hanging" | "text-before-edge") => y + h / 2.0,
                    _ => y - fs * 0.35,
                };
                let c = apply(&t, cx, cy);
                s.texts.push(SText {
                    text: content.split_whitespace().collect::<Vec<_>>().join(" "),
                    rect: [c[0] - w / 2.0, c[1] - h / 2.0, w, h],
                });
            }
        }
        i = gt + 1;
        if let Some(closing) = tag.strip_prefix('/') {
            if closing.trim_start().starts_with('g') && stack.len() > 1 {
                stack.pop();
            }
            continue;
        }
        if tag.starts_with('!') || tag.starts_with('?') {
            continue;
        }
        let self_close = tag.ends_with('/');
        let body = tag.trim_end_matches('/');
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let name = &body[..name_end];
        let a = attrs(&body[name_end..]);
        let parent = *stack.last().unwrap_or(&IDENTITY);
        let t = a
            .get("transform")
            .map_or(parent, |tr| compose(&parent, &transform(tr)));
        if name == "g" {
            if !self_close {
                stack.push(t);
            }
            continue;
        }
        let class = a.get("class").map(String::as_str).unwrap_or("");
        if name == "text" && (class == "text" || class == "icon") && !self_close {
            pending_text = Some((t, a));
            continue;
        }
        if class != "key" {
            continue;
        }
        let fill = a.get("fill").map(String::as_str).unwrap_or("black");
        let stroke = a.get("stroke").map(String::as_str).unwrap_or("none");
        let no_fill = fill == "none" || fill == "transparent";
        if no_fill && (stroke == "transparent" || stroke == "none") {
            continue;
        }
        let local: Vec<Vec<[f64; 2]>> = match name {
            "circle" => {
                let (cx, cy, r) = (num(&a, "cx"), num(&a, "cy"), num(&a, "r"));
                vec![vec![[cx - r, cy - r], [cx + r, cy + r]]]
            }
            "ellipse" => {
                let (cx, cy, rx, ry) = (num(&a, "cx"), num(&a, "cy"), num(&a, "rx"), num(&a, "ry"));
                vec![vec![[cx - rx, cy - ry], [cx + rx, cy + ry]]]
            }
            "rect" | "image" => {
                let (x, y, w, h) = (
                    num(&a, "x"),
                    num(&a, "y"),
                    num(&a, "width"),
                    num(&a, "height"),
                );
                vec![vec![[x, y], [x + w, y + h]]]
            }
            "polygon" | "polyline" => {
                let v = numbers(a.get("points").map(String::as_str).unwrap_or(""));
                vec![v.chunks_exact(2).map(|p| [p[0], p[1]]).collect()]
            }
            "line" => vec![vec![
                [num(&a, "x1"), num(&a, "y1")],
                [num(&a, "x2"), num(&a, "y2")],
            ]],
            "path" => path_points(a.get("d").map(String::as_str).unwrap_or("")),
            _ => continue,
        };
        let global: Vec<Vec<[f64; 2]>> = local
            .iter()
            .map(|sp| sp.iter().map(|p| apply(&t, p[0], p[1])).collect())
            .collect();
        let is_line = no_fill && matches!(name, "path" | "polyline" | "line");
        if is_line {
            for sp in global {
                if sp.len() >= 2 {
                    s.lines.push(SLine {
                        kind: "edge".into(),
                        points: resample(&sp, 4.0),
                    });
                }
            }
        } else {
            let all: Vec<[f64; 2]> = global.into_iter().flatten().collect();
            if let Some(r) = bbox(&all) {
                let fo = a
                    .get("fill-opacity")
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(1.0);
                s.boxes.push(SBox {
                    kind: if fo < 0.05 { "cluster" } else { "node" }.into(),
                    rect: r,
                });
            }
        }
    }
    let _ = bytes;
    s
}

/// SVG → 白底 RGBA（resvg）。示例：500×500 的快照 -> 500×500 的图。
fn render_svg(path: &Path, opt: &usvg::Options) -> Option<Image> {
    let data = fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&data, opt).ok()?;
    let size = tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())?;
    pixmap.fill(tiny_skia::Color::WHITE);
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    Some(Image {
        width: size.width(),
        height: size.height(),
        rgba: pixmap.data().to_vec(),
    })
}

/// 按比例 `s`（< 1）缩小，盒式平均。示例：100×100、0.5 -> 50×50，每个像素是 2×2 的平均。
fn downscale(img: &Image, s: f64) -> Image {
    let w = ((f64::from(img.width) * s).round() as u32).max(1);
    let h = ((f64::from(img.height) * s).round() as u32).max(1);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (y0, y1) = (
            (f64::from(y) / s) as u32,
            ((f64::from(y + 1) / s) as u32).min(img.height),
        );
        for x in 0..w {
            let (x0, x1) = (
                (f64::from(x) / s) as u32,
                ((f64::from(x + 1) / s) as u32).min(img.width),
            );
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for yy in y0..y1.max(y0 + 1).min(img.height) {
                for xx in x0..x1.max(x0 + 1).min(img.width) {
                    let p = img.get(xx, yy);
                    for k in 0..4 {
                        acc[k] += u32::from(p[k]);
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            rgba.extend(acc.iter().map(|v| (v / n) as u8));
        }
    }
    Image {
        width: w,
        height: h,
        rgba,
    }
}

/// 平均值。示例：`[1, 3]` -> 2。
fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// 中位数。示例：`[1, 5, 3]` -> 3。
fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    s.get(s.len() / 2).copied().unwrap_or(0.0)
}

/// 入口。示例：见文件头。
fn main() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opt_arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let tests = opt_arg("--tests").map_or(home.join(".cache/gsdv-work/g6/tests"), PathBuf::from);
    let out = opt_arg("--out").map_or(home.join(".cache/gsdv-work/g6-p3/compare"), PathBuf::from);
    let filter: Vec<String> = opt_arg("--filter")
        .map(|f| f.split(',').map(String::from).collect())
        .unwrap_or_default();
    let all_shots = args.iter().any(|a| a == "--all-shots");
    let shots = out.join("shots");
    fs::create_dir_all(&shots).expect("输出目录");
    let index =
        fs::read_to_string(tests.join("index.tsv")).expect("tests/index.tsv（先运行 regen.sh）");
    let mut usvg_opt = usvg::Options::default();
    usvg_opt.fontdb_mut().load_system_fonts();
    let mut off = Offscreen::new();
    let style = Style::default();
    std::panic::set_hook(Box::new(|_| {}));
    let mut rows: Vec<Row> = Vec::new();
    let mut warning_kinds: BTreeMap<String, usize> = BTreeMap::new();
    for line in index.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 4 || cols[3] != "initial" {
            continue;
        }
        let (name, svg) = (cols[0], cols[1]);
        if !filter.is_empty() && !filter.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        let (bucket, in_scope) = bucket(name);
        let mut row = Row {
            name: name.into(),
            bucket,
            in_scope,
            ..Row::default()
        };
        let Ok(src) = fs::read_to_string(tests.join(format!("{name}.json"))) else {
            row.status = "no-options".into();
            rows.push(row);
            continue;
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            let parsed = g6::parse(&src)?;
            let n = parsed.warnings.len();
            let msgs: Vec<String> = parsed.warnings.iter().map(|w| w.message.clone()).collect();
            eguidiagram::layout::layout(&parsed, Some(&off.ctx), &style).map(|g| (g, n, msgs))
        }));
        let (geom, nw, msgs) = match result {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => {
                row.status = "our-error".into();
                rows.push(row);
                continue;
            }
            Err(_) => {
                row.status = "panic".into();
                rows.push(row);
                continue;
            }
        };
        for m in msgs {
            let key: String = m.split(';').next().unwrap_or(&m).chars().take(70).collect();
            *warning_kinds.entry(key).or_default() += 1;
        }
        row.warnings = nw;
        let Ok(svg_src) = fs::read_to_string(svg) else {
            row.status = "ref-error".into();
            rows.push(row);
            continue;
        };
        // 两边都去掉没有字母数字的文字（G6 的 iconfont 图标是私用区字符，配不上对，只会虚增误差）。
        let keep = |mut s: Structure| {
            s.texts
                .retain(|t| !eguidiagram::compare::text_key(&t.text).is_empty());
            s
        };
        let refs = keep(svg_structure(&svg_src));
        let ours = keep(Structure::from_geometry(&geom, f64::from(PAD)));
        if std::env::var_os("G6_COMPARE_DUMP").is_some() {
            // 调试：两边的框与文字。
            for (side, st) in [("ours", &ours), ("ref", &refs)] {
                for b in &st.boxes {
                    eprintln!(
                        "{name} {side} box {} {:?}",
                        b.kind,
                        b.rect.map(|v| v.round())
                    );
                }
                for t in &st.texts {
                    eprintln!(
                        "{name} {side} text {:?} {:?}",
                        t.text,
                        t.rect.map(|v| v.round())
                    );
                }
                eprintln!("{name} {side} lines {}", st.lines.len());
            }
        }
        let s = structure_score(&ours, &refs);
        row.tolerant = s.total;
        row.text = s.text;
        row.boxes = s.boxes;
        row.lines = s.lines;
        let mut img = off.render(&geom, &style, PAD);
        let fit_view = src.contains("\"autoFit\":\"view\"");
        match render_svg(Path::new(svg), &usvg_opt) {
            Some(r) => {
                // `autoFit: 'view'` 时 G6 把整张图缩放到画布里：像素比较前把我们的图按墨迹框缩到同样大小
                // （只缩小；结构分本来就按外接框对齐了尺度）。
                if fit_view && let (Some(o), Some(rb)) = (ink_bounds(&img), ink_bounds(&r)) {
                    let s =
                        (f64::from(rb.2) / f64::from(o.2)).min(f64::from(rb.3) / f64::from(o.3));
                    if s < 0.98 {
                        img = downscale(&img, s.max(0.05));
                    }
                }
                let (a, b) = align_pair(&r, &img, 6);
                let (strict, _) = pixel_scores(&a, &b);
                row.strict = strict;
                if row.in_scope || all_shots {
                    let file = format!("{}.png", name.replace('/', "-"));
                    let _ = side_by_side(&a, &b).save_png(&shots.join(file));
                }
            }
            None => row.strict = 1.0,
        }
        row.status = "ok".into();
        rows.push(row);
    }

    // scores.tsv
    let mut tsv = String::from(
        "name\tbucket\tscope\tstatus\ttolerant\tstrict\ttext\tboxes\tlines\twarnings\n",
    );
    for r in &rows {
        let _ = writeln!(
            tsv,
            "{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}",
            r.name,
            r.bucket,
            if r.in_scope { "in" } else { "later" },
            r.status,
            r.tolerant,
            r.strict,
            r.text,
            r.boxes,
            r.lines,
            r.warnings
        );
    }
    fs::write(out.join("scores.tsv"), tsv).expect("scores.tsv");

    // report.md
    let mut md = String::from(
        "# G6 compare (P1 + P2 + P3)\n\nTolerant = structure error (0 best), strict = pixel error, both mean.\n\n",
    );
    md.push_str("| bucket | n | ok | tolerant mean | tolerant median | strict mean | text | boxes | lines |\n|---|---|---|---|---|---|---|---|---|\n");
    let mut buckets: BTreeMap<(bool, String), Vec<&Row>> = BTreeMap::new();
    for r in &rows {
        buckets
            .entry((!r.in_scope, r.bucket.clone()))
            .or_default()
            .push(r);
    }
    let mut all_p1: Vec<&Row> = Vec::new();
    for ((later, b), rs) in &buckets {
        if *later {
            continue;
        }
        let ok: Vec<&&Row> = rs.iter().filter(|r| r.status == "ok").collect();
        all_p1.extend(rs.iter().copied());
        let col = |f: &dyn Fn(&Row) -> f64| ok.iter().map(|r| f(r) * 100.0).collect::<Vec<f64>>();
        let tol = col(&|r| r.tolerant);
        let _ = writeln!(
            md,
            "| {b} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |",
            rs.len(),
            ok.len(),
            mean(&tol),
            median(&tol),
            mean(&col(&|r| r.strict)),
            mean(&col(&|r| r.text)),
            mean(&col(&|r| r.boxes)),
            mean(&col(&|r| r.lines)),
        );
    }
    let ok: Vec<f64> = all_p1
        .iter()
        .filter(|r| r.status == "ok")
        .map(|r| r.tolerant * 100.0)
        .collect();
    let strict: Vec<f64> = all_p1
        .iter()
        .filter(|r| r.status == "ok")
        .map(|r| r.strict * 100.0)
        .collect();
    let _ = writeln!(
        md,
        "| **all in scope** | {} | {} | {:.1} | {:.1} | {:.1} | | | |",
        all_p1.len(),
        ok.len(),
        mean(&ok),
        median(&ok),
        mean(&strict)
    );
    md.push_str("\n## Out of scope (later phases; rendered with fallbacks, not scored)\n\n");
    for ((later, b), rs) in &buckets {
        if *later {
            let _ = writeln!(md, "- {b}: {}", rs.len());
        }
    }
    md.push_str(
        "\n## Worst in scope\n\n| name | tolerant | strict | status |\n|---|---|---|---|\n",
    );
    let mut worst: Vec<&&Row> = all_p1.iter().collect();
    worst.sort_by(|a, b| b.tolerant.total_cmp(&a.tolerant));
    for r in worst.iter().take(15) {
        let _ = writeln!(
            md,
            "| {} | {:.1} | {:.1} | {} |",
            r.name,
            r.tolerant * 100.0,
            r.strict * 100.0,
            r.status
        );
    }
    md.push_str("\n## Warnings (all, by message)\n\n");
    let mut wk: Vec<(&String, &usize)> = warning_kinds.iter().collect();
    wk.sort_by(|a, b| b.1.cmp(a.1));
    for (k, n) in wk.iter().take(25) {
        let _ = writeln!(md, "- {n} × {k}");
    }
    fs::write(out.join("report.md"), &md).expect("report.md");
    print!("{md}");
}
