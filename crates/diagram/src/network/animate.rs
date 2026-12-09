//! 节点-边图的动画几何：元素 id、边流动、节点循环动效与过渡配置从 [`Network`] 放进 [`Geometry`]。
//!
//! Role 下标就是模型下标（`Role::Node(i)` ↔ `net.nodes[i]`），前端已经滤掉隐藏 / 无效的元素，所以 id 表与
//! 图元的 Role 一一对应。字符格几何里的长度、速度按这一档的每列像素换算到格（[`crate::motion`]）。
//!
//! 示例：两个节点 `a`、`b`，一条 `ant-line` 边 -> `keys.nodes = ["a", "b"]`、`keys.edges = ["a-b"]`、
//! `flows = [(0, Flow { dash: [10, 10], speed: 40 })]`（字符格每列 8px 时 `dash [1, 1]`、`speed 5`）。

use super::Network;
use crate::motion::{flow_cells, pulse_cells};
use std::sync::Arc;
use vizshape::geom::{Geometry, Keys};

/// 把动画放进几何。`px_per_col` 是字符格每列的像素（GUI 几何传 `None`，长度保持像素）。
///
/// 示例：`animate(&mut geom, &net, None)` -> `geom.keys.nodes.len() == net.nodes.len()`、`geom.motion == net.motion`。
pub(super) fn animate(geom: &mut Geometry, net: &Network, px_per_col: Option<f64>) {
    let key = |s: &str| Arc::<str>::from(s);
    geom.keys = Keys {
        nodes: net.nodes.iter().map(|n| key(&n.id)).collect(),
        edges: net.edges.iter().map(|e| key(&e.id)).collect(),
        clusters: net.combos.iter().map(|c| key(&c.id)).collect(),
    };
    geom.flows = net
        .edges
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let f = e.flow?;
            Some((i, px_per_col.map_or(f, |p| flow_cells(f, p))))
        })
        .collect();
    geom.pulses = net
        .nodes
        .iter()
        .enumerate()
        .flat_map(|(i, n)| {
            n.pulses
                .iter()
                .map(move |&p| (i, px_per_col.map_or(p, |c| pulse_cells(p, c))))
        })
        .collect();
    geom.motion = net.motion.clone();
}
