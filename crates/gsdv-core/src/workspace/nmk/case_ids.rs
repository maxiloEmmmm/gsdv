//! Case IDs are gsdv's own bookkeeping: before a step's document becomes what a K works by
//! (`start`, `declare`, `amend`, an `answer` that renews the snapshot) and when a `result` reads
//! its cases, every case without an ID gets one, committed on the spec branch. Nothing else in
//! the document changes, and IDs are left out of a node's digest, so nobody is mailed about it. A
//! malformed section is refused there, naming the document, the line and what to write.
use super::cmd::{Caller, Handled, Later, Out, refuse};
use super::spec_document::{SpecDocument, Written};
use super::*;
use serde_json::json;

/// The steps of a command, each with the spec branch commit that has all its case IDs, by graph
/// ID, e.g. {"shop#p1/t1/a1b2c3": "3f2a…"}; a step not read from its spec branch is left out.
pub(super) type Numbered = BTreeMap<String, String>;

/// The rest of a command once its steps are numbered; it may take the reply for more background
/// work.
type Then = Box<
    dyn FnOnce(&mut WorkspaceRuntime, &Caller, &Numbered, &mut Option<Later>) -> Handled + Send,
>;

/// A step whose cases get their IDs.
#[derive(Debug, Clone)]
pub(super) struct StepCases {
    /// Its document on the spec branch.
    document: SpecDocument,
    /// Its ID in the document, e.g. "a1b2c3".
    step: String,
}

impl StepCases {
    /// The cases of the step with graph ID `node` in `document`. Example: (t1.md on main,
    /// "shop#p1/t1/a1b2c3") -> step a1b2c3 there.
    pub(super) fn new(document: SpecDocument, node: &str) -> Self {
        Self {
            document,
            step: node.rsplit('/').next().unwrap_or(node).to_owned(),
        }
    }

    /// Give every case of the step an ID and return the document that has them. Example: a
    /// committed "#### 导出 case" -> main one commit further with "#### 导出 case {#k3f9}"; two
    /// cases with one ID -> Err("gsdv-spec/ps/p1.app/t1.md line 9: case ID k3f9 is already …").
    pub(super) async fn number(&self) -> Result<Written, String> {
        let shown = self.document.path.display();
        let message = format!("spec({}): case ID", self.step);
        let what = format!("writing the case IDs of step {}", self.step);
        self.document
            .rewrite(&message, &what, |doc| {
                crate::nmk_spec::number_cases(doc, &self.step)
                    .map_err(|error| format!("{shown} {error:#}"))
            })
            .await
    }
}

/// The steps of a command were numbered, or why not.
pub struct CasesNumbered {
    /// Who runs the command.
    caller: Caller,
    /// The commits, or the refusal.
    outcome: Result<Numbered, String>,
    /// A document was committed: the workflow is read again.
    changed: bool,
    /// The rest of the command.
    then: Then,
    /// The reply.
    later: Later,
}

/// Number each step in turn; `changed` tells whether anything was committed, also when a later
/// one is refused. Example: [(s1, …), (s2, …)], s2 malformed -> Err(…), changed when s1 was.
async fn number_all(
    steps: Vec<(String, StepCases)>,
    changed: &mut bool,
) -> Result<Numbered, String> {
    let mut commits = Numbered::new();
    for (node, step) in steps {
        let written = step.number().await?;
        *changed |= written.changed;
        commits.insert(node, written.commit);
    }
    Ok(commits)
}

impl WorkspaceRuntime {
    /// Where the cases of step `node` are numbered; None when the latest load has no such step or
    /// did not read it from its spec branch (then it gives no snapshot either).
    /// Example: "shop#p1/t1/a1b2c3" -> its task file on shop's main, step a1b2c3.
    fn nmk_step_cases(&self, index: usize, node: &str) -> Option<StepCases> {
        let found = self
            .nmk_spec_node(index, node)
            .filter(|found| found.kind == crate::data::WorkflowAgentTargetKind::Step)?;
        self.nmk_facts(index).spec_heads.get(&found.repo)?;
        let document = self.nmk_spec_document(index, found).ok()?;
        Some(StepCases::new(document, node))
    }

    /// Number the cases of `nodes` off the drain, then run `then` in the drain with the commits;
    /// a step that cannot be numbered refuses the command. Example: m1 `start` on a step whose
    /// cases have no ID -> IDs committed, then the change is opened.
    pub(super) fn nmk_number_cases(
        &self,
        caller: &Caller,
        nodes: Vec<String>,
        later: &mut Option<Later>,
        then: Then,
    ) -> Handled {
        let Some(later) = later.take() else {
            return Err(refuse("this reply cannot wait"));
        };
        let steps: Vec<(String, StepCases)> = nodes
            .into_iter()
            .filter_map(|node| {
                let step = self.nmk_step_cases(caller.index, &node)?;
                Some((node, step))
            })
            .collect();
        let tx = self.app_event_tx.clone();
        let caller = caller.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut changed = false;
            let outcome = number_all(steps, &mut changed).await;
            (tx)(RuntimeEvent::Spec(
                super::spec_event::SpecEvent::CasesNumbered(Box::new(CasesNumbered {
                    caller,
                    outcome,
                    changed,
                    then,
                    later,
                })),
            ));
        });
        // The reply was taken; this value is not sent.
        Ok(Out {
            text: String::new(),
            json: json!({}),
        })
    }

    /// The steps were numbered: run the rest of the command and answer, unless it keeps the
    /// reply; then release holds whose waits are done, as after any command.
    /// Example: `start` numbered -> "开了 c35 …"; refused -> its reason, no change opened.
    pub(super) fn nmk_cases_numbered(&mut self, done: CasesNumbered) {
        let CasesNumbered {
            mut caller,
            outcome,
            changed,
            then,
            later,
        } = done;
        let path = later.path().to_path_buf();
        let Some(index) = self.slot_index_by_path(&path) else {
            return self.nmk_finish(later, Err(refuse("the workspace is closed")));
        };
        caller.index = index;
        let mut later = Some(later);
        let handled = outcome
            .map_err(refuse)
            .and_then(|commits| then(self, &caller, &commits, &mut later));
        if let Some(later) = later {
            self.nmk_finish(later, handled);
        }
        self.nmk_release_waits(index);
        if changed {
            (self.present)(Presentation::Refresh(path));
        }
    }
}
