//! The M row every NMK read shows: its process, its declared K, its unread mail, each open
//! change with its state, and the marks of docs/nmk-v2.md §11 — 停摆 (stall), 有在途变更没人做
//! (idle with unclaimed work), 疑似空转 (suspected spin), 没连上 (no session registered), a
//! missing git identity and a target branch behind its remote. Marks only; nobody is told or
//! stopped.
use super::{Behind, Marks, change_state};
use crate::data::WorkspaceActivity;
use crate::nmk_ledger::{AgentRole, Change, Ledger};
use crate::nmk_progress::ChangeState;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// What gsdv knows of an agent's process at read time (runtime state, not the ledger), e.g.
/// {running: true, activity: Idle, spinning: true}.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Live {
    /// A process runs for it (or its PTY is opening).
    pub running: bool,
    /// What it does by its own reports, e.g. Idle; Unknown when not running.
    pub activity: WorkspaceActivity,
    /// An M marked 疑似空转 by the spin breaker ([`crate::nmk_turn_loop`]): turns in a row that
    /// brought nothing in and did nothing new; cleared by progress.
    pub spinning: bool,
    /// 没连上: the process runs but its session did not register in time, e.g. it is held by a
    /// trust or login dialog; cleared when it registers. An agent that may simply be waiting for
    /// the user's first message (Codex N, main dialogue) is never marked.
    pub unconnected: bool,
}

/// One change as the reads list it, e.g. c34 development of shop#p1/t1/a1 by m1, k13
/// developing, 1 unread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Flight {
    /// Change ID, e.g. "c34".
    pub change: String,
    /// Its spec node, e.g. "shop#p1/t1/a1b2c3".
    pub node: String,
    /// Its NS, e.g. "main".
    pub ns: String,
    /// Its M, e.g. "m1".
    pub m: String,
    /// The K its M declared on it, e.g. Some("k13").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k: Option<String>,
    /// Where it is.
    pub state: ChangeState,
    /// Since when (Unix ms), when the ledger knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// Mail on it its K has not read, e.g. 2.
    pub unread: usize,
    /// Open, and nobody works on it or holds it: no K declared, not waiting, not in gsdv's
    /// hands (verifying, accepting, landing).
    pub unclaimed: bool,
    /// Its K is at it: it is developing and its M, whose process the K runs in, is in a turn. Set
    /// only in an M's row ([`m_rows`]); of several such K gsdv cannot tell which one works.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub working: bool,
    /// What gsdv's run of its tests is at, e.g. "lab1 · 1/3 · 重启后还在：重启". Set only in an
    /// M's row ([`m_rows`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

impl Flight {
    /// Its K as an M's row shows it, e.g. "◐ k13" at work, "k13" otherwise, "" without a K.
    pub fn k_text(&self) -> String {
        match &self.k {
            Some(k) if self.working => format!("◐ {k}"),
            Some(k) => k.clone(),
            None => String::new(),
        }
    }
}

/// One M with its open work and marks, e.g. m1 running idle, k13 on c34, c35 unclaimed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MRow {
    /// Agent ID, e.g. "m1".
    pub id: String,
    /// Its name, e.g. "billing".
    pub label: String,
    /// Its NS, e.g. "main".
    pub ns: String,
    /// Its process.
    pub live: Live,
    /// Its Main stopped it; gsdv does not start it by itself.
    pub stopped_by_main: bool,
    /// Declared K and their changes, e.g. {k13: [c34]}.
    pub ks: BTreeMap<String, BTreeSet<String>>,
    /// Mail in its own mailbox it has not read, e.g. 0.
    pub unread: usize,
    /// Its open changes in ID order.
    pub flights: Vec<Flight>,
    /// 停摆: open changes and the M not running — its K run inside it, so nothing moves until
    /// someone starts it (claimed or not, unread or not).
    pub stall: bool,
    /// 有在途变更没人做: the M runs idle with no unread mail while open changes are unclaimed.
    pub idle_unclaimed: bool,
    /// Commits in one of its repositories would fail: the reason and the fix, e.g. Some("/w
    /// 没有设置 git 的 user.name…"). gsdv does not start it until that is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_identity: Option<String>,
    /// Target branches of its open changes that are behind their remote (the user should pull).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub behind: Vec<Behind>,
}

impl MRow {
    /// What the user has to see to on this M, in words: no git identity, 没连上, a target branch
    /// behind its remote. Example: a current, connected M -> [].
    pub fn notes(&self) -> Vec<String> {
        let mut notes: Vec<String> = self
            .no_identity
            .iter()
            .map(|reason| super::identity_note(reason))
            .collect();
        notes.extend(super::unconnected_note(self.live, &self.id));
        notes.extend(self.behind.iter().map(Behind::note));
        notes
    }

    /// Its unclaimed changes, e.g. ["c35"].
    pub fn unclaimed(&self) -> Vec<&str> {
        self.flights
            .iter()
            .filter(|flight| flight.unclaimed)
            .map(|flight| flight.change.as_str())
            .collect()
    }
}

/// A change as a flight row. Example: ("c34", c34 of m1 declared to k13) -> {c34, k13,
/// Developing, unclaimed: false}.
pub fn flight(ledger: &Ledger, id: &str, change: &Change) -> Flight {
    let (state, since) = change_state(ledger, id, change);
    let k = ledger.change_k(id).map(str::to_owned);
    let unclaimed = change.is_open()
        && k.is_none()
        && matches!(state, ChangeState::Queued | ChangeState::Failed(_));
    Flight {
        change: id.to_owned(),
        node: change.node.clone(),
        ns: change.ns.clone(),
        m: change.m.clone(),
        k,
        state,
        since,
        unread: ledger
            .mail
            .iter()
            .filter(|mail| mail.change.as_deref() == Some(id) && !mail.read_k)
            .count(),
        unclaimed,
        working: false,
        at: None,
    }
}

/// Every M of one NS (or all) in ID order, with its process from `live` (by agent ID; absent
/// means not running) and the runtime's `marks`. Example: m1 not running, c35 open without a K, nothing unread ->
/// [m1 {stall: true, flights: [c35 unclaimed]}].
pub fn m_rows(
    ledger: &Ledger,
    live: &BTreeMap<String, Live>,
    marks: &Marks,
    ns: Option<&str>,
) -> Vec<MRow> {
    let mut rows: Vec<MRow> = ledger
        .agents
        .iter()
        .filter(|(_, agent)| agent.role == AgentRole::M)
        .filter(|(_, agent)| ns.is_none_or(|ns| agent.ns == ns))
        .map(|(id, agent)| {
            let live = live.get(id).copied().unwrap_or_default();
            let mut flights: Vec<Flight> = ledger
                .changes
                .iter()
                .filter(|(_, change)| change.m == *id && change.is_open())
                .map(|(change_id, change)| {
                    let mut flight = flight(ledger, change_id, change);
                    flight.working = live.running
                        && live.activity.in_turn()
                        && flight.k.is_some()
                        && flight.state == ChangeState::Developing;
                    flight.at = marks.verifying.get(change_id).cloned();
                    flight
                })
                .collect();
            flights.sort_by_key(|flight| serial(&flight.change));
            let unread = ledger.unread_m(id);
            let unclaimed = flights.iter().any(|flight| flight.unclaimed);
            MRow {
                id: id.clone(),
                label: agent.label.clone(),
                ns: agent.ns.clone(),
                live,
                stopped_by_main: agent.stopped_by_main,
                ks: ledger.declarations_of(id).cloned().unwrap_or_default(),
                unread,
                // Its K run inside it: an M not running moves none of its changes, claimed or
                // not (a crashed M is not restarted by gsdv, a stopped one waits for `m start`).
                stall: !live.running
                    && flights.iter().any(|one| one.state != ChangeState::Inactive),
                idle_unclaimed: unclaimed
                    && unread == 0
                    && live.running
                    && !live.activity.in_turn(),
                no_identity: marks.no_identity.get(id).cloned(),
                behind: marks.behind_of(flights.iter().map(|flight| flight.change.as_str())),
                flights,
            }
        })
        .collect();
    rows.sort_by_key(|row| serial(&row.id));
    rows
}

/// Numeric part of a serial ID for ordering, e.g. "c34" -> 34, "m2" -> 2, "c-main" -> 0.
pub fn serial(id: &str) -> u64 {
    id.trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}
