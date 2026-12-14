use super::*;

/// 表单原文按统一规则规范化：裁剪空白、空值为 None、只保留该 Agent 支持的字段。
#[test]
fn new_agent_spec_from_form_trims_and_drops_unsupported_fields() {
    let codex = NewAgentSpec::from_form(
        " reviewer ",
        AgentKind::Codex,
        "  ",
        " openai ",
        " high ",
        Some(true),
        "",
        " ",
        " s-1 ",
    );
    assert_eq!(codex.name, "reviewer");
    assert_eq!(codex.model, None);
    assert_eq!(codex.model_provider.as_deref(), Some("openai"));
    // 先裁剪再校验强度：带空格的合法值保留为裁剪后的值。
    assert_eq!(codex.effort.as_deref(), Some("high"));
    assert_eq!(codex.fast_mode, Some(true));
    assert_eq!(codex.work_dir, None);
    assert_eq!(codex.helix_work_dir, None);
    assert_eq!(codex.session_id.as_deref(), Some("s-1"));

    let claude = NewAgentSpec::from_form(
        "c",
        AgentKind::Claude,
        "opus",
        "",
        "bogus",
        Some(true),
        "",
        "",
        "",
    );
    assert_eq!(claude.model.as_deref(), Some("opus"));
    assert_eq!(claude.model_provider, None);
    assert_eq!(claude.effort, None, "unsupported effort is dropped");
    assert_eq!(claude.fast_mode, None, "fast mode is Codex-only");
    assert_eq!(claude.session_id, None);
}
