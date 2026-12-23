//! Steps to do in a document no M owns ([`WhichM`]). A Main or N that wrote them asks the user in
//! its conversation ([`WhichM::hint`] in the reply); a change nobody talks about (a direct commit, a
//! save in the editor, a plain agent's step) raises a 待确认 item (`QKind::Route`), one per piece of
//! work. Everything an item says follows the documents and the ledger ([`Ledger::route_changes`]
//! tells what no longer fits), and it goes when its reason goes: every step got an M, is done or
//! was dropped, or an item higher up covers it.
use super::{AgentRole, Asker, Ledger, LedgerError, QKind, QState, Question, main_agent_id};
use super::{at_or_below, doc_parent, document_of};
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::NmkRequirement;

/// Longest default name of a new M in characters, e.g. "导出订单".
const NAME_CHARS: usize = 12;

/// Steps an item lists in its detail; more are only counted.
const LISTED: usize = 20;

/// A document with steps to do that no M owns, and which M could take it; all of it derived.
/// Example: task 导出 with two such steps where m1 is the NS's only M -> {node: "shop#p1/t1", ns:
/// "main", title: "导出", steps: 2, options: ["m1"], fit: Some(("m1", …)), …}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhichM {
    /// The repository, project or task.
    pub node: String,
    /// The NS it belongs to ([`Ledger::ns_of`]).
    ns: String,
    /// The node's title.
    title: String,
    /// How many steps need an M, e.g. 2.
    pub steps: usize,
    /// The M of that NS, e.g. ["m1", "m2"]; empty when it has none.
    options: Vec<String>,
    /// Their names, e.g. ["m1「alpha」", "m2「beta」"].
    names: Vec<String>,
    /// The M that clearly fits (as position in `options`) and why, e.g. (0, "旁边的文档归它").
    fit: Option<(usize, &'static str)>,
    /// The steps to do, as a Markdown list.
    detail: String,
}

impl WhichM {
    /// The question of its 待确认 item. Example: no M in the NS -> "导出 有 2 个 step 要做，这个 NS 还没有
    /// M：新建一个来做？"; m1 its only M -> "导出 有 2 个 step 要做：交给 m1「alpha」？（这个 NS 只有它一个 M）".
    fn question(&self) -> String {
        let work = format!("{} 有 {} 个 step 要做", self.title, self.steps);
        match self.fit {
            _ if self.options.is_empty() => {
                format!("{work}，这个 NS 还没有 M：新建一个来做？")
            }
            Some((at, why)) => format!("{work}：交给 {}？（{why}）", self.names[at]),
            None => format!("{work}：交给哪个 M？（{}）", self.names.join("、")),
        }
    }

    /// The M its item recommends, e.g. Some("m1").
    fn recommend(&self) -> Option<&String> {
        self.fit.map(|(at, _)| &self.options[at])
    }

    /// What a Main or N that just wrote the steps is told to do now. Example: m2 fits -> "导出 有 2 个
    /// step 还没有 M。现在就问用户：交给 m2「beta」（旁边的文档归它），还是新建一个 M？用户同意后 `assign
    /// shop#p1/t1 m2` 或 `assign shop#p1/t1 --new 名字`。".
    pub fn hint(&self) -> String {
        let node = &self.node;
        let new = format!("`assign {node} --new 名字`");
        let (ask, then) = match self.fit {
            _ if self.options.is_empty() => {
                ("这个 NS 还没有 M，要不要新建一个来做？".to_owned(), new)
            }
            Some((at, why)) => (
                format!("交给 {}（{why}），还是新建一个 M？", self.names[at]),
                format!("`assign {node} {}` 或 {new}", self.options[at]),
            ),
            None => (
                format!("交给 {} 中的哪个，还是新建一个 M？", self.names.join("、")),
                format!("`assign {node} <M 的 ID>` 或 {new}"),
            ),
        };
        format!(
            "{} 有 {} 个 step 还没有 M。现在就问用户：{ask}用户同意后 {then}。",
            self.title, self.steps
        )
    }
}

/// What a pending item has to become, e.g. ("d2", Close {"并入 d1"}).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteChange {
    /// Its node has an M by now, e.g. "m1".
    Answered(String),
    /// Its reason is gone, e.g. "下面没有要做的 step 了".
    Withdrawn(String),
    /// It says something else now.
    Rewritten(Question),
}

/// How a Main answers an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// This M, e.g. "m2".
    M(String),
    /// What the item proposes: the recommended M, or a new one when the NS has none.
    Proposed,
    /// A new M with this name, e.g. "billing".
    New(String),
}

/// What an answer gave, e.g. {node: "shop#p1/t1", m: "m1", created: true, settled: ["d1"]}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Given {
    /// The node, with everything below it.
    pub node: String,
    /// Its M from now on.
    pub m: String,
    /// The M was created for it.
    pub created: bool,
    /// The items this answered, itself included.
    pub settled: Vec<String>,
}

impl Ledger {
    /// The pending items with their nodes, e.g. [("d7", "shop#p1/t1")].
    pub(super) fn which_m_items(&self) -> impl Iterator<Item = (&str, &str)> {
        self.questions.iter().filter_map(|(id, q)| match &q.kind {
            QKind::Route { node } if q.state == QState::Pending => {
                Some((id.as_str(), node.as_str()))
            }
            _ => None,
        })
    }

    /// Whether a node is a step that needs an M: unticked, no M owns it, none works on it. Example:
    /// a1 to do -> true; ticked, m1's, started by m1, or a task -> false.
    pub fn needs_m(&self, node: &NmkRequirement) -> bool {
        node.kind == WorkflowAgentTargetKind::Step
            && !node.completed
            && self.owner_of(&node.spec_id).is_none()
            && !self.changes.values().any(|change| {
                change.node == node.spec_id && (change.is_open() || change.tick_pending)
            })
    }

    /// The M that clearly fits `node` among `ms`, by position, and why: the only one, or the one
    /// owning the nearest documents beside it. Example: [m1, m2] with shop#p1/t2 owned by m2, for
    /// shop#p1/t1 -> Some((1, "旁边的文档归它")); the documents beside it owned by both -> None.
    fn fitting_m(&self, node: &str, ms: &[String]) -> Option<(usize, &'static str)> {
        if ms.len() == 1 {
            return Some((0, "这个 NS 只有它一个 M"));
        }
        let mut above = doc_parent(node);
        while let Some(parent) = above {
            let mut owners: Vec<usize> = self
                .doc_owner
                .iter()
                .filter(|(owned, _)| at_or_below(owned, parent))
                .filter_map(|(_, m)| ms.iter().position(|one| one == m))
                .collect();
            owners.sort_unstable();
            owners.dedup();
            match owners.as_slice() {
                [] => above = doc_parent(parent),
                [at] => return Some((*at, "旁边的文档归它")),
                _ => return None,
            }
        }
        None
    }

    /// The steps under `node` that need an M and who could take them; None when there are none.
    /// Example: task 导出 with two steps in an NS without M -> {steps: 2, options: [], …}.
    fn which_m(&self, node: &str, docs: &[NmkRequirement]) -> Option<WhichM> {
        let steps: Vec<&NmkRequirement> = docs
            .iter()
            .filter(|step| at_or_below(&step.spec_id, node) && self.needs_m(step))
            .collect();
        if steps.is_empty() {
            return None;
        }
        let ns = self.ns_of(node);
        let mut options: Vec<String> = self
            .agents
            .iter()
            .filter(|(_, agent)| agent.role == AgentRole::M && agent.ns == ns)
            .map(|(id, _)| id.clone())
            .collect();
        options.sort_by_key(|id| super::serial_of(id));
        let names = options
            .iter()
            .map(|m| format!("{m}「{}」", self.agents[m].label))
            .collect();
        let mut lines: Vec<String> = steps
            .iter()
            .take(LISTED)
            .map(|step| format!("- {}「{}」", step.spec_id, step.title()))
            .collect();
        if steps.len() > LISTED {
            lines.push(format!("- 还有 {} 个", steps.len() - LISTED));
        }
        Some(WhichM {
            node: node.to_owned(),
            ns: ns.to_owned(),
            title: title_of(node, docs).to_owned(),
            steps: steps.len(),
            fit: self.fitting_m(node, &options),
            options,
            names,
            detail: lines.join("\n"),
        })
    }

    /// The topmost changed documents with steps that need an M. Example: [shop#p1, shop#p1/t1,
    /// shop#p1/t1/a1], a1 to do -> [shop#p1]; [shop#p1/t2] without a step -> [].
    pub fn without_m(&self, changed: &[String], docs: &[NmkRequirement]) -> Vec<WhichM> {
        let mut documents: Vec<&str> = changed.iter().map(|node| document_of(node)).collect();
        // What is above another has the shorter ID.
        documents.sort_by_key(|node| node.len());
        let mut found: Vec<WhichM> = Vec::new();
        for node in documents {
            if !found.iter().any(|above| at_or_below(node, &above.node)) {
                found.extend(self.which_m(node, docs));
            }
        }
        found
    }

    /// The pending item covering `node`: on it or above it. Example: d1 pending on shop#p1,
    /// "shop#p1/t1" -> Some("d1").
    pub fn covering_item(&self, node: &str) -> Option<&str> {
        self.which_m_items()
            .find(|(_, asked)| at_or_below(node, asked))
            .map(|(id, _)| id)
    }

    /// Raise the items of changed nodes no M owns: one per topmost changed document with a step to
    /// do, none below a pending one; items below a new one end. Example: [shop#p1, shop#p1/t1/a1],
    /// a1 to do, d3 pending on shop#p1/t1 -> d7 on shop#p1, d3 withdrawn.
    pub fn ask_which_m(&mut self, changed: &[String], docs: &[NmkRequirement], at: u64) {
        for ask in self.without_m(changed, docs) {
            if self.covering_item(&ask.node).is_some() {
                continue;
            }
            let covered: Vec<String> = self
                .which_m_items()
                .filter(|(_, asked)| at_or_below(asked, &ask.node))
                .map(|(id, _)| id.to_owned())
                .collect();
            self.serials.question += 1;
            let id = format!("d{}", self.serials.question);
            for lower in covered {
                self.withdraw_item(&lower, &format!("并入 {id}"), at);
            }
            self.questions.insert(id, item(ask, at));
        }
    }

    /// The pending items that no longer fit the documents or the ledger, and what each becomes.
    /// An item whose document the load could not read stays. Example: d1 on shop, d2 on shop#p1 of
    /// an older gsdv with a step to do -> [(d1, Rewritten), (d2, Withdrawn("并入 d1"))]; m1 made
    /// owner of shop -> [(d1, Answered("m1")), …]; all as it was -> [].
    pub fn route_changes(&self, docs: &[NmkRequirement]) -> Vec<(String, RouteChange)> {
        let mut changes = Vec::new();
        for (id, asked) in self.which_m_items() {
            let node = document_of(asked);
            if self.doc_seen.contains_key(node) && !docs.iter().any(|doc| doc.spec_id == node) {
                continue;
            }
            let above = self.which_m_items().find(|(other, asked)| {
                let top = document_of(asked);
                *other != id
                    && at_or_below(node, top)
                    && (top != node || super::serial_of(other) < super::serial_of(id))
            });
            let change = match (self.owner_of(node), above, self.which_m(node, docs)) {
                (Some(m), ..) => RouteChange::Answered(m.to_owned()),
                (_, _, None) => RouteChange::Withdrawn("下面没有要指定 M 的 step 了".to_owned()),
                (_, Some((top, _)), _) => RouteChange::Withdrawn(format!("并入 {top}")),
                (_, _, Some(now)) => {
                    let old = &self.questions[id];
                    let now = item(now, old.at);
                    if *old == now {
                        continue;
                    }
                    RouteChange::Rewritten(now)
                }
            };
            changes.push((id.to_owned(), change));
        }
        changes
    }

    /// Carry out what [`Ledger::route_changes`] found. Example: [("d2", Withdrawn("并入 d1"))] ->
    /// d2 off the pending list; an item that moves to another NS stops being the old one's focus.
    pub fn change_routes(&mut self, changes: Vec<(String, RouteChange)>, at: u64) {
        for (id, change) in changes {
            match change {
                RouteChange::Answered(answer) => {
                    self.close_question(&id, QState::Answered { answer, at });
                }
                RouteChange::Withdrawn(reason) => self.withdraw_item(&id, &reason, at),
                RouteChange::Rewritten(now) => {
                    let ns = now.ns.clone();
                    let before = self.questions.insert(id.clone(), now);
                    if let Some(before) = before.filter(|before| before.ns != ns)
                        && let Some(ns) = self.ns.get_mut(&before.ns)
                    {
                        ns.focus.take_if(|focus| *focus == id);
                    }
                }
            }
        }
    }

    /// gsdv takes an item back. Example: ("d2", "并入 d1") -> withdrawn by "gsdv".
    fn withdraw_item(&mut self, id: &str, reason: &str, at: u64) {
        let reason = reason.to_owned();
        let by = Asker::Gsdv.id();
        self.close_question(id, QState::Withdrawn { reason, by, at });
    }

    /// The node of NS `ns`'s focus `id`, a "which M" item. Example: ("main", "d1") -> "shop#p1/t1"; a
    /// plain question -> Err(NoVerdict); the lease item -> Err(GateOpen).
    fn which_m_focus(&self, ns: &str, id: &str) -> Result<String, LedgerError> {
        match &self.check_focus(ns, id)?.kind {
            QKind::Route { node } => Ok(node.clone()),
            QKind::Ask => Err(LedgerError::NoVerdict(id.to_owned())),
            QKind::Gate => Err(LedgerError::GateOpen(id.to_owned())),
        }
    }

    /// NS `ns`'s Main answers its focus, a "which M" item: the picked M, created when the pick
    /// says so, gets the node ([`Ledger::assign`]). Example: ("main", "d1", Proposed) in an NS
    /// without M -> m1「导出」 created, shop#p1/t1 its own; ("main", "d1", M("n1")) ->
    /// Err(WrongRole), d1 stays pending.
    pub fn answer_which_m(
        &mut self,
        ns: &str,
        id: &str,
        pick: Pick,
        docs: &[NmkRequirement],
        at: u64,
    ) -> Result<Given, LedgerError> {
        let node = self.which_m_focus(ns, id)?;
        let question = &self.questions[id];
        let (options, recommend) = (question.options.clone(), question.recommend.clone());
        let (m, created) = match pick {
            Pick::M(m) => (m, false),
            Pick::Proposed if !options.is_empty() => {
                let refused = LedgerError::NoRecommendation {
                    question: id.to_owned(),
                    ms: options,
                };
                (recommend.ok_or(refused)?, false)
            }
            Pick::Proposed => {
                let name: String = title_of(&node, docs).chars().take(NAME_CHARS).collect();
                (self.add_agent(ns, AgentRole::M, &name)?, true)
            }
            Pick::New(name) => (self.add_agent(ns, AgentRole::M, name.trim())?, true),
        };
        if self.agent_as(&m, AgentRole::M)?.ns != ns {
            return Err(LedgerError::CrossNs {
                n: main_agent_id(ns),
                m,
            });
        }
        let settled = self.assign(&node, &m, at)?;
        Ok(Given {
            node,
            m,
            created,
            settled,
        })
    }

    /// NS `ns`'s Main closes its focus, a "which M" item, for a user who wants no M now; the steps
    /// stay without one. Example: ("main", "d1", "先放着") -> d1 rejected; a plain question ->
    /// Err(NoVerdict).
    pub fn leave_without_m(
        &mut self,
        ns: &str,
        id: &str,
        reason: &str,
        at: u64,
    ) -> Result<(), LedgerError> {
        super::require_text(reason)?;
        self.which_m_focus(ns, id)?;
        let reason = reason.to_owned();
        self.close_question(id, QState::Rejected { reason, at });
        Ok(())
    }
}

/// The title of a node, e.g. "shop#p1/t1" -> "导出"; one the load does not have -> its ID.
fn title_of<'a>(node: &'a str, docs: &'a [NmkRequirement]) -> &'a str {
    docs.iter()
        .find(|doc| doc.spec_id == node)
        .map_or(node, NmkRequirement::title)
}

/// A "which M" item asked at `at`. Example: task 导出, two steps, no M -> gsdv's question "导出 有 2 个
/// step 要做，这个 NS 还没有 M：新建一个来做？" with the two steps as its detail.
fn item(ask: WhichM, at: u64) -> Question {
    Question {
        text: ask.question(),
        recommend: ask.recommend().cloned(),
        ns: ask.ns,
        asker: Asker::Gsdv,
        kind: QKind::Route { node: ask.node },
        change: None,
        options: ask.options,
        detail: Some(ask.detail),
        at,
        state: QState::Pending,
    }
}
