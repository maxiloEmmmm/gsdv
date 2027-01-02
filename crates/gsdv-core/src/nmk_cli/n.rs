//! Parsing of the document commands N and the main dialogue share: `spec …`, cancel, fact,
//! branch, amend.
use super::{Command, flags, repeated, spec_fragment, text_of};
use anyhow::{Context, Result, anyhow, bail};

/// Parse a document command; None when the verb is not one. Example: ["spec", "drop",
/// "a1b2c3", "--why", "不做了"] -> Some(Ok(SpecDrop)); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    let text = |word: &str| word.to_owned();
    Some(match (*verb, rest) {
        ("spec", [what, rest @ ..]) => spec(what, rest),
        ("spec", []) => Err(anyhow!(
            "expected `spec edit|add-step|add-task|add-project|init|drop|docs …`"
        )),
        ("cancel", [change, reason]) => Ok(Command::Cancel {
            change: text(change),
            reason: text(reason),
        }),
        ("cancel", _) => Err(anyhow!("expected `cancel C REASON`")),
        ("fact", ["--drop", ..]) => drop_facts(rest),
        ("fact", [body, rest @ ..]) => flags(rest, &["--scope"]).and_then(|options| {
            Ok(Command::Fact {
                text: text(body),
                scope: text_of(&options, "--scope")
                    .context("--scope NODE is required (the step, task or project it holds for)")?,
            })
        }),
        ("fact", []) => Err(anyhow!(
            "expected `fact TEXT --scope NODE` or `fact --drop KEY… --scope NODE --why T`"
        )),
        ("branch", rest) => branch(rest),
        ("amend", [change, rest @ ..]) => amend(change, rest),
        ("amend", []) => Err(anyhow!("expected `amend C --invalidates CASE TEXT`")),
        _ => return None,
    })
}

/// `fact --drop KEY [--drop KEY]… --scope NODE --why T`. Example: ["--drop", "测试机", "--scope",
/// "shop#p1", "--why", "改由 gsdv 排"] -> DropFacts of [测试机].
fn drop_facts(rest: &[&str]) -> Result<Command> {
    let (keys, rest) = repeated(rest, "--drop");
    let options = flags(&rest, &["--scope", "--why"])?;
    Ok(Command::DropFacts {
        keys: keys.into_iter().map(str::to_owned).collect(),
        scope: text_of(&options, "--scope")
            .context("--scope NODE is required (the step, task or project that states them)")?,
        why: text_of(&options, "--why"),
    })
}

/// `spec edit|add-step|add-task|add-project|init|drop|docs …`; fragment files are read here.
/// Example: ("edit", ["a1b2c3", "--old-file", "o", "--new-file", "n", "--why", "w"]) ->
/// SpecEdit with both files' text.
fn spec(what: &str, rest: &[&str]) -> Result<Command> {
    let text = |word: &&str| (*word).to_owned();
    let file = |options: &std::collections::BTreeMap<&str, &str>, flag: &str| {
        spec_fragment(
            options
                .get(flag)
                .with_context(|| format!("{flag} FILE is required"))?,
        )
    };
    let required = |options: &std::collections::BTreeMap<&str, &str>, flag: &str| {
        text_of(options, flag).with_context(|| format!("{flag} is required"))
    };
    Ok(match (what, rest) {
        ("edit", [node, rest @ ..]) => {
            let options = flags(rest, &["--old-file", "--new-file", "--why"])?;
            Command::SpecEdit {
                node: text(node),
                old: file(&options, "--old-file")?,
                new: file(&options, "--new-file")?,
                why: text_of(&options, "--why"),
            }
        }
        ("add-step", [task, rest @ ..]) => {
            let options = flags(rest, &["--title", "--file", "--why", "--coord"])?;
            Command::SpecAddStep {
                task: text(task),
                title: required(&options, "--title")?,
                body: file(&options, "--file")?,
                why: text_of(&options, "--why"),
                coord: text_of(&options, "--coord"),
            }
        }
        ("add-task", [project, rest @ ..]) => {
            let options = flags(rest, &["--name", "--file", "--why"])?;
            Command::SpecAddTask {
                project: text(project),
                name: required(&options, "--name")?,
                body: file(&options, "--file")?,
                why: text_of(&options, "--why"),
            }
        }
        ("add-project", [repo, rest @ ..]) => {
            let options = flags(rest, &["--name", "--file", "--why"])?;
            Command::SpecAddProject {
                repo: text(repo),
                name: required(&options, "--name")?,
                body: file(&options, "--file")?,
                why: text_of(&options, "--why"),
            }
        }
        ("init", [repo, rest @ ..]) => {
            let options = flags(rest, &["--file", "--why"])?;
            Command::SpecInit {
                repo: text(repo),
                body: file(&options, "--file")?,
                why: text_of(&options, "--why"),
            }
        }
        ("drop", [node, rest @ ..]) => Command::SpecDrop {
            node: text(node),
            why: text_of(&flags(rest, &["--why"])?, "--why"),
        },
        ("docs", [node, rest @ ..]) => Command::SpecDocs {
            node: text(node),
            why: text_of(&flags(rest, &["--why"])?, "--why"),
        },
        _ => bail!(
            "expected `spec edit|add-step|add-task|add-project|init|drop|docs …` (see --help)"
        ),
    })
}

/// `branch [NODE [BRANCH [--from BASE] | --unset]]`. Example: ["svc-a", "release/1.0"] ->
/// Branch {node: svc-a, branch: release/1.0}; [] lists every repository.
fn branch(rest: &[&str]) -> Result<Command> {
    let text = |word: &&str| Some((*word).to_owned());
    let (node, branch, unset, from) = match rest {
        [] => (None, None, false, None),
        [node] => (text(node), None, false, None),
        [node, "--unset"] => (text(node), None, true, None),
        [node, branch] => (text(node), text(branch), false, None),
        [node, branch, "--from", base] => (text(node), text(branch), false, text(base)),
        _ => bail!("expected `branch [REPO|REPO#STEP [BRANCH [--from BASE] | --unset]]`"),
    };
    Ok(Command::Branch {
        node,
        branch,
        unset,
        from,
    })
}

/// `amend C` with its `--invalidates CASE` pairs anywhere and one TEXT.
/// Example: ("c3", ["--invalidates", "实测 导出", "导出改成 CSV"]) -> Amend {invalidates:
/// ["实测 导出"], text: "导出改成 CSV"}; ("c3", ["a", "b"]) -> Err.
fn amend(change: &str, rest: &[&str]) -> Result<Command> {
    let mut invalidates = Vec::new();
    let mut texts = Vec::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        if *word == "--invalidates" {
            let case = words.next().context("--invalidates needs a case title")?;
            invalidates.push((*case).to_owned());
        } else {
            texts.push(*word);
        }
    }
    let [text] = texts.as_slice() else {
        bail!("expected `amend C --invalidates CASE TEXT` (TEXT is one quoted argument)");
    };
    Ok(Command::Amend {
        change: change.to_owned(),
        text: (*text).to_owned(),
        invalidates,
    })
}
