//! 组件在绘图区四周的排布（G2 `layout.ts` 的 `groupComponents` / `computePadding` / `placeComponents`）：
//! 同组组件合成一个单元、组内长度分配、单元沿主方向由内向外叠放、组内沿交叉方向排开与对齐，
//! 以及组件厚度的公式。
//!
//! 组件本身（种类、样式、文字）归图表；这里只接收量好的数（厚度、长度、间距、order、组名），
//! 按后端原生类型计算（[`Scalar`]），与迁移前 egui 的 `f32` 手写代码逐位相同。

use crate::Scalar;
use crate::legend::Justify;

/// 一个排布单元：同组的组件（或单独一个组件）。
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// 成员（调用方组件表里的序号，保持出现顺序）。
    pub members: Vec<usize>,
    /// 单元的 order：成员 order 的最大值（G2：组按最大 order 参与排序）。
    pub order: f64,
}

/// 按组名合成单元：`key(i)` 为 `Some` 且与某个已有单元第一个成员的组名相同就并进去，否则自成一个单元。
/// 单元按第一个成员出现的顺序排列（调用方需要时再按 order 排序）。
///
/// 例：成员 `[0, 1, 2]`，组名 `[Some("legend"), None, Some("legend")]`，order `[1, 2, 3]`
/// -> `[Group { members: [0, 2], order: 3 }, Group { members: [1], order: 2 }]`
pub fn units<K: PartialEq>(
    members: &[usize],
    key: impl Fn(usize) -> Option<K>,
    order: impl Fn(usize) -> f64,
) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for &i in members {
        let k = key(i);
        match out
            .iter_mut()
            .find(|g| k.is_some() && key(g.members[0]) == k)
        {
            Some(g) => {
                g.members.push(i);
                g.order = g.order.max(order(i));
            }
            None => out.push(Group {
                members: vec![i],
                order: order(i),
            }),
        }
    }
    out
}

/// G2 groupComponents 的长度分配：组内已有长度之和放得下交叉长度 `cross` 时，没有长度的成员均分剩余长度，
/// 返回每个成员的长度；放不下时返回 `None`（整组拆成独立组件）。
///
/// 例：`fill(&[Some(100.0), None, None], 300.0) -> Some([Some(100.0), Some(100.0), Some(100.0)])`；
/// `fill(&[Some(200.0), Some(200.0)], 300.0) -> None`
pub fn fill<S: Scalar>(lengths: &[Option<S>], cross: S) -> Option<Vec<Option<S>>> {
    // 用 `Sum`（与迁移前的 `.sum::<f32>()` 同一个起始值）。
    let total: S = lengths.iter().filter_map(|l| *l).sum();
    if total > cross {
        return None;
    }
    let empty = lengths.iter().filter(|l| l.is_none()).count();
    if empty == 0 {
        return Some(lengths.to_vec());
    }
    let each = (cross - total) / S::from_count(empty);
    Some(lengths.iter().map(|l| Some(l.unwrap_or(each))).collect())
}

/// 单元的厚度与外侧间距：成员厚度的最大值、成员 crossPadding 的最大值（从 0 起取最大）。
///
/// 例：`thickness([(24.0, 8.0), (40.0, 0.0)]) -> (40.0, 8.0)`
pub fn thickness<S: Scalar>(members: impl IntoIterator<Item = (S, S)>) -> (S, S) {
    members
        .into_iter()
        .fold((S::zero(), S::zero()), |(s, c), (size, cp)| {
            (s.max_of(size), c.max_of(cp))
        })
}

/// 单元沿主方向由内向外叠放：每个单元是（厚度，外侧间距），从 `start`（内侧边）开始。
/// 正向（下边、右边）：单元起点 = 当前位置 + 间距；反向（上边、左边）：起点 = 当前位置 − 厚度 − 间距。
/// 返回每个单元的主方向起点。
///
/// 例：`stack(100.0, &[(20.0, 4.0), (10.0, 0.0)], false) -> [104.0, 124.0]`；
/// `stack(100.0, &[(20.0, 4.0)], true) -> [76.0]`
pub fn stack<S: Scalar>(start: S, units: &[(S, S)], reverse: bool) -> Vec<S> {
    let mut at = start;
    units
        .iter()
        .map(|&(size, cp)| {
            let main = if reverse {
                at - size - cp
            } else {
                at + cp
            };
            // 迁移前是 `at += (size + cp) * ±1.0`：乘 −1 是精确取负，`a + (−b)` 与 `a − b` 逐位相同。
            at = if reverse {
                at - (size + cp)
            } else {
                at + (size + cp)
            };
            main
        })
        .collect()
}

/// 组内成员沿交叉方向依次排开：每个成员是（长度，与下一个成员的间距）；没有长度的成员占
/// `avail / 成员数`。整组按 `justify` 在 `avail` 里对齐（不夹到 0：放不下时可以负偏移，与 G2 一致）。
/// 返回每个成员的（起点，长度）。
///
/// 例：`spread(0.0, 100.0, &[(Some(30.0), 10.0), (None, 0.0)], Justify::Start) -> [(0.0, 30.0), (40.0, 50.0)]`
pub fn spread<S: Scalar>(
    start: S,
    avail: S,
    members: &[(Option<S>, S)],
    justify: Justify,
) -> Vec<(S, S)> {
    let n = members.len();
    let step = avail / S::from_count(n);
    // 每个成员占的长度连同它后面的间距（最后一个不加间距）。
    let lens: Vec<S> = members
        .iter()
        .enumerate()
        .map(|(k, &(len, gap))| len.unwrap_or(step) + if k + 1 == n { S::zero() } else { gap })
        .collect();
    let diff = avail - lens.iter().copied().sum::<S>();
    let mut at = start + justify.offset(diff);
    let mut out = Vec::with_capacity(n);
    for (k, &(_, gap)) in members.iter().enumerate() {
        let gap = if k + 1 == n { S::zero() } else { gap };
        out.push((at, lens[k] - gap));
        at = at + lens[k];
    }
    out
}

/// slider 与连续图例的厚度：轨道（色带）与手柄图标 2.4 倍中较大的（G2 手柄上下各伸出一截）。
///
/// 例：`handle_thickness(16.0, 10.0) -> 24.0`；`handle_thickness(12.0, 12.0 / 1.8)` -> 约 16.0
pub fn handle_thickness(track: f32, handle: f32) -> f32 {
    track.max(handle * 2.4)
}
