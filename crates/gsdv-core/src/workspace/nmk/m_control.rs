//! The main dialogue's control of an M: `m stop` (asked first when it still has open changes)
//! and `m start`. The ledger keeps `stopped_by_main`; the process side is the hook below, the
//! one place the lifecycle (P4) refines: stopping ends the M's process and every process it
//! started (its K run inside it), starting launches it again with its saved session.
use super::cmd::{Caller, Handled, Out, refuse};
use super::*;
use crate::nmk_ledger::AgentRole;
use serde_json::json;

impl WorkspaceRuntime {
    /// `m stop M`: an M without open changes stops now; with open changes the user confirms
    /// first (a ConfirmStopM 待确认; `answer D --yes` forces it). Example: m1 idle -> stopped;
    /// m1 with c34 open -> "d4 待确认".
    pub(super) fn nmk_m_stop(&mut self, caller: &Caller, m: &str) -> Handled {
        let ledger = self.nmk_ledger(caller.index).map_err(refuse)?;
        let agent = ledger
            .agent_as(m, AgentRole::M)
            .map_err(|error| refuse(error.to_string()))?;
        if agent.ns != caller.ns {
            return Err(refuse(format!("{m} belongs to NS {}", agent.ns)));
        }
        let open: Vec<String> = ledger
            .changes
            .iter()
            .filter(|(_, change)| change.m == m && change.is_open())
            .map(|(id, _)| id.clone())
            .collect();
        if !open.is_empty() {
            let text = format!(
                "{m} 还有在途变更 {}：停掉它会连带停掉它的 K，在途工作停在原地。确认要强行停吗？",
                open.join("、")
            );
            let at = crate::file_sink::now_ms();
            let id = self
                .nmk_ledger_mut(caller.index)
                .map_err(refuse)?
                .ask_stop_m(m, &text, at)
                .map_err(|error| refuse(error.to_string()))?;
            return Ok(Out {
                text: format!(
                    "{m} 还有在途变更 {}：已进待确认 {id}，用户点开它确认（answer {id} --yes）后才停",
                    open.join("、")
                ),
                json: json!({"m": m, "stopped": false, "question": id, "open": open}),
            });
        }
        self.nmk_ledger_mut(caller.index)
            .map_err(refuse)?
            .set_stopped_by_main(m, true)
            .map_err(|error| refuse(error.to_string()))?;
        self.nmk_stop_agent_process(caller.index, m, "m stop");
        Ok(Out {
            text: format!("{m} 已停（连同它的 K）；gsdv 不会自己再拉起它，`m start {m}` 重新启动"),
            json: json!({"m": m, "stopped": true}),
        })
    }

    /// `m start M`: clear the stop and start the M (resuming its session). Example: m1 stopped
    /// -> running again; before the lease gate passed -> stop cleared, start refused with why.
    pub(super) fn nmk_m_start(&mut self, caller: &Caller, m: &str) -> Handled {
        let ledger = self.nmk_ledger(caller.index).map_err(refuse)?;
        let agent = ledger
            .agent_as(m, AgentRole::M)
            .map_err(|error| refuse(error.to_string()))?;
        if agent.ns != caller.ns {
            return Err(refuse(format!("{m} belongs to NS {}", agent.ns)));
        }
        self.nmk_ledger_mut(caller.index)
            .map_err(refuse)?
            .set_stopped_by_main(m, false)
            .map_err(|error| refuse(error.to_string()))?;
        self.nmk_start_agent_process(caller.index, m)
            .map_err(|error| refuse(format!("{m} 的停止标记已清除，但没能启动：{error}")))?;
        Ok(Out {
            text: format!("{m} 已启动（接着它保存的会话）"),
            json: json!({"m": m, "started": true}),
        })
    }

    /// Process hook: stop agent `id`'s process and everything it started (marked with its
    /// [`crate::nmk_procs::MARKER_ENV`] prefix, so an M's K and their tools go too).
    /// Example: (0, "m1", "m stop") -> m1's PTY closed, its descendants signalled, journal stop.
    pub(super) fn nmk_stop_agent_process(&mut self, index: usize, id: &str, reason: &str) {
        let path = self.slots[index].data.path.clone();
        if let Some(host) = self.nmk_host_mut(&path, id) {
            host.stop_process();
        }
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.live.remove(id);
            if view.selected.as_deref() == Some(id) {
                view.selected = None;
            }
        }
        let prefix = crate::nmk_procs::agent_prefix(&path, id);
        crate::task::spawn_on(&self.background_runtime, async move {
            crate::nmk_procs::stop_marked(vec![prefix], Vec::new()).await;
        });
        crate::nmk_journal::record(
            &path,
            crate::nmk_journal::NmkEvent::Stop,
            json!({"agent": id, "reason": reason}),
        );
        self.mark_render_dirty();
    }

    /// Process hook: start agent `id` again unless it runs, without showing its terminal.
    /// Example: (0, "m1") -> launched with its saved session.
    pub(super) fn nmk_start_agent_process(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.launch_nmk_agent(index, id)
    }
}
