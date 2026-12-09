//! 过渡的点数对齐：折线 / 多边形点数不同时，在点少的一边"最长的段上插点"补齐（插在段上，形状不变，
//! 所以起止帧与原图一致；去掉插入点后与原折线相同）。
//!
//! 示例：`[(0,0), (10,0), (10,2)]` 补到 4 个点 -> `[(0,0), (5,0), (10,0), (10,2)]`（最长的段对半分）。

use crate::geom::Point;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// 把两条折线补成同样的点数（点少的一边插点）。`closed` 为真时首尾相连的段也参与插点（多边形）。
///
/// 示例：`a` 2 个点、`b` 4 个点 -> `a` 补成 4 个点（唯一一段三等分），`b` 不变。
pub(crate) fn match_counts(a: &mut Vec<Point>, b: &mut Vec<Point>, closed: bool) {
    match a.len().cmp(&b.len()) {
        Ordering::Less => densify(a, b.len(), closed),
        Ordering::Greater => densify(b, a.len(), closed),
        Ordering::Equal => {}
    }
}

/// 堆里的一段：当前每小段长度、段下标（长度相同时下标小的先分）。
#[derive(PartialEq)]
struct Seg {
    /// 段长 / 当前份数。
    piece: f64,
    /// 段下标。
    index: usize,
}

impl Eq for Seg {}

impl Ord for Seg {
    /// 大顶堆：小段更长的先出；相同时下标小的先出。示例：`Seg { 5.0, 1 } > Seg { 3.0, 0 }`。
    fn cmp(&self, o: &Seg) -> Ordering {
        self.piece
            .total_cmp(&o.piece)
            .then_with(|| o.index.cmp(&self.index))
    }
}

impl PartialOrd for Seg {
    /// 同 [`Ord::cmp`]。
    fn partial_cmp(&self, o: &Seg) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// 把折线补到 `target` 个点：每次把"当前小段最长"的段多分一份，最后按份数等分各段。
/// 只有一个点时复制它；`p` 已经够长时不变。
///
/// 示例：`[(0,0), (9,0)]` 补到 4 个点 -> `[(0,0), (3,0), (6,0), (9,0)]`。
pub(crate) fn densify(p: &mut Vec<Point>, target: usize, closed: bool) {
    let n = p.len();
    if n >= target || n == 0 {
        return;
    }
    if n == 1 {
        p.resize(target, p[0]);
        return;
    }
    let segs = if closed { n } else { n - 1 };
    let end = |i: usize| p[(i + 1) % n];
    let len = |i: usize| {
        let (a, b) = (p[i], end(i));
        (b.x - a.x).hypot(b.y - a.y)
    };
    // 每段分几份（1 = 不插点）。
    let mut pieces = vec![1u32; segs];
    let mut heap: BinaryHeap<Seg> = (0..segs)
        .map(|index| Seg {
            piece: len(index),
            index,
        })
        .collect();
    for _ in 0..target - n {
        let Some(top) = heap.pop() else { break };
        let i = top.index;
        pieces[i] += 1;
        heap.push(Seg {
            piece: len(i) / f64::from(pieces[i]),
            index: i,
        });
    }
    let mut out = Vec::with_capacity(target);
    for (i, &k) in pieces.iter().enumerate() {
        let (a, b) = (p[i], end(i));
        out.push(a);
        for j in 1..k {
            let t = f64::from(j) / f64::from(k);
            out.push(Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
        }
    }
    if !closed {
        out.push(p[n - 1]);
    }
    *p = out;
}

#[cfg(test)]
#[path = "tween_dense_test.rs"]
mod tests;
