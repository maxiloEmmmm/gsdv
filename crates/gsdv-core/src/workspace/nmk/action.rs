//! What a front end asks of the NMK view ([`NmkAction`]), applied in the drain: show an NS's
//! main dialogue, open an agent, show or close a document, the revision of a document change or the
//! overview, run
//! a 待确认 click, pause and resume the workspace, restart or stop one
//! agent, save the role settings, create, rename or remove an NS. The desktop's
//! actions own its center (a refusal becomes a toast); the Web page's actions
//! run the same shared steps (start, the items given once) without touching them and get the
//! refusal back.
use super::start_wait::Answer;
use super::*;
use crate::nmk_ledger::main_agent_id;
use crate::nmk_view::{Center, Named, NmkAction};

/// Who sent an action: the desktop shows its result in the center; the Web page keeps its own
/// page in the browser, so its actions never write the desktop's center; nor do gsdv's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    /// The TUI or GUI of this gsdv.
    Desktop,
    /// The remote Web page.
    Web,
    /// gsdv itself, for a 待确认 item left lying (`click_due.rs`).
    Auto,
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
            Self::Auto => "auto",
            Self::Command => "command",
        }
    }
}

impl WorkspaceRuntime {
    /// Apply one desktop action to the workspace at `path`; a refusal becomes a toast.
    /// Example: (/w, OpenNs("main")) -> c-main shows, running or not;
    /// (/w, OpenAgent("n1")) while the lease is not settled -> a toast with the reason.
    pub(super) fn nmk_action(&mut self, path: &Path, action: NmkAction) {
        self.nmk_act(path, action, Origin::Desktop, None);
    }

    /// Apply one action of the Web page to the workspace at `path` right in the drain, then
    /// bring the M processes in line as [`WorkspaceRuntime::handle`] does; the desktop's center
    /// stays as it is. `answer` takes the outcome, later when the click waits
    /// for a check. Example: (/w, OpenNs("main")) -> Ok, nothing starts, the desktop still shows
    /// n1; (/w, Pending("d9")) answered already -> Err("d9: d9 is no longer pending").
    pub fn nmk_web_action(&mut self, path: &Path, action: NmkAction, answer: Answer) {
        self.nmk_act(path, action, Origin::Web, Some(answer));
        self.nmk_reconcile_all();
    }

    /// The one place an action runs; Err carries the refusal as "<what>: <reason>".
    /// Example: (/w, OpenNs("main"), Web) -> nothing starts, nothing shown; (/w, NewNs{"a b"},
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
                // Looking at an NS starts nothing: its line in the center does.
                let result = match self.nmk_agent_running(index, &main) {
                    true => self.nmk_open(index, &main, origin),
                    false => self.nmk_look_at(index, &main, origin),
                };
                (main, result)
            }
            NmkAction::OpenAgent(id) => {
                let result = self.nmk_open(index, &id, origin);
                (id, result)
            }
            NmkAction::ReturnTo(id) => {
                let result = match self.nmk_comes_back_running(index, &id) {
                    true => self.nmk_open(index, &id, origin),
                    false => self.nmk_look_at(index, &id, origin),
                };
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
                let result = self.nmk_new_ns(index, (&id, &label), "user").map(|new| {
                    // The user made it to talk in it.
                    let main = NmkAction::OpenAgent(main_agent_id(&new.id));
                    self.nmk_act(path, main, origin, None);
                });
                (id, result)
            }
            NmkAction::Rename { of, name } => {
                let result = self.nmk_rename(index, &of, &name, "user").map(drop);
                let (Named::Ns(id) | Named::Agent(id)) = of;
                (id, result)
            }
            NmkAction::RemoveNs(ns) => {
                // The refusal names the NS itself.
                let name = self.nmk_remove_ns(index, &ns, "user")?;
                let text =
                    format!("NS「{name}」移除了，文档、分支和对话都还在；新建同名的 NS 就回来");
                self.push_toast(text, ToastLevel::Info);
                return Ok(());
            }
            NmkAction::SetActive { node, on } => {
                let result = self.nmk_set_active(index, &node, on, None).map(|done| {
                    if !done.no_case.is_empty() {
                        let text = format!("{}，先不开工，写上就自动开始", done.no_case.join("；"));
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
                        format!("「{name}」从 N 列表移除了；勾上「显示已完成和已移除」能放回来")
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
                self.nmk_tell_opened(index, id, &before);
            }
            Origin::Web | Origin::Auto => {
                self.launch_nmk_agent(index, id, Some(origin))?;
                self.mark_render_dirty();
            }
            Origin::Command => return self.nmk_ensure_running(index, id),
        }
        self.nmk_bring_pending(index, id, origin);
        Ok(())
    }

    /// Show agent `id` on the desktop without starting it; the Web page has a page of its own for it.
    /// Example: (0, "c-shop", Desktop) not running -> its title and how to start it in the center; an
    /// unknown agent -> Err.
    pub(super) fn nmk_look_at(
        &mut self,
        index: usize,
        id: &str,
        origin: Origin,
    ) -> Result<(), String> {
        if !self.nmk_ledger(index)?.agents.contains_key(id) {
            return Err(format!("no agent {id} in this workspace's ledger"));
        }
        if origin == Origin::Desktop {
            let before = self.slots[index].data.nmk_settings.place.center.clone();
            self.nmk_show(index, Center::Agent(id.to_owned()));
            self.nmk_tell_opened(index, id, &before);
        }
        Ok(())
    }

    /// Agent `id` took the place of `before` in the center: what shows beside it follows. Example:
    /// n1 opened over c-main -> its document at the right; c-main shown again after a restart -> no
    /// change.
    fn nmk_tell_opened(&self, index: usize, id: &str, before: &Center) {
        if before.agent() == Some(id) {
            return;
        }
        let agent = self.nmk_ledger(index).ok();
        let agent = agent.and_then(|ledger| ledger.agents.get(id));
        (self.present)(Presentation::AgentOpened {
            path: self.slots[index].data.path.clone(),
            agent: id.to_owned(),
            node: agent.and_then(|agent| agent.node.clone()),
        });
    }
}
