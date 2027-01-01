//! gsdv clicks a 待确认 item itself when the user leaves it lying: the same click as the user's,
//! nothing more. On each tick an item is due when
//! - it was asked [`lying_after`] ago or longer and its agent
//!   ([`crate::nmk_ledger::Ledger::answerer`]) has not got it and it is not on its way there;
//! - that agent does not run, or it is in no turn (a question its CLI has open is part of one) and
//!   neither the user typed into it nor a turn of it began or ended for [`unused_after`].
//!
//! One click for each agent, which brings all its items. An item due again after its click means
//! that click failed: the agent's next one comes [`lying_after`] later.
use super::action::Origin;
use super::*;
use crate::nmk_guard::seconds;
use crate::nmk_ledger::Answerer;
use crate::nmk_view::NmkAction;
use std::time::{Duration, Instant};

/// How long an item lies before gsdv clicks it, and how long a failed click rests: 5 minutes, or
/// `GSDV_NMK_PENDING_CLICK_SECS`.
fn lying_after() -> Duration {
    seconds("GSDV_NMK_PENDING_CLICK_SECS", 5 * 60)
}

/// How long a running agent is unused before gsdv puts items into its dialogue: 10 minutes, or
/// `GSDV_NMK_PENDING_UNUSED_SECS`.
fn unused_after() -> Duration {
    seconds("GSDV_NMK_PENDING_UNUSED_SECS", 10 * 60)
}

/// When gsdv clicked which item that its agent still has not got, e.g. {"d1": 40 s ago}.
#[derive(Default)]
pub(super) struct AutoClicks(BTreeMap<String, Instant>);

/// The items one agent has not got, e.g. {answerer: Agent("n3"), items: ["d1", "d4"]}.
struct Lying {
    /// Whose they are.
    answerer: Answerer,
    /// Oldest first, never empty.
    items: Vec<String>,
}

impl WorkspaceRuntime {
    /// Click for every agent whose items are due, on each tick, once the lease check answered.
    /// Example: d1 and d4 of n3 and d2 of c-main, 5 minutes old, neither runs -> both start, n3
    /// with d1 and d4; the center stays; n3 refused -> one toast, the next try 5 minutes later.
    pub(super) fn nmk_click_due(&mut self) {
        for index in 0..self.slots.len() {
            if !self.nmk_line_ready(index) || self.nmk_gate_unchecked(index) {
                continue;
            }
            let lying = self.nmk_lying(index);
            let Some(view) = self.slots[index].nmk.as_mut() else {
                continue;
            };
            let still = |item: &String| lying.iter().any(|one| one.items.contains(item));
            view.clicks.0.retain(|item, _| still(item));
            let view = &*view;
            let due: Vec<(String, bool)> = lying
                .iter()
                .filter(|one| view.takes_click(one))
                .map(|one| (one.items[0].clone(), view.clicks.last(one).is_some()))
                .collect();
            let path = self.slots[index].data.path.clone();
            for (item, again) in due {
                if let Some(view) = self.slots[index].nmk.as_mut() {
                    view.clicks.0.insert(item.clone(), Instant::now());
                }
                // A refusal is told once, as that of a click; the later ones change nothing for the user.
                let quiet: Option<start_wait::Answer> = match again {
                    true => Some(Box::new(|_| {})),
                    false => None,
                };
                self.nmk_act(&path, NmkAction::Pending(item), Origin::Auto, quiet);
            }
        }
    }

    /// The items old enough that their agents have not got, by agent. Example: d1 and d4 for n3, d2
    /// given to c-main, d5 asked just now -> [{n3, [d1, d4]}].
    fn nmk_lying(&self, index: usize) -> Vec<Lying> {
        let Ok((ledger, docs)) = self.nmk_ledger_and_loaded(index) else {
            return Vec::new();
        };
        let before = crate::file_sink::now_ms().saturating_sub(lying_after().as_millis() as u64);
        let mut lying: Vec<Lying> = Vec::new();
        for (item, question) in ledger.pending(None) {
            if question.at > before {
                continue;
            }
            let answerer = ledger.answerer(item, question, docs);
            if let Answerer::Agent(id) = &answerer
                && let Some(agent) = ledger.agents.get(id)
                && agent.told.contains(item)
            {
                continue;
            }
            match lying.iter_mut().find(|one| one.answerer == answerer) {
                Some(one) => one.items.push(item.to_owned()),
                None => lying.push(Lying {
                    answerer,
                    items: vec![item.to_owned()],
                }),
            }
        }
        lying
    }
}

impl AutoClicks {
    /// The last click for these items. Example: d1 clicked 40 s ago, d4 never -> 40 s ago.
    fn last(&self, lying: &Lying) -> Option<Instant> {
        let clicked = lying.items.iter().filter_map(|item| self.0.get(item));
        clicked.max().copied()
    }
}

impl WorkspaceNodes {
    /// Whether the agent of these items is to get a click now (the module's rules). Example: n3
    /// stopped -> true; n3 in a turn, used 3 minutes ago, or with all of them on their way ->
    /// false; its click failed a minute ago -> false.
    fn takes_click(&self, lying: &Lying) -> bool {
        let failed = self.clicks.last(lying);
        if failed.is_some_and(|at| at.elapsed() < lying_after()) {
            return false;
        }
        let Answerer::Agent(id) = &lying.answerer else {
            return true;
        };
        let Some(live) = self.live.get(id).filter(|_| self.running(id)) else {
            return true;
        };
        !live.activity.in_turn()
            && live.unused_for() >= unused_after()
            && lying.items.iter().any(|item| !live.telling.contains(item))
    }
}
