//! The overview page of an NMK workspace (docs/nmk-v2.md §7), front-end-neutral: per NS one
//! timeline row per piece of work ([`WorkRow`]) with a bar per phase, what each waiting row
//! wants, the steps that come next in their order, and what the selected row's strip tells
//! ([`WorkRow::story`]). Built from what the runtime holds when that changed, never per frame;
//! zoom, pan and the place of a time are [`window`]'s.
use crate::data::{AppLanguage, WorkflowAgentTargetKind};
use crate::nmk_history::{History, Span};
use crate::nmk_ledger::{Asker, Change, Ledger, MAIN_NS, QKind, QState};
use crate::nmk_model::NmkRequirement;
use crate::nmk_read::{Live, Phase, Stage, TodoScope, TodoStep, Why, asked, todo};
use crate::spec_graph::Graph;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

mod next;
mod page;
mod window;
pub mod words;

pub use page::{Link, PageState};
pub use window::{Axis, Window, clock};

/// Where a row stands from top to bottom, e.g. You above Stuck.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Waits for the user.
    You,
    /// Stuck until the user does something.
    Stuck,
    /// In progress.
    Doing,
    /// Not started.
    Next,
    /// Landed or cancelled.
    Done,
}

/// One bar of a row, e.g. Verify 10:29-10:32 "没过：用例「重名」".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bar {
    /// Its phase.
    pub phase: Phase,
    /// Unix ms when it began.
    pub from: u64,
    /// Unix ms when it ended; None while it grows with now.
    pub to: Option<u64>,
    /// What came of it or why, for the story; often empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// One row of the timeline, e.g. c12 「重名处理」 of m1, waiting for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkRow {
    /// Its identity while the page is open: "c12", a step's node ID, "d7" or "m1/behind".
    pub key: String,
    /// Where it stands.
    pub group: Group,
    /// Its title, e.g. "c12 重名处理".
    pub title: String,
    /// Its M, e.g. Some("m1"); None for a step no M owns and an item of gsdv or a main dialogue.
    pub m: Option<String>,
    /// What happened, oldest first; empty for a step not started.
    pub bars: Vec<Bar>,
    /// The column of a step not started, e.g. 0 when it is free.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    /// What it wants or waits for, written right of now, e.g. "等你：覆盖还是改名？"; empty while
    /// it runs or is done.
    pub text: String,
    /// The pending question a click on the text opens, e.g. Some("d7").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    /// Its step, whose document opens, e.g. Some("shop#p1/t1/a1b2c3").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// How it ended, e.g. "已取消"; empty for one that landed or is not done.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub end: String,
}

/// One NS of the page, e.g. download: 1 for you, 1 stuck, 12 of 18 steps done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NsOverview {
    /// NS ID, e.g. "main".
    pub id: String,
    /// Its name, e.g. "Main".
    pub label: String,
    /// Rows that wait for the user (the orange count of its tab).
    pub you: usize,
    /// Rows that are stuck (the red count).
    pub stuck: usize,
    /// Its finished steps.
    pub done: usize,
    /// All its steps.
    pub steps: usize,
    /// Its rows from top to bottom.
    pub rows: Vec<WorkRow>,
}

/// The page: one tab per NS, Main first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Overview {
    /// The NS in the order of the NS list.
    pub ns: Vec<NsOverview>,
}

/// What the page is built from: data the runtime holds, borrowed for one build.
pub struct OverviewSource<'a> {
    /// The workspace ledger.
    pub ledger: &'a Ledger,
    /// The loaded requirement projection.
    pub requirements: &'a [NmkRequirement],
    /// The reference graph of the same load.
    pub graph: &'a Graph,
    /// Each agent's process by ID.
    pub live: &'a BTreeMap<String, Live>,
    /// The past, as far as the journal was read.
    pub history: &'a History,
    /// Where everything stands now, by change ID or M mark, e.g. {"c12": You because …}.
    pub stages: &'a BTreeMap<String, Stage>,
    /// The UI language.
    pub language: AppLanguage,
}

/// Build the page. Example: c12 of Main asked about, c14 developing, a step after c14 -> [Main
/// {you: 1, rows: [c12, c14, the step]}].
pub fn build(source: &OverviewSource<'_>) -> Overview {
    let ledger = source.ledger;
    let titles: HashMap<&str, &str> = source
        .requirements
        .iter()
        .map(|node| (node.spec_id.as_str(), node.label.trim()))
        .collect();
    let mut rows: BTreeMap<&str, Vec<WorkRow>> = BTreeMap::new();
    let mut shown = HashSet::new();
    for (id, change) in &ledger.changes {
        let Some(row) = change_row(source, &titles, id, change) else {
            continue;
        };
        if row.group == Group::You {
            shown.extend(row.question.clone());
        }
        rows.entry(&change.ns).or_default().push(row);
    }
    for (id, question) in &ledger.questions {
        if question.state == QState::Pending && !shown.contains(id) {
            let row = question_row(source, id, question);
            rows.entry(&question.ns).or_default().push(row);
        }
    }
    for (key, stage) in source.stages {
        if let Some((m, _)) = key.split_once('/')
            && let Some(agent) = ledger.agents.get(m)
        {
            let row = mark_row(source, key, m, &agent.label, stage);
            rows.entry(&agent.ns).or_default().push(row);
        }
    }
    let left = todo(ledger, source.requirements, source.graph, TodoScope::All);
    let steps: Vec<&TodoStep> = left
        .not_started
        .iter()
        .chain(&left.unowned)
        .chain(&left.waiting)
        .collect();
    for (step, column) in steps.iter().zip(next::columns(&steps, source.graph)) {
        let row = next_row(source, &titles, step, column);
        if let Some((ns, _)) = ledger.ns.get_key_value(&step.ns) {
            rows.entry(ns).or_default().push(row);
        }
    }
    let mut count: HashMap<&str, (usize, usize)> = HashMap::new();
    for step in source.requirements {
        if step.kind == WorkflowAgentTargetKind::Step {
            let owner = ledger.owner_of(&step.spec_id);
            let ns = owner
                .and_then(|m| ledger.agents.get(m))
                .map_or(MAIN_NS, |agent| agent.ns.as_str());
            let (done, all) = count.entry(ns).or_default();
            *done += usize::from(step.completed);
            *all += 1;
        }
    }
    let mut ids: Vec<&String> = ledger.ns.keys().collect();
    ids.sort_by_key(|id| (id.as_str() != MAIN_NS, id.as_str()));
    let ns = ids
        .into_iter()
        .map(|id| {
            let mut rows = rows.remove(id.as_str()).unwrap_or_default();
            // Stable: steps keep the documents' order within a column.
            rows.sort_by_key(order);
            let (done, steps) = count.get(id.as_str()).copied().unwrap_or_default();
            let of = |group| rows.iter().filter(|row| row.group == group).count();
            NsOverview {
                id: id.clone(),
                label: ledger.ns[id].label.clone(),
                you: of(Group::You),
                stuck: of(Group::Stuck),
                done,
                steps,
                rows,
            }
        })
        .collect();
    Overview { ns }
}

/// The place of a row: its group; what waits longest first, next steps by column, the newest
/// finished first. Example: You since 10:00 before You since 10:20 before Stuck.
fn order(row: &WorkRow) -> (Group, u64) {
    let place = match row.group {
        Group::You | Group::Stuck => row.since(),
        Group::Doing => row.bars.first().map_or(0, |bar| bar.from),
        Group::Next => row.column.unwrap_or(0) as u64,
        Group::Done => u64::MAX - row.end_at().unwrap_or(0),
    };
    (row.group, place)
}

/// A change by its ID and step title, e.g. "c7" -> "c7 失败重试"; unknown -> "c7".
fn change_name(ledger: &Ledger, titles: &HashMap<&str, &str>, id: &str) -> String {
    ledger.changes.get(id).map_or_else(
        || id.to_owned(),
        |change| {
            let title = titles.get(change.node.as_str()).copied();
            format!("{id} {}", title.unwrap_or(change.text.trim()))
        },
    )
}

/// The row of a change; None for one cancelled before the journal knew it. Example: c12 with d7
/// pending -> {You, bars: [Dev, Verify, Dev, You], text: "等你：覆盖还是改名？", question: d7}.
fn change_row(
    source: &OverviewSource<'_>,
    titles: &HashMap<&str, &str>,
    id: &str,
    change: &Change,
) -> Option<WorkRow> {
    let (ledger, language) = (source.ledger, source.language);
    let ended = change
        .landed_at
        .or(change.cancelled.as_ref().map(|cancel| cancel.at));
    let mut spans = source.history.spans(id);
    let stage = source.stages.get(id).filter(|_| ended.is_none());
    if let Some(last) = spans.last_mut()
        && last.to.is_none()
    {
        last.to = ended;
    }
    // Nothing in the journal: only what the ledger itself has a time for.
    if spans.is_empty() {
        spans.extend(match (ended, stage) {
            (Some(at), _) if change.landed_at.is_some() => Some(Span {
                phase: Phase::Land,
                why: None,
                from: at,
                to: ended,
            }),
            (None, Some(stage)) => {
                let since = change.state_since.as_ref().map(|mark| mark.at);
                Some(Span {
                    phase: stage.phase,
                    why: stage.why.as_ref(),
                    from: since.unwrap_or(change.at),
                    to: None,
                })
            }
            _ => return None,
        });
    }
    let name = |id: &str| change_name(ledger, titles, id);
    let bars = bars(&spans, &name, language);
    let group = match stage.map(|stage| stage.phase) {
        _ if ended.is_some() => Group::Done,
        Some(Phase::You) => Group::You,
        Some(Phase::Stuck) => Group::Stuck,
        _ => Group::Doing,
    };
    let text = match stage {
        Some(Stage {
            phase: phase @ (Phase::You | Phase::Stuck | Phase::Wait),
            why,
        }) => match why {
            // Nobody took it: whether its M has nothing on its hands says who should.
            Some(Why::Unclaimed) if idle(source, &change.m) => {
                i18n_arg(language, "no K on it yet, {detail} is idle", &change.m)
            }
            Some(why @ Why::Unclaimed) => words::why(why, &name, language),
            Some(why) => words::wanted(*phase, &words::why(why, &name, language), language),
            None => String::new(),
        },
        _ => String::new(),
    };
    Some(WorkRow {
        key: id.to_owned(),
        group,
        title: name(id),
        m: Some(change.m.clone()),
        bars,
        column: None,
        text,
        question: (group == Group::You)
            .then(|| asked(ledger, id, change).map(str::to_owned))
            .flatten(),
        node: Some(change.node.clone()),
        end: if change.cancelled.is_some() {
            crate::i18n::text(language, "Cancelled").to_owned()
        } else {
            String::new()
        },
    })
}

/// The bars of a change's stretches, each with its note: what a verification came to stands on
/// the verification, not on the work after it. Example: [Verify, Dev because of 「重名」] ->
/// [Verify "没过：用例「重名」", Dev].
fn bars(spans: &[Span<'_>], name: &dyn Fn(&str) -> String, language: AppLanguage) -> Vec<Bar> {
    let mut bars: Vec<Bar> = Vec::new();
    for span in spans {
        let note = span
            .why
            .as_ref()
            .map_or_else(String::new, |why| words::why(why, name, language));
        let result = matches!(
            span.why,
            Some(Why::Case(_) | Why::Failed(_) | Why::Returned(_) | Why::Conflict)
        );
        let first = bars.is_empty();
        let before = bars
            .last_mut()
            .filter(|bar| matches!(bar.phase, Phase::Verify | Phase::Land));
        let own = match before {
            Some(bar) if result => {
                bar.note = note;
                String::new()
            }
            // Developed on after a question: the verification before that says it.
            None if result && !first => String::new(),
            _ => note,
        };
        bars.push(Bar {
            phase: span.phase,
            from: span.from,
            to: span.to,
            note: own,
        });
    }
    bars
}

/// The row of a pending question no change row shows: a proposal, the lease, a second question
/// on one change. Titled by who asked (a K by its M). Example: d9 of c-main -> {title: "Main
/// 主对话", text: "等你：新建 NS search？", question: d9}.
fn question_row(
    source: &OverviewSource<'_>,
    id: &str,
    question: &crate::nmk_ledger::Question,
) -> WorkRow {
    let (ledger, language) = (source.ledger, source.language);
    let m = question.asker.m().map(str::to_owned);
    let title = match &question.asker {
        Asker::Gsdv => "gsdv".to_owned(),
        Asker::Main { .. } => {
            let ns = ledger.ns.get(&question.ns).map(|ns| ns.label.as_str());
            format!(
                "{} {}",
                ns.unwrap_or(&question.ns),
                crate::i18n::text(language, "Main dialogue")
            )
        }
        Asker::M { id } | Asker::K { m: id, .. } => m_name(ledger, id),
    };
    let text = question.text.trim().lines().next().unwrap_or_default();
    let node = match &question.kind {
        QKind::Route { node, .. } => Some(node.clone()),
        _ => question
            .change
            .as_ref()
            .and_then(|change| ledger.changes.get(change))
            .map(|change| change.node.clone()),
    };
    WorkRow {
        key: id.to_owned(),
        group: Group::You,
        title: format!("{id} {title}"),
        m,
        bars: vec![Bar {
            phase: Phase::You,
            from: question.at,
            to: None,
            note: text.to_owned(),
        }],
        column: None,
        text: words::wanted(Phase::You, text, language),
        question: Some(id.to_owned()),
        node,
        end: String::new(),
    }
}

/// An M by ID and name, e.g. "m1" -> "m1 alpha".
fn m_name(ledger: &Ledger, id: &str) -> String {
    ledger
        .agents
        .get(id)
        .map_or_else(|| id.to_owned(), |agent| format!("{id} {}", agent.label))
}

/// The row of an M's own mark, e.g. "m1/behind" -> {Stuck, title: "m1 alpha", text: "卡住：目标分支
/// 落后远端：…"}.
fn mark_row(
    source: &OverviewSource<'_>,
    key: &str,
    m: &str,
    label: &str,
    stage: &Stage,
) -> WorkRow {
    let name = |id: &str| id.to_owned();
    let what = stage
        .why
        .as_ref()
        .map_or_else(String::new, |why| words::why(why, &name, source.language));
    WorkRow {
        key: key.to_owned(),
        group: Group::Stuck,
        title: format!("{m} {label}"),
        m: Some(m.to_owned()),
        bars: bars(&source.history.spans(key), &name, source.language),
        column: None,
        text: words::wanted(Phase::Stuck, &what, source.language),
        question: None,
        node: None,
        end: String::new(),
    }
}

/// The row of a step not started: what it waits for by title, or its M when it is free. Example:
/// 「限速面板」 after c15 -> {column: 1, text: "等 c15 限速开关"}; free, of m1 with nothing to do ->
/// {column: 0, text: "m1 空闲"}.
fn next_row(
    source: &OverviewSource<'_>,
    titles: &HashMap<&str, &str>,
    step: &TodoStep,
    column: usize,
) -> WorkRow {
    let (ledger, language) = (source.ledger, source.language);
    let text = if !step.waits.is_empty() {
        let names: Vec<String> = step
            .waits
            .iter()
            .map(|node| {
                let change = ledger
                    .changes
                    .iter()
                    .find(|(_, change)| change.node == *node && change.is_open());
                match change {
                    Some((id, _)) => change_name(ledger, titles, id),
                    None => titles
                        .get(node.as_str())
                        .unwrap_or(&node.as_str())
                        .to_string(),
                }
            })
            .collect();
        words::wanted(Phase::Wait, &names.join("、"), language)
    } else {
        match &step.m {
            Some(m) if idle(source, m) => i18n_arg(language, "{detail} is idle", m),
            Some(m) => m.clone(),
            None => crate::i18n::text(language, "no M owns it").to_owned(),
        }
    };
    WorkRow {
        key: step.node.clone(),
        group: Group::Next,
        title: step.title.clone(),
        m: step.m.clone(),
        bars: Vec::new(),
        column: Some(column),
        text,
        question: None,
        node: Some(step.node.clone()),
        end: String::new(),
    }
}

/// Whether M `m` has nothing on its hands: in no turn, and no K of it on an open change that is
/// its to move. Example: m1 at rest, c15 of it verifying -> true; k13 developing c14 -> false.
fn idle(source: &OverviewSource<'_>, m: &str) -> bool {
    let ledger = source.ledger;
    let busy = source
        .live
        .get(m)
        .is_some_and(|live| live.activity.in_turn());
    !busy
        && !ledger.changes.iter().any(|(id, change)| {
            change.m == m
                && change.is_open()
                && ledger.change_k(id).is_some()
                && crate::nmk_read::needs_m(ledger, id, change)
        })
}

/// A translated text with its one detail, e.g. ("{detail} is idle", "m1") -> "m1 空闲".
fn i18n_arg(language: AppLanguage, source: &'static str, detail: &str) -> String {
    crate::i18n::text_with_arg(language, source, "{detail}", detail)
}

/// One part of a row's story, e.g. {phase: Some(Verify), text: "验证 3m 没过：用例「重名」"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryPart {
    /// The phase it is about, for its color; None for words around it.
    pub phase: Option<Phase>,
    /// Its text.
    pub text: String,
}

impl WorkRow {
    /// When it ended, e.g. landed at 10:40 -> Some; going on -> None.
    pub fn end_at(&self) -> Option<u64> {
        self.bars.last()?.to
    }

    /// Since when it is in its last phase, over pauses of gsdv; 0 without a bar. Example: [Dev,
    /// You 10:40-11:00, You 11:05-] -> 10:40.
    fn since(&self) -> u64 {
        let last = self.bars.last().map(|bar| bar.phase);
        let run = self.bars.iter().rev();
        run.take_while(|bar| Some(bar.phase) == last)
            .last()
            .map_or(0, |bar| bar.from)
    }

    /// Whether it grows with now, e.g. in progress -> true; a next step -> false.
    pub fn live(&self) -> bool {
        self.bars.last().is_some_and(|bar| bar.to.is_none())
    }

    /// The strip's first line: title, M, how long it took in all, how it ended. Example: "c12
    /// 重名处理 · m1 · 1h10m".
    pub fn head(&self, now: u64) -> String {
        let mut parts = vec![self.title.clone()];
        parts.extend(self.m.clone().filter(|m| !self.title.starts_with(m)));
        if let Some(first) = self.bars.first() {
            let end = self.end_at().unwrap_or(now);
            parts.push(words::duration(end.saturating_sub(first.from)));
        }
        parts.extend(Some(self.end.clone()).filter(|end| !end.is_empty()));
        parts.join(" · ")
    }

    /// The strip's second line: each phase with its length and what came of it; the last one says
    /// what is wanted in full. Example: ["开发 32m", "验证 3m 没过：用例「重名」", "开发 23m",
    /// "等你 12m：覆盖还是改名？"]; a next step -> ["等 c15 限速开关"].
    pub fn story(&self, now: u64, language: AppLanguage) -> Vec<StoryPart> {
        if self.bars.is_empty() {
            return vec![StoryPart {
                phase: None,
                text: self.text.clone(),
            }];
        }
        // A pause of gsdv splits a phase on the timeline, not in the story.
        let mut parts: Vec<(Phase, u64, &str)> = Vec::new();
        for bar in &self.bars {
            let took = bar.to.unwrap_or(now).saturating_sub(bar.from);
            match parts.last_mut() {
                Some((phase, all, note)) if *phase == bar.phase => {
                    *all += took;
                    if !bar.note.is_empty() {
                        *note = &bar.note;
                    }
                }
                _ => parts.push((bar.phase, took, &bar.note)),
            }
        }
        // The moments until a K took it are not worth a word once over.
        let going = parts.pop();
        parts.retain(|(phase, took, _)| *phase != Phase::Wait || *took >= 60_000);
        parts.extend(going);
        let last = parts.len() - 1;
        parts
            .into_iter()
            .enumerate()
            .map(|(at, (phase, took, note))| {
                let mut text = format!(
                    "{} {}",
                    words::phase(phase, language),
                    words::duration(took)
                );
                let asks = matches!(phase, Phase::You | Phase::Stuck | Phase::Wait);
                if !note.is_empty() && (at == last || !asks) {
                    text.push_str(if asks { "：" } else { " " });
                    text.push_str(note);
                }
                StoryPart {
                    phase: Some(phase),
                    text,
                }
            })
            .collect()
    }
}

impl NsOverview {
    /// The rows a window shows from `from` on, and how many finished ones ended before it: they
    /// come back when the user zooms out or pans. Example: 2 h, c31 landed yesterday -> ([…], 1).
    pub fn shown(&self, from: u64) -> (Vec<&WorkRow>, usize) {
        let rows: Vec<&WorkRow> = self
            .rows
            .iter()
            .filter(|row| row.group != Group::Done || row.end_at().is_some_and(|end| end >= from))
            .collect();
        let hidden = self.rows.len() - rows.len();
        (rows, hidden)
    }

    /// When its oldest work began, e.g. for how far back a pan goes; `now` without any.
    pub fn oldest(&self, now: u64) -> u64 {
        let first = self.rows.iter().filter_map(|row| row.bars.first());
        first.map(|bar| bar.from).min().unwrap_or(now)
    }

    /// Whether anything grows with now, e.g. a change in progress -> true; all landed -> false.
    pub fn live(&self) -> bool {
        self.rows.iter().any(WorkRow::live)
    }
}

impl Overview {
    /// The NS of `id`, e.g. "main" -> Main's tab.
    pub fn ns(&self, id: &str) -> Option<&NsOverview> {
        self.ns.iter().find(|ns| ns.id == id)
    }
}
