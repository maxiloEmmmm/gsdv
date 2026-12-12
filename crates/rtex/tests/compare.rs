//! E2E comparison of rtex runs with expected transcripts.
//!
//! Each `tests/cases/NAME.tex` is an INITEX-level input (primitives only,
//! no plain.tex). The test runs `rtex NAME` in a fresh directory with the
//! terminal input closed and compares
//!
//! * the terminal output with `tests/cases/NAME.fot`, and
//! * the transcript after its first line (banner and date) with
//!   `tests/cases/NAME.log`.
//!
//! The expected files follow tex.web (the sections are cited in each case
//! file); `tests/e2e/third_party/rtex_tectonic.sh` cross-checks the same
//! cases against Tectonic and lists the known XeTeX/plain differences.
//! Cases named `etex_*` run in e-TeX's extended mode: the first line is
//! `*NAME` (etex.web §1379).
//! Set `RTEX_BLESS=1` to rewrite the expected files from the current run.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The directory with the case files.
/// Example: `crates/rtex/tests/cases`.
fn cases_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("cases")
}

/// Runs one case and returns `(terminal, log without its first line)`;
/// `etex_*` cases start with `*` and so run in extended mode.
/// Example: `run_case("macros")`; `run_case("etex_expand")` runs `rtex *etex_expand`.
fn run_case(name: &str) -> (String, String) {
    let work = std::env::temp_dir().join(format!("rtex-compare-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::copy(
        cases_dir().join(format!("{name}.tex")),
        work.join(format!("{name}.tex")),
    )
    .unwrap();
    let first_line = if name.starts_with("etex_") {
        format!("*{name}")
    } else {
        name.to_string()
    };
    let out = Command::new(env!("CARGO_BIN_EXE_rtex"))
        .arg(first_line)
        .current_dir(&work)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let fot = String::from_utf8_lossy(&out.stdout).into_owned();
    let log = std::fs::read_to_string(work.join(format!("{name}.log"))).unwrap_or_default();
    let log = log
        .split_once('\n')
        .map(|(_, rest)| rest.to_string())
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&work);
    (fot, log)
}

/// Compares one case against its expected files (or rewrites them).
/// Example: `check("catcodes")` -> `Ok(())` when both transcripts match.
fn check(name: &str) -> Result<(), String> {
    let (fot, log) = run_case(name);
    let fot_path = cases_dir().join(format!("{name}.fot"));
    let log_path = cases_dir().join(format!("{name}.log"));
    if std::env::var_os("RTEX_BLESS").is_some() {
        std::fs::write(&fot_path, &fot).unwrap();
        std::fs::write(&log_path, &log).unwrap();
        return Ok(());
    }
    let want_fot = std::fs::read_to_string(&fot_path).unwrap_or_default();
    let want_log = std::fs::read_to_string(&log_path).unwrap_or_default();
    let mut errs = String::new();
    if fot != want_fot {
        errs.push_str(&format!(
            "{name}: terminal differs\n--- want\n{want_fot}\n--- got\n{fot}\n"
        ));
    }
    if log != want_log {
        errs.push_str(&format!(
            "{name}: log differs\n--- want\n{want_log}\n--- got\n{log}\n"
        ));
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

/// Every case in `tests/cases` must reproduce its expected transcripts.
#[test]
fn cases_match_expected_transcripts() {
    let mut names: Vec<String> = std::fs::read_dir(cases_dir())
        .unwrap()
        .filter_map(|e| {
            let p = e.ok()?.path();
            if p.extension()? != "tex" {
                return None;
            }
            Some(p.file_stem()?.to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let failures: Vec<String> = names.iter().filter_map(|n| check(n).err()).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
