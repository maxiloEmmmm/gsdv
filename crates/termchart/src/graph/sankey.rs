//! 桑基图布局：移植 G2 内置的 d3-sankey（`src/data/utils/d3-sankey`，ISC 许可，Mike Bostock）。
//! 范围固定为 [0,1]²。

use std::cmp::Ordering;

/// 节点对齐方式（d3 `sankeyLeft` 等）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// 按深度靠左。
    Left,
    /// 按高度靠右。
    Right,
    /// 居中。
    Center,
    /// 两端对齐（默认）。
    Justify,
}

impl Align {
    /// 由名字解析。
    pub fn parse(name: &str) -> Align {
        match name {
            "left" => Align::Left,
            "right" => Align::Right,
            "center" => Align::Center,
            _ => Align::Justify,
        }
    }
}

/// 节点。
#[derive(Debug, Clone, Default)]
pub struct SNode {
    /// 值（入、出流量的较大者）。
    pub value: f64,
    /// 深度（从源头起）。
    pub depth: usize,
    /// 高度（到汇点）。
    pub height: usize,
    /// 所在列。
    pub layer: usize,
    /// 矩形。
    pub x0: f64,
    /// 矩形。
    pub x1: f64,
    /// 矩形。
    pub y0: f64,
    /// 矩形。
    pub y1: f64,
    /// 出边。
    pub source_links: Vec<usize>,
    /// 入边。
    pub target_links: Vec<usize>,
}

/// 边。
#[derive(Debug, Clone, Default)]
pub struct SLink {
    /// 源节点。
    pub source: usize,
    /// 目标节点。
    pub target: usize,
    /// 流量。
    pub value: f64,
    /// 宽度（与 y 同单位）。
    pub width: f64,
    /// 在源节点一侧的中心 y。
    pub y0: f64,
    /// 在目标节点一侧的中心 y。
    pub y1: f64,
}

/// 布局参数。
#[derive(Debug, Clone, Copy)]
pub struct SankeyOptions {
    /// 对齐。
    pub align: Align,
    /// 节点宽（[0,1]）。
    pub node_width: f64,
    /// 节点间距（[0,1]）。
    pub node_padding: f64,
    /// 松弛迭代次数。
    pub iterations: usize,
}

impl Default for SankeyOptions {
    fn default() -> Self {
        SankeyOptions {
            align: Align::Justify,
            node_width: 0.02,
            node_padding: 0.02,
            iterations: 6,
        }
    }
}

/// 计算布局。`links` 中的 source/target 是节点下标。出现环时返回错误。
pub fn layout(
    node_count: usize,
    links: &mut [SLink],
    o: SankeyOptions,
) -> Result<Vec<SNode>, String> {
    let mut nodes: Vec<SNode> = vec![SNode::default(); node_count];
    for (i, l) in links.iter().enumerate() {
        nodes[l.source].source_links.push(i);
        nodes[l.target].target_links.push(i);
    }
    // 节点值。
    for n in &mut nodes {
        let out: f64 = n.source_links.iter().map(|&l| links[l].value).sum();
        let inn: f64 = n.target_links.iter().map(|&l| links[l].value).sum();
        n.value = out.max(inn);
    }
    // 深度与高度（逐层传播，层数超过节点数说明有环）。
    let propagate = |nodes: &mut Vec<SNode>, forward: bool| -> Result<(), String> {
        let n = nodes.len();
        let mut current: Vec<usize> = (0..n).collect();
        let mut x = 0;
        while !current.is_empty() {
            let mut next: Vec<usize> = Vec::new();
            let mut seen = vec![false; n];
            for &i in &current {
                if forward {
                    nodes[i].depth = x;
                } else {
                    nodes[i].height = x;
                }
                let edges = if forward {
                    &nodes[i].source_links
                } else {
                    &nodes[i].target_links
                };
                for &l in edges {
                    let j = if forward {
                        links[l].target
                    } else {
                        links[l].source
                    };
                    if !seen[j] {
                        seen[j] = true;
                        next.push(j);
                    }
                }
            }
            x += 1;
            if x > n {
                return Err("桑基图的边成环".into());
            }
            current = next;
        }
        Ok(())
    };
    propagate(&mut nodes, true)?;
    propagate(&mut nodes, false)?;
    // 分列。
    let x = nodes.iter().map(|n| n.depth).max().map_or(0, |d| d + 1);
    let kx = if x > 1 {
        (1.0 - o.node_width) / (x - 1) as f64
    } else {
        0.0
    };
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); x.max(1)];
    for i in 0..nodes.len() {
        let col = match o.align {
            Align::Left => nodes[i].depth as f64,
            Align::Right => (x as f64) - 1.0 - nodes[i].height as f64,
            Align::Justify => {
                if nodes[i].source_links.is_empty() {
                    x as f64 - 1.0
                } else {
                    nodes[i].depth as f64
                }
            }
            Align::Center => {
                if !nodes[i].target_links.is_empty() {
                    nodes[i].depth as f64
                } else if !nodes[i].source_links.is_empty() {
                    nodes[i]
                        .source_links
                        .iter()
                        .map(|&l| nodes[links[l].target].depth)
                        .min()
                        .map_or(0.0, |d| d as f64 - 1.0)
                } else {
                    0.0
                }
            }
        };
        let layer = (col.floor().max(0.0) as usize).min(x.saturating_sub(1));
        nodes[i].layer = layer;
        nodes[i].x0 = layer as f64 * kx;
        nodes[i].x1 = nodes[i].x0 + o.node_width;
        columns[layer].push(i);
    }
    let max_len = columns.iter().map(Vec::len).max().unwrap_or(1);
    let py = if max_len > 1 {
        o.node_padding.min(1.0 / (max_len - 1) as f64)
    } else {
        o.node_padding
    };
    let mut s = Sankey { nodes, links, py };
    s.initialize_breadths(&columns);
    for i in 0..o.iterations {
        let alpha = 0.99f64.powi(i as i32);
        let beta = (1.0 - alpha).max((i + 1) as f64 / o.iterations as f64);
        s.relax_right_to_left(&mut columns, alpha, beta);
        s.relax_left_to_right(&mut columns, alpha, beta);
    }
    s.compute_link_breadths();
    Ok(s.nodes)
}

struct Sankey<'a> {
    nodes: Vec<SNode>,
    links: &'a mut [SLink],
    py: f64,
}

impl Sankey<'_> {
    fn initialize_breadths(&mut self, columns: &[Vec<usize>]) {
        let ky = columns
            .iter()
            .map(|c| {
                let sum: f64 = c.iter().map(|&i| self.nodes[i].value).sum();
                (1.0 - (c.len() as f64 - 1.0) * self.py) / sum
            })
            .filter(|v| !v.is_nan())
            .fold(f64::INFINITY, f64::min);
        let ky = if ky.is_finite() { ky } else { 0.0 };
        for col in columns {
            let mut y = 0.0;
            for &i in col {
                let n = &mut self.nodes[i];
                n.y0 = y;
                n.y1 = y + n.value * ky;
                y = n.y1 + self.py;
                for &l in &self.nodes[i].source_links.clone() {
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let gap = (1.0 - y + self.py) / (col.len() + 1) as f64;
            for (k, &i) in col.iter().enumerate() {
                self.nodes[i].y0 += gap * (k + 1) as f64;
                self.nodes[i].y1 += gap * (k + 1) as f64;
            }
            self.reorder_links(col);
        }
    }

    fn by_breadth(&self, a: usize, b: usize) -> Ordering {
        self.nodes[a].y0.total_cmp(&self.nodes[b].y0)
    }

    fn reorder_links(&mut self, col: &[usize]) {
        for &i in col {
            self.sort_node_links(i);
        }
    }

    /// 出边按目标的 y 排、入边按源的 y 排（d3 `ascendingTargetBreadth` / `ascendingSourceBreadth`）。
    fn sort_node_links(&mut self, i: usize) {
        let mut out = std::mem::take(&mut self.nodes[i].source_links);
        out.sort_by(|&a, &b| {
            self.by_breadth(self.links[a].target, self.links[b].target)
                .then(a.cmp(&b))
        });
        self.nodes[i].source_links = out;
        let mut inn = std::mem::take(&mut self.nodes[i].target_links);
        inn.sort_by(|&a, &b| {
            self.by_breadth(self.links[a].source, self.links[b].source)
                .then(a.cmp(&b))
        });
        self.nodes[i].target_links = inn;
    }

    /// d3 `reorderNodeLinks`：节点移动后，重排相邻节点的边。
    fn reorder_node_links(&mut self, i: usize) {
        let sources: Vec<usize> = self.nodes[i]
            .target_links
            .iter()
            .map(|&l| self.links[l].source)
            .collect();
        for s in sources {
            let mut out = std::mem::take(&mut self.nodes[s].source_links);
            out.sort_by(|&a, &b| {
                self.by_breadth(self.links[a].target, self.links[b].target)
                    .then(a.cmp(&b))
            });
            self.nodes[s].source_links = out;
        }
        let targets: Vec<usize> = self.nodes[i]
            .source_links
            .iter()
            .map(|&l| self.links[l].target)
            .collect();
        for t in targets {
            let mut inn = std::mem::take(&mut self.nodes[t].target_links);
            inn.sort_by(|&a, &b| {
                self.by_breadth(self.links[a].source, self.links[b].source)
                    .then(a.cmp(&b))
            });
            self.nodes[t].target_links = inn;
        }
    }

    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        let mut y = s.y0 - (s.source_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.source_links {
            if self.links[l].target == target {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[target].target_links {
            if self.links[l].source == source {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        let mut y = t.y0 - (t.target_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.target_links {
            if self.links[l].source == source {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[source].source_links {
            if self.links[l].target == target {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    #[allow(clippy::needless_range_loop)]
    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for c in 1..columns.len() {
            for &target in &columns[c] {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[target].target_links {
                    let source = self.links[l].source;
                    let v = self.links[l].value
                        * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.target_top(source, target) * v;
                    w += v;
                }
                if w.is_nan() || w <= 0.0 {
                    continue;
                }
                let dy = (y / w - self.nodes[target].y0) * alpha;
                self.nodes[target].y0 += dy;
                self.nodes[target].y1 += dy;
                self.reorder_node_links(target);
            }
            let mut col = std::mem::take(&mut columns[c]);
            col.sort_by(|&a, &b| self.by_breadth(a, b));
            if !col.is_empty() {
                self.resolve_collisions(&col, beta);
            }
            columns[c] = col;
        }
    }

    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for c in (0..columns.len().saturating_sub(1)).rev() {
            for &source in &columns[c] {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[source].source_links {
                    let target = self.links[l].target;
                    let v = self.links[l].value
                        * (self.nodes[target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.source_top(source, target) * v;
                    w += v;
                }
                if w.is_nan() || w <= 0.0 {
                    continue;
                }
                let dy = (y / w - self.nodes[source].y0) * alpha;
                self.nodes[source].y0 += dy;
                self.nodes[source].y1 += dy;
                self.reorder_node_links(source);
            }
            let mut col = std::mem::take(&mut columns[c]);
            col.sort_by(|&a, &b| self.by_breadth(a, b));
            if !col.is_empty() {
                self.resolve_collisions(&col, beta);
            }
            columns[c] = col;
        }
    }

    fn resolve_collisions(&mut self, col: &[usize], alpha: f64) {
        let i = col.len() >> 1;
        let subject = col[i];
        let (y0, y1) = (self.nodes[subject].y0, self.nodes[subject].y1);
        self.collide_bottom_to_top(col, y0 - self.py, i as isize - 1, alpha);
        self.collide_top_to_bottom(col, y1 + self.py, i + 1, alpha);
        self.collide_bottom_to_top(col, 1.0, col.len() as isize - 1, alpha);
        self.collide_top_to_bottom(col, 0.0, 0, alpha);
    }

    fn collide_top_to_bottom(&mut self, col: &[usize], mut y: f64, start: usize, alpha: f64) {
        for &i in col.iter().skip(start) {
            let n = &mut self.nodes[i];
            let dy = (y - n.y0) * alpha;
            if dy > 1e-6 {
                n.y0 += dy;
                n.y1 += dy;
            }
            y = n.y1 + self.py;
        }
    }

    fn collide_bottom_to_top(&mut self, col: &[usize], mut y: f64, start: isize, alpha: f64) {
        let mut i = start;
        while i >= 0 {
            let n = &mut self.nodes[col[i as usize]];
            let dy = (n.y1 - y) * alpha;
            if dy > 1e-6 {
                n.y0 -= dy;
                n.y1 -= dy;
            }
            y = n.y0 - self.py;
            i -= 1;
        }
    }

    fn compute_link_breadths(&mut self) {
        for i in 0..self.nodes.len() {
            let mut y0 = self.nodes[i].y0;
            let mut y1 = y0;
            for &l in &self.nodes[i].source_links {
                self.links[l].y0 = y0 + self.links[l].width / 2.0;
                y0 += self.links[l].width;
            }
            for &l in &self.nodes[i].target_links {
                self.links[l].y1 = y1 + self.links[l].width / 2.0;
                y1 += self.links[l].width;
            }
        }
    }
}
