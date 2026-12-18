//! Upgrade of ledgers written while deliveries went through the Makefile Suite: a change may
//! still record a Suite run (`suite`) that was in flight or held (with its held Suite item).
//! The Suite no longer exists, so nothing would ever finish that run: each one becomes an
//! explicit next step once, at the git start. A gate's K delivers again under the new rules
//! (its result was never recorded: the gate recorded it only on a pass), with one short note,
//! and its M hears it in one line; an accepted change's landing run lands again the new way.
use crate::nmk_model::NmkState;
use serde::{Deserialize, Serialize};

/// The part of an older ledger's Suite run that decides its next step, e.g. k9's gate of c8
/// plan 4. Other fields of the old record are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacySuiteRun {
    /// Why it ran: "gate" (a K's delivery), "land" (an accepted change) or "probe", e.g. "gate".
    pub purpose: String,
    /// The delivering K, e.g. "k9".
    pub worker: String,
    /// The plan the delivery answered, e.g. 4.
    pub plan: u64,
}

/// What becomes of one old Suite run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextStep {
    /// Its K delivers again under the new rules: a note to the K, one line to its M.
    Redeliver {
        /// The K, e.g. "k9".
        worker: String,
        /// The plan it delivers, e.g. 4.
        plan: u64,
        /// The change's M, e.g. "m1".
        manager: String,
    },
    /// The accepted change lands again; its landing re-runs only `--cmd` cases.
    Land,
    /// Nothing waits on it any more: the plan moved on, the change landed or was cancelled.
    Nothing,
}

impl NextStep {
    /// Journal name, e.g. Redeliver -> "redeliver".
    pub fn name(&self) -> &'static str {
        match self {
            Self::Redeliver { .. } => "redeliver",
            Self::Land => "land",
            Self::Nothing => "nothing",
        }
    }
}

/// Take every old Suite run off the ledger with its next step, decided from the ledger alone.
/// Example: c8 with k9's gate on plan 4, k9 still holding plan 4 open -> [("c8", run,
/// Redeliver {k9, 4, m1})]; c3 accepted with a landing run -> [("c3", run, Land)].
pub fn take(state: &mut NmkState) -> Vec<(String, LegacySuiteRun, NextStep)> {
    let mut taken = Vec::new();
    for (id, change) in &mut state.changes {
        let Some(run) = change.legacy_suite.take() else {
            continue;
        };
        let next = if run.purpose == "land" {
            if change.accepted() && change.landed_at.is_none() && change.cancelled.is_none() {
                NextStep::Land
            } else {
                NextStep::Nothing
            }
        } else if change.worker_has_open_assignment(&run.worker) && change.plan_round() == run.plan
        {
            NextStep::Redeliver {
                worker: run.worker.clone(),
                plan: run.plan,
                manager: change.manager.clone(),
            }
        } else {
            NextStep::Nothing
        };
        taken.push((id.clone(), run, next));
    }
    taken
}

/// The K's note: its delivery sat in the removed Suite gate and was not recorded; deliver
/// again with every case verified the new way. Example: ("c8", 4) -> "验收方式已更新：c8 plan 4
/// …重新 result…".
pub fn worker_note(change: &str, plan: u64) -> String {
    format!(
        "验收方式已更新：你交的 {change} plan {plan} 停在旧的 Suite 门禁里，这套门禁已经移除，结果没有记录。按新规则重新 result：每条 case 用 --case ID 加 --cmd \"命令\"、--on 机器 --evidence 文件 或 --note \"说明\" 之一，例如 `gsdv nmk result {change} 说明 --plan {plan} --case ID --cmd \"…\"`。"
    )
}

/// M's one line about it. Example: ("c8", "k9", 4) -> "[升级] c8 plan 4 的旧 Suite 门禁已移除：
/// gsdv 已让 k9 按新规则重新 result，不需要你处理。".
pub fn manager_line(change: &str, worker: &str, plan: u64) -> String {
    format!(
        "[升级] {change} plan {plan} 的旧 Suite 门禁已移除：gsdv 已让 {worker} 按新规则重新 result，不需要你处理。"
    )
}
