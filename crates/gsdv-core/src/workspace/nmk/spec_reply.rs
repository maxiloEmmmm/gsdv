//! Held replies of spec writes: a reply goes out only once the installed load has the commit
//! (and shows a created node), so the caller's next command finds what it wrote; a load that
//! could not read the repository answers with its reason. The loaded spec head decides, never
//! a count of loads ([`super::load_check`]). While held, the reply also names who wrote the
//! commit, for the routing of the nodes it changed ([`super::doc_route`]).
use super::cmd::Responder;
use super::load_check::{self, LoadChecked, LoadVerdict, Loaded};
use super::spec::{SpecMeta, spec_out};
use super::*;
use serde_json::{Value, json};

/// A held reply of a spec write, e.g. n1's add-task bftc until the load that has
/// `orbit-api#cmyr/bftc`.
pub struct SpecReplyWait {
    /// Graph ID of the node it created; None for an edit.
    spec_id: Option<String>,
    /// The graph IDs the write is about: every node it created, else the edited one, e.g.
    /// ["shop#p1/t1/a1b2c3"].
    pub(super) nodes: Vec<String>,
    /// Who wrote it, e.g. "n1".
    pub(super) editor: String,
    /// Its `--why`, e.g. Some("导出只保留 CSV"); None for a plain agent.
    pub(super) why: Option<String>,
    /// The reply so far (`commit`, `repo_rel`, …; `routed` is added by the load).
    pub(super) value: Value,
    /// The caller waiting for it.
    responder: Responder,
    /// The repository written, workspace-relative, e.g. "svc/a".
    pub(super) repo: PathBuf,
    /// The spec commit, e.g. "3f2a…".
    commit: String,
    /// A git check of the loaded head against the commit is running.
    checking: bool,
}

/// The note of a reply whose committed node the load that read the commit does not show.
/// Example: ("a#wehg", {branch: "main", commit: "5f13…"}, "the latest load could not read a's
/// spec branch: …") -> "a#wehg is committed on main (5f13…) but the latest load could not …".
fn unloaded_note(spec_id: &str, value: &Value, why: &str) -> String {
    let branch = value["branch"].as_str().unwrap_or_default();
    let commit = value["commit"].as_str().unwrap_or_default();
    format!("{spec_id} is committed on {branch} ({commit}) but {why}")
}

impl WorkspaceRuntime {
    /// Hold the reply of a committed spec write until a load has it. Example: n1's add-step
    /// -> waits; [`Self::nmk_release_spec_replies`] sends it with the routing of its nodes.
    pub(super) fn nmk_hold_spec_reply(
        &mut self,
        index: usize,
        meta: SpecMeta,
        value: Value,
        responder: Responder,
    ) {
        let mut nodes: Vec<String> = value["created"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        nodes.extend(value["spec_id"].as_str().map(str::to_owned));
        // A creating write is about what it created, not the parent it went into.
        if nodes.is_empty() {
            nodes.extend(meta.node.clone());
        }
        nodes.dedup();
        let wait = SpecReplyWait {
            spec_id: value["spec_id"].as_str().map(str::to_owned),
            nodes,
            editor: meta.editor,
            why: meta.why,
            repo: PathBuf::from(value["repo_rel"].as_str().unwrap_or_default()),
            commit: value["commit"].as_str().unwrap_or_default().to_owned(),
            value,
            responder,
            checking: false,
        };
        let path = self.slots[index].data.path.clone();
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .spec_replies
            .push(wait);
        self.nmk_release_spec_replies(&path);
    }

    /// Send the held replies the installed load answers: its new node shows, or an edit's
    /// commit is loaded -> the reply; the load has the commit but not the new node, could not
    /// read the repository, or does not list it -> the reply with a note naming why; an older
    /// head -> git tells ([`Self::nmk_spec_reply_checked`]); no spec yet -> wait.
    /// Example: add-task bftc held, the reload has bftc -> its reply goes out now.
    pub(super) fn nmk_release_spec_replies(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let facts = view.facts.clone();
        let mut checks = Vec::new();
        let mut done = Vec::new();
        for mut wait in std::mem::take(&mut view.spec_replies) {
            let shown = wait
                .spec_id
                .as_deref()
                .is_some_and(|id| view.requirements.iter().any(|node| node.spec_id == id));
            let why = if shown {
                None
            } else {
                let name = wait.repo.display().to_string();
                match load_check::loaded(&facts, &wait.repo, &wait.commit) {
                    Loaded::NotYet => {
                        view.spec_replies.push(wait);
                        continue;
                    }
                    Loaded::Compare(head) => {
                        if !wait.checking {
                            wait.checking = true;
                            checks.push((wait.repo.clone(), wait.commit.clone(), head));
                        }
                        view.spec_replies.push(wait);
                        continue;
                    }
                    // An edit needs nothing but its commit loaded.
                    Loaded::Has if wait.spec_id.is_none() => None,
                    Loaded::Has => Some(format!(
                        "the latest load read {name} at {} without it",
                        facts
                            .spec_heads
                            .get(&wait.repo)
                            .map_or("its directory", String::as_str)
                    )),
                    Loaded::Unread(reason) => Some(format!(
                        "the latest load could not read {name}'s spec branch: {reason}"
                    )),
                    Loaded::Missing => {
                        Some(format!("the latest load does not list repository {name}"))
                    }
                }
            };
            done.push((wait, why));
        }
        for (wait, why) in done {
            self.nmk_send_held(path, wait, why);
        }
        for (repo, commit, head) in checks {
            self.nmk_check_load(index, &repo, commit, head);
        }
    }

    /// A held reply's git check of the loaded head finished: the load has the commit -> reply
    /// (with a note when a new node does not show); the branch was rewritten, or git could not
    /// tell -> reply with a note; older -> judge the current load again when one came
    /// meanwhile, else wait. Example: head c1 older than commit c2, no newer load yet -> waits.
    pub(super) fn nmk_spec_reply_checked(&mut self, checked: LoadChecked) {
        let LoadChecked {
            workspace,
            commit,
            head,
            verdict,
        } = checked;
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        let Some(at) = view
            .spec_replies
            .iter()
            .position(|wait| wait.commit == commit && wait.checking)
        else {
            return;
        };
        view.spec_replies[at].checking = false;
        let repo = view.spec_replies[at].repo.clone();
        let edit = view.spec_replies[at].spec_id.is_none();
        let why = match verdict {
            Ok(LoadVerdict::Older) => {
                if view.facts.spec_heads.get(&repo) != Some(&head) {
                    self.nmk_release_spec_replies(&workspace);
                }
                return;
            }
            Ok(LoadVerdict::Has) if edit => None,
            Ok(LoadVerdict::Has) => Some(format!(
                "the latest load read {} at {head} without it",
                repo.display()
            )),
            Ok(LoadVerdict::Rewritten) => Some(format!(
                "the loaded head {head} of {} does not contain it (the branch was rewritten after the commit)",
                repo.display()
            )),
            Err(error) => Some(format!(
                "could not tell whether the loaded head {head} contains it: {error}"
            )),
        };
        let wait = view.spec_replies.remove(at);
        let shown = wait
            .spec_id
            .as_deref()
            .is_some_and(|id| view.requirements.iter().any(|node| node.spec_id == id));
        self.nmk_send_held(&workspace, wait, why.filter(|_| !shown));
    }

    /// Send a held reply; `why` (the load does not show the node or the commit) becomes its
    /// note and a WARN. Example: (w, add-task bftc, None) -> plain reply; Some("the latest
    /// load could not read …") -> reply with note "orbit-api#cmyr/bftc is committed on main …".
    fn nmk_send_held(&self, path: &Path, mut wait: SpecReplyWait, why: Option<String>) {
        if let Some(why) = why {
            let what = wait.spec_id.as_deref().unwrap_or("the edit");
            let note = unloaded_note(what, &wait.value, &why);
            log::warn!("spec reply {}: {note}", path.display());
            wait.value["note"] = json!(note);
        }
        self.nmk_respond(wait.responder, Ok(spec_out(&wait.value)));
    }
}
