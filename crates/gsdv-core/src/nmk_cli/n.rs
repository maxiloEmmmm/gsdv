//! Parsing of the document commands of N (the main dialogue shares spec, submit and cancel):
//! `spec …`, submit, cancel, fact, branch, amend, accept, return.
use super::{Command, flags, round, spec_fragment, text_of};
use crate::nmk_model::NmkTaskKind;
use anyhow::{Context, Result, anyhow, bail};

/// Parse a document command; None when the verb is not one. Example: ["spec", "drop",
/// "a1b2c3", "--why", "不做了"] -> Some(Ok(SpecDrop)); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    let text = |word: &str| word.to_owned();
    Some(match (*verb, rest) {
        ("spec", [what, rest @ ..]) => spec(what, rest),
        ("spec", []) => Err(anyhow!(
            "expected `spec edit|add-step|add-task|add-project|init|drop …`"
        )),
        ("submit", rest) => submit(rest),
        ("cancel", [change, reason]) => Ok(Command::Cancel {
            change: text(change),
            reason: text(reason),
        }),
        ("cancel", _) => Err(anyhow!("expected `cancel C REASON`")),
        ("fact", [body, rest @ ..]) => flags(rest, &["--scope"]).and_then(|options| {
            Ok(Command::Fact {
                text: text(body),
                scope: text_of(&options, "--scope").context(
                    "--scope NODE is required (the step, task or project it holds for)",
                )?,
            })
        }),
        ("fact", []) => Err(anyhow!("expected `fact TEXT --scope NODE`")),
        ("branch", rest) => branch(rest),
        ("amend", [change, rest @ ..]) => amend(change, rest),
        ("amend", []) => Err(anyhow!("expected `amend C --invalidates CASE TEXT`")),
        ("accept", [change, number]) => round(number).map(|round| Command::Accept {
            change: text(change),
            round,
        }),
        ("accept", _) => Err(anyhow!("expected `accept C ROUND`")),
        ("return", [change, number, feedback]) => round(number).map(|round| Command::Return {
            change: text(change),
            round,
            feedback: text(feedback),
        }),
        ("return", _) => Err(anyhow!("expected `return C ROUND FEEDBACK`")),
        _ => return None,
    })
}

/// `spec edit|add-step|add-task|add-project|init|drop …`; fragment files are read here.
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
        _ => bail!("expected `spec edit|add-step|add-task|add-project|init|drop …` (see --help)"),
    })
}

/// `submit smoke|research NODE TEXT [--m M]`; development is opened by the M with `start`.
/// Example: ["smoke", "shop#p1", "跑一遍导出"] -> Submit {Smoke}; ["development", …] -> Err.
fn submit(rest: &[&str]) -> Result<Command> {
    let (kind, node, text, rest) = match rest {
        [kind, node, text, rest @ ..] => (*kind, *node, *text, rest),
        _ => bail!("expected `submit smoke|research NODE TEXT [--m M]`"),
    };
    let kind = match kind {
        "smoke" => NmkTaskKind::Smoke,
        "research" => NmkTaskKind::Research,
        "development" => bail!(
            "development changes are opened by the M with `start NODE`: edit the documents and the M is told"
        ),
        other => bail!("expected smoke or research, got {other:?}"),
    };
    Ok(Command::Submit {
        kind,
        node: node.to_owned(),
        text: text.to_owned(),
        m: text_of(&flags(rest, &["--m"])?, "--m"),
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
