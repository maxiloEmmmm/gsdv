use super::*;

const BOTH: &str = r#"
profile = "work"
developer_instructions = "top"

[profiles.work]
developer_instructions = "work rules"

[profiles.ci]
model = "x"
"#;

#[test]
fn top_level_value_is_read_without_a_profile() {
    let value = instructions_from_config("developer_instructions = \"Be terse.\"\n", None);
    assert_eq!(value.unwrap().as_deref(), Some("Be terse."));
}

#[test]
fn config_profile_value_wins_over_top_level() {
    assert_eq!(
        instructions_from_config(BOTH, None).unwrap().as_deref(),
        Some("work rules")
    );
}

#[test]
fn launch_profile_overrides_the_config_profile() {
    // ci has no value of its own: the top-level one applies, not the config's `work`.
    assert_eq!(
        instructions_from_config(BOTH, Some("ci"))
            .unwrap()
            .as_deref(),
        Some("top")
    );
    let args = ["-c", "model_provider=\"x\"", "-p", "ci"].map(String::from);
    assert_eq!(profile_arg(&args).as_deref(), Some("ci"));
    assert_eq!(profile_arg(&["--profile=ci".into()]).as_deref(), Some("ci"));
    // A `-c` value is never a flag, and nothing after `--` is Codex's.
    assert_eq!(profile_arg(&["-c".into(), "-p".into()]), None);
    assert_eq!(profile_arg(&["--".into(), "-p".into(), "x".into()]), None);
}

#[test]
fn no_value_anywhere_is_none() {
    assert_eq!(
        instructions_from_config("model = \"x\"\n", None).unwrap(),
        None
    );
}

#[test]
fn missing_file_is_no_value_and_invalid_file_is_an_error() {
    let dir = std::env::temp_dir().join(format!("gsdv-codex-config-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    let _ = std::fs::remove_file(&path);
    assert_eq!(read_instructions(&path, None).unwrap(), None);
    std::fs::write(&path, "developer_instructions = [\n").unwrap();
    let error = read_instructions(&path, None).unwrap_err();
    assert!(error.contains("config.toml"), "{error}");
    std::fs::write(&path, BOTH).unwrap();
    assert_eq!(
        read_instructions(&path, Some("work")).unwrap().as_deref(),
        Some("work rules")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn codex_home_picks_the_config_file() {
    let home = Some(PathBuf::from("/home/u"));
    assert_eq!(
        config_path(Some("/x".into()), home.clone()),
        Some(PathBuf::from("/x/config.toml"))
    );
    assert_eq!(
        config_path(Some("".into()), home.clone()),
        Some(PathBuf::from("/home/u/.codex/config.toml"))
    );
    assert_eq!(config_path(None, None), None);
}

#[test]
fn launch_override_is_the_user_value() {
    let launch = AgentLaunchConfig::from_args(
        [
            "--coder-arg",
            "-c",
            "--coder-arg",
            "developer_instructions=\"mine\"",
        ]
        .map(String::from),
    );
    assert_eq!(
        with_user_instructions(&launch, "[gsdv] note"),
        "mine\n\n[gsdv] note"
    );
}
