//! `changes [--ns NS] [--m M] [--n N] [--state open|landed|all]`: one line per change with its
//! kind, M and K, state and time in it, node, unread mail and marks (无人认领 / 停摆), then the
//! marks of the M rows involved (停摆, 有在途变更没人做, 疑似空转).
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_cli::StateFilter;
use crate::nmk_ledger::AgentRole;
use crate::nmk_read::{Flight, flight, serial};
use serde_json::json;
use std::collections::BTreeSet;

/// The filters of one `changes` call, e.g. {m: Some("m1"), state: All}.
pub(super) struct Filter<'a> {
    /// `--ns NS`.
    pub ns: Option<&'a str>,
    /// `--m M`.
    pub m: Option<&'a str>,
    /// `--n N`.
    pub n: Option<&'a str>,
    /// `--state`.
    pub state: StateFilter,
}

/// Run `changes`. Example: n1 `changes --n n1` -> "变更 · n1 请求的及 m1 的 · 在途 2\nc1 开发
/// m1/k13 开发中 · …".
pub(super) fn run(view: &View, filter: Filter) -> Handled {
    let ledger = view.ledger;
    if let Some(m) = filter.m {
        view.agent(m, AgentRole::M).map_err(refuse)?;
    }
    if let Some(n) = filter.n {
        view.agent(n, AgentRole::N).map_err(refuse)?;
    }
    // An M or N names its NS; else the --ns one or the caller's.
    let ns = match (filter.ns, filter.m.or(filter.n)) {
        (None, Some(_)) => None,
        (named, _) => Some(view.ns(named).map_err(refuse)?),
    };
    let bound: Vec<&str> = filter.n.map(|n| ledger.bound_ms(n)).unwrap_or_default();
    let mut flights: Vec<Flight> = ledger
        .changes
        .iter()
        .filter(|(_, change)| ns.as_deref().is_none_or(|ns| change.ns == ns))
        .filter(|(_, change)| filter.m.is_none_or(|m| change.m == m))
        .filter(|(_, change)| {
            filter
                .n
                .is_none_or(|n| change.source == n || bound.contains(&change.m.as_str()))
        })
        .filter(|(_, change)| {
            filter
                .state
                .passes(change.is_open(), change.landed_at.is_some())
        })
        .map(|(id, change)| flight(ledger, id, change))
        .collect();
    flights.sort_by_key(|flight| serial(&flight.change));
    let ms: BTreeSet<&str> = flights.iter().map(|flight| flight.m.as_str()).collect();
    let rows: Vec<_> = view
        .m_rows(ns.as_deref())
        .into_iter()
        .filter(|row| ms.contains(row.id.as_str()) || filter.m == Some(row.id.as_str()))
        .collect();
    let stalled = |m: &str| rows.iter().any(|row| row.id == m && row.stall);
    let scope = match (filter.m, filter.n, &ns) {
        (Some(m), _, _) => format!("{m} 的"),
        (None, Some(n), _) => format!("{n} 请求的及 {} 的", bound.join("、")),
        (None, None, Some(ns)) => format!("NS {}", view.ns_label(ns)),
        (None, None, None) => "全部".to_owned(),
    };
    let state = match filter.state {
        StateFilter::Open => "在途",
        StateFilter::Landed => "已合入",
        StateFilter::All => "全部",
    };
    let mut text = format!("变更 · {scope} · {state} {}", flights.len());
    for one in &flights {
        text.push_str(&format!("\n{}", fmt::flight(view, one, stalled(&one.m))));
    }
    for row in &rows {
        for mark in fmt::marks(row) {
            text.push_str(&format!("\n{}：{mark}", row.id));
        }
    }
    if flights.is_empty() && filter.state == StateFilter::Open {
        text.push_str("\n（没有在途变更；`--state all` 看已合入和已取消的）");
    }
    Ok(Out {
        text,
        json: json!({"changes": flights, "m": rows}),
    })
}
