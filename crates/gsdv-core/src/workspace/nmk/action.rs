//! What a front end asks of the NMK view ([`NmkAction`]), applied in the drain: open an NS's
//! main dialogue or an agent, show or close a document, the revision of a document change or the
//! overview, run
//! a 待确认 click, pause and resume the workspace, restart or stop one
//! agent, save the role settings, create an NS. The desktop's
//! actions own its center (a refusal becomes a toast); the Web page's actions
//! run the same shared steps (start, the items given once) without touching them and get the
//! refusal back.
use super::start_wait::Answer;
use super::*;
use crate::nmk_ledger::main_agent_id;
use crate::nmk_view::{Center, NmkAction};

/// Who sent an action: the desktop shows its result in the center; the Web page keeps its own
/// page in the browser, so its actions never write the desktop's center.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// The TUI or GUI of this gsdv.
    Desktop,
    /// The remote Web page.
    Web,
    /// No click: a main dialogue's `m start`, text from the Web page for a stopped agent, or the
    /// restart for saved settings.
    Command,
}

impl Origin {
    /// The journal's name of the origin, e.g. Web -> "web".
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Web => "web",
            Self::Command => "command",
        }
    }
}

impl WorkspaceRuntime {
    /// Apply one desktop action to the workspace at `path`; a refusal becomes a toast.
    /// Example: (/w, OpenNs("main")) -> c-main starts (or keeps running) and shows;
    /// (/w, OpenAgent("n1")) while the lease is not settled -> a toast with the reason.
    pub(super) fn nmk_action(&mut self, path: &Path, action: NmkAction) {
        self.nmk_act(path, action, Origin::Desktop, None);
    }

    /// Apply one action of the Web page to the workspace at `path` right in the drain, then
    /// bring the M processes in line as [`WorkspaceRuntime::handle`] does; the desktop's center
    /// stays as it is. `answer` takes the outcome, later when the click waits
    /// for a check. Example: (/w, OpenNs("main")) -> Ok, c-main runs, the desktop still shows
    /// n1; (/w, Pending("d9")) answered already -> Err("d9: d9 is no longer pending").
    pub fn nmk_web_action(&mut self, path: &Path, action: NmkAction, answer: Answer) {
        self.nmk_act(path, action, Origin::Web, Some(answer));
        self.nmk_reconcile_all();
    }

    /// The one place an action runs; Err carries the refusal as "<what>: <reason>".
    /// Example: (/w, OpenNs("main"), Web) -> c-main runs, nothing shown; (/w, NewNs{"a b"},
    /// Desktop) -> Err("a b: invalid NS ID …"); a document action from the Web -> Err.
    pub(super) fn nmk_apply(
        &mut self,
        path: &Path,
        action: NmkAction,
        origin: Origin,
    ) -> Result<(), String> {
        let Some(index) = self.slot_index_by_path(path) else {
            return Err("NMK workspace not found".to_owned());
        };
        let desktop = origin == Origin::Desktop;
        let (what, result) = match action {
            NmkAction::OpenNs(ns) => {
                let main = main_agent_id(&ns);
                let result = self.nmk_open(index, &main, origin);
                (main, result)
            }
            NmkAction::OpenAgent(id) => {
                let result = self.nmk_open(index, &id, origin);
                (id, result)
            }
            NmkAction::OpenDoc(node) if desktop => {
                self.nmk_show(index, Center::Doc(node));
                return Ok(());
            }
            NmkAction::OpenRevision(id) if desktop => {
                let result = self.nmk_open_revision(index, id);
                (format!("document change {id}"), result)
            }
            NmkAction::OpenOverview => {
                self.nmk_want_history(index);
                if desktop {
                    self.nmk_show(index, Center::Overview);
                }
                return Ok(());
            }
            NmkAction::CloseDoc if desktop => {
                self.nmk_close_page(index);
                return Ok(());
            }
            NmkAction::SaveDoc { node, base, text } if desktop => {
                self.nmk_save_doc(index, node, base, text);
                return Ok(());
            }
            // `nmk_act` turned both into OpenAgent.
            NmkAction::OpenNode { node, .. } => (node, Err("no N of it".to_owned())),
            NmkAction::Pending(id) => (id, Err("nobody answers it".to_owned())),
            NmkAction::OpenDoc(_)
            | NmkAction::OpenRevision(_)
            | NmkAction::CloseDoc
            | NmkAction::SaveDoc { .. } => {
                return Err("only the desktop shows documents".to_owned());
            }
            NmkAction::NewNs { id, label } => {
                let label = if label.trim().is_empty() {
                    id.clone()
                } else {
                    label
                };
                let result = self.nmk_ledger_mut(index).and_then(|ledger| {
                    ledger
                        .add_ns(id.trim(), label.trim())
                        .map_err(|e| e.to_string())
                });
                (id, result)
            }
            NmkAction::SetActive { node, on } => {
                let result = self.nmk_set_active(index, &node, on, None).map(|done| {
                    if !done.no_case.is_empty() {
                        let text = format!(
                            "{}还没有验收 case，先不开工，写上就自动开始",
                            done.no_case.concat()
                        );
                        self.push_toast(text, ToastLevel::Info);
                    }
                });
                (node, result)
            }
            NmkAction::SetListed { ns, key, on } => {
                let result = self.nmk_set_listed(index, &ns, &key, on, None);
                // The refusal names the row itself.
                let name = result?;
                let text = match on {
                    false => {
                        format!("「{name}」从 N 列表移除了，N 标签最下面的「已移除」里能放回来")
                    }
                    true => format!("「{name}」放回 N 列表了"),
                };
                self.push_toast(text, ToastLevel::Info);
                return Ok(());
            }
            NmkAction::Pause => ("NMK".to_owned(), self.nmk_pause(index)),
            NmkAction::ResumePause => ("NMK".to_owned(), self.nmk_resume_pause(index)),
            NmkAction::Agent { id, op, confirmed } => {
                let result = self.nmk_agent_op(index, &id, op, confirmed);
                (id, result)
            }
            NmkAction::SaveSettings(settings) => {
                self.nmk_save_settings(index, *settings);
                return Ok(());
            }
        };
        self.mark_render_dirty();
        result.map_err(|error| format!("{what}: {error}"))
    }

    /// Start agent `id` (or keep its process); the desktop also shows it in its center. One the
    /// user opened is given its 待确认 items (`pending.rs`), and what shows beside the center
    /// follows it; the one gsdv brings back at its start is in the stored place already.
    /// Example: (0, "c-main", Desktop) -> runs and shows; (0, "c-main", Web) -> runs only.
    fn nmk_open(&mut self, index: usize, id: &str, origin: Origin) -> Result<(), String> {
        match origin {
            Origin::Desktop => {
                let before = self.slots[index].data.nmk_settings.place.center.clone();
                self.nmk_start(index, id)?;
                if before.agent() != Some(id) {
                    let agent = self.nmk_ledger(index)?.agents.get(id);
                    (self.present)(Presentation::AgentOpened {
                        path: self.slots[index].data.path.clone(),
                        agent: id.to_owned(),
                        node: agent.and_then(|agent| agent.node.clone()),
                    });
                }
            }
            Origin::Web => self.nmk_ensure_running(index, id)?,
            Origin::Command => return self.nmk_ensure_running(index, id),
        }
        self.nmk_bring_pending(index, id, origin);
        Ok(())
    }
}
