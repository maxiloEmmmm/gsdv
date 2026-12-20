use super::*;
use std::path::PathBuf;

/// A fresh workspace root holding `files`. Example: root("own", &[("Makefile", "…")]).
fn root(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gsdv-ws-env-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

/// A file's text, empty when missing.
fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_default()
}

#[test]
fn own_makefile_passes_and_writes_only_the_record() {
    let own = "lease-acquire lease-release:\n\t@a\nlease-take:\n\t@b\nlease-list:\n\t@c\n";
    let dir = root("own", &[("Makefile", own)]);
    assert_eq!(sync(&dir).unwrap(), Check::Passed);
    assert_eq!(read(&dir, "Makefile"), own);
    assert!(!dir.join(LEASE_MK).exists());
    assert_eq!(
        read(&dir, "AGENTS.md"),
        format!("{SECTION}\n\n{OWN_LINE}\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gsdv_choice_installs_without_touching_other_lines() {
    let dir = root(
        "gsdv",
        &[
            ("Makefile", "all:\n\techo hi"),
            ("AGENTS.md", "# Rules\n\n## Other\nx\n"),
        ],
    );
    assert_eq!(sync(&dir).unwrap(), Check::Ask);
    assert_eq!(read(&dir, "Makefile"), "all:\n\techo hi");
    answer(&dir, USE_GSDV).unwrap();
    assert_eq!(
        read(&dir, "Makefile"),
        format!("all:\n\techo hi\n{INCLUDE_LINE}\n")
    );
    assert!(read(&dir, LEASE_MK).contains("lease-acquire:"));
    assert_eq!(
        read(&dir, "AGENTS.md"),
        format!("# Rules\n\n## Other\nx\n\n{SECTION}\n\n{GSDV_LINE}\n")
    );
    assert_eq!(sync(&dir).unwrap(), Check::Passed);
    let _ = std::fs::remove_dir_all(&dir);
    // Some own lease targets are not "provided", and gsdv never joins them.
    let partial = root("partial", &[("Makefile", "lease-list:\n\t@mine\n")]);
    assert_eq!(sync(&partial).unwrap(), Check::Ask);
    answer(&partial, USE_GSDV).unwrap();
    assert_eq!(read(&partial, "Makefile"), "lease-list:\n\t@mine\n");
    assert!(read(&partial, "AGENTS.md").contains(GSDV_SEPARATE_LINE));
    let _ = std::fs::remove_dir_all(&partial);
}

#[test]
fn local_choice_replaces_the_line_in_place() {
    let doc = format!("{SECTION}\n\n- {GSDV_LINE}\n备注\n\n## Next\n");
    let dir = root("local", &[("AGENTS.md", &doc)]);
    answer(&dir, LOCAL_ONLY).unwrap();
    assert_eq!(
        read(&dir, "AGENTS.md"),
        format!("{SECTION}\n\n{LOCAL_LINE}\n备注\n\n## Next\n")
    );
    assert!(!dir.join("Makefile").exists());
    assert_eq!(sync(&dir).unwrap(), Check::Passed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_choice_waits_for_all_four_own_targets() {
    let dir = root("other", &[]);
    assert_eq!(answer(&dir, OTHER).unwrap(), Check::Providing);
    assert_eq!(
        read(&dir, "AGENTS.md"),
        format!("{SECTION}\n\n{PROVIDING_LINE}\n")
    );
    assert!(!dir.join("Makefile").exists());
    let some = "lease-acquire lease-release:\n\t@a\n";
    std::fs::write(dir.join("Makefile"), some).unwrap();
    assert_eq!(sync(&dir).unwrap(), Check::Providing);
    let all = "lease-acquire lease-release lease-take lease-list:\n\t@a\n";
    std::fs::write(dir.join("Makefile"), all).unwrap();
    assert_eq!(sync(&dir).unwrap(), Check::Passed);
    assert_eq!(
        read(&dir, "AGENTS.md"),
        format!("{SECTION}\n\n{OWN_LINE}\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
