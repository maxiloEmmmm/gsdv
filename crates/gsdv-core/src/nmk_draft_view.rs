//! How a draft is shown to the user, in two layers: the N's own words for the user (`给你`,
//! from `--for-user`, required when a command becomes a draft) and the original text the
//! receiver gets. Above the N's terminal a draft is its title, `给你` and where it comes from;
//! the drafts Live Panel adds the original text as Markdown ([`Draft::markdown`]).
use crate::nmk_draft::{
    Action, Draft, cancel_line, change_context, clip, decision_context, depend_line, discard_line,
    first_line, name, question_context, spec_change, start_steps_line,
};
use crate::nmk_model::{NmkDecisionKind, NmkRequirement, NmkState};
use crate::nmk_spec::Edit;

/// Most characters `--for-user` may have.
pub const FOR_USER_MAX: usize = 120;
/// What a draft from an older ledger, without `--for-user`, shows for it.
pub const FOR_USER_MISSING: &str = "（未提供，展开看原文）";

/// Check the `--for-user` text of a command that becomes a draft: present, one or two plain
/// sentences on one line, at most [`FOR_USER_MAX`] characters. Returns it trimmed.
/// Example: None -> Err("…--for-user…"); Some(" 同意用 30 秒 ") -> Ok("同意用 30 秒").
pub fn check_for_user(text: Option<&str>) -> Result<String, String> {
    let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
        return Err(format!(
            "这条命令会进入待发出，等用户检查后输入 done：加 --for-user TEXT 再执行一次。TEXT 是写给用户的一两句话（不超过 {FOR_USER_MAX} 字）：这一项做什么、为什么，用户在终端上方读它；细节留在原文里"
        ));
    };
    if text.contains('\n') {
        return Err("--for-user 只写一两句话，不要换行；细节留在原文里".into());
    }
    let count = text.chars().count();
    if count > FOR_USER_MAX {
        return Err(format!(
            "--for-user 有 {count} 字，超过 {FOR_USER_MAX} 字：只写一两句这一项做什么、为什么，细节留在原文里"
        ));
    }
    Ok(text.to_owned())
}

impl Draft {
    /// The action and who receives it, marked when it is stale (O-48).
    /// Example: answer d63 asked by step 种子 -> "回答 d63 → 种子"; stale amend c20 ->
    /// "已过时（起草于 plan 2）修订 c20 → m1".
    pub fn title(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        match self.action.stale_plan(state) {
            Some(plan) => format!(
                "已过时（起草于 plan {plan}）{}",
                self.action.title(state, nodes)
            ),
            None => self.action.title(state, nodes),
        }
    }

    /// The N's words for the user, or the note for a draft without them.
    /// Example: Some("超时定 30 秒") -> "超时定 30 秒"; None -> "（未提供，展开看原文）".
    pub fn for_user_text(&self) -> &str {
        self.for_user.as_deref().unwrap_or(FOR_USER_MISSING)
    }

    /// The detail of one draft as Markdown for the drafts Live Panel: its numbered title,
    /// `给你`, where it comes from (the whole question for an answer), and the original text
    /// as the N wrote it (paragraphs and lists kept), a spec replacement as a diff block.
    /// Example: (1, answer d63) -> "### 1. 回答 d63 → 种子\n\n**给你**：…\n\n**来自**：种子 请求\n\n> …".
    pub fn markdown(&self, number: usize, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        let mut out = format!(
            "### {number}. {}\n\n**给你**：{}\n",
            self.title(state, nodes),
            self.for_user_text()
        );
        match &self.action {
            Action::Answer { decision, .. } | Action::Withdraw { decision, .. } => {
                if let Some(found) = state.decisions.get(decision) {
                    let who = name(state, nodes, found.asked_by());
                    let asked = match found.kind {
                        NmkDecisionKind::Question => format!("{who} 问"),
                        NmkDecisionKind::LocalQuestion => "你登记的待确认".to_owned(),
                        NmkDecisionKind::Report => format!("{who} 报告"),
                        NmkDecisionKind::Request => format!("{who} 请求"),
                    };
                    out.push_str(&format!("\n**来自**：{asked}（{decision}）\n\n"));
                    for line in found.question.trim().lines() {
                        out.push_str(&format!("> {line}\n"));
                    }
                }
            }
            action => {
                if let Some(origin) = action.origin(state, nodes) {
                    out.push_str(&format!("\n{origin}\n"));
                }
            }
        }
        let original = self.action.original(state);
        if !original.trim().is_empty() {
            out.push_str(&format!(
                "\n**发给对方的原文（{} 字）**\n\n",
                original.chars().count()
            ));
            match &self.action {
                Action::Spec {
                    edit: Edit::Replace { .. },
                    ..
                } => out.push_str(&format!("```diff\n{original}\n```\n")),
                _ => {
                    out.push_str(original.trim_end());
                    out.push('\n');
                }
            }
        }
        out
    }
}

impl Action {
    /// What it does and to whom: the action word, what it names, and its receiver after `→`.
    /// Example: answer d63 asked by m1 -> "回答 d63 → m1"; return c84 round 1 -> "退回 c84 第 1
    /// 轮 → m1"; a spec edit of Echo -> "改规格 Echo"; a notify -> "通知 → 下层"; an amend of c7
    /// waiting for its intent -> "修订 c7 → 等意图（交给 M 时一起带上）".
    pub fn title(&self, state: &NmkState, nodes: &[NmkRequirement]) -> String {
        // A change still waiting for its intent has no M yet; its amend goes with it.
        let manager = |change: &str| match state.changes.get(change) {
            Some(found) if found.manager.is_empty() => " → 等意图（交给 M 时一起带上）".to_owned(),
            Some(found) => format!(" → {}", name(state, nodes, &found.manager)),
            None => String::new(),
        };
        match self {
            Self::Review {
                change,
                round,
                feedback,
            } => {
                let word = if feedback.is_some() {
                    "退回"
                } else {
                    "通过"
                };
                format!("{word} {change} 第 {round} 轮{}", manager(change))
            }
            Self::Amend { change, .. } => format!("修订 {change}{}", manager(change)),
            Self::Cancel { change, .. } => format!("取消 {change}{}", manager(change)),
            Self::Answer { decision, .. } => match state.decisions.get(decision) {
                Some(found) if found.kind != NmkDecisionKind::LocalQuestion => {
                    format!("回答 {decision} → {}", name(state, nodes, found.asked_by()))
                }
                _ => format!("回答 {decision}"),
            },
            Self::Spec { target, .. } => format!("改规格 {}", name(state, nodes, target)),
            Self::Request { node, .. } => format!("请求修改 → {}", name(state, nodes, node)),
            Self::Notify { to, .. } if to.is_empty() => "通知 → 下层".to_owned(),
            Self::Notify { to, .. } => format!("通知 → {}", to.join("、")),
            Self::Handoff { node, .. } => format!("交接 → {}", name(state, nodes, node)),
            Self::HandoffWithdraw { node } => format!("撤回交接 → {}", name(state, nodes, node)),
            Self::Withdraw { decision, .. } => match state.decisions.get(decision) {
                Some(found) if found.kind == NmkDecisionKind::Request => {
                    format!("撤回 {decision} → {}", name(state, nodes, &found.source_n))
                }
                _ => format!("撤回 {decision}"),
            },
            Self::StartSteps { parts } => start_steps_line(*parts),
            Self::Submit { kind, .. } => format!("提交 {kind}"),
            Self::Discard { target } => discard_line(target),
            Self::Depend { decision, waits } => depend_line(state, decision, waits),
        }
    }

    /// Where it comes from or what it changes, one short line (dim under its `给你`): who
    /// asked what for an answer, the change for a review or amend, the question for a
    /// withdrawal, the changed fragment for a spec write; None otherwise.
    /// Example: answer to a request of 种子 -> Some("来自：种子 请求：要一台下载机…"); spec edit ->
    /// Some("改动：「B」→「B2」"); a request -> Some("内容：<first line>").
    pub fn origin(&self, state: &NmkState, nodes: &[NmkRequirement]) -> Option<String> {
        match self {
            Self::Answer { decision, .. } => {
                decision_context(state, nodes, decision).map(|context| format!("来自：{context}"))
            }
            Self::Review { change, .. } | Self::Amend { change, .. } => {
                change_context(state, change).map(|what| format!("变更：{what}"))
            }
            Self::Cancel { change, reason } => Some(match change_context(state, change) {
                Some(what) => format!("{}（变更：{what}）", cancel_line(change, reason)),
                None => cancel_line(change, reason),
            }),
            Self::Withdraw { decision, .. } => {
                question_context(state, decision).map(|what| format!("问题：{what}"))
            }
            Self::Spec { edit, .. } => Some(format!("改动：{}", spec_change(edit))),
            Self::Handoff { text, .. }
            | Self::Request { text, .. }
            | Self::Notify { text, .. }
            | Self::Submit { text, .. } => Some(format!("内容：{}", clip(first_line(text), 60))),
            _ => None,
        }
    }

    /// The text the receiver gets, as the N wrote it; a spec replacement's removed (`-`) and
    /// added (`+`) lines, a new node's body; empty when there is none.
    /// Example: answer d63 "a\n\n- b" -> "a\n\n- b"; accept -> "".
    pub fn original(&self, state: &NmkState) -> String {
        match self {
            Self::Answer { text, .. } => text.clone(),
            _ => self.details(state),
        }
    }
}
