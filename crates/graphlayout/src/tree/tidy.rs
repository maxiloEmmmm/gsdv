//! 紧凑树（`compact-box`）：@antv/hierarchy `non-layered-tidy.ts`，即 van der Ploeg 的
//! "Drawing Non-layered Tidy Trees in Linear Time"——节点高度不同也不分层，子树按轮廓贴紧，O(n)。
//!
//! 原版是递归的；这里 `firstWalk` 改成后序、`secondWalk` 改成先序的迭代：`firstWalk(t)` 里每处理
//! 第 i 个子节点前只要求它的子树已经算完，而 `separate` 只改 `t` 的子节点与它们子树的极端节点，
//! 所以先把所有子节点算完、再按顺序逐个分开，结果相同。

use super::hierarchy::Hier;

/// 包装后的节点（字段名同原版）。
#[derive(Debug, Clone, Default)]
struct W {
    /// 沿"宽"方向的尺寸（横向布局时是节点高）。
    w: f64,
    /// 沿"层"方向的尺寸。
    h: f64,
    /// 层方向的坐标（盒子起点）。
    y: f64,
    /// 结果坐标。
    x: f64,
    /// 子节点（`W` 下标）。
    c: Vec<usize>,
    /// 初步坐标。
    prelim: f64,
    /// 子树的修正量。
    modv: f64,
    /// 均匀分配间距的位移。
    shift: f64,
    /// 均匀分配间距的变化量。
    change: f64,
    /// 左线程。
    tl: Option<usize>,
    /// 右线程。
    tr: Option<usize>,
    /// 最左的极端节点。
    el: Option<usize>,
    /// 最右的极端节点。
    er: Option<usize>,
    /// 最左极端节点的修正量和。
    msel: f64,
    /// 最右极端节点的修正量和。
    mser: f64,
}

/// 下沿（层方向的结束坐标）。
fn bottom(ws: &[W], t: usize) -> f64 {
    ws[t].y + ws[t].h
}

/// 紧凑树布局（`horizontal` 时层沿 x 展开）。示例：根带两个 32×32 的叶子、横向 -> 叶子同在根的右边一层，
/// 上下贴着（间距由盒子里的 vgap 给出）。
pub(crate) fn tidy(h: &mut Hier, root: usize, horizontal: bool) {
    // 分层（原版 `layer`）：根在 0，层方向的坐标 = 祖先盒子在层方向的尺寸之和。
    let pre = h.preorder(root);
    if horizontal {
        h.nodes[root].x = 0.0;
    } else {
        h.nodes[root].y = 0.0;
    }
    for &v in &pre {
        let d = if horizontal {
            h.nodes[v].x + h.nodes[v].width
        } else {
            h.nodes[v].y + h.nodes[v].height
        };
        let kids = h.nodes[v].children.clone();
        for c in kids {
            if horizontal {
                h.nodes[c].x = d;
            } else {
                h.nodes[c].y = d;
            }
        }
    }
    // 建包装树（W 下标 = 先序位置）。
    let mut idx = vec![usize::MAX; h.nodes.len()];
    for (k, &v) in pre.iter().enumerate() {
        idx[v] = k;
    }
    let mut ws: Vec<W> = pre
        .iter()
        .map(|&v| {
            let n = &h.nodes[v];
            let (w, hh, y) = if horizontal {
                (n.height, n.width, n.x)
            } else {
                (n.width, n.height, n.y)
            };
            W {
                w,
                h: hh,
                y,
                c: n.children.iter().map(|&c| idx[c]).collect(),
                ..W::default()
            }
        })
        .collect();
    // firstWalk：后序。
    for t in (0..ws.len()).rev() {
        // 先序位置的逆序也是"子节点先于父节点"（子节点的先序位置都大于父节点）。
        first_walk(&mut ws, t);
    }
    // secondWalk：先序（父节点先算，`addChildSpacing` 再改子节点的修正量）。
    let mut stack = vec![(0usize, 0.0f64)];
    while let Some((t, modsum)) = stack.pop() {
        let modsum = modsum + ws[t].modv;
        ws[t].x = ws[t].prelim + modsum;
        add_child_spacing(&mut ws, t);
        for &c in ws[t].c.iter().rev() {
            stack.push((c, modsum));
        }
    }
    // 写回并平移到最小值为 0（`normalize`）。
    let mut min = f64::INFINITY;
    for (k, &v) in pre.iter().enumerate() {
        if horizontal {
            h.nodes[v].y = ws[k].x;
        } else {
            h.nodes[v].x = ws[k].x;
        }
        min = min.min(ws[k].x);
    }
    if min.is_finite() {
        for &v in &pre {
            if horizontal {
                h.nodes[v].y -= min;
            } else {
                h.nodes[v].x -= min;
            }
        }
    }
}

/// 原版 `firstWalk` 的单个节点（子节点都已算完）。
fn first_walk(ws: &mut [W], t: usize) {
    if ws[t].c.is_empty() {
        set_extremes(ws, t);
        return;
    }
    let c0 = ws[t].c[0];
    let el0 = ws[c0].el.unwrap_or(c0);
    // IYL 链表用栈表示：栈顶是表头，`nxt` 是下面一个。
    let mut iyl: Vec<(f64, usize)> = Vec::new();
    update_iyl(&mut iyl, bottom(ws, el0), 0);
    for i in 1..ws[t].c.len() {
        let ci = ws[t].c[i];
        let min = bottom(ws, ws[ci].er.unwrap_or(ci));
        separate(ws, t, i, &iyl);
        update_iyl(&mut iyl, min, i);
    }
    position_root(ws, t);
    set_extremes(ws, t);
}

/// 叶子的极端节点是自己；内部节点取第一个 / 最后一个子节点的。
fn set_extremes(ws: &mut [W], t: usize) {
    if ws[t].c.is_empty() {
        ws[t].el = Some(t);
        ws[t].er = Some(t);
        ws[t].msel = 0.0;
        ws[t].mser = 0.0;
    } else {
        let (a, b) = (ws[t].c[0], *ws[t].c.last().unwrap_or(&t));
        ws[t].el = ws[a].el;
        ws[t].msel = ws[a].msel;
        ws[t].er = ws[b].er;
        ws[t].mser = ws[b].mser;
    }
}

/// 把第 i 个子树推到与左边的兄弟子树不重叠。
fn separate(ws: &mut [W], t: usize, i: usize, iyl: &[(f64, usize)]) {
    let mut cur = iyl.len().checked_sub(1);
    let mut sr = Some(ws[t].c[i - 1]);
    let mut mssr = sr.map_or(0.0, |s| ws[s].modv);
    let mut cl = Some(ws[t].c[i]);
    let mut mscl = cl.map_or(0.0, |c| ws[c].modv);
    // 轮廓线的步数不超过节点数；上限防病态输入（线程成环）下死循环。
    let mut guard = 4 * ws.len() + 16;
    while let (Some(s), Some(c)) = (sr, cl) {
        guard -= 1;
        if guard == 0 {
            break;
        }
        if let Some(k) = cur
            && bottom(ws, s) > iyl[k].0
        {
            cur = k.checked_sub(1);
        }
        let dist = mssr + ws[s].prelim + ws[s].w - (mscl + ws[c].prelim);
        if dist > 0.0 {
            mscl += dist;
            if let Some(k) = cur {
                move_subtree(ws, t, i, iyl[k].1, dist);
            }
        }
        let (sy, cy) = (bottom(ws, s), bottom(ws, c));
        if sy <= cy {
            sr = next_right(ws, s);
            if let Some(s) = sr {
                mssr += ws[s].modv;
            }
        }
        if sy >= cy {
            cl = next_left(ws, c);
            if let Some(c) = cl {
                mscl += ws[c].modv;
            }
        }
    }
    match (sr, cl) {
        (None, Some(c)) => set_left_thread(ws, t, i, c, mscl),
        (Some(s), None) => set_right_thread(ws, t, i, s, mssr),
        _ => {}
    }
}

/// 第 i 个子树整体右移 `dist`，并把间距分给中间的兄弟。
fn move_subtree(ws: &mut [W], t: usize, i: usize, si: usize, dist: f64) {
    let ci = ws[t].c[i];
    ws[ci].modv += dist;
    ws[ci].msel += dist;
    ws[ci].mser += dist;
    if si != i - 1 {
        let nr = (i - si) as f64;
        let s1 = ws[t].c[si + 1];
        ws[s1].shift += dist / nr;
        ws[ci].shift -= dist / nr;
        ws[ci].change -= dist - dist / nr;
    }
}

/// 左轮廓的下一个节点。
fn next_left(ws: &[W], t: usize) -> Option<usize> {
    if ws[t].c.is_empty() {
        ws[t].tl
    } else {
        Some(ws[t].c[0])
    }
}

/// 右轮廓的下一个节点。
fn next_right(ws: &[W], t: usize) -> Option<usize> {
    match ws[t].c.last() {
        None => ws[t].tr,
        Some(&c) => Some(c),
    }
}

/// 左边的子树更浅：把第一个子树最左的极端节点线程接到 `cl`。
fn set_left_thread(ws: &mut [W], t: usize, i: usize, cl: usize, modsumcl: f64) {
    let c0 = ws[t].c[0];
    let ci = ws[t].c[i];
    let Some(li) = ws[c0].el else { return };
    ws[li].tl = Some(cl);
    let diff = modsumcl - ws[cl].modv - ws[c0].msel;
    ws[li].modv += diff;
    ws[li].prelim -= diff;
    ws[c0].el = ws[ci].el;
    ws[c0].msel = ws[ci].msel;
}

/// 右边的子树更浅：把第 i 个子树最右的极端节点线程接到 `sr`。
fn set_right_thread(ws: &mut [W], t: usize, i: usize, sr: usize, modsumsr: f64) {
    let ci = ws[t].c[i];
    let cp = ws[t].c[i - 1];
    let Some(ri) = ws[ci].er else { return };
    ws[ri].tr = Some(sr);
    let diff = modsumsr - ws[sr].modv - ws[ci].mser;
    ws[ri].modv += diff;
    ws[ri].prelim -= diff;
    ws[ci].er = ws[cp].er;
    ws[ci].mser = ws[cp].mser;
}

/// 父节点放在第一个与最后一个子节点的中间。
fn position_root(ws: &mut [W], t: usize) {
    let (a, b) = (ws[t].c[0], *ws[t].c.last().unwrap_or(&t));
    ws[t].prelim =
        (ws[a].prelim + ws[a].modv + ws[b].modv + ws[b].prelim + ws[b].w) / 2.0 - ws[t].w / 2.0;
}

/// 把累计的 shift / change 加到子节点的修正量上。
fn add_child_spacing(ws: &mut [W], t: usize) {
    let (mut d, mut delta) = (0.0, 0.0);
    for k in 0..ws[t].c.len() {
        let c = ws[t].c[k];
        d += ws[c].shift;
        delta += d + ws[c].change;
        ws[c].modv += delta;
    }
}

/// IYL 链表的 `updateIYL`：弹出被 `low` 盖住的表头，再压入 `(low, index)`。
fn update_iyl(iyl: &mut Vec<(f64, usize)>, low: f64, index: usize) {
    while let Some(&(l, _)) = iyl.last() {
        if low >= l {
            iyl.pop();
        } else {
            break;
        }
    }
    iyl.push((low, index));
}
