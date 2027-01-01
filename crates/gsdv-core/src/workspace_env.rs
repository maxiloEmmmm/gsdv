//! gsdv's test-machine lease gate of a workspace, and the only writer of what gsdv puts into
//! the workspace root for it: the 「测试机租约：」 line of the `## gsdv` section of
//! `<ws>/AGENTS.md`, and, only when the user chose gsdv's lease set, `.gsdv/lease.mk` (make
//! targets over `gsdv lease`) and the `include .gsdv/lease.mk` line of `<ws>/Makefile`.
//! The gate passes when the line records a choice or the Makefile has all four lease targets of
//! its own; otherwise Main's main dialogue discusses it with the user, who ends it with
//! `gsdv lease setup gsdv|local` ([`setup`]) or the four Makefile targets; no other agent
//! starts until then. Every function here is blocking IO, run off the drain by the runtime's
//! per-workspace job task (`workspace::nmk::workspace_env`), the only caller.
//! Other lines of the Makefile and AGENTS.md are never touched.
use std::collections::BTreeSet;
use std::path::Path;

/// gsdv's make include, relative to the workspace root.
pub const LEASE_MK: &str = ".gsdv/lease.mk";
/// The line that makes `<ws>/Makefile` use it.
pub const INCLUDE_LINE: &str = "include .gsdv/lease.mk";
/// gsdv's section of `<ws>/AGENTS.md`.
pub const SECTION: &str = "## gsdv";
/// Prefix of the recorded choice inside [`SECTION`].
pub const LINE_PREFIX: &str = "测试机租约：";
/// Recorded when the workspace Makefile has its own four targets.
pub const OWN_LINE: &str = "测试机租约：工作区 Makefile（自带）";
/// Recorded for gsdv's set, included in the Makefile.
pub const GSDV_LINE: &str =
    "测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）";
/// Recorded for gsdv's set when the Makefile already has some lease targets of its own.
pub const GSDV_SEPARATE_LINE: &str = "测试机租约：gsdv（机器登记在 .gsdv/machines.json；工作区 Makefile 有自己的 lease-* 目标，在工作区根目录用 make -f .gsdv/lease.mk lease-* 申请和释放）";
/// Recorded for local-only testing.
pub const LOCAL_LINE: &str = "测试机租约：只在本机测试";
/// What older gsdv recorded while the user provided the Makefile targets: read as no choice.
const LEGACY_PROVIDING: &str = "工作区 Makefile（自行提供，进行中）";
/// The make targets a lease set provides.
const TARGETS: [&str; 4] = ["lease-acquire", "lease-release", "lease-take", "lease-list"];

/// Where a workspace's gate is (runtime only; the runtime's workspace_env glue writes it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Gate {
    /// Not checked since gsdv opened the workspace: only NS Main's main dialogue runs.
    #[default]
    Unchecked,
    /// A choice is recorded or the Makefile has its own targets.
    Passed,
    /// Nothing is chosen: Main's main dialogue discusses it with the user (a 待确认 item in NS
    /// Main); every other agent waits.
    Discussing,
}

/// What a check found. Example: an own Makefile -> Passed; nothing -> Ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// The gate passes.
    Passed,
    /// Nothing provides or records leases: the user has to choose.
    Ask,
}

/// What `gsdv lease setup` records. Example: `gsdv lease setup local` -> Local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Setup {
    /// gsdv's lease set: lease.mk, machines in `.gsdv/machines.json`.
    Gsdv,
    /// No test machines.
    Local,
}

/// Where the machines of a workspace and who holds them are told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// By the `lease-list` of the workspace's own Makefile.
    Own,
    /// By gsdv's lease set.
    Gsdv,
    /// Nowhere: it tests on this computer only.
    Local,
    /// Nothing is chosen yet.
    Unsettled,
}

impl Gate {
    /// Whether every agent may start. Example: Passed -> true; Discussing -> false.
    pub fn passed(self) -> bool {
        self == Self::Passed
    }
}

/// `.gsdv/lease.mk`: one target per `gsdv lease` command; make variables MACHINE, RESOURCES,
/// INFO, HOLDER and FROM go to the command as environment variables, so JSON needs no make
/// quoting; an empty RESOURCES passes no `--resources` (acquire: the whole machine; take and
/// release: all of the holder's). Example: `make lease-release MACHINE=lab1 RESOURCES=svc-a`
/// -> `gsdv lease release lab1 --resources svc-a --holder ""`.
const LEASE_MK_TEXT: &str = r#"# Written by gsdv (the workspace chose gsdv's lease set); edits are overwritten.
# make lease-list
# make lease-acquire MACHINE=lab1 RESOURCES=svc-a:shared,svc-b INFO='{"purpose": "…", "deploy": "…", "contact": "…"}'
# make lease-acquire MACHINE=lab1 INFO='{…}'          (no RESOURCES: the whole machine, `*`)
# make lease-take MACHINE=lab1 FROM=ws/k2 RESOURCES=svc-a INFO='{…}'
# make lease-release MACHINE=lab1 RESOURCES=svc-b     (no RESOURCES: all of yours on lab1)
# RESOURCES: name[:shared|:exclusive],… (mode omitted = exclusive; `*` = the whole machine).
# INFO's "holder" and HOLDER default to <workspace dir name>/$GSDV_AGENT_ID.
export MACHINE RESOURCES INFO HOLDER FROM
GSDV_LEASE = "$${GSDV_BIN:-gsdv}" lease

.PHONY: lease-list lease-acquire lease-take lease-release
lease-list:
	@$(GSDV_LEASE) list
lease-acquire:
	@$(GSDV_LEASE) acquire "$$MACHINE" $${RESOURCES:+--resources "$$RESOURCES"} --info "$$INFO"
lease-take:
	@$(GSDV_LEASE) take "$$MACHINE" --from "$$FROM" $${RESOURCES:+--resources "$$RESOURCES"} --info "$$INFO"
lease-release:
	@$(GSDV_LEASE) release "$$MACHINE" $${RESOURCES:+--resources "$$RESOURCES"} --holder "$$HOLDER"
"#;

/// Check the gate after a workflow load or a turn of Main's main dialogue: a recorded choice passes (gsdv's set
/// is kept current), a Makefile with its own four targets is recorded as such and passes, a
/// Makefile already including lease.mk is recorded as gsdv's set and passes; otherwise Ask.
/// Older gsdv's 「自行提供，进行中」 counts as no choice. Example: empty root -> Ask, nothing
/// written; Makefile with all four targets -> Passed and AGENTS.md gets [`OWN_LINE`], the
/// Makefile untouched.
pub fn sync(workspace: &Path) -> std::io::Result<Check> {
    let agents = workspace.join("AGENTS.md");
    let doc = read_or_empty(&agents)?;
    let makefile = read_or_empty(&workspace.join("Makefile"))?;
    let own = own_targets(&makefile).len() == TARGETS.len();
    if let Some(value) = recorded(&doc).filter(|value| *value != LEGACY_PROVIDING) {
        if value.starts_with("gsdv") {
            let line = install(workspace, &makefile)?;
            write_line(&agents, &doc, line)?;
        }
        return Ok(Check::Passed);
    }
    let line = if own {
        OWN_LINE
    } else if has_include(&makefile) {
        install(workspace, &makefile)?
    } else {
        return Ok(Check::Ask);
    };
    write_line(&agents, &doc, line)?;
    Ok(Check::Passed)
}

/// Who tells the machines of `workspace`, as recorded, else as its Makefile has it; it only reads.
/// Example: [`OWN_LINE`] -> Own; [`GSDV_SEPARATE_LINE`] -> Gsdv; an empty root -> Unsettled.
pub fn source(workspace: &Path) -> std::io::Result<Source> {
    let doc = read_or_empty(&workspace.join("AGENTS.md"))?;
    let local = &LOCAL_LINE[LINE_PREFIX.len()..];
    if let Some(value) = recorded(&doc).filter(|value| *value != LEGACY_PROVIDING) {
        return Ok(match value {
            _ if value.starts_with("gsdv") => Source::Gsdv,
            _ if value.starts_with(local) => Source::Local,
            _ => Source::Own,
        });
    }
    let makefile = read_or_empty(&workspace.join("Makefile"))?;
    Ok(match own_targets(&makefile).len() == TARGETS.len() {
        true => Source::Own,
        false if has_include(&makefile) => Source::Gsdv,
        false => Source::Unsettled,
    })
}

/// Record the user's choice (`gsdv lease setup`): gsdv's set writes lease.mk and the include,
/// then records it; local records only. Returns the recorded line. Example: Gsdv in an empty
/// root -> Makefile `include .gsdv/lease.mk`, lease.mk, AGENTS.md `## gsdv` with
/// [`GSDV_LINE`], returns GSDV_LINE; Local -> AGENTS.md gets [`LOCAL_LINE`].
pub fn setup(workspace: &Path, choice: Setup) -> std::io::Result<&'static str> {
    let agents = workspace.join("AGENTS.md");
    let doc = read_or_empty(&agents)?;
    let line = match choice {
        Setup::Gsdv => {
            let makefile = read_or_empty(&workspace.join("Makefile"))?;
            install(workspace, &makefile)?
        }
        Setup::Local => LOCAL_LINE,
    };
    write_line(&agents, &doc, line)?;
    Ok(line)
}

/// Write gsdv's lease.mk and, when the Makefile has no lease target of its own, its include;
/// returns the line to record. Example: Makefile "all:\n" -> include appended, GSDV_LINE;
/// Makefile with its own lease-list -> no include, GSDV_SEPARATE_LINE.
fn install(workspace: &Path, makefile: &str) -> std::io::Result<&'static str> {
    write_if_changed(&workspace.join(LEASE_MK), LEASE_MK_TEXT)?;
    // gsdv's targets never replace or join the user's own.
    if !own_targets(makefile).is_empty() {
        return Ok(GSDV_SEPARATE_LINE);
    }
    if !has_include(makefile) {
        let mut next = makefile.to_owned();
        if !next.is_empty() && !next.ends_with('\n') {
            next.push('\n');
        }
        next.push_str(INCLUDE_LINE);
        next.push('\n');
        std::fs::write(workspace.join("Makefile"), next)?;
    }
    Ok(GSDV_LINE)
}

/// The lease targets a Makefile defines itself (rule lines, not recipes or the include).
/// Example: "lease-list lease-take:\n\t@x\n" -> {lease-list, lease-take}; "A := lease-list:" -> {}.
fn own_targets(makefile: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    for line in makefile.lines() {
        if line.starts_with('\t') || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((names, rest)) = line.split_once(':') else {
            continue;
        };
        // `:=` / `::=` assign a variable.
        if rest.starts_with('=') || rest.starts_with(":=") || names.contains('=') {
            continue;
        }
        for name in names.split_whitespace() {
            if let Some(target) = TARGETS.iter().find(|target| **target == name) {
                found.insert(*target);
            }
        }
    }
    found
}

/// Whether the Makefile includes gsdv's lease.mk. Example: "-include .gsdv/lease.mk" -> true.
fn has_include(makefile: &str) -> bool {
    makefile.lines().any(|line| {
        let line = line.trim();
        line == INCLUDE_LINE || line.strip_prefix('-') == Some(INCLUDE_LINE)
    })
}

/// Line range of the `## gsdv` section: (heading index, end index exclusive).
/// Example: ["# A", "## gsdv", "x", "## B"] -> Some((1, 3)).
fn section(lines: &[&str]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|line| line.trim_end() == SECTION)?;
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with("# ") || line.starts_with("## "))
        .map_or(lines.len(), |at| start + 1 + at);
    Some((start, end))
}

/// The choice line's text without a bullet, if `line` is one.
/// Example: "- 测试机租约：只在本机测试" -> Some("测试机租约：只在本机测试"); "测试机" -> None.
fn choice_line(line: &str) -> Option<&str> {
    let text = line
        .trim_start()
        .trim_start_matches(['-', '*'])
        .trim_start()
        .trim_end();
    text.starts_with(LINE_PREFIX).then_some(text)
}

/// The recorded choice of `## gsdv`, after its prefix. Example: "## gsdv\n测试机租约：只在本机测试\n"
/// -> Some("只在本机测试"); no section -> None.
fn recorded(doc: &str) -> Option<&str> {
    let lines: Vec<&str> = doc.lines().collect();
    let (start, end) = section(&lines)?;
    lines[start + 1..end]
        .iter()
        .find_map(|line| choice_line(line))
        .map(|text| text[LINE_PREFIX.len()..].trim())
}

/// Write `doc` with `line` as the choice line, when that changes it.
/// Example: the same line already there -> nothing written.
fn write_line(path: &Path, doc: &str, line: &str) -> std::io::Result<()> {
    let next = with_line(doc, line);
    if next != doc {
        std::fs::write(path, next)?;
    }
    Ok(())
}

/// The document with `line` as the only choice line of `## gsdv`: replaced in place, else
/// added at the end of the section, else a new section at the end of the file.
/// Example: "" -> "## gsdv\n\n<line>\n"; "# X\n" -> "# X\n\n## gsdv\n\n<line>\n".
fn with_line(doc: &str, line: &str) -> String {
    let mut lines: Vec<String> = doc.lines().map(str::to_owned).collect();
    let borrowed: Vec<&str> = lines.iter().map(String::as_str).collect();
    match section(&borrowed) {
        Some((start, end)) => {
            if let Some(at) = (start + 1..end).find(|&at| choice_line(&lines[at]).is_some()) {
                if choice_line(&lines[at]) == Some(line) {
                    return doc.to_owned();
                }
                lines[at] = line.to_owned();
            } else {
                // After the section's last non-blank line, before the blank lines ahead of the
                // next heading.
                let mut at = end;
                while at > start + 1 && lines[at - 1].trim().is_empty() {
                    at -= 1;
                }
                if at == start + 1 {
                    lines.insert(at, String::new());
                    at += 1;
                }
                lines.insert(at, line.to_owned());
            }
        }
        None => {
            if lines.last().is_some_and(|last| !last.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(SECTION.to_owned());
            lines.push(String::new());
            lines.push(line.to_owned());
        }
    }
    let mut next = lines.join("\n");
    next.push('\n');
    next
}

/// A file's text, empty when it does not exist. Example: missing Makefile -> "".
fn read_or_empty(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error),
    }
}

/// Write a file only when its text differs, creating its directory.
/// Example: lease.mk already current -> nothing written.
fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    if read_or_empty(path)? == text {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
#[path = "workspace_env_test.rs"]
mod workspace_env_test;
