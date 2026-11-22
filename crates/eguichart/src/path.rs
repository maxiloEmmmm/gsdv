//! 曲线插值（d3-shape：linear、monotoneX / monotoneY、catmullRomClosed、step / stepBefore / stepAfter）
//! 与 SVG 路径的像素版，输出折线（贝塞尔按长度细分）。
//!
//! 移植自 d3-shape（ISC）。

use egui::{Pos2, pos2};

/// 曲线类型。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// 直线连接。
    Linear,
    /// 单调三次（横向，G2 `smooth`）。
    MonotoneX,
    /// 单调三次（纵向，转置时的 `smooth`）。
    MonotoneY,
    /// 闭合 Catmull-Rom（极坐标的 `smooth`，alpha 0.5）。
    CatmullRomClosed,
    /// 阶梯：t = 0（vh）、0.5（hvh）、1（hv）。
    Step(f32),
    /// 普通三次样条（G2 `curve` 默认 curveLinear；这里用于 link smooth）。
    Basis,
}

/// 三次贝塞尔细分。
pub fn bezier(out: &mut Vec<Pos2>, p0: Pos2, c1: Pos2, c2: Pos2, p1: Pos2) {
    let len = (c1 - p0).length() + (c2 - c1).length() + (p1 - c2).length();
    let n = (len / 3.0).ceil().clamp(2.0, 64.0) as usize;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let p = p0.to_vec2() * (u * u * u)
            + c1.to_vec2() * (3.0 * u * u * t)
            + c2.to_vec2() * (3.0 * u * t * t)
            + p1.to_vec2() * (t * t * t);
        out.push(p.to_pos2());
    }
}

/// 二次贝塞尔细分。
pub fn quad(out: &mut Vec<Pos2>, p0: Pos2, c: Pos2, p1: Pos2) {
    let len = (c - p0).length() + (p1 - c).length();
    let n = (len / 3.0).ceil().clamp(2.0, 64.0) as usize;
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let u = 1.0 - t;
        let p = p0.to_vec2() * (u * u) + c.to_vec2() * (2.0 * u * t) + p1.to_vec2() * (t * t);
        out.push(p.to_pos2());
    }
}

/// 按曲线插值一段连续的点。
pub fn curve(points: &[Pos2], curve: Curve) -> Vec<Pos2> {
    if points.len() < 2 {
        return points.to_vec();
    }
    match curve {
        Curve::Linear => points.to_vec(),
        Curve::MonotoneX => monotone(points, false),
        Curve::MonotoneY => monotone(points, true),
        Curve::CatmullRomClosed => catmull_rom_closed(points, 0.5),
        Curve::Step(t) => step(points, t),
        Curve::Basis => basis(points),
    }
}

fn step(points: &[Pos2], t: f32) -> Vec<Pos2> {
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= 0.0 {
            out.push(pos2(a.x, b.y));
        } else if t >= 1.0 {
            out.push(pos2(b.x, a.y));
        } else {
            let x = a.x * (1.0 - t) + b.x * t;
            out.push(pos2(x, a.y));
            out.push(pos2(x, b.y));
        }
        out.push(b);
    }
    out
}

fn sign(x: f32) -> f32 {
    if x < 0.0 { -1.0 } else { 1.0 }
}

fn monotone(points: &[Pos2], swap: bool) -> Vec<Pos2> {
    let pts: Vec<(f32, f32)> = points
        .iter()
        .map(|p| if swap { (p.y, p.x) } else { (p.x, p.y) })
        .collect();
    let n = pts.len();
    let back = |x: f32, y: f32| if swap { pos2(y, x) } else { pos2(x, y) };
    if n == 2 {
        return points.to_vec();
    }
    // slope3：点 i 处的切线（i 在 1..n-1）。
    let slope3 = |i: usize| -> f32 {
        let (x0, y0) = pts[i - 1];
        let (x1, y1) = pts[i];
        let (x2, y2) = pts[i + 1];
        let (h0, h1) = (x1 - x0, x2 - x1);
        let s0 = (y1 - y0)
            / if h0 != 0.0 {
                h0
            } else if h1 < 0.0 {
                -0.0
            } else {
                0.0
            };
        let s1 = (y2 - y1)
            / if h1 != 0.0 {
                h1
            } else if h0 < 0.0 {
                -0.0
            } else {
                0.0
            };
        let p = (s0 * h1 + s1 * h0) / (h0 + h1);
        let v = (sign(s0) + sign(s1)) * s0.abs().min(s1.abs()).min(0.5 * p.abs());
        if v.is_finite() { v } else { 0.0 }
    };
    let slope2 = |i: usize, t: f32| -> f32 {
        // 线段 i（pts[i] → pts[i+1]）的端点切线。
        let h = pts[i + 1].0 - pts[i].0;
        if h != 0.0 {
            (3.0 * (pts[i + 1].1 - pts[i].1) / h - t) / 2.0
        } else {
            t
        }
    };
    let mut t = vec![0.0f32; n];
    for (i, ti) in t.iter_mut().enumerate().take(n - 1).skip(1) {
        *ti = slope3(i);
    }
    t[0] = slope2(0, t[1]);
    t[n - 1] = slope2(n - 2, t[n - 2]);
    let mut out = vec![points[0]];
    for i in 0..n - 1 {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[i + 1];
        let dx = (x1 - x0) / 3.0;
        bezier(
            &mut out,
            back(x0, y0),
            back(x0 + dx, y0 + dx * t[i]),
            back(x1 - dx, y1 - dx * t[i + 1]),
            back(x1, y1),
        );
    }
    out
}

fn catmull_rom_closed(points: &[Pos2], alpha: f32) -> Vec<Pos2> {
    let n = points.len();
    if n < 3 {
        let mut v = points.to_vec();
        v.push(points[0]);
        return v;
    }
    let mut out = vec![points[0]];
    for i in 0..n {
        let p0 = points[(i + n - 1) % n];
        let p1 = points[i];
        let p2 = points[(i + 1) % n];
        let p3 = points[(i + 2) % n];
        let l01 = (p1 - p0).length().powf(alpha);
        let l12 = (p2 - p1).length().powf(alpha);
        let l23 = (p3 - p2).length().powf(alpha);
        let (l01_2, l12_2, l23_2) = (l01 * l01, l12 * l12, l23 * l23);
        let mut c1 = p1;
        let mut c2 = p2;
        if l01 > 1e-12 {
            let a = 2.0 * l01_2 + 3.0 * l01 * l12 + l12_2;
            let m = 3.0 * l01 * (l01 + l12);
            c1 = ((p1.to_vec2() * a - p0.to_vec2() * l12_2 + p2.to_vec2() * l01_2) / m).to_pos2();
        }
        if l23 > 1e-12 {
            let b = 2.0 * l23_2 + 3.0 * l23 * l12 + l12_2;
            let m = 3.0 * l23 * (l23 + l12);
            c2 = ((p2.to_vec2() * b + p1.to_vec2() * l23_2 - p3.to_vec2() * l12_2) / m).to_pos2();
        }
        bezier(&mut out, p1, c1, c2, p2);
    }
    out
}

fn basis(points: &[Pos2]) -> Vec<Pos2> {
    // d3 curveBasis（B 样条）。
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    let p = |i: usize| points[i.min(n - 1)];
    let mut x0 = p(0);
    let mut x1 = p(0);
    let mut started = false;
    for i in 0..n {
        let x = p(i);
        if !started {
            if i == 1 {
                started = true;
            }
            x0 = x1;
            x1 = x;
            if i == 1 {
                let a = x0;
                let b = x1;
                out.push(((a.to_vec2() * 5.0 + b.to_vec2()) / 6.0).to_pos2());
            }
            continue;
        }
        let c1 = ((x0.to_vec2() * 2.0 + x1.to_vec2()) / 3.0).to_pos2();
        let c2 = ((x0.to_vec2() + x1.to_vec2() * 2.0) / 3.0).to_pos2();
        let end = ((x0.to_vec2() + x1.to_vec2() * 4.0 + x.to_vec2()) / 6.0).to_pos2();
        let start = *out.last().unwrap_or(&x0);
        bezier(&mut out, start, c1, c2, end);
        x0 = x1;
        x1 = x;
    }
    let c1 = ((x0.to_vec2() * 2.0 + x1.to_vec2()) / 3.0).to_pos2();
    let c2 = ((x0.to_vec2() + x1.to_vec2() * 2.0) / 3.0).to_pos2();
    let start = *out.last().unwrap_or(&x0);
    bezier(&mut out, start, c1, c2, x1);
    out
}

/// 圆弧（圆心、半径、起止角，弧度，屏幕坐标顺时针为正）。
pub fn arc(out: &mut Vec<Pos2>, c: Pos2, r: f32, a0: f32, a1: f32) {
    let span = a1 - a0;
    let n = ((span.abs() * r.max(1.0)) / 3.0).ceil().clamp(2.0, 256.0) as usize;
    for i in 0..=n {
        let a = a0 + span * i as f32 / n as f32;
        out.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
    }
}

/// 解析 SVG 路径（M L H V C S Q T A Z，大小写）成若干子路径（折线）与是否闭合。
pub fn parse_svg(d: &str) -> Vec<(Vec<Pos2>, bool)> {
    let mut out: Vec<(Vec<Pos2>, bool)> = Vec::new();
    let mut cur: Vec<Pos2> = Vec::new();
    let tokens = tokenize(d);
    let mut i = 0;
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<Pos2> = None;
    let mut cmd = 'M';
    let num = |i: &mut usize| -> Option<f32> {
        match tokens.get(*i) {
            Some(Tok::Num(v)) => {
                *i += 1;
                Some(*v)
            }
            _ => None,
        }
    };
    while i < tokens.len() {
        if let Tok::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                if cur.len() > 1 {
                    out.push((std::mem::take(&mut cur), true));
                }
                x = sx;
                y = sy;
                cur.clear();
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (Some(a), Some(b)) = (num(&mut i), num(&mut i)) else {
                    break;
                };
                if cur.len() > 1 {
                    out.push((std::mem::take(&mut cur), false));
                }
                cur.clear();
                x = ox + a;
                y = oy + b;
                sx = x;
                sy = y;
                cur.push(pos2(x, y));
                cmd = if rel { 'l' } else { 'L' };
                last_ctrl = None;
            }
            'L' => {
                let (Some(a), Some(b)) = (num(&mut i), num(&mut i)) else {
                    break;
                };
                x = ox + a;
                y = oy + b;
                cur.push(pos2(x, y));
                last_ctrl = None;
            }
            'H' => {
                let Some(a) = num(&mut i) else { break };
                x = ox + a;
                cur.push(pos2(x, y));
                last_ctrl = None;
            }
            'V' => {
                let Some(b) = num(&mut i) else { break };
                y = oy + b;
                cur.push(pos2(x, y));
                last_ctrl = None;
            }
            'C' => {
                let v: Vec<f32> = (0..6).filter_map(|_| num(&mut i)).collect();
                if v.len() < 6 {
                    break;
                }
                let c1 = pos2(ox + v[0], oy + v[1]);
                let c2 = pos2(ox + v[2], oy + v[3]);
                let p = pos2(ox + v[4], oy + v[5]);
                bezier(&mut cur, pos2(x, y), c1, c2, p);
                last_ctrl = Some(c2);
                x = p.x;
                y = p.y;
            }
            'S' => {
                let v: Vec<f32> = (0..4).filter_map(|_| num(&mut i)).collect();
                if v.len() < 4 {
                    break;
                }
                let c1 = last_ctrl.map_or(pos2(x, y), |c| pos2(2.0 * x - c.x, 2.0 * y - c.y));
                let c2 = pos2(ox + v[0], oy + v[1]);
                let p = pos2(ox + v[2], oy + v[3]);
                bezier(&mut cur, pos2(x, y), c1, c2, p);
                last_ctrl = Some(c2);
                x = p.x;
                y = p.y;
            }
            'Q' => {
                let v: Vec<f32> = (0..4).filter_map(|_| num(&mut i)).collect();
                if v.len() < 4 {
                    break;
                }
                let c = pos2(ox + v[0], oy + v[1]);
                let p = pos2(ox + v[2], oy + v[3]);
                quad(&mut cur, pos2(x, y), c, p);
                last_ctrl = Some(c);
                x = p.x;
                y = p.y;
            }
            'T' => {
                let v: Vec<f32> = (0..2).filter_map(|_| num(&mut i)).collect();
                if v.len() < 2 {
                    break;
                }
                let c = last_ctrl.map_or(pos2(x, y), |c| pos2(2.0 * x - c.x, 2.0 * y - c.y));
                let p = pos2(ox + v[0], oy + v[1]);
                quad(&mut cur, pos2(x, y), c, p);
                last_ctrl = Some(c);
                x = p.x;
                y = p.y;
            }
            'A' => {
                let v: Vec<f32> = (0..7).filter_map(|_| num(&mut i)).collect();
                if v.len() < 7 {
                    break;
                }
                let p = pos2(ox + v[5], oy + v[6]);
                svg_arc(
                    &mut cur,
                    pos2(x, y),
                    v[0],
                    v[1],
                    v[2],
                    v[3] != 0.0,
                    v[4] != 0.0,
                    p,
                );
                x = p.x;
                y = p.y;
                last_ctrl = None;
            }
            _ => {
                i += 1;
            }
        }
    }
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

#[derive(Debug, Clone, Copy)]
enum Tok {
    Cmd(char),
    Num(f32),
}

fn tokenize(d: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let b = d.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            out.push(Tok::Cmd(c));
            i += 1;
        } else if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' {
            let start = i;
            i += 1;
            let mut seen_dot = c == '.';
            while i < b.len() {
                let ch = b[i] as char;
                if ch.is_ascii_digit() {
                    i += 1;
                } else if ch == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else if (ch == 'e' || ch == 'E') && i + 1 < b.len() {
                    i += 1;
                    if b[i] == b'-' || b[i] == b'+' {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(v) = d[start..i].parse::<f32>() {
                out.push(Tok::Num(v));
            }
        } else {
            i += 1;
        }
    }
    out
}

/// SVG 椭圆弧（端点参数化 → 圆心参数化）。
#[allow(clippy::too_many_arguments)]
fn svg_arc(
    out: &mut Vec<Pos2>,
    p0: Pos2,
    rx: f32,
    ry: f32,
    phi_deg: f32,
    large: bool,
    sweep: bool,
    p1: Pos2,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 {
        out.push(p1);
        return;
    }
    let phi = phi_deg.to_radians();
    let (sp, cp) = phi.sin_cos();
    let dx = (p0.x - p1.x) / 2.0;
    let dy = (p0.y - p1.y) / 2.0;
    let x1p = cp * dx + sp * dy;
    let y1p = -sp * dx + cp * dy;
    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        rx *= lam.sqrt();
        ry *= lam.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut co = (num / den).max(0.0).sqrt();
    if large == sweep {
        co = -co;
    }
    let cxp = co * rx * y1p / ry;
    let cyp = -co * ry * x1p / rx;
    let cx = cp * cxp - sp * cyp + (p0.x + p1.x) / 2.0;
    let cy = sp * cxp + cp * cyp + (p0.y + p1.y) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        a
    };
    let t1 = ang(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dt = ang(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let n = ((dt.abs() * rx.max(ry)) / 3.0).ceil().clamp(2.0, 256.0) as usize;
    for i in 1..=n {
        let t = t1 + dt * i as f32 / n as f32;
        let (st, ct) = t.sin_cos();
        out.push(pos2(
            cx + rx * ct * cp - ry * st * sp,
            cy + rx * ct * sp + ry * st * cp,
        ));
    }
}
