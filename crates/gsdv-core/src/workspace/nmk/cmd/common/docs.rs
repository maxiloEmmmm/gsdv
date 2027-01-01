//! `docs [NODE] [--ns NS] [--all]`: the document tree ([`crate::nmk_tree`]), unfinished nodes
//! unless `--all`, each with the M it belongs to (own assignment or inherited from the nearest
//! assigned ancestor), its open changes and what is in flight under it. NODE shows its subtree;
//! `--ns` keeps the nodes of that NS ([`Row::of_ns`]). What the user took off tab N and what no NS
//! claimed show only with `--all`, marked, or when NODE is one of them.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_tree::{Row, rows, visible};
use serde_json::json;

/// Run `docs`. Example: no flags -> "文档 · 未完成（--all 看全部）\nshop · 归 m1\n  shop#p1「导出」
/// · 归 m1（继承自 shop）· 下有在途 1\n    …".
pub(super) fn run(view: &View, node: Option<&str>, ns: Option<&str>, all: bool) -> Handled {
    if !view.loaded {
        return Err(refuse(
            "the document tree is not loaded yet (gsdv is still reading the specs); try again in a few seconds",
        ));
    }
    let ns = ns.map(|ns| view.ns(Some(ns))).transpose().map_err(refuse)?;
    let rows = rows(view.requirements, view.ledger, view.graph);
    let root = match node {
        Some(node) => Some(find(&rows, node).map_err(refuse)?),
        None => None,
    };
    let in_root = |at: usize| {
        root.is_none_or(|root| {
            let mut up = Some(at);
            while let Some(row) = up {
                if row == root {
                    return true;
                }
                up = rows[row].parent;
            }
            false
        })
    };
    let in_ns = |row: &Row| ns.as_deref().is_none_or(|ns| row.of_ns(ns));
    let off = |row: &Row| {
        let list = ns.as_deref().or(row.ns.as_deref());
        list.map_or(!row.unlisted.is_empty(), |ns| row.unlisted_from(ns))
    };
    let hidden = |row: &Row| off(row) || row.ns.is_none() && row.flights.is_empty();
    let hide = !all && root.is_none_or(|root| !hidden(&rows[root]));
    // M whose unclaimed changes are stalled (停摆), so their lines say so.
    let stalled: Vec<String> = view
        .m_rows(None)
        .into_iter()
        .filter(|row| row.stall)
        .map(|row| row.id)
        .collect();
    let shown = visible(&rows, |row| {
        (all || row.unfinished()) && in_ns(row) && !(hide && hidden(row))
    });
    let mut text = format!(
        "文档 · {}{}",
        if all {
            "全部"
        } else {
            "未完成（--all 看全部）"
        },
        ns.as_deref()
            .map_or(String::new(), |ns| format!(" · NS {}", view.ns_label(ns)))
    );
    let depth0 = root.map_or(0, |root| rows[root].depth);
    let mut listed = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        if !shown[at] || !in_root(at) {
            continue;
        }
        let indent = "  ".repeat(row.depth.saturating_sub(depth0));
        text.push_str(&format!("\n{indent}{}", line(row)));
        if off(row) {
            text.push_str(" · 已从 N 列表移除");
        } else if row.ns.is_none() {
            text.push_str(" · 没人认领");
        }
        for flight in &row.flights {
            text.push_str(&format!(
                "\n{indent}  {}",
                fmt::flight(view, flight, stalled.contains(&flight.m))
            ));
        }
        listed.push(row);
    }
    if listed.is_empty() {
        text.push_str("\n（没有）");
    }
    let lists = view.ledger.unlisted.iter();
    let removed: Vec<&str> = lists
        .filter(|(one, _)| root.is_none() && ns.as_ref().is_none_or(|ns| ns == *one))
        .flat_map(|(_, tops)| tops.iter().map(String::as_str))
        .collect();
    if !removed.is_empty() {
        text.push_str(&format!(
            "\n已从 N 列表移除：{}（`relist` 放回）",
            removed.join("、")
        ));
    }
    Ok(Out {
        text,
        json: json!({"rows": listed, "removed": removed}),
    })
}

/// The row whose spec ID is `node`, or ends with "#node" / "/node" when that is unique.
/// Example: "a1b2c3" -> the row of "shop#p1/t1/a1b2c3"; "zz" -> Err.
pub(super) fn find(rows: &[Row], node: &str) -> Result<usize, String> {
    let own = |row: &Row| !row.reference;
    if let Some(at) = rows.iter().position(|row| own(row) && row.node == node) {
        return Ok(at);
    }
    let matches: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            own(row)
                && (row.node.ends_with(&format!("#{node}"))
                    || row.node.ends_with(&format!("/{node}")))
        })
        .map(|(at, _)| at)
        .collect();
    match matches.as_slice() {
        [at] => Ok(*at),
        [] => Err(format!(
            "no document node {node:?}; `docs --all` lists them"
        )),
        _ => Err(format!(
            "{node:?} names several nodes: {}",
            matches
                .iter()
                .map(|at| rows[*at].node.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// One node in words: ID, title, owner M, tick and what is under it. Example: "shop#p1/t1
/// 「按钮」· 归 m2（继承自 shop#p1）· 下有在途 1 · 待确认 1".
fn line(row: &Row) -> String {
    let mut line = if row.reference {
        format!("↗ {}", row.node)
    } else {
        row.node.clone()
    };
    if row.title != row.node {
        line.push_str(&format!("「{}」", row.title));
    }
    match &row.owner {
        Some(owner) if owner.inherited => {
            line.push_str(&format!(" · 归 {}（继承自 {}）", owner.m, owner.at));
        }
        Some(owner) => line.push_str(&format!(" · 归 {}", owner.m)),
        None => line.push_str(" · 未指定 M"),
    }
    if let Some(route) = &row.route {
        line.push_str(&format!(" · 待指定 M（{route}）"));
    }
    if row.completed {
        line.push_str(" · ✓");
    } else if !row.active {
        line.push_str(match (row.no_case, row.no_joint_case) {
            (true, _) => " · 未激活（缺验收 case）",
            (_, true) => " · 未激活（缺联合验收的 case）",
            _ => " · 未激活",
        });
    }
    if let Some(joint) = &row.joint {
        line.push_str(&format!(" · {}", joint.words()));
    }
    if row.in_flight_below > 0 {
        line.push_str(&format!(" · 下有在途 {}", row.in_flight_below));
    }
    if row.questions > 0 {
        line.push_str(&format!(" · 待确认 {}", row.questions));
    }
    line
}
