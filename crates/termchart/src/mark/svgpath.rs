//! SVG path（`d` 属性）解析与折线化：path mark、liquid 的形状都用它。
//!
//! 支持 M L H V C S Q T A Z 及其相对形式；曲线按固定段数细分，椭圆弧按 SVG 规范
//! （附录 F.6.5）从端点参数化换算到圆心参数化。输出每个子路径一条折线（像素坐标）。

use std::f64::consts::PI;

/// 一个子路径：折线点与是否闭合。
#[derive(Debug, Clone, PartialEq)]
pub struct SubPath {
    /// 折线点。
    pub points: Vec<(f64, f64)>,
    /// 以 Z 结束。
    pub closed: bool,
}

/// 曲线细分段数。
const CURVE_STEPS: usize = 16;

fn tokens(d: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let chars: Vec<char> = d.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E') {
            out.push(Tok::Cmd(c));
            i += 1;
        } else if c.is_ascii_digit() || matches!(c, '-' | '+' | '.') {
            let start = i;
            let mut seen_dot = false;
            let mut seen_exp = false;
            if matches!(c, '-' | '+') {
                i += 1;
            }
            while i < chars.len() {
                let ch = chars[i];
                if ch.is_ascii_digit() {
                    i += 1;
                } else if ch == '.' && !seen_dot && !seen_exp {
                    seen_dot = true;
                    i += 1;
                } else if matches!(ch, 'e' | 'E') && !seen_exp {
                    seen_exp = true;
                    i += 1;
                    if i < chars.len() && matches!(chars[i], '-' | '+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            let text: String = chars[start..i].iter().collect();
            match text.parse::<f64>() {
                Ok(v) => out.push(Tok::Num(v)),
                Err(_) => {
                    // 无法解析的数字：跳过一个字符，避免死循环。
                    if i == start {
                        i += 1;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Cmd(char),
    Num(f64),
}

/// 解析 SVG path，返回各子路径的折线。无法识别的内容被忽略，不会 panic。
pub fn parse(d: &str) -> Vec<SubPath> {
    let toks = tokens(d);
    let mut out: Vec<SubPath> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let (mut x, mut y) = (0.0f64, 0.0f64);
    let (mut sx, mut sy) = (0.0f64, 0.0f64);
    // 上一个控制点（S / T 反射用）。
    let mut last_cubic: Option<(f64, f64)> = None;
    let mut last_quad: Option<(f64, f64)> = None;
    let mut cmd = ' ';
    let mut i = 0;
    let flush = |cur: &mut Vec<(f64, f64)>, out: &mut Vec<SubPath>, closed: bool| {
        if cur.len() > 1 || (closed && !cur.is_empty()) {
            out.push(SubPath {
                points: std::mem::take(cur),
                closed,
            });
        } else {
            cur.clear();
        }
    };
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
            if matches!(c, 'Z' | 'z') {
                flush(&mut cur, &mut out, true);
                x = sx;
                y = sy;
                last_cubic = None;
                last_quad = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let argc = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'S' | 'Q' => 4,
            'C' => 6,
            'A' => 7,
            _ => {
                // 未知命令或 Z 后跟数字：跳过。
                i += 1;
                continue;
            }
        };
        let mut a = [0.0f64; 7];
        let mut n = 0;
        while n < argc {
            match toks.get(i + n) {
                Some(Tok::Num(v)) => a[n] = *v,
                _ => break,
            }
            n += 1;
        }
        if n < argc {
            // 参数不足：丢弃余下的数字直到下一个命令。
            i += n.max(1);
            continue;
        }
        i += argc;
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                flush(&mut cur, &mut out, false);
                x = a[0] + ox;
                y = a[1] + oy;
                sx = x;
                sy = y;
                cur.push((x, y));
                // M 之后的坐标对按 L 处理。
                cmd = if rel { 'l' } else { 'L' };
                last_cubic = None;
                last_quad = None;
            }
            'L' => {
                x = a[0] + ox;
                y = a[1] + oy;
                push_point(&mut cur, (x, y), (sx, sy));
                last_cubic = None;
                last_quad = None;
            }
            'H' => {
                x = a[0] + ox;
                push_point(&mut cur, (x, y), (sx, sy));
                last_cubic = None;
                last_quad = None;
            }
            'V' => {
                y = a[0] + oy;
                push_point(&mut cur, (x, y), (sx, sy));
                last_cubic = None;
                last_quad = None;
            }
            'C' | 'S' => {
                let (c1, c2, end) = if cmd.eq_ignore_ascii_case(&'C') {
                    (
                        (a[0] + ox, a[1] + oy),
                        (a[2] + ox, a[3] + oy),
                        (a[4] + ox, a[5] + oy),
                    )
                } else {
                    let c1 = last_cubic.map_or((x, y), |(px, py)| (2.0 * x - px, 2.0 * y - py));
                    (c1, (a[0] + ox, a[1] + oy), (a[2] + ox, a[3] + oy))
                };
                if cur.is_empty() {
                    cur.push((x, y));
                }
                for s in 1..=CURVE_STEPS {
                    let t = s as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    let px = u * u * u * x
                        + 3.0 * u * u * t * c1.0
                        + 3.0 * u * t * t * c2.0
                        + t * t * t * end.0;
                    let py = u * u * u * y
                        + 3.0 * u * u * t * c1.1
                        + 3.0 * u * t * t * c2.1
                        + t * t * t * end.1;
                    cur.push((px, py));
                }
                last_cubic = Some(c2);
                last_quad = None;
                (x, y) = end;
            }
            'Q' | 'T' => {
                let (c, end) = if cmd.eq_ignore_ascii_case(&'Q') {
                    ((a[0] + ox, a[1] + oy), (a[2] + ox, a[3] + oy))
                } else {
                    let c = last_quad.map_or((x, y), |(px, py)| (2.0 * x - px, 2.0 * y - py));
                    (c, (a[0] + ox, a[1] + oy))
                };
                if cur.is_empty() {
                    cur.push((x, y));
                }
                for s in 1..=CURVE_STEPS {
                    let t = s as f64 / CURVE_STEPS as f64;
                    let u = 1.0 - t;
                    cur.push((
                        u * u * x + 2.0 * u * t * c.0 + t * t * end.0,
                        u * u * y + 2.0 * u * t * c.1 + t * t * end.1,
                    ));
                }
                last_quad = Some(c);
                last_cubic = None;
                (x, y) = end;
            }
            'A' => {
                let end = (a[5] + ox, a[6] + oy);
                if cur.is_empty() {
                    cur.push((x, y));
                }
                arc(
                    (x, y),
                    end,
                    a[0],
                    a[1],
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    &mut cur,
                );
                (x, y) = end;
                last_cubic = None;
                last_quad = None;
            }
            _ => {}
        }
    }
    flush(&mut cur, &mut out, false);
    out
}

fn push_point(cur: &mut Vec<(f64, f64)>, p: (f64, f64), start: (f64, f64)) {
    if cur.is_empty() {
        cur.push(start);
    }
    cur.push(p);
}

/// 椭圆弧折线化（SVG 规范 F.6.5 / F.6.6）。
#[allow(clippy::too_many_arguments)]
fn arc(
    from: (f64, f64),
    to: (f64, f64),
    rx: f64,
    ry: f64,
    rotation_deg: f64,
    large: bool,
    sweep: bool,
    out: &mut Vec<(f64, f64)>,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-12 || ry < 1e-12 || (from.0 - to.0).hypot(from.1 - to.1) < 1e-12 {
        out.push(to);
        return;
    }
    let phi = rotation_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx = (from.0 - to.0) / 2.0;
    let dy = (from.1 - to.1) / 2.0;
    let x1p = cos_p * dx + sin_p * dy;
    let y1p = -sin_p * dx + cos_p * dy;
    // 半径过小时等比放大。
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den.abs() < 1e-12 {
        0.0
    } else {
        (num / den).max(0.0).sqrt()
    };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos_p * cxp - sin_p * cyp + (from.0 + to.0) / 2.0;
    let cy = sin_p * cxp + cos_p * cyp + (from.1 + to.1) / 2.0;
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        if a.is_nan() { 0.0 } else { a }
    };
    let theta1 = angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut delta = angle(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && delta > 0.0 {
        delta -= 2.0 * PI;
    } else if sweep && delta < 0.0 {
        delta += 2.0 * PI;
    }
    let steps = ((delta.abs() / (2.0 * PI)) * 64.0).ceil().max(4.0) as usize;
    for s in 1..=steps {
        let t = theta1 + delta * s as f64 / steps as f64;
        let (st, ct) = t.sin_cos();
        out.push((
            cx + rx * ct * cos_p - ry * st * sin_p,
            cy + rx * ct * sin_p + ry * st * cos_p,
        ));
    }
    // 末点精确落在终点上。
    if let Some(last) = out.last_mut() {
        *last = to;
    }
}

/// 所有子路径的包围盒：x0, y0, x1, y1。没有点时为 `None`。
pub fn bounds(paths: &[SubPath]) -> Option<(f64, f64, f64, f64)> {
    let mut b = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in paths.iter().flat_map(|s| &s.points) {
        if p.0.is_finite() && p.1.is_finite() {
            b = (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1));
        }
    }
    b.0.is_finite().then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_path_parses_lines_and_close() {
        let p = parse("M0 0 L10 0 l0 10 H0 Z M 20,20 h5 v5");
        assert_eq!(p.len(), 2);
        assert!(p[0].closed);
        assert_eq!(
            p[0].points,
            vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
        );
        assert!(!p[1].closed);
        assert_eq!(p[1].points.last(), Some(&(25.0, 25.0)));
    }

    #[test]
    fn svg_arc_full_circle_stays_on_radius() {
        // G2 liquid 的圆：两段半圆弧。
        let p = parse("M 50 40 a 10 10 0 1 0 0 20 a 10 10 0 1 0 0 -20 Z");
        assert_eq!(p.len(), 1);
        for &(x, y) in &p[0].points {
            let r = ((x - 50.0).powi(2) + (y - 50.0).powi(2)).sqrt();
            assert!((r - 10.0).abs() < 1e-6, "r = {r}");
        }
        let (x0, y0, x1, y1) = bounds(&p).unwrap();
        assert!((x0 - 40.0).abs() < 0.2 && (x1 - 60.0).abs() < 0.2);
        assert!((y0 - 40.0).abs() < 1e-6 && (y1 - 60.0).abs() < 1e-6);
    }

    #[test]
    fn svg_path_handles_compact_numbers_and_garbage() {
        let p = parse("M1.5.5L-2-3 ?? Q 0 0 1 1 T 2 2 C 1 1 2 2 3 3 S 4 4 5 5");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].points[0], (1.5, 0.5));
        assert_eq!(p[0].points[1], (-2.0, -3.0));
        assert_eq!(p[0].points.last(), Some(&(5.0, 5.0)));
        assert!(parse("").is_empty());
        assert!(parse("Z Z 1 2 3").is_empty());
    }
}
