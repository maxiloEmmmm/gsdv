//! 层级布局：移植 d3-hierarchy v3（hierarchy、stratify、sum/count/sort、treemap 各切分方法、
//! pack、tree、cluster）。版权归 Mike Bostock（ISC 许可）；G2 通过 `@antv/vendor/d3-hierarchy` 使用同一实现。

use crate::opts::Opt;
use graphlayout::rng::{Lcg, SEED};
use std::cmp::Ordering;
use std::collections::HashMap;

/// 层级节点。
#[derive(Debug, Clone, Default)]
pub struct Node {
    /// 原始数据（对象，去掉了 `children`）；stratify 补出的中间节点为 `Null`。
    pub data: Opt,
    /// 父节点。
    pub parent: Option<usize>,
    /// 子节点（按顺序）。
    pub children: Vec<usize>,
    /// 深度（根为 0）。
    pub depth: usize,
    /// 高度（叶子为 0）。
    pub height: usize,
    /// 汇总值（`sum` / `count`）。
    pub value: f64,
    /// 从根到本节点的名字路径。
    pub path: Vec<String>,
    /// 矩形（treemap）。
    pub x0: f64,
    /// 矩形（treemap）。
    pub y0: f64,
    /// 矩形（treemap）。
    pub x1: f64,
    /// 矩形（treemap）。
    pub y1: f64,
    /// 圆心或节点位置（pack / tree）。
    pub x: f64,
    /// 圆心或节点位置（pack / tree）。
    pub y: f64,
    /// 半径（pack）。
    pub r: f64,
}

impl Node {
    /// 名字：数据里的 `name`，没有时取路径最后一段。
    pub fn name(&self) -> String {
        match self.data.get("name") {
            Opt::Str(s) => s.to_string(),
            Opt::Num(n) => crate::format::shortest(*n),
            _ => self.path.last().cloned().unwrap_or_default(),
        }
    }
}

/// 一棵树（节点存放在数组里，`nodes[root]` 为根）。
#[derive(Debug, Clone, Default)]
pub struct Tree {
    /// 节点。
    pub nodes: Vec<Node>,
    /// 根。
    pub root: usize,
}

/// 去掉 `children` 的数据对象。
fn strip_children(data: &Opt, key: &str) -> Opt {
    match data {
        Opt::Obj(o) => {
            let mut out = Opt::obj();
            for (k, v) in o.iter() {
                if k != key {
                    out.obj_mut().set(k, v.clone());
                }
            }
            out
        }
        other => other.clone(),
    }
}

/// stratify 的路径规范化：去掉末尾单个 `/`，补前导 `/`。
fn normalize_path(path: &str) -> String {
    let mut p = path.to_string();
    if p.ends_with('/') && !p.ends_with("//") {
        p.pop();
    }
    if p.starts_with('/') {
        p
    } else {
        format!("/{p}")
    }
}

/// 父路径："/a/b" → "/a"，"/a" → "/"，"/" → ""。
fn parent_path(path: &str) -> String {
    if path.len() < 2 {
        return String::new();
    }
    match path[1..].rfind('/') {
        Some(i) if i > 0 => path[..i + 1].to_string(),
        _ => "/".to_string(),
    }
}

impl Tree {
    /// d3 `hierarchy(data)`：从嵌套对象（`children` 数组）构造。
    pub fn from_nested(data: &Opt) -> Tree {
        let mut tree = Tree::default();
        let mut stack: Vec<(Opt, Option<usize>)> = vec![(data.clone(), None)];
        while let Some((d, parent)) = stack.pop() {
            let id = tree.nodes.len();
            let depth = parent.map_or(0, |p| tree.nodes[p].depth + 1);
            tree.nodes.push(Node {
                data: strip_children(&d, "children"),
                parent,
                depth,
                ..Node::default()
            });
            if let Some(p) = parent {
                tree.nodes[p].children.push(id);
            }
            for c in d.get("children").arr().iter().rev() {
                stack.push((c.clone(), Some(id)));
            }
        }
        tree.finish_paths();
        tree.compute_heights();
        tree
    }

    /// d3 `stratify().path(...)`：每行一个节点，`paths[i]` 为第 i 行的路径（`a/b/c`），缺失的祖先自动补出。
    pub fn stratify_paths(rows: &[Opt], paths: &[String]) -> Result<Tree, String> {
        let mut ids: Vec<String> = paths.iter().map(|p| normalize_path(p)).collect();
        let mut datas: Vec<Opt> = rows.to_vec();
        let mut parents: Vec<String> = ids.iter().map(|p| parent_path(p)).collect();
        let mut known: std::collections::HashSet<String> = ids.iter().cloned().collect();
        known.insert(String::new());
        let mut i = 0;
        while i < parents.len() {
            let p = parents[i].clone();
            if !known.contains(&p) {
                known.insert(p.clone());
                parents.push(parent_path(&p));
                ids.push(p);
                datas.push(Opt::Null);
            }
            i += 1;
        }
        let parent_ids: Vec<Option<String>> = parents
            .into_iter()
            .map(|p| (!p.is_empty()).then_some(p))
            .collect();
        let mut tree = Tree::build(datas, &ids, &parent_ids, true)?;
        // 补出的根只有一个孩子时去掉（d3：只在需要时引入根）。
        while tree.nodes[tree.root].data.is_null() && tree.nodes[tree.root].children.len() == 1 {
            let child = tree.nodes[tree.root].children[0];
            tree.nodes[child].parent = None;
            tree.root = child;
        }
        tree.reindex();
        Ok(tree)
    }

    /// d3 `stratify()`：按 `id` / `parentId` 字段构造。
    pub fn stratify_ids(rows: &[Opt], id: &str, parent_id: &str) -> Result<Tree, String> {
        let key = |o: &Opt| -> Option<String> {
            match o {
                Opt::Str(s) if !s.is_empty() => Some(s.to_string()),
                Opt::Num(n) => Some(crate::format::shortest(*n)),
                _ => None,
            }
        };
        let ids: Vec<String> = rows
            .iter()
            .map(|r| key(r.get(id)).unwrap_or_default())
            .collect();
        let parents: Vec<Option<String>> = rows.iter().map(|r| key(r.get(parent_id))).collect();
        let mut tree = Tree::build(rows.to_vec(), &ids, &parents, false)?;
        tree.reindex();
        Ok(tree)
    }

    fn build(
        datas: Vec<Opt>,
        ids: &[String],
        parents: &[Option<String>],
        by_path: bool,
    ) -> Result<Tree, String> {
        let mut by_id: HashMap<&str, usize> = HashMap::new();
        for (i, id) in ids.iter().enumerate() {
            if !id.is_empty() && by_id.insert(id.as_str(), i).is_some() {
                return Err(format!("stratify：节点 id 重复 {id}"));
            }
        }
        let mut tree = Tree {
            nodes: datas
                .into_iter()
                .map(|d| Node {
                    data: d,
                    ..Node::default()
                })
                .collect(),
            root: usize::MAX,
        };
        for (i, p) in parents.iter().enumerate() {
            match p {
                Some(p) => {
                    let parent = *by_id
                        .get(p.as_str())
                        .ok_or_else(|| format!("stratify：找不到父节点 {p}"))?;
                    tree.nodes[i].parent = Some(parent);
                    tree.nodes[parent].children.push(i);
                }
                None => {
                    if tree.root != usize::MAX {
                        return Err("stratify：有多个根节点".into());
                    }
                    tree.root = i;
                }
            }
        }
        if tree.root == usize::MAX {
            return Err("stratify：没有根节点".into());
        }
        // 按路径构造时，路径名取路径最后一段（G2 `addArrayDataPath`）；按 id 构造时没有名字才用 id。
        for (i, id) in ids.iter().enumerate() {
            let last = id.rsplit('/').next().unwrap_or(id);
            if by_path || tree.nodes[i].data.get("name").is_null() {
                tree.nodes[i].path = vec![last.to_string()];
            }
        }
        Ok(tree)
    }

    /// 只保留从根可达的节点并重排为前序，重算深度、路径、高度。
    fn reindex(&mut self) {
        let order = self.pre_order();
        let mut map = vec![usize::MAX; self.nodes.len()];
        for (new, &old) in order.iter().enumerate() {
            map[old] = new;
        }
        let mut nodes: Vec<Node> = order
            .iter()
            .map(|&old| std::mem::take(&mut self.nodes[old]))
            .collect();
        for n in &mut nodes {
            n.parent = n.parent.map(|p| map[p]).filter(|&p| p != usize::MAX);
            for c in &mut n.children {
                *c = map[*c];
            }
        }
        nodes[0].parent = None;
        self.nodes = nodes;
        self.root = 0;
        for i in 0..self.nodes.len() {
            self.nodes[i].depth = self.nodes[i].parent.map_or(0, |p| self.nodes[p].depth + 1);
        }
        self.finish_paths();
        self.compute_heights();
    }

    /// 路径：父路径加自己的名字（G2 treemap 的 `path`）。已有路径段（stratify）优先，否则取数据的 name。
    fn finish_paths(&mut self) {
        for i in self.pre_order() {
            let own = match (self.nodes[i].path.last(), self.nodes[i].data.get("name")) {
                (Some(p), _) => p.clone(),
                (None, Opt::Str(s)) => s.to_string(),
                (None, Opt::Num(n)) => crate::format::shortest(*n),
                _ => String::new(),
            };
            let mut path = self.nodes[i]
                .parent
                .map(|p| self.nodes[p].path.clone())
                .unwrap_or_default();
            path.push(own);
            self.nodes[i].path = path;
        }
    }

    fn compute_heights(&mut self) {
        for i in self.post_order() {
            let h = self.nodes[i]
                .children
                .iter()
                .map(|&c| self.nodes[c].height + 1)
                .max()
                .unwrap_or(0);
            self.nodes[i].height = h;
        }
    }

    /// 前序（d3 `eachBefore`）。
    pub fn pre_order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root];
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.nodes[n].children.iter().rev());
        }
        out
    }

    /// 后序（d3 `eachAfter`）。
    pub fn post_order(&self) -> Vec<usize> {
        let mut out = self.pre_order_right_first();
        out.reverse();
        out
    }

    fn pre_order_right_first(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root];
        while let Some(n) = stack.pop() {
            out.push(n);
            stack.extend(self.nodes[n].children.iter());
        }
        out
    }

    /// 广度优先（d3 `each` / `descendants`）。
    pub fn breadth_first(&self) -> Vec<usize> {
        let mut out = vec![self.root];
        let mut i = 0;
        while i < out.len() {
            let n = out[i];
            out.extend(self.nodes[n].children.iter());
            i += 1;
        }
        out
    }

    /// d3 `sum`：自身值加所有子孙值。
    pub fn sum(&mut self, value: impl Fn(&Node) -> f64) {
        for i in self.post_order() {
            let own = value(&self.nodes[i]);
            let own = if own.is_finite() { own } else { 0.0 };
            let s: f64 = self.nodes[i]
                .children
                .iter()
                .map(|&c| self.nodes[c].value)
                .sum();
            self.nodes[i].value = own + s;
        }
    }

    /// d3 `count`：叶子数。
    pub fn count(&mut self) {
        for i in self.post_order() {
            let s: f64 = self.nodes[i]
                .children
                .iter()
                .map(|&c| self.nodes[c].value)
                .sum();
            self.nodes[i].value = if self.nodes[i].children.is_empty() {
                1.0
            } else {
                s
            };
        }
    }

    /// d3 `sort`：对每个节点的子节点做稳定排序。
    pub fn sort_by(&mut self, cmp: impl Fn(&Node, &Node) -> Ordering) {
        for i in 0..self.nodes.len() {
            let mut children = std::mem::take(&mut self.nodes[i].children);
            children.sort_by(|&a, &b| cmp(&self.nodes[a], &self.nodes[b]));
            self.nodes[i].children = children;
        }
    }

    /// 所有父子连线（d3 `links`），按广度优先顺序。
    pub fn links(&self) -> Vec<(usize, usize)> {
        self.breadth_first()
            .into_iter()
            .filter_map(|n| self.nodes[n].parent.map(|p| (p, n)))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// treemap
// ---------------------------------------------------------------------------

/// treemap 的切分方法（d3 `treemapSquarify` 等）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tile {
    /// 近似正方形，参数为目标宽高比（默认黄金比）。
    Squarify(f64),
    /// 二分（按值平衡）。
    Binary,
    /// 横向切分。
    Dice,
    /// 纵向切分。
    Slice,
    /// 奇数层纵切、偶数层横切。
    SliceDice,
}

impl Tile {
    /// 由 G2 名字解析。
    pub fn parse(name: &str, ratio: f64) -> Tile {
        match name {
            "treemapBinary" | "binary" => Tile::Binary,
            "treemapDice" | "dice" => Tile::Dice,
            "treemapSlice" | "slice" => Tile::Slice,
            "treemapSliceDice" | "sliceDice" => Tile::SliceDice,
            _ => Tile::Squarify(if ratio > 1.0 { ratio } else { 1.0 }),
        }
    }
}

/// treemap 的留白（与 d3 一致，单位同 `size`）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Padding {
    /// 兄弟之间。
    pub inner: f64,
    /// 上。
    pub top: f64,
    /// 右。
    pub right: f64,
    /// 下。
    pub bottom: f64,
    /// 左。
    pub left: f64,
}

/// 黄金比（squarify 默认目标比）。
pub const PHI: f64 = 1.618_033_988_749_895;

fn dice(t: &mut Tree, children: &[usize], value: f64, x0: f64, y0: f64, x1: f64, y1: f64) {
    let k = if value != 0.0 { (x1 - x0) / value } else { 0.0 };
    let mut x = x0;
    for &c in children {
        let n = &mut t.nodes[c];
        n.y0 = y0;
        n.y1 = y1;
        n.x0 = x;
        x += n.value * k;
        n.x1 = x;
    }
}

fn slice(t: &mut Tree, children: &[usize], value: f64, x0: f64, y0: f64, x1: f64, y1: f64) {
    let k = if value != 0.0 { (y1 - y0) / value } else { 0.0 };
    let mut y = y0;
    for &c in children {
        let n = &mut t.nodes[c];
        n.x0 = x0;
        n.x1 = x1;
        n.y0 = y;
        y += n.value * k;
        n.y1 = y;
    }
}

fn squarify(t: &mut Tree, parent: usize, ratio: f64, mut x0: f64, mut y0: f64, x1: f64, y1: f64) {
    let nodes = t.nodes[parent].children.clone();
    let n = nodes.len();
    let mut value = t.nodes[parent].value;
    let (mut i0, mut i1) = (0, 0);
    while i0 < n {
        let (dx, dy) = (x1 - x0, y1 - y0);
        // 找下一个非空节点。
        let mut sum_value;
        loop {
            sum_value = t.nodes[nodes[i1]].value;
            i1 += 1;
            if sum_value != 0.0 || i1 >= n {
                break;
            }
        }
        let (mut min_value, mut max_value) = (sum_value, sum_value);
        let alpha = (dy / dx).max(dx / dy) / (value * ratio);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = (max_value / beta).max(beta / min_value);
        // 只要宽高比不变差就继续往这一行里加。
        while i1 < n {
            let node_value = t.nodes[nodes[i1]].value;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = (max_value / beta).max(beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let row = &nodes[i0..i1];
        if dx < dy {
            let y = if value != 0.0 {
                y0 + dy * sum_value / value
            } else {
                y1
            };
            dice(t, row, sum_value, x0, y0, x1, y);
            if value != 0.0 {
                y0 = y;
            }
        } else {
            let x = if value != 0.0 {
                x0 + dx * sum_value / value
            } else {
                x1
            };
            slice(t, row, sum_value, x0, y0, x, y1);
            if value != 0.0 {
                x0 = x;
            }
        }
        value -= sum_value;
        i0 = i1;
    }
}

fn binary(t: &mut Tree, parent: usize, x0: f64, y0: f64, x1: f64, y1: f64) {
    let nodes = t.nodes[parent].children.clone();
    let n = nodes.len();
    let mut sums = vec![0.0; n + 1];
    for i in 0..n {
        sums[i + 1] = sums[i] + t.nodes[nodes[i]].value;
    }
    #[allow(clippy::too_many_arguments)]
    fn part(
        t: &mut Tree,
        nodes: &[usize],
        sums: &[f64],
        i: usize,
        j: usize,
        value: f64,
        r: (f64, f64, f64, f64),
    ) {
        let (x0, y0, x1, y1) = r;
        if i + 1 >= j {
            let node = &mut t.nodes[nodes[i]];
            (node.x0, node.y0, node.x1, node.y1) = (x0, y0, x1, y1);
            return;
        }
        let value_offset = sums[i];
        let value_target = value / 2.0 + value_offset;
        let (mut k, mut hi) = (i + 1, j - 1);
        while k < hi {
            let mid = (k + hi) >> 1;
            if sums[mid] < value_target {
                k = mid + 1;
            } else {
                hi = mid;
            }
        }
        if value_target - sums[k - 1] < sums[k] - value_target && i + 1 < k {
            k -= 1;
        }
        let value_left = sums[k] - value_offset;
        let value_right = value - value_left;
        if x1 - x0 > y1 - y0 {
            let xk = if value != 0.0 {
                (x0 * value_right + x1 * value_left) / value
            } else {
                x1
            };
            part(t, nodes, sums, i, k, value_left, (x0, y0, xk, y1));
            part(t, nodes, sums, k, j, value_right, (xk, y0, x1, y1));
        } else {
            let yk = if value != 0.0 {
                (y0 * value_right + y1 * value_left) / value
            } else {
                y1
            };
            part(t, nodes, sums, i, k, value_left, (x0, y0, x1, yk));
            part(t, nodes, sums, k, j, value_right, (x0, yk, x1, y1));
        }
    }
    if n > 0 {
        let value = t.nodes[parent].value;
        part(t, &nodes, &sums, 0, n, value, (x0, y0, x1, y1));
    }
}

impl Tree {
    /// d3 `treemap()`：在 `size` 内按 `tile` 切分，结果写入每个节点的 x0..y1。
    pub fn treemap(&mut self, tile: Tile, size: (f64, f64), padding: Padding, round: bool) {
        let root = self.root;
        let r = &mut self.nodes[root];
        (r.x0, r.y0, r.x1, r.y1) = (0.0, 0.0, size.0, size.1);
        let mut stack = vec![0.0; self.nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 2];
        for i in self.pre_order() {
            let depth = self.nodes[i].depth;
            let p = stack[depth];
            let n = &mut self.nodes[i];
            let (mut x0, mut y0, mut x1, mut y1) = (n.x0 + p, n.y0 + p, n.x1 - p, n.y1 - p);
            if x1 < x0 {
                x0 = (x0 + x1) / 2.0;
                x1 = x0;
            }
            if y1 < y0 {
                y0 = (y0 + y1) / 2.0;
                y1 = y0;
            }
            (n.x0, n.y0, n.x1, n.y1) = (x0, y0, x1, y1);
            if !n.children.is_empty() {
                let p = padding.inner / 2.0;
                stack[depth + 1] = p;
                x0 += padding.left - p;
                y0 += padding.top - p;
                x1 -= padding.right - p;
                y1 -= padding.bottom - p;
                if x1 < x0 {
                    x0 = (x0 + x1) / 2.0;
                    x1 = x0;
                }
                if y1 < y0 {
                    y0 = (y0 + y1) / 2.0;
                    y1 = y0;
                }
                let children = self.nodes[i].children.clone();
                let value = self.nodes[i].value;
                match tile {
                    Tile::Squarify(ratio) => squarify(self, i, ratio, x0, y0, x1, y1),
                    Tile::Binary => binary(self, i, x0, y0, x1, y1),
                    Tile::Dice => dice(self, &children, value, x0, y0, x1, y1),
                    Tile::Slice => slice(self, &children, value, x0, y0, x1, y1),
                    Tile::SliceDice => {
                        if depth % 2 == 1 {
                            slice(self, &children, value, x0, y0, x1, y1)
                        } else {
                            dice(self, &children, value, x0, y0, x1, y1)
                        }
                    }
                }
            }
        }
        if round {
            for n in &mut self.nodes {
                n.x0 = n.x0.round();
                n.y0 = n.y0.round();
                n.x1 = n.x1.round();
                n.y1 = n.y1.round();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// pack
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Circle {
    x: f64,
    y: f64,
    r: f64,
}

fn place(b: Circle, a: Circle, c: &mut Circle) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let d2 = dx * dx + dy * dy;
    if d2 != 0.0 {
        let a2 = (a.r + c.r).powi(2);
        let b2 = (b.r + c.r).powi(2);
        if a2 > b2 {
            let x = (d2 + b2 - a2) / (2.0 * d2);
            let y = (b2 / d2 - x * x).max(0.0).sqrt();
            c.x = b.x - x * dx - y * dy;
            c.y = b.y - x * dy + y * dx;
        } else {
            let x = (d2 + a2 - b2) / (2.0 * d2);
            let y = (a2 / d2 - x * x).max(0.0).sqrt();
            c.x = a.x + x * dx - y * dy;
            c.y = a.y + x * dy + y * dx;
        }
    } else {
        c.x = a.x + c.r;
        c.y = a.y;
    }
}

fn intersects(a: Circle, b: Circle) -> bool {
    let dr = a.r + b.r - 1e-6;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    dr > 0.0 && dr * dr > dx * dx + dy * dy
}

/// 把兄弟圆紧密排列（d3 `packSiblingsRandom`，前沿链算法），返回外接圆半径；圆心移到原点附近。
fn pack_siblings(circles: &mut [Circle], random: &mut Lcg) -> f64 {
    let n = circles.len();
    if n == 0 {
        return 0.0;
    }
    circles[0].x = 0.0;
    circles[0].y = 0.0;
    if n == 1 {
        return circles[0].r;
    }
    circles[0].x = -circles[1].r;
    circles[1].x = circles[0].r;
    circles[1].y = 0.0;
    if n == 2 {
        return circles[0].r + circles[1].r;
    }
    let (c0, c1) = (circles[0], circles[1]);
    place(c1, c0, &mut circles[2]);
    // 前沿链：双向循环链表（下标）。
    let mut next = vec![usize::MAX; n];
    let mut prev = vec![usize::MAX; n];
    let (mut a, mut b) = (0usize, 1usize);
    next[0] = 1;
    prev[1] = 0;
    next[1] = 2;
    prev[2] = 1;
    next[2] = 0;
    prev[0] = 2;
    let score = |circles: &[Circle], next: &[usize], node: usize| -> f64 {
        let (a, b) = (circles[node], circles[next[node]]);
        let ab = a.r + b.r;
        let dx = (a.x * b.r + b.x * a.r) / ab;
        let dy = (a.y * b.r + b.y * a.r) / ab;
        dx * dx + dy * dy
    };
    let mut i = 3;
    'pack: while i < n {
        let (ca, cb) = (circles[a], circles[b]);
        place(ca, cb, &mut circles[i]);
        let c = i;
        // 在前沿链上找最近的相交圆。
        let (mut j, mut k) = (next[b], prev[a]);
        let (mut sj, mut sk) = (circles[b].r, circles[a].r);
        loop {
            if sj <= sk {
                if intersects(circles[j], circles[c]) {
                    b = j;
                    next[a] = b;
                    prev[b] = a;
                    continue 'pack;
                }
                sj += circles[j].r;
                j = next[j];
            } else {
                if intersects(circles[k], circles[c]) {
                    a = k;
                    next[a] = b;
                    prev[b] = a;
                    continue 'pack;
                }
                sk += circles[k].r;
                k = prev[k];
            }
            if j == next[k] {
                break;
            }
        }
        // 插入 c 到 a、b 之间。
        prev[c] = a;
        next[c] = b;
        next[a] = c;
        prev[b] = c;
        b = c;
        // 找离质心最近的一对。
        let mut aa = score(circles, &next, a);
        let mut cur = next[c];
        while cur != b {
            let ca = score(circles, &next, cur);
            if ca < aa {
                a = cur;
                aa = ca;
            }
            cur = next[cur];
        }
        b = next[a];
        i += 1;
    }
    // 前沿链的外接圆。
    let mut chain = vec![circles[b]];
    let mut cur = next[b];
    while cur != b {
        chain.push(circles[cur]);
        cur = next[cur];
    }
    let e = pack_enclose(chain, random);
    for c in circles.iter_mut() {
        c.x -= e.x;
        c.y -= e.y;
    }
    e.r
}

fn encloses_not(a: Circle, b: Circle) -> bool {
    let dr = a.r - b.r;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    dr < 0.0 || dr * dr < dx * dx + dy * dy
}

fn encloses_weak(a: Circle, b: Circle) -> bool {
    let dr = a.r - b.r + a.r.max(b.r).max(1.0) * 1e-9;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    dr > 0.0 && dr * dr > dx * dx + dy * dy
}

fn encloses_weak_all(a: Circle, set: &[Circle]) -> bool {
    set.iter().all(|&b| encloses_weak(a, b))
}

fn enclose2(a: Circle, b: Circle) -> Circle {
    let (x21, y21, r21) = (b.x - a.x, b.y - a.y, b.r - a.r);
    let l = (x21 * x21 + y21 * y21).sqrt();
    Circle {
        x: (a.x + b.x + x21 / l * r21) / 2.0,
        y: (a.y + b.y + y21 / l * r21) / 2.0,
        r: (l + a.r + b.r) / 2.0,
    }
}

fn enclose3(a: Circle, b: Circle, c: Circle) -> Circle {
    let (x1, y1, r1) = (a.x, a.y, a.r);
    let (x2, y2, r2) = (b.x, b.y, b.r);
    let (x3, y3, r3) = (c.x, c.y, c.r);
    let (a2, a3, b2, b3) = (x1 - x2, x1 - x3, y1 - y2, y1 - y3);
    let (c2, c3) = (r2 - r1, r3 - r1);
    let d1 = x1 * x1 + y1 * y1 - r1 * r1;
    let d2 = d1 - x2 * x2 - y2 * y2 + r2 * r2;
    let d3 = d1 - x3 * x3 - y3 * y3 + r3 * r3;
    let ab = a3 * b2 - a2 * b3;
    let xa = (b2 * d3 - b3 * d2) / (ab * 2.0) - x1;
    let xb = (b3 * c2 - b2 * c3) / ab;
    let ya = (a3 * d2 - a2 * d3) / (ab * 2.0) - y1;
    let yb = (a2 * c3 - a3 * c2) / ab;
    let qa = xb * xb + yb * yb - 1.0;
    let qb = 2.0 * (r1 + xa * xb + ya * yb);
    let qc = xa * xa + ya * ya - r1 * r1;
    let r = -(if qa.abs() > 1e-6 {
        (qb + (qb * qb - 4.0 * qa * qc).sqrt()) / (2.0 * qa)
    } else {
        qc / qb
    });
    Circle {
        x: x1 + xa + xb * r,
        y: y1 + ya + yb * r,
        r,
    }
}

fn enclose_basis(set: &[Circle]) -> Circle {
    match set.len() {
        1 => set[0],
        2 => enclose2(set[0], set[1]),
        _ => enclose3(set[0], set[1], set[2]),
    }
}

fn extend_basis(set: &[Circle], p: Circle) -> Vec<Circle> {
    if encloses_weak_all(p, set) {
        return vec![p];
    }
    for &bi in set {
        if encloses_not(p, bi) && encloses_weak_all(enclose2(bi, p), set) {
            return vec![bi, p];
        }
    }
    for i in 0..set.len().saturating_sub(1) {
        for j in i + 1..set.len() {
            let (bi, bj) = (set[i], set[j]);
            if encloses_not(enclose2(bi, bj), p)
                && encloses_not(enclose2(bi, p), bj)
                && encloses_not(enclose2(bj, p), bi)
                && encloses_weak_all(enclose3(bi, bj, p), set)
            {
                return vec![bi, bj, p];
            }
        }
    }
    // 数值退化：退回到只含 p 的基。
    vec![p]
}

/// 最小外接圆（d3 `packEncloseRandom`，Welzl 随机增量）。
fn pack_enclose(mut circles: Vec<Circle>, random: &mut Lcg) -> Circle {
    // d3 的 shuffle。
    let mut m = circles.len();
    while m > 0 {
        let i = (random.next_f64() * m as f64) as usize;
        m -= 1;
        circles.swap(m, i);
    }
    let n = circles.len();
    let mut basis: Vec<Circle> = Vec::new();
    let mut e: Option<Circle> = None;
    let mut i = 0;
    let mut guard = 0usize;
    while i < n {
        let p = circles[i];
        if e.is_some_and(|e| encloses_weak(e, p)) {
            i += 1;
        } else {
            basis = extend_basis(&basis, p);
            e = Some(enclose_basis(&basis));
            i = 0;
            guard += 1;
            if guard > n * n + 64 {
                break;
            }
        }
    }
    e.unwrap_or(Circle {
        x: 0.0,
        y: 0.0,
        r: 0.0,
    })
}

impl Tree {
    /// d3 `pack()`：叶子半径为 `sqrt(value)`，逐层紧密排列后整体缩放到 `size`（圆心在中心）。
    pub fn pack(&mut self, size: (f64, f64), padding: f64) {
        let mut random = Lcg::new(SEED);
        let root = self.root;
        self.nodes[root].x = size.0 / 2.0;
        self.nodes[root].y = size.1 / 2.0;
        for n in &mut self.nodes {
            if n.children.is_empty() {
                n.r = n.value.max(0.0).sqrt();
            }
        }
        let post = self.post_order();
        self.pack_children(&post, 0.0, 1.0, &mut random);
        let k0 = self.nodes[root].r / size.0.min(size.1);
        self.pack_children(&post, padding, k0, &mut random);
        let k = size.0.min(size.1) / (2.0 * self.nodes[root].r);
        for i in self.pre_order() {
            self.nodes[i].r *= k;
            if let Some(p) = self.nodes[i].parent {
                let (px, py) = (self.nodes[p].x, self.nodes[p].y);
                self.nodes[i].x = px + k * self.nodes[i].x;
                self.nodes[i].y = py + k * self.nodes[i].y;
            }
        }
    }

    fn pack_children(&mut self, post: &[usize], padding: f64, k: f64, random: &mut Lcg) {
        for &i in post {
            let children = self.nodes[i].children.clone();
            if children.is_empty() {
                continue;
            }
            let r = padding * k;
            let mut circles: Vec<Circle> = children
                .iter()
                .map(|&c| Circle {
                    x: self.nodes[c].x,
                    y: self.nodes[c].y,
                    r: self.nodes[c].r + r,
                })
                .collect();
            let e = pack_siblings(&mut circles, random);
            for (&c, circle) in children.iter().zip(&circles) {
                let n = &mut self.nodes[c];
                n.x = circle.x;
                n.y = circle.y;
                n.r = circle.r - r;
            }
            self.nodes[i].r = e + r;
        }
    }
}

// ---------------------------------------------------------------------------
// tree（Reingold-Tilford / Buchheim）与 cluster
// ---------------------------------------------------------------------------

fn separation(t: &Tree, a: usize, b: usize) -> f64 {
    if t.nodes[a].parent == t.nodes[b].parent {
        1.0
    } else {
        2.0
    }
}

/// Buchheim 算法的工作节点；下标 0 是虚拟的"根的父节点"，其余为 `tree 节点 + 1`。
#[derive(Clone)]
struct Walk {
    parent: usize,
    children: Vec<usize>,
    big_a: Option<usize>,
    a: usize,
    z: f64,
    m: f64,
    c: f64,
    s: f64,
    t: Option<usize>,
    i: usize,
}

impl Tree {
    /// d3 `tree().size([1, 1])`：整齐树布局，x 为横向位置、y 为深度，都在 [0,1]。
    pub fn tidy(&mut self) {
        let n = self.nodes.len();
        let mut w: Vec<Walk> = (0..=n)
            .map(|k| Walk {
                parent: 0,
                children: Vec::new(),
                big_a: None,
                a: k,
                z: 0.0,
                m: 0.0,
                c: 0.0,
                s: 0.0,
                t: None,
                i: 0,
            })
            .collect();
        for (k, node) in self.nodes.iter().enumerate() {
            w[k + 1].children = node.children.iter().map(|&c| c + 1).collect();
            for (i, &c) in node.children.iter().enumerate() {
                w[c + 1].parent = k + 1;
                w[c + 1].i = i;
            }
        }
        let root = self.root + 1;
        w[0].children = vec![root];
        w[root].parent = 0;
        w[root].i = 0;
        let orig = |k: usize| k - 1;
        let next_left = |w: &[Walk], v: usize| w[v].children.first().copied().or(w[v].t);
        let next_right = |w: &[Walk], v: usize| w[v].children.last().copied().or(w[v].t);
        // 第一遍（后序）。
        for v in self.post_order().into_iter().map(|k| k + 1) {
            let parent = w[v].parent;
            let siblings = w[parent].children.clone();
            let left_sibling = (w[v].i > 0).then(|| siblings[w[v].i - 1]);
            if !w[v].children.is_empty() {
                // executeShifts
                let (mut shift, mut change) = (0.0, 0.0);
                for &c in w[v].children.clone().iter().rev() {
                    w[c].z += shift;
                    w[c].m += shift;
                    change += w[c].c;
                    shift += w[c].s + change;
                }
                let first = w[v].children[0];
                let last = *w[v].children.last().expect("非空");
                let midpoint = (w[first].z + w[last].z) / 2.0;
                if let Some(lw) = left_sibling {
                    w[v].z = w[lw].z + separation(self, orig(v), orig(lw));
                    w[v].m = w[v].z - midpoint;
                } else {
                    w[v].z = midpoint;
                }
            } else if let Some(lw) = left_sibling {
                w[v].z = w[lw].z + separation(self, orig(v), orig(lw));
            }
            let default_ancestor = w[parent].big_a.unwrap_or(siblings[0]);
            // apportion
            let mut ancestor = default_ancestor;
            if let Some(lw) = left_sibling {
                let (mut vip, mut vop, mut vim) = (v, v, lw);
                let mut vom = w[parent].children[0];
                let (mut sip, mut sop, mut sim, mut som) = (w[vip].m, w[vop].m, w[vim].m, w[vom].m);
                loop {
                    let (nr, nl) = (next_right(&w, vim), next_left(&w, vip));
                    let (Some(nr), Some(nl)) = (nr, nl) else {
                        // 保存循环结束时的 vim / vip，用于下方的线程设置。
                        let vim_end = nr;
                        let vip_end = nl;
                        if let Some(vim_e) = vim_end
                            && next_right(&w, vop).is_none()
                        {
                            w[vop].t = Some(vim_e);
                            w[vop].m += sim - sop;
                        }
                        if let Some(vip_e) = vip_end
                            && next_left(&w, vom).is_none()
                        {
                            w[vom].t = Some(vip_e);
                            w[vom].m += sip - som;
                            ancestor = v;
                        }
                        break;
                    };
                    vim = nr;
                    vip = nl;
                    vom = next_left(&w, vom).unwrap_or(vom);
                    vop = next_right(&w, vop).unwrap_or(vop);
                    w[vop].a = v;
                    let shift =
                        w[vim].z + sim - w[vip].z - sip + separation(self, orig(vim), orig(vip));
                    if shift > 0.0 {
                        let wm = if w[w[vim].a].parent == w[v].parent {
                            w[vim].a
                        } else {
                            ancestor
                        };
                        // moveSubtree(wm, v, shift)
                        let change = shift / (w[v].i as f64 - w[wm].i as f64);
                        w[v].c -= change;
                        w[v].s += shift;
                        w[wm].c += change;
                        w[v].z += shift;
                        w[v].m += shift;
                        sip += shift;
                        sop += shift;
                    }
                    sim += w[vim].m;
                    sip += w[vip].m;
                    som += w[vom].m;
                    sop += w[vop].m;
                }
            }
            w[parent].big_a = Some(ancestor);
        }
        w[0].m = -w[root].z;
        // 第二遍（前序）：累加修正量。
        for v in self.pre_order().into_iter().map(|k| k + 1) {
            let p = w[v].parent;
            self.nodes[orig(v)].x = w[v].z + w[p].m;
            w[v].m += w[p].m;
        }
        // 缩放到 [0,1]。
        let (mut left, mut right, mut bottom) = (self.root, self.root, self.root);
        for i in self.pre_order() {
            if self.nodes[i].x < self.nodes[left].x {
                left = i;
            }
            if self.nodes[i].x > self.nodes[right].x {
                right = i;
            }
            if self.nodes[i].depth > self.nodes[bottom].depth {
                bottom = i;
            }
        }
        let s = if left == right {
            1.0
        } else {
            separation(self, left, right) / 2.0
        };
        let tx = s - self.nodes[left].x;
        let kx = 1.0 / (self.nodes[right].x + s + tx);
        let ky = 1.0 / (self.nodes[bottom].depth.max(1) as f64);
        for node in &mut self.nodes {
            node.x = (node.x + tx) * kx;
            node.y = node.depth as f64 * ky;
        }
    }

    /// d3 `cluster().size([1, 1])`：树状图（叶子对齐在同一层）。
    pub fn cluster(&mut self) {
        let mut previous: Option<usize> = None;
        let mut x = 0.0;
        for i in self.post_order() {
            let children = self.nodes[i].children.clone();
            if children.is_empty() {
                if let Some(p) = previous {
                    x += separation(self, i, p);
                }
                self.nodes[i].x = x;
                self.nodes[i].y = 0.0;
                previous = Some(i);
            } else {
                let mean =
                    children.iter().map(|&c| self.nodes[c].x).sum::<f64>() / children.len() as f64;
                let max_y = children
                    .iter()
                    .map(|&c| self.nodes[c].y)
                    .fold(0.0, f64::max);
                self.nodes[i].x = mean;
                self.nodes[i].y = 1.0 + max_y;
            }
        }
        let leaf = |t: &Tree, first: bool| {
            let mut n = t.root;
            while let Some(&c) = if first {
                t.nodes[n].children.first()
            } else {
                t.nodes[n].children.last()
            } {
                n = c;
            }
            n
        };
        let (left, right) = (leaf(self, true), leaf(self, false));
        let x0 = self.nodes[left].x - separation(self, left, right) / 2.0;
        let x1 = self.nodes[right].x + separation(self, right, left) / 2.0;
        let root_y = self.nodes[self.root].y;
        for node in &mut self.nodes {
            node.x = (node.x - x0) / (x1 - x0);
            node.y = 1.0 - if root_y != 0.0 { node.y / root_y } else { 1.0 };
        }
    }
}
