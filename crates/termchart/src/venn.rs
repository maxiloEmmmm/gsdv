//! 韦恩图布局（G2 `src/data/venn.ts` 的数据变换，G2 底层用 venn.js）。
//!
//! 输入每行一个集合或交集：`sets`（数组，载入时展开为 `sets.0`、`sets.1`…）与 `size`。
//! 输出在原行上加 `key`（集合名用 `&` 连接）与 `path`（SVG 路径），交给 `path` mark 绘制。
//!
//! 算法（简化版 venn.js）：
//! 1. 单个集合的圆半径 r = √(size/π)；
//! 2. 两两交集按面积用二分法反推圆心距离；没有交集数据的两圆只要求不重叠；
//! 3. 梯度下降最小化"实际距离 − 目标距离"的平方和，初值放在圆周上（确定性）；
//! 4. 集合输出圆的路径，交集输出各圆的公共区域（采样多边形）。

use crate::data::{Table, Value};
use crate::opts::Opt;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// 两圆（半径 r1、r2，圆心距 d）的相交面积。
fn overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        let r = r1.min(r2);
        return PI * r * r;
    }
    let a = r1
        * r1
        * ((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1))
            .clamp(-1.0, 1.0)
            .acos();
    let b = r2
        * r2
        * ((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2))
            .clamp(-1.0, 1.0)
            .acos();
    let c = 0.5
        * ((-d + r1 + r2) * (d + r1 - r2) * (d - r1 + r2) * (d + r1 + r2))
            .max(0.0)
            .sqrt();
    a + b - c
}

/// 让相交面积等于 `area` 的圆心距离（二分）。
fn distance_for(r1: f64, r2: f64, area: f64) -> f64 {
    if area <= 0.0 {
        return r1 + r2;
    }
    let (mut lo, mut hi) = ((r1 - r2).abs(), r1 + r2);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if overlap(r1, r2, mid) > area {
            lo = mid
        } else {
            hi = mid
        }
    }
    (lo + hi) / 2.0
}

fn sets_of(table: &Table, field: &str, row: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let v = table.get(row, &format!("{field}.{i}"));
        if v.is_null() {
            break;
        }
        out.push(v.to_string());
        i += 1;
    }
    if out.is_empty() {
        let v = table.get(row, field);
        if !v.is_null() {
            out.push(v.to_string());
        }
    }
    out
}

/// 摆正方向，和 G2（venn.js `greedyLayout`）一致：交集总量最大的集合在原点，第二个在它右边
/// （+x），第三个在下方（+y，屏幕向下）。梯度下降的结果只差一个旋转 / 镜像。
fn orient_like_greedy(pos: &mut [(f64, f64)], overlap: &[f64]) {
    let n = pos.len();
    if n < 2 {
        return;
    }
    // venn.js：按与其他集合的两两交集大小之和排序（稳定排序，相同时按数据顺序）。
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| overlap[b].total_cmp(&overlap[a]));
    let o = pos[order[0]];
    for p in pos.iter_mut() {
        *p = (p.0 - o.0, p.1 - o.1);
    }
    let s = pos[order[1]];
    let rot = -s.1.atan2(s.0);
    let (c, sn) = (rot.cos(), rot.sin());
    for p in pos.iter_mut() {
        *p = (c * p.0 - sn * p.1, sn * p.0 + c * p.1);
    }
    if n > 2 && pos[order[2]].1 < 0.0 {
        for p in pos.iter_mut() {
            p.1 = -p.1;
        }
    }
}

/// 数据变换入口：`{type: 'venn', sets: 'sets', size: 'size', as: ['key', 'path']}`。
pub fn layout(table: &Table, spec: &Opt) -> Arc<Table> {
    let sets_field = spec.get("sets").str().unwrap_or("sets");
    let size_field = spec.get("size").str().unwrap_or("size");
    let as_names: Vec<String> = spec
        .get("as")
        .arr()
        .iter()
        .filter_map(|a| a.str().map(str::to_string))
        .collect();
    let key_name = as_names.first().cloned().unwrap_or_else(|| "key".into());
    let path_name = as_names.get(1).cloned().unwrap_or_else(|| "path".into());
    let rows: Vec<(Vec<String>, f64)> = (0..table.len())
        .map(|r| {
            (
                sets_of(table, sets_field, r),
                table.get(r, size_field).as_f64().unwrap_or(0.0),
            )
        })
        .collect();
    // 单个集合 → 圆。
    let names: Vec<String> = rows
        .iter()
        .filter(|(s, _)| s.len() == 1)
        .map(|(s, _)| s[0].clone())
        .collect();
    let index: HashMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let n = names.len();
    let radius: Vec<f64> = names
        .iter()
        .map(|name| {
            rows.iter()
                .find(|(s, _)| s.len() == 1 && s[0] == *name)
                .map_or(1.0, |(_, size)| (size.max(0.0) / PI).sqrt())
        })
        .collect();
    // 两两目标距离。
    let mut target = vec![vec![None::<f64>; n]; n];
    let mut overlap_sum = vec![0.0; n];
    for (s, size) in rows.iter().filter(|(s, _)| s.len() == 2) {
        if let (Some(&a), Some(&b)) = (index.get(s[0].as_str()), index.get(s[1].as_str())) {
            overlap_sum[a] += size;
            overlap_sum[b] += size;
            let d = distance_for(radius[a], radius[b], *size);
            target[a][b] = Some(d);
            target[b][a] = Some(d);
        }
    }
    // 初值：按半径从大到小放在圆周上。
    let total: f64 = radius.iter().sum::<f64>().max(1.0);
    let mut pos: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let a = i as f64 / n.max(1) as f64 * 2.0 * PI;
            (a.cos() * total * 0.5, a.sin() * total * 0.5)
        })
        .collect();
    let mut step = total * 0.05;
    for _ in 0..600 {
        let mut grad = vec![(0.0, 0.0); n];
        for i in 0..n {
            for j in i + 1..n {
                let (dx, dy) = (pos[i].0 - pos[j].0, pos[i].1 - pos[j].1);
                let d = (dx * dx + dy * dy).sqrt().max(1e-9);
                let want = match target[i][j] {
                    Some(t) => t,
                    // 没有交集数据：只要求不重叠（距离不小于半径和）。
                    None if d < radius[i] + radius[j] => radius[i] + radius[j],
                    None => continue,
                };
                let g = (d - want) / d;
                grad[i].0 += g * dx;
                grad[i].1 += g * dy;
                grad[j].0 -= g * dx;
                grad[j].1 -= g * dy;
            }
        }
        let norm = grad
            .iter()
            .map(|g| g.0.abs() + g.1.abs())
            .fold(0.0, f64::max)
            .max(1e-12);
        for i in 0..n {
            pos[i].0 -= grad[i].0 / norm * step;
            pos[i].1 -= grad[i].1 / norm * step;
        }
        step *= 0.993;
    }
    orient_like_greedy(&mut pos, &overlap_sum);
    // 路径：集合画圆，交集画各圆公共区域的采样多边形。
    let circle_points = |i: usize, k: usize| -> Vec<(f64, f64)> {
        (0..k)
            .map(|t| {
                let a = t as f64 / k as f64 * 2.0 * PI;
                (
                    pos[i].0 + radius[i] * a.cos(),
                    pos[i].1 + radius[i] * a.sin(),
                )
            })
            .collect()
    };
    let inside = |p: (f64, f64), i: usize| {
        ((p.0 - pos[i].0).powi(2) + (p.1 - pos[i].1).powi(2)).sqrt() <= radius[i] * (1.0 + 1e-9)
    };
    let path_of = |members: &[usize]| -> String {
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for &i in members {
            pts.extend(
                circle_points(i, 96)
                    .into_iter()
                    .filter(|p| members.iter().all(|&j| j == i || inside(*p, j))),
            );
        }
        if pts.len() < 3 {
            return String::new();
        }
        let cx = pts.iter().map(|p| p.0).sum::<f64>() / pts.len() as f64;
        let cy = pts.iter().map(|p| p.1).sum::<f64>() / pts.len() as f64;
        pts.sort_by(|a, b| {
            (a.1 - cy)
                .atan2(a.0 - cx)
                .total_cmp(&(b.1 - cy).atan2(b.0 - cx))
        });
        let mut d = String::new();
        for (k, p) in pts.iter().enumerate() {
            d.push_str(&format!(
                "{}{:.3} {:.3} ",
                if k == 0 { "M" } else { "L" },
                p.0,
                p.1
            ));
        }
        d.push('Z');
        d
    };
    // 按集合数排序（G2：先画大集合、后画交集，避免遮挡）。
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&r| rows[r].0.len());
    let mut out = Vec::new();
    for r in order {
        let (sets, _) = &rows[r];
        let members: Vec<usize> = sets
            .iter()
            .filter_map(|s| index.get(s.as_str()).copied())
            .collect();
        if members.len() != sets.len() || members.is_empty() {
            continue;
        }
        let mut row: Vec<(Arc<str>, Value)> =
            table.row(r).map(|(k, v)| (Arc::from(k), v)).collect();
        // G2 把 `size` 选项指的字段复制成 `size`（formatter 里常写 `d.size`）。
        if size_field != "size" && table.column("size").is_none() {
            row.push((Arc::from("size"), table.get(r, size_field)));
        }
        row.push((Arc::from(key_name.as_str()), Value::from(sets.join("&"))));
        row.push((
            Arc::from(path_name.as_str()),
            Value::from(path_of(&members)),
        ));
        out.push(row);
    }
    Arc::new(Table::from_rows(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_and_distance_are_inverse() {
        let d = distance_for(2.0, 1.5, 3.0);
        assert!((overlap(2.0, 1.5, d) - 3.0).abs() < 1e-6);
        assert_eq!(overlap(1.0, 1.0, 5.0), 0.0);
        assert!((overlap(2.0, 1.0, 0.1) - PI).abs() < 1e-9);
    }

    #[test]
    fn two_sets_produce_circles_and_a_lens() {
        let table = Table::from_rows(vec![
            vec![("sets.0", Value::from("A")), ("size", Value::from(12))],
            vec![("sets.0", Value::from("B")), ("size", Value::from(12))],
            vec![
                ("sets.0", Value::from("A")),
                ("sets.1", Value::from("B")),
                ("size", Value::from(2)),
            ],
        ]);
        let out = layout(&table, &Opt::Null);
        assert_eq!(out.len(), 3);
        assert_eq!(out.get(2, "key"), Value::from("A&B"));
        for r in 0..3 {
            assert!(out.get(r, "path").to_string().starts_with('M'), "{r}");
        }
    }

    #[test]
    fn orientation_follows_venn_js_greedy_layout() {
        // A 交集最多 → 原点；B → 右边；C → 下方（屏幕 y 向下）。
        let mut pos = vec![(3.0, 4.0), (1.0, 6.0), (6.0, 7.0)];
        orient_like_greedy(&mut pos, &[4.0, 3.0, 3.0]);
        assert!(pos[0].0.abs() < 1e-9 && pos[0].1.abs() < 1e-9);
        assert!(pos[1].0 > 0.0 && pos[1].1.abs() < 1e-9, "{pos:?}");
        assert!(pos[2].1 > 0.0, "{pos:?}");
    }
}
