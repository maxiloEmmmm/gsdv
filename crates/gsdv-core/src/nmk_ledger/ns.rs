//! NS: the logical areas of a workspace, each with one Main conversation. A workspace has at least
//! one: a new one starts with [`FIRST_NS`]. Which one it is does not matter afterwards; what a
//! workspace needs one NS for (the test-machine lease, documents nobody claimed) is the oldest's
//! ([`Ledger::oldest_ns`]). Names are `name.rs`'s, taking one away and back `removed_ns.rs`'s.
use super::{Agent, AgentRole, Ledger, LedgerError};
use serde::{Deserialize, Serialize};

/// ID of the NS a new workspace starts with, e.g. its Main conversation is "c-main".
pub const FIRST_NS: &str = "main";
/// Its name until the user gives it another.
const FIRST_NS_LABEL: &str = "Main";

/// One NS, keyed by its ID in [`Ledger::ns`], e.g. "download" -> {label: "下载", order: 2}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ns {
    /// User-visible name, also of its Main conversation, e.g. "Main". Written by `name.rs`.
    pub label: String,
    /// Its place in the order they were created, from 1; an older ledger has none (0) until it is
    /// loaded ([`Ledger::ensure_ns`]).
    #[serde(default)]
    pub order: u64,
}

/// What creating an NS came to, e.g. {id: "search", back: false}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNs {
    /// Its ID, e.g. "search"; "search-2" when an NS renamed since has that one.
    pub id: String,
    /// It was removed before and is back with everything it had.
    pub back: bool,
}

/// The Main conversation agent of an NS, e.g. "main" -> "c-main", "search" -> "c-search".
pub fn main_agent_id(ns: &str) -> String {
    format!("c-{ns}")
}

/// Whether an NS ID is usable in branch names, e.g. "dark-mode" -> true, "Dark Mode" -> false.
fn valid_ns_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Ledger {
    /// Bring the NS of a ledger just read in shape: there is one at least, each has its place in the
    /// order of creation and its Main conversation, whose name is the NS's alone. Example: "{}" ->
    /// "main" (Main) and "c-main"; an older ledger with ops, main and search -> main 1, ops 2,
    /// search 3.
    pub(super) fn ensure_ns(&mut self) {
        // An older gsdv kept no order and had this one always, whether the file says so or not.
        let ordered = self.ns.values().any(|ns| ns.order > 0);
        if !ordered && !self.ns.contains_key(FIRST_NS) {
            let label = FIRST_NS_LABEL.to_owned();
            self.ns.insert(FIRST_NS.to_owned(), Ns { label, order: 0 });
        }
        let mut unplaced: Vec<String> = self
            .ns
            .iter()
            .filter(|(_, ns)| ns.order == 0)
            .map(|(id, _)| id.clone())
            .collect();
        // An older gsdv showed them this way.
        unplaced.sort_by_key(|id| id != FIRST_NS);
        for id in unplaced {
            let order = self.next_order();
            if let Some(ns) = self.ns.get_mut(&id) {
                ns.order = order;
            }
        }
        for id in self.ns.keys() {
            let main = self
                .agents
                .entry(main_agent_id(id))
                .or_insert_with(|| Agent::new(id, AgentRole::Main, ""));
            main.label.clear();
        }
    }

    /// The place of an NS created now, behind every other one, removed ones too. Example: main 1 and
    /// ops 2 -> 3.
    fn next_order(&self) -> u64 {
        let removed = self.removed_ns.values().map(|one| one.ns.order);
        let orders = self.ns.values().map(|ns| ns.order).chain(removed);
        orders.max().unwrap_or(0) + 1
    }

    /// The NS IDs in the order they were created, e.g. ["main", "search", "ops"].
    pub fn ns_ids(&self) -> Vec<&str> {
        let mut ids: Vec<(&str, u64)> = self
            .ns
            .iter()
            .map(|(id, ns)| (id.as_str(), ns.order))
            .collect();
        ids.sort_by_key(|(_, order)| *order);
        ids.into_iter().map(|(id, _)| id).collect()
    }

    /// The NS that was created first of those there are: it settles the workspace's test-machine
    /// lease and is asked about documents nobody claimed. Example: main and ops -> "main"; main
    /// removed -> "ops".
    pub fn oldest_ns(&self) -> &str {
        self.ns_ids().first().copied().unwrap_or(FIRST_NS)
    }

    /// Create an NS and its Main conversation, `label` its name, `id` the ID it would like. One
    /// removed before under that name or ID comes back instead. Example: ("search", "Search") -> NS
    /// "search", agent "c-search"; an NS of that name -> Err(NsExists); "search" taken by an NS
    /// called "找" since -> NS "search-2".
    pub fn add_ns(&mut self, id: &str, label: &str, at: u64) -> Result<NewNs, LedgerError> {
        let label = super::name::clean(label)?;
        // (An ID the user still knows an NS by is that NS.)
        let called = |ns: &Ns, name: &str| super::name::same(&ns.label, name);
        let mut all = self.ns.iter();
        if all.any(|(own, ns)| called(ns, &label) || own == id && called(ns, id)) {
            return Err(LedgerError::NsExists(label));
        }
        if let Some(back) = self.removed_named(id).or(self.removed_named(&label)) {
            let id = back.to_owned();
            self.restore_ns(&id, at);
            return Ok(NewNs { id, back: true });
        }
        if !valid_ns_id(id) {
            return Err(LedgerError::BadNsId(id.to_owned()));
        }
        let free = |id: &String| !self.ns.contains_key(id);
        let mut ids = std::iter::once(id.to_owned()).chain((2..).map(|n| format!("{id}-{n}")));
        let id = ids.find(free).unwrap_or_else(|| id.to_owned());
        let order = self.next_order();
        self.ns.insert(id.clone(), Ns { label, order });
        self.agents
            .insert(main_agent_id(&id), Agent::new(&id, AgentRole::Main, ""));
        Ok(NewNs { id, back: false })
    }
}
