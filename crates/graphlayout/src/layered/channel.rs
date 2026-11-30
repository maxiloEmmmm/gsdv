//! 相邻两层之间的通道走线（channel routing）：每条边在通道里先竖直离开上层节点，在分配到的
//! 横向轨道上拐弯，再竖直进入下层节点。轨道分配是带竖向约束的左边算法，平行的横线不会叠在
//! 一起；通道高度由调用方按 [`Channel::tracks`] 决定。

use std::collections::HashMap;

/// 一条通道里的线网。
#[derive(Debug, Clone, Default)]
struct Net {
    tops: Vec<f64>,
    bots: Vec<f64>,
    lo: f64,
    hi: f64,
    track: Option<usize>,
}

/// 一条通道（相邻两层之间）里的线网与轨道。
#[derive(Debug, Clone, Default)]
pub struct Channel {
    nets: Vec<Net>,
    /// (链, 段) → 线网。
    seg_net: HashMap<(usize, usize), usize>,
    /// 引脚（节点, cross 取整键, 是上端）→ 线网。
    pin_net: HashMap<(usize, i64, bool), usize>,
    /// 分配出的横向轨道数（[`Channel::assign`] 之后有效）。
    pub tracks: usize,
    /// 有线网进入真实节点（下端要留出箭头的空间）。
    pub arrows: bool,
    /// 有段接在实心节点上（调用方设置，用来留出间隙）。
    pub touches: bool,
}

fn key(x: f64) -> i64 {
    (x * 64.0).round() as i64
}

impl Channel {
    /// 没有线网。示例：`Channel::default()` -> true；`add` 过一段 -> false。
    pub fn is_empty(&self) -> bool {
        self.nets.is_empty()
    }

    fn union(&mut self, a: usize, b: usize) -> usize {
        if a == b {
            return a;
        }
        let (keep, drop) = (a.min(b), a.max(b));
        let moved = std::mem::take(&mut self.nets[drop]);
        let k = &mut self.nets[keep];
        k.tops.extend(moved.tops);
        k.bots.extend(moved.bots);
        k.lo = k.lo.min(moved.lo);
        k.hi = k.hi.max(moved.hi);
        for v in self.seg_net.values_mut() {
            if *v == drop {
                *v = keep;
            }
        }
        for v in self.pin_net.values_mut() {
            if *v == drop {
                *v = keep;
            }
        }
        keep
    }

    /// 加一段从上层节点 `a`（cross 坐标 `xa`）到下层节点 `b`（`xb`）的竖线段；`seg` 是（链, 段）键，
    /// 同一引脚上的段并成一个线网；`into_real` 表示下端是真实节点。
    ///
    /// 示例：`add(0, 1.0, 5, 4.0, (0, 0), true)` -> 一个横跨 1..4 的线网，`arrows = true`。
    pub fn add(
        &mut self,
        a: usize,
        xa: f64,
        b: usize,
        xb: f64,
        seg: (usize, usize),
        into_real: bool,
    ) {
        if into_real {
            self.arrows = true;
        }
        let id = self.nets.len();
        self.nets.push(Net {
            tops: vec![xa],
            bots: vec![xb],
            lo: xa.min(xb),
            hi: xa.max(xb),
            track: None,
        });
        let mut net = id;
        if let Some(&other) = self.pin_net.get(&(a, key(xa), true)) {
            net = self.union(net, other);
        }
        if let Some(&other) = self.pin_net.get(&(b, key(xb), false)) {
            net = self.union(net, other);
        }
        self.pin_net.insert((a, key(xa), true), net);
        self.pin_net.insert((b, key(xb), false), net);
        self.seg_net.insert(seg, net);
    }

    /// 自环：两个引脚都在上端。示例：`add_loop(0, 2.0, 6.0, seg)` -> 横跨 2..6、只有上端引脚的线网。
    pub fn add_loop(&mut self, a: usize, back: f64, outer: f64, seg: (usize, usize)) {
        let id = self.nets.len();
        self.nets.push(Net {
            tops: vec![back, outer],
            bots: Vec::new(),
            lo: back.min(outer),
            hi: back.max(outer),
            track: None,
        });
        let _ = a;
        self.seg_net.insert(seg, id);
    }

    /// 段 `seg` 分到的轨道（没有时为 0）。示例：`assign` 后第一个线网的段 -> 0。
    pub fn track_of(&self, seg: (usize, usize)) -> usize {
        self.seg_net
            .get(&seg)
            .and_then(|&n| self.nets[n].track)
            .unwrap_or(0)
    }

    /// 带竖向约束的左边算法：给每个线网分轨道并写 `tracks`。
    ///
    /// 示例：两个横向区间重叠的线网 -> 两条轨道；不重叠 -> 一条。
    pub fn assign(&mut self) {
        let live: Vec<usize> = (0..self.nets.len())
            .filter(|&i| {
                let n = &self.nets[i];
                !(n.tops.is_empty() && n.bots.is_empty()) && n.hi - n.lo > 1e-6
            })
            .collect();
        if live.is_empty() {
            self.tracks = 0;
            return;
        }
        // 竖向约束：A 的上引脚与 B 的下引脚同列 → A 在 B 上面。
        let mut above: HashMap<usize, Vec<usize>> = HashMap::new(); // b → 必须在它上面的 a
        for &a in &live {
            for &b in &live {
                if a == b {
                    continue;
                }
                let na = &self.nets[a];
                let nb = &self.nets[b];
                if na
                    .tops
                    .iter()
                    .any(|t| nb.bots.iter().any(|x| (x - t).abs() < 0.5))
                {
                    above.entry(b).or_default().push(a);
                }
            }
        }
        // 软约束（不交叉）：X 的上引脚落在 Y 的横段里，X 在下面的话它的竖线会穿过 Y 的横段，所以 X 在 Y
        // 上面；Y 的下引脚落在 X 的横段里同理。两个方向都要求时（只能交叉一次）不加。
        // 为什么需要：左边算法按左端从左到右往上面的轨道放，同向、错开的几条线（平行边 flowchart/188、
        // 扇出的横段）左边那条占了最上面的轨道，右边那条的竖线就要穿过它，几条线拧成一股。
        let inside = |p: f64, n: &Net| p > n.lo + 0.5 && p < n.hi - 0.5;
        let over = |x: &Net, y: &Net| {
            x.tops.iter().any(|&t| inside(t, y)) || y.bots.iter().any(|&b| inside(b, x))
        };
        for (i, &a) in live.iter().enumerate() {
            for &b in &live[i + 1..] {
                let (na, nb) = (&self.nets[a], &self.nets[b]);
                if na.hi + 0.6 < nb.lo || nb.hi + 0.6 < na.lo {
                    continue;
                }
                match (over(na, nb), over(nb, na)) {
                    (true, false) => above.entry(b).or_default().push(a),
                    (false, true) => above.entry(a).or_default().push(b),
                    _ => {}
                }
            }
        }
        let mut done: Vec<bool> = vec![false; self.nets.len()];
        let mut remaining: Vec<usize> = live.clone();
        remaining.sort_by(|&a, &b| self.nets[a].lo.total_cmp(&self.nets[b].lo));
        let mut track = 0;
        let mut guard = 0;
        while !remaining.is_empty() && guard < live.len() * 2 + 4 {
            guard += 1;
            let mut placed: Vec<(f64, f64)> = Vec::new();
            let mut any = false;
            let mut next_remaining = Vec::new();
            for &n in &remaining {
                let ready = above.get(&n).is_none_or(|ps| {
                    ps.iter()
                        .all(|&p| done[p] && self.nets[p].track.is_some_and(|t| t < track))
                });
                let (lo, hi) = (self.nets[n].lo, self.nets[n].hi);
                let free = placed.iter().all(|&(a, b)| hi + 0.6 < a || lo > b + 0.6);
                if ready && free {
                    self.nets[n].track = Some(track);
                    placed.push((lo, hi));
                    any = true;
                } else {
                    next_remaining.push(n);
                }
            }
            if !any {
                // 约束成环：放第一个，忽略它的约束。
                let n = next_remaining.remove(0);
                self.nets[n].track = Some(track);
            }
            for &n in &remaining {
                if self.nets[n].track == Some(track) {
                    done[n] = true;
                }
            }
            remaining = next_remaining
                .into_iter()
                .filter(|&n| self.nets[n].track.is_none())
                .collect();
            track += 1;
        }
        for &n in &remaining {
            self.nets[n].track = Some(track);
            track += 1;
        }
        self.tracks = track;
    }
}
