//! Parsing of the read-only commands any role may run: rules, whoami, status, changes, change,
//! docs, questions, question, log, overview.
use super::{Command, flags, switch, text_of};
use anyhow::{Context, Result, bail};

/// Parse a read-only command; None when the verb is not one. Example: ["changes", "--m", "m1"]
/// -> Some(Ok(Changes {m: m1})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    Some(match *verb {
        "rules" => none_after("rules", rest).map(|()| Command::Rules),
        "whoami" => none_after("whoami", rest).map(|()| Command::Whoami),
        "status" => status(rest),
        "changes" => changes(rest),
        "change" => match rest {
            [change] => Ok(Command::Change {
                change: (*change).to_owned(),
            }),
            _ => Err(anyhow::anyhow!("expected `change C`, e.g. change c34")),
        },
        "docs" => docs(rest),
        "questions" => questions(rest),
        "question" => match rest {
            [id] => Ok(Command::Question {
                id: (*id).to_owned(),
            }),
            _ => Err(anyhow::anyhow!("expected `question D`, e.g. question d155")),
        },
        "log" => log(rest),
        "overview" => overview(rest),
        _ => return None,
    })
}

/// Refuse arguments after a verb that takes none, e.g. ("whoami", ["x"]) -> Err.
fn none_after(verb: &str, rest: &[&str]) -> Result<()> {
    if rest.is_empty() {
        Ok(())
    } else {
        bail!("`{verb}` takes no arguments (got {rest:?})")
    }
}

/// `status [--ns NS | --all]`. Example: ["--all"] -> Status {all}.
fn status(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let options = flags(&rest, &["--ns"])?;
    Ok(Command::Status {
        ns: text_of(&options, "--ns"),
        all,
    })
}

/// `changes [--ns NS] [--m M] [--all]`. Example: ["--m", "m1"] -> Changes {m: m1}.
fn changes(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let options = flags(&rest, &["--ns", "--m"])?;
    Ok(Command::Changes {
        ns: text_of(&options, "--ns"),
        m: text_of(&options, "--m"),
        all,
    })
}

/// `docs [NODE] [--ns NS] [--all]`. Example: ["shop#p1"] -> Docs {node: shop#p1}.
fn docs(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let (node, rest) = match rest.split_first() {
        Some((node, rest)) if !node.starts_with("--") => (Some((*node).to_owned()), rest),
        _ => (None, rest.as_slice()),
    };
    let options = flags(rest, &["--ns"])?;
    Ok(Command::Docs {
        node,
        ns: text_of(&options, "--ns"),
        all,
    })
}

/// `questions [--ns NS | --all]`. Example: [] -> Questions for the caller's NS.
fn questions(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let options = flags(&rest, &["--ns"])?;
    Ok(Command::Questions {
        ns: text_of(&options, "--ns"),
        all,
    })
}

/// `log [--change C] [--agent A] [--limit N]`. Example: ["--limit", "20"] -> Log {limit: 20}.
fn log(rest: &[&str]) -> Result<Command> {
    let options = flags(rest, &["--change", "--agent", "--limit"])?;
    Ok(Command::Log {
        change: text_of(&options, "--change"),
        agent: text_of(&options, "--agent"),
        limit: options
            .get("--limit")
            .map(|limit| limit.parse().context("--limit takes a number"))
            .transpose()?,
    })
}

/// `overview [--panel ID] [--markdown]`. Example: ["--markdown"] -> Overview {markdown}.
fn overview(rest: &[&str]) -> Result<Command> {
    let (markdown, rest) = switch(rest, "--markdown");
    let options = flags(&rest, &["--panel"])?;
    Ok(Command::Overview {
        panel: text_of(&options, "--panel"),
        markdown,
    })
}
