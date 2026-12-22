//! The role prompt an NMK agent launches with, passed inline as developer instructions: who it
//! is and where its rules are. The rules themselves come from `gsdv nmk rules`, so a resumed
//! session always reads the current ones.
use crate::nmk_ledger::AgentRole;

/// The prompt of agent `id`. Example: ("m1", M, "billing", "Main") -> "你是 gsdv NMK 的 M：m1
/// 「billing」，属于 NS「Main」。… 每次启动后先跑一次 `"${GSDV_BIN:-gsdv}" nmk rules` …".
pub(super) fn role_prompt(id: &str, role: AgentRole, label: &str, ns: &str) -> String {
    let who = match role {
        AgentRole::Main => format!("你是 gsdv NMK 中 NS「{ns}」的主对话（ID {id}）。"),
        AgentRole::N => format!("你是 gsdv NMK 的 N：{id}「{label}」，属于 NS「{ns}」。"),
        AgentRole::M => format!(
            "你是 gsdv NMK 的 M：{id}「{label}」，属于 NS「{ns}」。你派出的 subagent 是 K，K 的每条命令都写成 `\"${{GSDV_BIN:-gsdv}}\" nmk --as kNN …`。"
        ),
    };
    format!(
        "{who}\ngsdv 的命令一律写成 `\"${{GSDV_BIN:-gsdv}}\" nmk …`。每次启动后先跑一次 `\"${{GSDV_BIN:-gsdv}}\" nmk rules` 读你的角色规则，以它为准，再做别的；之后的轮次不用重读。拿不准自己是谁时跑 `\"${{GSDV_BIN:-gsdv}}\" nmk whoami`。"
    )
}
