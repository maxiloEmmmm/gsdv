//! Front-end-neutral NMK view model (docs/nmk-v2.md §7), shared by the TUI, the GUI and the web
//! page: the NS with their three tabs (N, M, 文档), the global 待确认 list grouped by NS,
//! the document change feed, the workspace pause, what the center shows and the 待确认 whose
//! detail panel is open; plus the [`NmkAction`]s a front end sends back. Built from data the
//! runtime already holds (the ledger, the processes, the loaded requirement projection and
//! reference graph), never by reading specs. Folds, tabs and scrolling are the front end's.
use crate::nmk_doc_change::NmkDocChange;
use crate::nmk_doc_diff::Revision;
use crate::nmk_ledger::{
    AgentRole, EnvironmentPause, Ledger, MAIN_NS, QKind, QState, Question, main_agent_id,
};
use crate::nmk_model::{NmkModels, NmkRequirement};
use crate::nmk_read::{Flight, Live, MRow, Marks, flight, m_rows, serial, unconnected_note};
use crate::nmk_tree::{self, Row};
use crate::spec_graph::Graph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[path = "nmk_view_menu.rs"]
mod menu;
#[path = "nmk_view_n.rs"]
mod n_tab;
#[path = "nmk_view_ns.rs"]
mod ns_line;
pub use menu::{AgentOp, MenuEntry, MenuOp};
pub use n_tab::{DONE_KEY, NLine, NTab};
pub use ns_line::NsLines;

/// Newest document changes the view keeps, e.g. 30.
const DOC_CHANGES: usize = 30;

/// What the center of the NMK view shows, written only by the runtime, e.g. Agent("c-main")
/// after a 待确认 click, Doc("shop#p1/t1") after a click on a 文档 node.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Center {
    /// Nothing open.
    #[default]
    Empty,
    /// An agent's terminal, by agent ID, e.g. "n1".
    Agent(String),
    /// A spec node's document, by spec ID, e.g. "shop#p1/t1/a1b2c3".
    Doc(String),
    /// The revision of a document change, by feed row, e.g. 17.
    Revision(u64),
    /// The overview page of the workspace ([`crate::nmk_overview`]).
    Overview,
}

impl Center {
    /// The agent shown, e.g. Agent("n1") -> Some("n1"); Doc(_) -> None.
    pub fn agent(&self) -> Option<&str> {
        match self {
            Self::Agent(id) => Some(id),
            _ => None,
        }
    }

    /// The spec node shown, e.g. Doc("shop#p1") -> Some("shop#p1"); Agent(_) -> None.
    pub fn doc(&self) -> Option<&str> {
        match self {
            Self::Doc(node) => Some(node),
            _ => None,
        }
    }

    /// Whether a page of gsdv's own shows (what CloseDoc closes): a document, a revision, the
    /// overview. Example: Revision(17) -> true; Agent("n1") -> false.
    pub fn document(&self) -> bool {
        matches!(self, Self::Doc(_) | Self::Revision(_) | Self::Overview)
    }

    /// The document change whose revision shows, e.g. Revision(17) -> Some(17); Doc(_) -> None.
    pub fn revision(&self) -> Option<u64> {
        match self {
            Self::Revision(id) => Some(*id),
            _ => None,
        }
    }
}

impl NmkAction {
    /// Whether it opens something in the front end that sent it, so that it takes the place of a
    /// click still waiting there. Example: OpenDoc(_), Pending(_) -> true; Pause -> false.
    pub fn opens(&self) -> bool {
        match self {
            Self::OpenNs(_)
            | Self::OpenAgent(_)
            | Self::OpenNode { .. }
            | Self::OpenDoc(_)
            | Self::OpenRevision(_)
            | Self::OpenOverview
            | Self::CloseDoc
            | Self::Pending(_)
            | Self::Agent { .. } => true,
            Self::SaveDoc { .. }
            | Self::NewNs { .. }
            | Self::CloseDetail
            | Self::Pause
            | Self::ResumePause
            | Self::SaveSettings(_) => false,
        }
    }
}

/// What a front end asks the runtime to do from the NMK view, e.g. Pending("d155") for a click
/// on a 待确认 item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NmkAction {
    /// Click on an NS tab: open its main dialogue, e.g. OpenNs("main") -> c-main.
    OpenNs(String),
    /// `>_` of an N or M: open its terminal, e.g. OpenAgent("n1").
    OpenAgent(String),
    /// A document of tab N without an N yet: create its N and open it, e.g. {ns: "main", node:
    /// "shop#p1/t1"} -> "n3" runs and shows.
    OpenNode {
        /// The NS whose tab was clicked; it takes the N when the document belongs to no NS.
        ns: String,
        /// The repository, project or task, by spec ID.
        node: String,
    },
    /// Click on a 文档 node: its document in the center, e.g. OpenDoc("shop#p1/t1").
    OpenDoc(String),
    /// Click on a 文档变更 row: the revision of its commit in the center, e.g. OpenRevision(17).
    OpenRevision(u64),
    /// 「概览」 of the menu: the overview page in the center; starts nothing.
    OpenOverview,
    /// Close the document, revision or overview in the center (nothing shows then).
    CloseDoc,
    /// Save the edited document of a node; the outcome goes to its editor
    /// (`nmk_take_doc_saved`).
    SaveDoc {
        /// Spec ID, e.g. "shop#p1/t1/a1b2c3".
        node: String,
        /// The text the edit began from: the save is refused when the document has another.
        base: String,
        /// The new text.
        text: String,
    },
    /// 「新建 NS」: create an NS and its main dialogue, e.g. {id: "search", label: "Search"}; an
    /// empty label takes the ID.
    NewNs {
        /// Its ID (letters, digits, -), e.g. "search".
        id: String,
        /// Its name, e.g. "Search".
        label: String,
    },
    /// Click on a 待确认 item: the flow of docs/nmk-v2.md §6, e.g. Pending("d155").
    Pending(String),
    /// Close the detail panel.
    CloseDetail,
    /// 「暂停工作区」: landing and `--cmd` runs stop until 「确认恢复」; agents keep running.
    Pause,
    /// 「确认恢复」: lift the workspace pause and resume the NMK line.
    ResumePause,
    /// Restart, start over or stop one agent, e.g. {id: "m1", op: Stop, confirmed: true}.
    Agent {
        /// Agent ID, e.g. "m1".
        id: String,
        /// What to do.
        op: AgentOp,
        /// The user confirmed what it ends (asked for by [`MenuEntry::confirm`]).
        confirmed: bool,
    },
    /// Save the role settings and the global defaults and restart the running agents they
    /// concern; the front end asked first (`WorkspaceRuntime::nmk_settings_question`).
    SaveSettings(Box<NmkModelSettings>),
}

impl NmkAction {
    /// Whether it puts something else in the center, so an unsaved document there is asked
    /// about first. Example: (OpenAgent("n1"), "shop#p1") -> true; (OpenDoc("shop#p1"),
    /// "shop#p1") and (Pause, …) -> false.
    pub fn leaves_doc(&self, shown: &str) -> bool {
        match self {
            Self::OpenDoc(node) => node != shown,
            Self::OpenNs(_)
            | Self::OpenAgent(_)
            | Self::OpenNode { .. }
            | Self::OpenRevision(_)
            | Self::OpenOverview
            | Self::CloseDoc
            | Self::Pending(_) => true,
            _ => false,
        }
    }
}

/// The NMK role settings as a form edits and saves them, e.g. {ns: {main: {m on Claude}},
/// global: {talk and m on frank}}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NmkModelSettings {
    /// The settings of the workspace's NS, by NS ID; no entry inherits everything.
    pub ns: BTreeMap<String, NmkModels>,
    /// The set behind them, for every workspace.
    pub global: NmkModels,
}

impl NmkModelSettings {
    /// The set a form edits. Example: Some("main") -> Main's (empty when it has none yet);
    /// None -> the global one.
    pub fn set_mut(&mut self, ns: Option<&str>) -> &mut NmkModels {
        match ns {
            Some(ns) => self.ns.entry(ns.to_owned()).or_default(),
            None => &mut self.global,
        }
    }
}

/// One N as the views show it, e.g. {n1, "ui", running} shown as 在用.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NRow {
    /// Agent ID, e.g. "n1".
    pub id: String,
    /// Its name, e.g. "ui".
    pub label: String,
    /// Its process: running is 在用, not running is 已休眠.
    pub live: Live,
}

/// A question as the views show it (list row and detail panel), e.g. d155 asked by m1:k13 on
/// c34 about shop#p1/t1/a1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuestionView {
    /// Question ID, e.g. "d155".
    pub id: String,
    /// Its NS, e.g. "main".
    pub ns: String,
    /// Who asked, e.g. "m1:k13", "gsdv".
    pub asker: String,
    /// What kind of item it is.
    pub kind: QKind,
    /// The change it is about, e.g. Some("c34").
    pub change: Option<String>,
    /// The spec node it concerns (its change's, or a Route question's), e.g.
    /// Some("shop#p1/t1/a1").
    pub node: Option<String>,
    /// That node's readable path, e.g. Some("shop / 导出 / 导出 CSV"); None before a load.
    pub node_path: Option<String>,
    /// That node's document, joinable with the workspace path.
    pub document: Option<PathBuf>,
    /// The question.
    pub text: String,
    /// Choices, e.g. ["只要 CSV", "CSV 和 Excel"].
    pub options: Vec<String>,
    /// The asker's recommendation.
    pub recommend: Option<String>,
    /// Markdown detail from the asker.
    pub detail: Option<String>,
    /// Unix milliseconds when it was asked.
    pub at: u64,
    /// Where it stands (the detail panel stays open after it is answered).
    pub state: QState,
    /// It is its NS's focus: the one its main dialogue may answer.
    pub focus: bool,
}

/// One NS with everything its row and its three tabs show, e.g. Main: c-main running, 2
/// pending, 1 in flight.
#[derive(Debug, Clone)]
pub struct NsView {
    /// NS ID, e.g. "main".
    pub id: String,
    /// Its name, e.g. "Main".
    pub label: String,
    /// Its main dialogue's agent ID, e.g. "c-main".
    pub main: String,
    /// That main dialogue's process.
    pub main_live: Live,
    /// Its pending questions, oldest first (the global list and the NS tab's count).
    pub pending: Vec<QuestionView>,
    /// Its open changes in ID order (the NS tab's count).
    pub in_flight: Vec<Flight>,
    /// Its N in ID order, those of documents included.
    pub n: Vec<NRow>,
    /// What its N tab lists.
    pub n_tab: NTab,
    /// The M tab: its M with their open changes and marks.
    pub m: Vec<MRow>,
    /// Which rows of [`NmkView::tree`] its 文档 tab shows: unfinished nodes of this NS
    /// ([`Row::in_ns`]) and the rows above them.
    pub tree_shown: Vec<bool>,
    /// One of its M is 停摆 (open work nobody claimed, the M not running).
    pub stall: bool,
    /// One of its M is marked 疑似空转.
    pub spin: bool,
    /// Pending "which M" questions (Route), e.g. 1.
    pub route: usize,
    /// What the user has to see to per agent (its main dialogue, N, M), in the words of
    /// `status`: no git identity, 没连上, a target branch behind its remote; agents with none
    /// are left out. Example: {"m1": ["没有 git 身份：…"]}.
    pub notes: BTreeMap<String, Vec<String>>,
}

/// The whole NMK view of one workspace.
#[derive(Debug, Clone)]
pub struct NmkView {
    /// The NS: Main first, then the others by ID.
    pub ns: Vec<NsView>,
    /// The cross-repository document tree (every row; each NS picks its rows), a repository and its
    /// only project merged.
    pub tree: Vec<Row>,
    /// The workspace pause waiting for 「确认恢复」.
    pub pause: Option<EnvironmentPause>,
    /// Document changes, newest first, at most [`DOC_CHANGES`].
    pub doc_changes: Vec<NmkDocChange>,
    /// Launch failures and exit statuses by agent ID, e.g. {"n1": "exit 1"}.
    pub statuses: BTreeMap<String, String>,
    /// What the center shows.
    pub center: Center,
    /// The question whose detail panel is open (any state); none beside the overview.
    pub detail: Option<QuestionView>,
    /// The revision the center shows; None while it shows something else.
    pub revision: Option<Arc<Revision>>,
}

impl NmkView {
    /// The NS of `id`, e.g. "main" -> Main's view.
    pub fn ns(&self, id: &str) -> Option<&NsView> {
        self.ns.iter().find(|ns| ns.id == id)
    }

    /// The global 待确认 list grouped by NS (NS with none left out), e.g. [(Main, [d1, d4])].
    pub fn pending_groups(&self) -> impl Iterator<Item = &NsView> {
        self.ns.iter().filter(|ns| !ns.pending.is_empty())
    }

    /// Pending questions over all NS, e.g. 3.
    pub fn pending_total(&self) -> usize {
        self.ns.iter().map(|ns| ns.pending.len()).sum()
    }

    /// Shown document changes the user has not opened, e.g. 2 for two fresh commits.
    pub fn unread_changes(&self) -> usize {
        self.doc_changes.iter().filter(|row| !row.read).count()
    }

    /// The 文档 tree rows of `ns` a front end shows with `unfolded` open (every node starts
    /// folded): each row's index in [`NmkView::tree`] and its fold state, Some(open) when
    /// shown rows sit under it (references never fold). Example: workspace > shop > 导出 all
    /// unfinished, nothing unfolded -> [(0, Some(false))]; {"workspace"} unfolded -> [(0,
    /// Some(true)), (1, Some(false))].
    pub fn doc_rows(
        &self,
        ns: &NsView,
        unfolded: &std::collections::BTreeSet<String>,
    ) -> Vec<(usize, Option<bool>)> {
        self.fold_rows(&ns.tree_shown, unfolded)
    }

    /// The `shown` rows of the tree with `unfolded` open, each with its fold state, as
    /// [`NmkView::doc_rows`] tells it.
    fn fold_rows(
        &self,
        shown: &[bool],
        unfolded: &std::collections::BTreeSet<String>,
    ) -> Vec<(usize, Option<bool>)> {
        // Rows with a shown row right under them: only those fold.
        let mut has_child = vec![false; self.tree.len()];
        for (at, row) in self.tree.iter().enumerate() {
            if shown[at]
                && let Some(parent) = row.parent
            {
                has_child[parent] = true;
            }
        }
        let open = |at: usize| {
            let mut up = self.tree[at].parent;
            while let Some(parent) = up {
                if !unfolded.contains(&self.tree[parent].node) {
                    return false;
                }
                up = self.tree[parent].parent;
            }
            true
        };
        (0..self.tree.len())
            .filter(|&at| shown[at] && open(at))
            .map(|at| {
                let row = &self.tree[at];
                let fold = (has_child[at] && !row.reference).then(|| unfolded.contains(&row.node));
                (at, fold)
            })
            .collect()
    }

    /// The center header of an agent: its NS and name. Example: "c-main" -> "Main · Main
    /// dialogue (c-main)"; "n1" -> "Main · N ui (n1)"; an unknown ID -> itself.
    pub fn agent_title(&self, id: &str, language: crate::data::AppLanguage) -> String {
        for ns in &self.ns {
            if ns.main == id {
                return format!(
                    "{} · {} ({id})",
                    ns.label,
                    crate::i18n::text(language, "Main dialogue")
                );
            }
            if let Some(n) = ns.n.iter().find(|n| n.id == id) {
                return format!("{} · N {} ({id})", ns.label, n.label);
            }
            if let Some(m) = ns.m.iter().find(|m| m.id == id) {
                return format!("{} · M {} ({id})", ns.label, m.label);
            }
        }
        id.to_owned()
    }

    /// The other document of a repository and its only project, which the views show as one, with
    /// what its button says. Example: "shop" -> Some(("Project document", "shop#p1")); "shop#p1"
    /// -> Some(("Repository document", "shop")); with two projects -> None.
    pub fn twin_document(&self, node: &str) -> Option<(&'static str, &str)> {
        self.tree
            .iter()
            .filter(|row| row.merged && !row.reference)
            .find_map(|project| {
                let repo = &self.tree[project.parent?];
                match node {
                    _ if node == repo.node => Some(("Project document", project.node.as_str())),
                    _ if node == project.node => Some(("Repository document", repo.node.as_str())),
                    _ => None,
                }
            })
    }

    /// The readable path of a document node shown in the center, e.g. "shop#p1/t1" -> "shop /
    /// 导出"; a node the tree does not hold -> its ID.
    pub fn doc_title(&self, node: &str) -> String {
        self.tree
            .iter()
            .find(|row| !row.reference && row.node == node)
            .map_or_else(|| node.to_owned(), |row| row.path.clone())
    }
}

/// What the view is built from: data the runtime holds, borrowed for one build.
pub struct ViewSource<'a> {
    /// The workspace ledger.
    pub ledger: &'a Ledger,
    /// Each agent's process by ID; an absent agent has none.
    pub live: &'a BTreeMap<String, Live>,
    /// What the runtime found beside the ledger (git identity, branches behind).
    pub marks: &'a Marks,
    /// The loaded requirement projection (empty before the first load).
    pub requirements: &'a [NmkRequirement],
    /// The reference graph of the same load.
    pub graph: &'a Graph,
    /// Launch failures and exit statuses by agent ID.
    pub statuses: &'a BTreeMap<String, String>,
    /// What the center shows.
    pub center: &'a Center,
    /// The question whose detail panel is open, e.g. Some("d155").
    pub detail: Option<&'a str>,
    /// The revision the center shows, e.g. row 17's.
    pub revision: Option<&'a Arc<Revision>>,
}

/// Build the view. Example: a ledger with NS Main, n1, m1 (c3 open, unclaimed, m1 not running)
/// and k13's question d1 on c3 -> [Main {n: [n1], m: [m1 stall], in_flight: [c3], pending:
/// [d1]}].
pub fn build(source: &ViewSource<'_>) -> NmkView {
    let ledger = source.ledger;
    let mut tree = nmk_tree::rows(source.requirements, ledger, source.graph);
    nmk_tree::merge_lone_projects(&mut tree, source.requirements);
    let mut ids: Vec<&String> = ledger.ns.keys().collect();
    ids.sort_by_key(|id| (id.as_str() != MAIN_NS, id.as_str()));
    let ns = ids
        .into_iter()
        .map(|id| ns_view(source, &tree, id))
        .collect();
    NmkView {
        ns,
        pause: ledger.environment_pause.clone(),
        doc_changes: ledger
            .doc_changes
            .iter()
            .rev()
            .take(DOC_CHANGES)
            .cloned()
            .collect(),
        statuses: source.statuses.clone(),
        center: source.center.clone(),
        // The panel goes with its main dialogue; the overview has the whole width.
        detail: source
            .detail
            .filter(|_| *source.center != Center::Overview)
            .and_then(|id| {
                let question = ledger.questions.get(id)?;
                Some(question_view(source, &tree, id, question))
            }),
        revision: source.revision.cloned(),
        tree,
    }
}

/// One NS's row and tabs. Example: ("main") with m1 spinning -> {spin: true, …}.
fn ns_view(source: &ViewSource<'_>, tree: &[Row], id: &str) -> NsView {
    let ledger = source.ledger;
    let live = |agent: &str| source.live.get(agent).copied().unwrap_or_default();
    let label = ledger
        .ns
        .get(id)
        .map_or_else(String::new, |ns| ns.label.clone());
    let main = main_agent_id(id);
    let mut n: Vec<NRow> = ledger
        .agents
        .iter()
        .filter(|(_, agent)| agent.ns == id && agent.role == AgentRole::N)
        .map(|(agent_id, agent)| NRow {
            id: agent_id.clone(),
            label: agent.label.clone(),
            live: live(agent_id),
        })
        .collect();
    n.sort_by_key(|row| serial(&row.id));
    let m = m_rows(ledger, source.live, source.marks, Some(id));
    let mut in_flight: Vec<Flight> = ledger
        .changes
        .iter()
        .filter(|(_, change)| change.ns == id && change.is_open())
        .map(|(change_id, change)| flight(ledger, change_id, change))
        .collect();
    in_flight.sort_by_key(|flight| serial(&flight.change));
    let pending: Vec<QuestionView> = ledger
        .pending(Some(id))
        .into_iter()
        .map(|(qid, question)| question_view(source, tree, qid, question))
        .collect();
    let route = pending
        .iter()
        .filter(|question| matches!(question.kind, QKind::Route { .. }))
        .count();
    let mut tree_shown = nmk_tree::visible(tree, |row| row.unfinished() && row.in_ns(id));
    for (shown, row) in tree_shown.iter_mut().zip(tree) {
        *shown &= !row.merged;
    }
    let main_live = live(&main);
    let mut notes: BTreeMap<String, Vec<String>> =
        m.iter().map(|row| (row.id.clone(), row.notes())).collect();
    let others = n.iter().map(|row| (&row.id, row.live));
    for (agent, live) in others.chain([(&main, main_live)]) {
        notes.insert(
            agent.clone(),
            unconnected_note(live, agent).into_iter().collect(),
        );
    }
    notes.retain(|_, notes| !notes.is_empty());
    NsView {
        id: id.to_owned(),
        label,
        notes,
        main_live,
        main,
        stall: m.iter().any(|row| row.stall),
        spin: m.iter().any(|row| row.live.spinning),
        route,
        pending,
        in_flight,
        n_tab: NTab::of(tree, ledger, id),
        n,
        m,
        tree_shown,
    }
}

/// A question as the views show it, with its node found through its change (or its Route).
/// Example: d155 of k13 on c34 (node shop#p1/t1/a1) -> {asker: "m1:k13", node_path: "shop /
/// 导出 / 导出 CSV", …}.
fn question_view(
    source: &ViewSource<'_>,
    tree: &[Row],
    id: &str,
    question: &Question,
) -> QuestionView {
    let ledger = source.ledger;
    let node = match &question.kind {
        QKind::Route { node } => Some(node.clone()),
        _ => question
            .change
            .as_ref()
            .and_then(|change| ledger.changes.get(change))
            .map(|change| change.node.clone()),
    };
    let row = node
        .as_deref()
        .and_then(|node| tree.iter().find(|row| !row.reference && row.node == node));
    QuestionView {
        id: id.to_owned(),
        ns: question.ns.clone(),
        asker: question.asker.id(),
        kind: question.kind.clone(),
        change: question.change.clone(),
        node_path: row.map(|row| row.path.clone()),
        document: row.map(|row| row.document.clone()),
        node,
        text: question.text.clone(),
        options: question.options.clone(),
        recommend: question.recommend.clone(),
        detail: question.detail.clone(),
        at: question.at,
        state: question.state.clone(),
        focus: ledger
            .ns
            .get(&question.ns)
            .is_some_and(|ns| ns.focus.as_deref() == Some(id)),
    }
}
