//! The switches in Codex's config.toml: only what was asked for changes.
use super::*;

/// The config after `want`. Example: ("", ONLY_IMAGEGEN) -> four switches off.
fn edited(text: &str, want: CodexExtras) -> String {
    let mut doc: DocumentMut = text.parse().unwrap();
    apply(&mut doc, want, Path::new("/h/.codex/skills/.system"));
    let after = doc.to_string();
    let again: DocumentMut = after.parse().unwrap();
    assert_eq!(extras(&again), want, "{after}");
    after
}

#[test]
fn only_these_switches_change_and_the_rest_stays_as_written() {
    let text = "# mine\nmodel = \"m\"\n\n[features]\n\nhooks = true # keep\nplugins = true # off?\n\n[agents]\nn = 10\n\n[[skills.config]]\npath = \"/h/.codex/skills/.system/skill-creator/SKILL.md\"\nenabled = true\n\n[[skills.config]]\nname = \"own\"\nenabled = false\n";
    let after = edited(text, CodexExtras::ONLY_IMAGEGEN);
    assert_eq!(
        after,
        "# mine\nmodel = \"m\"\n\n[features]\n\nhooks = true # keep\nplugins = false # off?\nomit_skill_descriptions = false\n\n[agents]\nn = 10\n\n[[skills.config]]\npath = \"/h/.codex/skills/.system/skill-creator/SKILL.md\"\nenabled = false\n\n[[skills.config]]\nname = \"own\"\nenabled = false\n\n[[skills.config]]\npath = \"/h/.codex/skills/.system/openai-docs/SKILL.md\"\nenabled = false\n\n[[skills.config]]\npath = \"/h/.codex/skills/.system/skill-installer/SKILL.md\"\nenabled = false\n"
    );
    // Asked for what is there: the same text.
    assert_eq!(edited(&after, CodexExtras::ONLY_IMAGEGEN), after);
}

#[test]
fn an_empty_config_and_the_inline_forms_work_too() {
    assert_eq!(
        extras(&DocumentMut::new()),
        CodexExtras([true; 6]).with(CodexExtra::Descriptions, false),
        "as Codex has it"
    );
    let on = edited("", CodexExtras::ONLY_IMAGEGEN);
    edited(&on, CodexExtras([true; 6]));
    edited(&on, CodexExtras([false; 6]));
    let inline = "features = { plugins = true }\nskills = { config = [{ name = \"imagegen\", enabled = false }] }\n";
    let after = edited(inline, CodexExtras::ONLY_IMAGEGEN);
    assert!(after.contains("{ name = \"imagegen\", enabled = true }"));
    edited("features.plugins = true\n", CodexExtras::ONLY_IMAGEGEN);
}
