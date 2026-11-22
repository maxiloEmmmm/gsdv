//! 词云（wordCloud）与蜂群图（beeswarm）：都在 layout 阶段按格放置，保证不重叠。
//!
//! 移植自 AntV G2 v5（MIT）`src/mark/wordCloud.ts`、`src/data/wordCloud.ts`（d3-cloud 的螺旋
//! 放置思路）与 `src/mark/beeswarm.ts`。
//!
//! 终端做法：
//! - wordCloud：字号无法改变，改为三档强调——大字加粗、中等正常、小字弱化；颜色照常编码。
//!   沿螺旋（archimedean / rectangular）从中心向外找第一个放得下的位置，词与词左右至少隔一格，
//!   完全确定性（不旋转、不随机）。放不下的词丢弃（与 d3-cloud 一样）。`imageMask` 不支持。
//! - beeswarm：不用力导向模拟，改为按格（或盲文点）的贪心放置：每个点保持数值轴位置，在带宽内
//!   从中线向两侧找第一个空位。整格放得下时每点一个字形，放不下时降到盲文点（每格 2×4）。

use super::special::part;
use super::*;
use crate::canvas::Resolution;
use crate::raster::attr;
use std::collections::HashMap;

/// 词云（G2 wordCloud，复合 mark：补齐 text / value 编码后展开成自身的放置部分）。
pub struct WordCloud;

/// 一个待放置的词。
struct Word {
    row: u32,
    width: i32,
    size: f64,
}

/// 螺旋路径（视觉单位：横向一格），从中心向外直到半径超过 `max_r`。
fn spiral_path(kind: &str, max_r: f64) -> Vec<(f64, f64)> {
    let mut out = vec![(0.0, 0.0)];
    if kind == "rectangular" {
        // d3-cloud rectangularSpiral：方形螺旋，每两条边边长加 1。
        let (mut x, mut y) = (0i64, 0i64);
        let (mut leg, mut dir, mut walked, mut legs_done) = (1i64, 0usize, 0i64, 0usize);
        while ((x * x + y * y) as f64).sqrt() <= max_r + 1.0 {
            match dir {
                0 => x += 1,
                1 => y += 1,
                2 => x -= 1,
                _ => y -= 1,
            }
            out.push((x as f64, y as f64));
            walked += 1;
            if walked == leg {
                walked = 0;
                dir = (dir + 1) % 4;
                legs_done += 1;
                if legs_done % 2 == 0 {
                    leg += 1;
                }
            }
        }
        return out;
    }
    // archimedean：r = a·θ，步长让相邻点间距约半格。
    for t in 1.. {
        let theta = f64::from(t).sqrt() * 1.6;
        let r = 0.55 * theta;
        if r > max_r + 1.0 {
            break;
        }
        out.push((r * theta.cos(), r * theta.sin()));
    }
    out
}

impl Mark for WordCloud {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("text").scale(Kind::Identity),
                ChannelDesc::new("value").scale(Kind::Identity),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "tag",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if part(mark).is_some() {
            return Vec::new();
        }
        let mut m = mark.clone();
        let mut encode = mark.get("encode").clone();
        if encode.is_null() {
            encode = Opt::obj();
        }
        // G2 initializeData：text = d[encode.text ?? 'text']，value = d[encode.value ?? 'value']。
        if encode.get("text").is_null() {
            encode.obj_mut().set("text", Opt::from("text"));
        }
        if encode.get("value").is_null() {
            encode.obj_mut().set("value", Opt::from("value"));
        }
        for k in ["x", "y", "rotate", "fontSize"] {
            encode.obj_mut().remove(k);
        }
        let o = m.obj_mut();
        o.set("_part", Opt::from("words"));
        o.set("encode", encode);
        o.set("axis", Opt::Bool(false));
        // 颜色多半按词编码，图例没有信息量；除非显式给出图例配置。
        if mark.get("legend").as_obj().is_none() {
            o.set("legend", Opt::Bool(false));
        }
        vec![m]
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let Some(text) = ctx.state.channel("text") else {
            return;
        };
        let c = ctx.coord;
        let (ox, oy) = (c.x.ceil(), c.y.ceil());
        let w = ((c.x + c.width).floor() - ox) as i32;
        let h = ((c.y + c.height).floor() - oy) as i32;
        if w <= 0 || h <= 0 {
            return;
        }
        let layout = ctx.state.opts.get("layout");
        let mut words: Vec<Word> = ctx
            .state
            .index
            .iter()
            .filter_map(|&row| {
                let t = text.column.get(row as usize).to_string();
                let width = unicode_width::UnicodeWidthStr::width(t.trim()) as i32;
                (width > 0).then(|| Word {
                    row,
                    width,
                    size: ctx.state.num("value", row),
                })
            })
            .collect();
        if words.is_empty() {
            return;
        }
        // 字号（G2 fontSize：数值为常量，[lo, hi] 按数值线性映射，缺省 sqrt(value)）。
        let (vmin, vmax) = words
            .iter()
            .map(|w| w.size)
            .filter(|v| v.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        let font = layout.get("fontSize");
        for word in &mut words {
            let v = if word.size.is_finite() {
                word.size
            } else {
                vmin
            };
            word.size = match (font.num(), font.arr()) {
                (Some(n), _) => n,
                (None, [lo, hi]) => {
                    let (lo, hi) = (lo.num().unwrap_or(12.0), hi.num().unwrap_or(12.0));
                    if vmax > vmin {
                        lo + (hi - lo) * (v - vmin) / (vmax - vmin)
                    } else {
                        hi
                    }
                }
                _ => v.max(0.0).sqrt(),
            };
        }
        let (fmin, fmax) = words
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), w| {
                (a.min(w.size), b.max(w.size))
            });
        // 大字先放（同字号保持原顺序）。
        words.sort_by(|a, b| b.size.total_cmp(&a.size));
        let spiral_kind = layout.get("spiral").str().unwrap_or("archimedean");
        let mut occupied = vec![false; (w * h) as usize];
        let free = |occ: &[bool], left: i32, row: i32, width: i32| -> bool {
            if row < 0 || row >= h || left < 0 || left + width > w {
                return false;
            }
            // 左右各留一格间隔（贴边时不要求）。
            let (a, b) = ((left - 1).max(0), (left + width + 1).min(w));
            (a..b).all(|x| !occ[(row * w + x) as usize])
        };
        let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        // 螺旋半径（视觉单位）超过绘图区对角线的一半就停止。
        let max_r = f64::from(w).hypot(f64::from(h) / c.aspect) / 2.0 + 2.0;
        let path = spiral_path(spiral_kind, max_r);
        for word in &words {
            let tier = if fmax - fmin < 1e-9 {
                2
            } else {
                let t = (word.size - fmin) / (fmax - fmin);
                if t >= 0.6 {
                    3
                } else if t >= 0.25 {
                    2
                } else {
                    1
                }
            };
            let mut placed = None;
            for &(dx, dy) in &path {
                let left = (cx + dx - f64::from(word.width) / 2.0).round() as i32;
                let row = (cy + dy * c.aspect - 0.5).round() as i32;
                if free(&occupied, left, row, word.width) {
                    placed = Some((left, row));
                    break;
                }
            }
            let Some((left, row)) = placed else { continue };
            for x in left..left + word.width {
                occupied[(row * w + x) as usize] = true;
            }
            let u = (ox + f64::from(left) + 0.5 - c.x) / c.width;
            let v = (oy + f64::from(row) + 0.5 - c.y) / c.height;
            // 点的个数记录强调档位（1 弱化、2 正常、3 加粗），不影响包围盒。
            out.push(Geom {
                index: word.row,
                points: vec![(u, v); tier],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let (Some(text), Some(&p)) = (el.text.as_deref(), el.norm.first()) else {
            return;
        };
        let (x, y) = ctx.coord.map(p);
        let attrs = match el.norm.len() {
            3 => attr::BOLD,
            1 => attr::DIM,
            _ => 0,
        };
        let style = Style {
            fg: Some(ctx.color),
            bg: None,
            attrs: ctx.attrs | attrs,
        };
        ctx.text(x.floor() as i32, y.floor() as i32, text.trim(), style, el);
    }
}

/// 蜂群图（G2 beeswarm）。
pub struct Beeswarm;

/// 放置一组点：`(带内位置, 数值位置)`（以槽为单位），返回每点的带内槽偏移；放不下返回 `None`。
fn swarm(values: &[(usize, f64)], half_slots: i64) -> Option<Vec<(usize, i64, i64)>> {
    let mut order: Vec<&(usize, f64)> = values.iter().collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut used: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut out = Vec::with_capacity(values.len());
    for &&(i, v) in &order {
        let row = v.floor() as i64;
        let taken = used.entry(row).or_default();
        let mut found = None;
        for k in 0..=(2 * half_slots) {
            let off = if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 };
            if off.abs() > half_slots {
                continue;
            }
            if !taken.contains(&off) {
                found = Some(off);
                break;
            }
        }
        let off = found?;
        taken.push(off);
        out.push((i, off, row));
    }
    Some(out)
}

impl Mark for Beeswarm {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Band).required(),
                ChannelDesc::new("y").required(),
                ChannelDesc::new("series").scale(Kind::Band),
                ChannelDesc::new("size"),
            ],
            pre: vec!["maybeZeroX", "maybeZeroY"],
            post: vec!["maybeSize"],
            default_shape: "point",
            tooltip: TooltipMode::TwoD,
            label_position: "top",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let series = ctx.v("series");
        let gw = ctx.bandwidth("x");
        let width = if series.is_some() {
            gw * ctx.bandwidth("series")
        } else {
            gw
        };
        let c = ctx.coord;
        let transposed = ctx.kind.transposed;
        // 按带分组（带中心的归一化位置）。
        let mut groups: Vec<(f64, Vec<u32>)> = Vec::new();
        for &i in &ctx.state.index {
            let r = i as usize;
            if xs[r].is_nan() || ys[r].is_nan() {
                continue;
            }
            let center = xs[r] + series.map_or(0.0, |s| s[r] * gw) + width / 2.0;
            match groups.iter_mut().find(|(k, _)| (k - center).abs() < 1e-9) {
                Some((_, rows)) => rows.push(i),
                None => groups.push((center, vec![i])),
            }
        }
        // 连续 x（没有带宽）：用相邻组中心的最小间距当带宽。
        let width = if width > 1e-9 {
            width
        } else {
            let mut centers: Vec<f64> = groups.iter().map(|g| g.0).collect();
            centers.sort_by(f64::total_cmp);
            let gap = centers
                .windows(2)
                .map(|w| w[1] - w[0])
                .fold(f64::INFINITY, f64::min);
            if gap.is_finite() { gap * 0.9 } else { 0.2 }
        };
        // 屏幕上：带的轴（转置时为纵向）与数值轴。
        let along = |p: (f64, f64)| if transposed { p.1 } else { p.0 };
        let value_of = |p: (f64, f64)| if transposed { p.0 } else { p.1 };
        let mut placed: Vec<(u32, f64, f64, bool)> = Vec::new();
        for (center, rows) in &groups {
            let y0 = ys[rows[0] as usize];
            let half_cells = (along(c.map((center + width / 2.0, y0)))
                - along(c.map((center - width / 2.0, y0))))
            .abs()
                / 2.0;
            let mid = along(c.map((*center, y0)));
            let screen: Vec<(u32, f64)> = rows
                .iter()
                .map(|&i| (i, value_of(c.map((*center, ys[i as usize])))))
                .collect();
            // 槽从粗到细依次尝试（单位：盲文点，横 0.5 格、纵 0.25 行）：先整格一个字形，
            // 再逐步加密的盲文点；取第一个放得下的，蜂群尽量舒展。都放不下就允许贴边重叠。
            let mut done = false;
            for (h_dots, v_dots) in [(2.0, 4.0), (2.0, 2.0), (1.0, 2.0), (2.0, 1.0), (1.0, 1.0)] {
                let fine = v_dots < 4.0;
                let (h, v) = (h_dots * 0.5, v_dots * 0.25);
                // 转置后带的轴是纵向（行），数值轴是横向（列）。
                let (slot_band, slot_value) = if transposed { (v, h) } else { (h, v) };
                let half = ((half_cells / slot_band).floor() as i64 - 1).max(0);
                let vals: Vec<(usize, f64)> = screen
                    .iter()
                    .enumerate()
                    .map(|(k, &(_, v))| (k, v / slot_value))
                    .collect();
                if let Some(res) = swarm(&vals, half) {
                    for (k, off, row) in res {
                        let b = mid + (off as f64) * slot_band;
                        let b = if fine {
                            (b / slot_band).floor() * slot_band + slot_band / 2.0
                        } else {
                            b.floor() + 0.5
                        };
                        let v = (row as f64 + 0.5) * slot_value;
                        placed.push((screen[k].0, b, v, fine));
                    }
                    done = true;
                    break;
                }
            }
            if !done {
                let half = ((half_cells / 0.5).floor() as i64).max(0);
                for (k, &(i, v)) in screen.iter().enumerate() {
                    let off = (k as i64 % (2 * half + 1)) - half;
                    placed.push((i, mid + off as f64 * 0.5, v, true));
                }
            }
        }
        for (i, b, v, fine) in placed {
            let p = if transposed { (v, b) } else { (b, v) };
            let n = c.invert(p);
            if n.0.is_nan() || n.1.is_nan() {
                continue;
            }
            out.push(Geom {
                index: i,
                points: if fine { vec![n, n] } else { vec![n] },
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        let Some(&p) = el.norm.first() else { return };
        let (x, y) = ctx.coord.map(p);
        if el.norm.len() >= 2 {
            ctx.paint(el);
            let (sx, sy) = ctx.canvas.sub();
            ctx.canvas.plot(
                (x * f64::from(sx)).floor() as i64,
                (y * f64::from(sy)).floor() as i64,
            );
        } else {
            ctx.glyph(
                x.floor() as i32,
                y.floor() as i32,
                // size 通道（px 半径）按大小分档选字形（`•` / `●`、`▪` / `■`），大小编码才看得出来。
                super::point_glyph_sized(&el.shape, el.size),
                el,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Chart;
    use crate::state::ChartState;
    use std::time::Instant;

    #[test]
    fn swarm_never_reuses_a_slot() {
        let vals: Vec<(usize, f64)> = (0..30).map(|i| (i, 5.2 + (i % 3) as f64)).collect();
        let res = swarm(&vals, 10).unwrap();
        let mut seen = std::collections::HashSet::new();
        for (_, off, row) in &res {
            assert!(off.abs() <= 10);
            assert!(seen.insert((*off, *row)), "重复的槽 {off},{row}");
        }
        assert!(swarm(&vals, 2).is_none(), "带宽不够时返回 None");
    }

    #[test]
    fn spirals_start_at_center_and_grow() {
        for kind in ["archimedean", "rectangular"] {
            let path = spiral_path(kind, 10.0);
            assert_eq!(path[0], (0.0, 0.0));
            let far = path[path.len() - 1];
            assert!(far.0.hypot(far.1) > 9.0, "{kind}");
            assert!(path.iter().all(|p| p.0.hypot(p.1) <= 12.5), "{kind}");
        }
    }

    #[test]
    fn word_cloud_places_words_without_overlap() {
        let words: Vec<String> = (0..40)
            .map(|i| format!(r#"{{"text":"word{i}","value":{}}}"#, 40 - i))
            .collect();
        let spec = format!(
            r#"{{"type":"wordCloud","data":[{}],"layout":{{"fontSize":[10,60]}},"encode":{{"color":"text"}}}}"#,
            words.join(",")
        );
        let mut chart = Chart::from_json(&spec).unwrap();
        let raster = chart.render(60, 16, &ChartState::default(), Instant::now());
        let plain = raster.to_plain();
        // 每个放下的词都完整出现（没有被别的词覆盖）。
        let plan = chart.plan().unwrap();
        assert!(plan.elements.len() >= 20, "{plain}");
        for el in &plan.elements {
            let t = el.text.as_deref().unwrap();
            assert!(
                plain.lines().any(|l| l.split_whitespace().any(|w| w == t)),
                "{t} 被覆盖\n{plain}"
            );
        }
        assert!(plain.contains("word0"), "最大的词一定放得下\n{plain}");
    }

    #[test]
    fn beeswarm_points_do_not_overlap() {
        let rows: Vec<String> = (0..60)
            .map(|i| {
                format!(
                    r#"{{"x":"{}","y":{}}}"#,
                    ["A", "B"][i % 2],
                    10.0 + (i % 5) as f64 * 0.1
                )
            })
            .collect();
        let spec = format!(
            r#"{{"type":"beeswarm","data":[{}],"encode":{{"x":"x","y":"y","color":"x"}}}}"#,
            rows.join(",")
        );
        let mut chart = Chart::from_json(&spec).unwrap();
        chart.render(60, 20, &ChartState::default(), Instant::now());
        let plan = chart.plan().unwrap();
        let mut cells = std::collections::HashSet::new();
        let mut fine = 0;
        for el in &plan.elements {
            let (x, y) = el.points[0];
            if el.norm.len() >= 2 {
                fine += 1;
                assert!(cells.insert(((x * 2.0).floor() as i64, (y * 4.0).floor() as i64, 1)));
            } else {
                assert!(cells.insert((x.floor() as i64, y.floor() as i64, 0)));
            }
        }
        assert_eq!(plan.elements.len(), 60);
        assert!(fine == 0 || fine == 30 || fine == 60);
    }
}
