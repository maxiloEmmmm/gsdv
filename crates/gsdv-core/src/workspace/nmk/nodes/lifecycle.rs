//! When agent processes run. An N runs while used: one that is not shown and idle for
//! [`park_after`] stops (its session stays and resumes on the next open). A main dialogue starts
//! on its first use and then keeps running, so chats on the desktop and the web go on. An M runs
//! while it has work, unless the ledger says it is stopped (`stopped_by_main`: `m stop`, or the
//! user's Stop) or the workspace is paused (`environment_pause`, which stops every M);
//! [`WorkspaceRuntime::nmk_reconcile`] brings the processes in line with the ledger.
//! Stopping a process also ends every process it started (an M's K with it).
use super::*;
use crate::workspace::nmk::identity::IdentityGate;

/// Why gsdv ends an N the user left; only such a one resumes when they come back to it.
const PARKED: &str = "parked";

/// Idle time before an unshown N stops, e.g. `GSDV_NMK_PARK_AFTER_SECS=2` ->
/// 2 s; 20 minutes by default.
fn park_after() -> std::time::Duration {
    std::time::Duration::from_secs(
        std::env::var("GSDV_NMK_PARK_AFTER_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(20 * 60),
    )
}

/// What stopping an M did, e.g. Stopped; NeedsConfirm(["c34"]) when the M still has open changes
/// and the stop was not forced (the caller asks the user, then stops with force).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopM {
    /// Marked stopped; its process and everything it started end.
    Stopped,
    /// Nothing done: these open changes would lose their K, e.g. ["c34", "c40"].
    NeedsConfirm(Vec<String>),
}

/// The Resume mail of M `m`: its K with work (`with_work`, e.g. ["k13 → c34"]) and, when a new
/// session replaces its conversation, what changed and how it and its K read the old ones; None
/// when there is nothing to say. Example: ("m1", ["k13 → c34"], None) -> "m1 恢复了：…\nk13 →
/// c34"; ("m1", [], Some("acme → work")) -> "m1 换了供应商（acme → work），…"; ("m1", [], None)
/// -> None.
fn resume_text(m: &str, with_work: &[String], handover: Option<&str>) -> Option<String> {
    let ks = with_work.join("\n");
    let Some(change) = handover else {
        return (!with_work.is_empty()).then(|| format!(
            "{m} 恢复了：下面这些 K 还有在途变更，把它们重新拉起来，让每个 K 先跑 `\"${{GSDV_BIN:-gsdv}}\" nmk --as kNN inbox` 查信再接着做：\n{ks}"
        ));
    };
    let bring_back = match with_work.is_empty() {
        true => String::new(),
        false => format!(
            "现在就按原名重新派出下面这些 K（声明还在，不用再 declare），告诉每个 K：「你接替上一个 kNN。先运行 `\"${{GSDV_BIN:-gsdv}}\" nmk --as kNN history` 看它做到哪、得出了什么，再跑 `\"${{GSDV_BIN:-gsdv}}\" nmk --as kNN inbox`，接着做，不从头来。」\n{ks}\n"
        ),
    };
    Some(format!(
        "{m} 换了供应商（{change}），这是新会话：之前的对话和 K 都不在了。\n{bring_back}你自己之前做过什么：`\"${{GSDV_BIN:-gsdv}}\" nmk history`。"
    ))
}

impl WorkspaceRuntime {
    /// Make sure agent `id` runs without showing it, e.g. the main dialogue the Web page sends
    /// text to; a running one is left as it is. Example: (0, "c-main") parked -> resumed in its
    /// session; (0, "m1") stopped by its main dialogue -> started again.
    pub fn nmk_ensure_running(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.launch_nmk_agent(index, id, None)?;
        self.mark_render_dirty();
        Ok(())
    }

    /// The open changes of M `m`, which nobody works on once it stops. Example: (0, "m1") with
    /// c34 open and c35 landed -> ["c34"]; (0, "n1") -> Err.
    pub(in crate::workspace::nmk) fn nmk_open_changes(
        &self,
        index: usize,
        m: &str,
    ) -> Result<Vec<String>, String> {
        let ledger = self.nmk_ledger(index)?;
        ledger
            .agent_as(m, AgentRole::M)
            .map_err(|error| error.to_string())?;
        Ok(ledger
            .changes
            .iter()
            .filter(|(_, change)| change.m == m && change.is_open())
            .map(|(id, _)| id.clone())
            .collect())
    }

    /// Stop M `m` for its main dialogue or the user (`reason` goes to the journal): with open
    /// changes and no `force` nothing happens and the changes are returned for the user's
    /// confirmation; otherwise the ledger marks it stopped and its process ends with everything
    /// it started (its K). Example: (0, "m1", false, "stopped by main") with no open change ->
    /// Stopped; with c34 open -> NeedsConfirm(["c34"]); (0, "m1", true, …) -> Stopped; (0,
    /// "n1", …) -> Err.
    pub fn nmk_stop_m(
        &mut self,
        index: usize,
        m: &str,
        force: bool,
        reason: &str,
    ) -> Result<StopM, String> {
        let open = self.nmk_open_changes(index, m)?;
        if !open.is_empty() && !force {
            return Ok(StopM::NeedsConfirm(open));
        }
        self.nmk_ledger_mut(index)?
            .set_stopped_by_main(m, true)
            .map_err(|error| error.to_string())?;
        // What the reconcile would do for this ledger change, done now for the caller's reply.
        self.nmk_stop_process(index, m, reason);
        Ok(StopM::Stopped)
    }

    /// The main dialogue starts M `m` again: it is no longer stopped and comes back to its
    /// inbox (Resume mail, nudge as first prompt); false when it starts only once the lease and
    /// identity checks answered. Example: (0, "m1") stopped -> running, true; (0, "n1") -> Err.
    pub fn nmk_start_m(&mut self, index: usize, m: &str) -> Result<bool, String> {
        self.nmk_ledger(index)?
            .agent_as(m, AgentRole::M)
            .map_err(|error| error.to_string())?;
        if !self.nmk_agent_running(index, m) && self.nmk_start_waits(index, m) {
            self.nmk_start_when_checked(index, m);
            return Ok(false);
        }
        self.nmk_ensure_running(index, m)?;
        Ok(true)
    }

    /// Prepare an M launch: it is no longer stopped (any start is an explicit one), and when K
    /// it declared still have open changes a Resume mail lists them, so its first look at the
    /// inbox tells it whom to bring back. A launch that replaces its conversation (`handover`
    /// says what changed) always writes the mail, which tells it so and where to read the old
    /// one, in place of earlier ones it has not read. Example: m1 with k13 -> {c34 open, c40 landed} and k14 -> {c35 landed} -> mail "… k13 →
    /// c34"; no K with work -> no mail; with Some("claude → codex") -> "m1 换了供应商（claude →
    /// codex）…".
    pub(super) fn nmk_m_comes_back(
        &mut self,
        index: usize,
        m: &str,
        handover: Option<&str>,
    ) -> Result<(), String> {
        let ledger = self.nmk_ledger(index)?;
        let stopped = ledger
            .agents
            .get(m)
            .is_some_and(|agent| agent.stopped_by_main);
        let with_work: Vec<String> = ledger
            .declarations_of(m)
            .into_iter()
            .flatten()
            .filter_map(|(k, changes)| {
                let open: Vec<&str> = changes
                    .iter()
                    .filter(|id| {
                        let change = ledger.changes.get(*id);
                        change.is_some_and(|c| c.is_open() && ledger.active(&c.node))
                    })
                    .map(String::as_str)
                    .collect();
                (!open.is_empty()).then(|| format!("{k} → {}", open.join(", ")))
            })
            .collect();
        let text = resume_text(m, &with_work, handover);
        if !stopped && text.is_none() {
            return Ok(());
        }
        let ledger = self.nmk_ledger_mut(index)?;
        if stopped {
            ledger
                .set_stopped_by_main(m, false)
                .map_err(|error| error.to_string())?;
        }
        if let Some(text) = text {
            if handover.is_some() {
                ledger.drop_unread_resume(m);
            }
            ledger
                .append_mail(
                    m,
                    None,
                    crate::nmk_ledger::MailKind::Resume,
                    &text,
                    crate::file_sink::now_ms(),
                )
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// End agent `id`'s process and every process it started (descendants, detached ones too,
    /// by their `GSDV_NMK_PROC`); its session stays in the ledger for the next launch, which
    /// waits until they are gone. Example: (0, "n1", "parked") -> n1's codex and its `nohup`
    /// runner end; journal `stop` with reason "parked".
    pub(in crate::workspace::nmk) fn nmk_stop_process(
        &mut self,
        index: usize,
        id: &str,
        reason: &str,
    ) {
        let path = self.slots[index].data.path.clone();
        let shown = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.live.contains_key(id) && view.center.agent() == Some(id));
        if shown {
            self.nmk_show(index, crate::nmk_view::Center::Empty);
        }
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let Some(live) = view.live.remove(id) else {
            return;
        };
        view.statuses.remove(id);
        match reason == PARKED {
            true => view.parked.insert(id.to_owned()),
            false => view.parked.remove(id),
        };
        // Every generation: a next launch waits for this, so nothing newer runs, and a process
        // left by a restart that was itself stopped goes too.
        let prefix = crate::nmk_procs::agent_prefix(&path, id);
        // Dropping the host ends the PTY child and its process group.
        drop(live);
        let ending = crate::task::spawn_on(&self.background_runtime, async move {
            crate::nmk_procs::stop_marked(vec![prefix], Vec::new()).await;
        });
        view.ending.insert(id.to_owned(), ending);
        crate::nmk_journal::record(
            &path,
            NmkEvent::Stop,
            serde_json::json!({"agent": id, "reason": reason}),
        );
        self.nmk_publish_awake();
        self.mark_render_dirty();
    }

    /// Stop every N that is not shown and has been idle for [`park_after`] (on each tick).
    /// Example: n1 closed 20 min ago and idle -> stopped, reason "parked"; c-main idle as
    /// long -> kept.
    pub(in crate::workspace::nmk) fn nmk_park_idle(&mut self) {
        let after = park_after();
        for index in 0..self.slots.len() {
            let Some(view) = self.slots[index].nmk.as_ref() else {
                continue;
            };
            let idle: Vec<String> = view
                .live
                .iter()
                .filter(|(id, live)| {
                    live.role == AgentRole::N
                        && view.center.agent() != Some(id.as_str())
                        && !live.activity.in_turn()
                        && live.dialogue.idle()
                        && live.host.as_ref().is_some_and(|host| !host.has_exited())
                        && live.active_at.elapsed() >= after
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in idle {
                self.nmk_stop_process(index, &id, PARKED);
            }
        }
    }

    /// Bring every workspace's M processes in line with its ledger once it changed (after each
    /// event; cheap when nothing changed). Example: a first mail to m1 -> it starts; m1 marked
    /// stopped -> its process ends.
    pub(in crate::workspace::nmk) fn nmk_reconcile_all(&mut self) {
        for index in 0..self.slots.len() {
            let ready = self.slots[index].nmk.as_ref().is_some_and(|view| {
                view.engine() == EngineStage::Ready && view.lease_gate.passed()
            }) && self.terminal_wake.is_some();
            let rev = self.slots[index].data.nmk_ledger.rev();
            let done = self.slots[index]
                .nmk
                .as_ref()
                .and_then(|view| view.reconciled);
            if ready && done != Some(rev) {
                self.nmk_reconcile(index);
            }
        }
    }

    /// Bring the M processes in line once more though the ledger did not change, e.g. a git
    /// identity the start of m1 waited for is set.
    pub(in crate::workspace::nmk) fn nmk_reconcile_again(&mut self, index: usize) {
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.reconciled = None;
        }
    }

    /// Bring the M processes of the workspace at `index` in line with its ledger: a stopped M's
    /// process ends, in a paused workspace every M's; an M with work (open changes or unread mail) and no process of this gsdv
    /// run yet starts (gsdv restarted, a new M got its first mail) once the repositories it
    /// commits in have a git identity. An M whose process exited is left to the user (no restart
    /// loop). Example: restart with m1 {c34 open} and m2 stopped -> m1 resumes, m2 stays down;
    /// paused -> m1 ends with its K, the resume brings it back to its session.
    pub(super) fn nmk_reconcile(&mut self, index: usize) {
        self.nmk_check_identity(index);
        let Ok(ledger) = self.slots[index].data.nmk_ledger.get() else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        let work = ledger.ms_with_work();
        let paused = ledger.environment_pause.is_some();
        let (mut stop, mut start) = (Vec::new(), Vec::new());
        for (id, agent) in &ledger.agents {
            if agent.role != AgentRole::M {
                continue;
            }
            let live = view.live.contains_key(id);
            if paused || agent.stopped_by_main {
                if live {
                    stop.push(id.clone());
                }
            } else if !live
                && work.contains(&id.as_str())
                && matches!(self.nmk_identity_gate(index, id), IdentityGate::Open)
            {
                start.push(id.clone());
            }
        }
        let reason = if paused { "paused" } else { "stopped by main" };
        for id in stop {
            self.nmk_stop_process(index, &id, reason);
        }
        for id in start {
            if let Err(error) = self.launch_nmk_agent(index, &id, None) {
                log::warn!("NMK could not start {id}: {error}");
                if let Some(view) = self.slots[index].nmk.as_mut() {
                    view.statuses.insert(id, error);
                }
            }
        }
        let rev = self.slots[index].data.nmk_ledger.rev();
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.reconciled = Some(rev);
        }
        self.mark_render_dirty();
    }
}
