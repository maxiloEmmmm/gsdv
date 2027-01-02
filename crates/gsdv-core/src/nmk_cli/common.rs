//! Parsing of the read-only commands any role may run: rules, whoami, status, todo, changes, change,
//! docs, questions, question, log, overview, history; and the changes a command names, for the journal.
use super::{Command, flags, switch, text_of};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Which changes `changes` lists, e.g. `--state landed` -> Landed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StateFilter {
    /// Not landed and not cancelled (the default).
    #[default]
    Open,
    /// Landed on their target.
    Landed,
    /// Every change, cancelled ones too.
    All,
}

impl StateFilter {
    /// Whether a change in this state passes, as (open, landed). Example: Open with (true,
    /// false) -> true; Landed with a cancelled change (false, false) -> false.
    pub fn passes(self, open: bool, landed: bool) -> bool {
        match self {
            Self::Open => open,
            Self::Landed => landed,
            Self::All => true,
        }
    }
}

/// Parse a read-only command; None when the verb is not one. Example: ["changes", "--m", "m1"]
/// -> Some(Ok(Changes {m: m1})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    Some(match *verb {
        "rules" => none_after("rules", rest).map(|()| Command::Rules),
        "whoami" => none_after("whoami", rest).map(|()| Command::Whoami),
        "status" => status(rest),
        "todo" => todo(rest),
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
        "overview" => none_after("overview", rest).map(|()| Command::Overview),
        "history" => history(rest),
        "queue" if rest.is_empty() => Ok(Command::Queue),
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

/// `todo [--ns NS | --all]`. Example: [] -> Todo for the caller's own scope.
fn todo(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let options = flags(&rest, &["--ns"])?;
    Ok(Command::Todo {
        ns: text_of(&options, "--ns"),
        all,
    })
}

/// `changes [--ns NS] [--m M] [--n N] [--state open|landed|all]`. Example: ["--m", "m1",
/// "--state", "all"] -> Changes {m: m1, state: All}; ["--state", "x"] -> Err.
fn changes(rest: &[&str]) -> Result<Command> {
    let options = flags(rest, &["--ns", "--m", "--n", "--state"])?;
    let state = match options.get("--state").copied() {
        None | Some("open") => StateFilter::Open,
        Some("landed") => StateFilter::Landed,
        Some("all") => StateFilter::All,
        Some(other) => bail!("--state takes open, landed or all (got {other:?})"),
    };
    Ok(Command::Changes {
        ns: text_of(&options, "--ns"),
        m: text_of(&options, "--m"),
        n: text_of(&options, "--n"),
        state,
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

/// `questions [--ns NS] [--mine] [--all]`. Example: ["--mine"] -> Questions {mine} for the
/// caller's NS.
fn questions(rest: &[&str]) -> Result<Command> {
    let (all, rest) = switch(rest, "--all");
    let (mine, rest) = switch(&rest, "--mine");
    let options = flags(&rest, &["--ns"])?;
    Ok(Command::Questions {
        ns: text_of(&options, "--ns"),
        mine,
        all,
    })
}

/// `log [C | --agent ID] [-n N]`. Example: ["c34", "-n", "20"] -> Log {change: c34, limit:
/// 20}; ["--agent", "m1:k13"] -> Log {agent: m1:k13}.
fn log(rest: &[&str]) -> Result<Command> {
    let (change, rest) = match rest.split_first() {
        Some((change, rest)) if !change.starts_with('-') => (Some((*change).to_owned()), rest),
        _ => (None, rest),
    };
    let rest: Vec<&str> = rest
        .iter()
        .map(|word| if *word == "-n" { "--limit" } else { word })
        .collect();
    let options = flags(&rest, &["--agent", "--limit"])?;
    Ok(Command::Log {
        change,
        agent: text_of(&options, "--agent"),
        limit: options
            .get("--limit")
            .map(|limit| limit.parse().context("-n takes a number of rows"))
            .transpose()?,
    })
}

/// `history [--before N]`. Example: ["--before", "73112"] -> History {before: 73112}.
fn history(rest: &[&str]) -> Result<Command> {
    let options = flags(rest, &["--before"])?;
    Ok(Command::History {
        before: options
            .get("--before")
            .map(|at| {
                at.parse()
                    .context("--before takes the number the last page gave")
            })
            .transpose()?,
    })
}

impl Command {
    /// The changes a command names, for the journal (so `log C` finds them), e.g. `declare
    /// k13 c34 c40` -> ["c34", "c40"]; `whoami` -> [].
    pub fn changes(&self) -> Vec<&str> {
        match self {
            Self::Change { change }
            | Self::Cancel { change, .. }
            | Self::Amend { change, .. }
            | Self::Accept { change, .. }
            | Self::Return { change, .. }
            | Self::Block { change, .. }
            | Self::BlockHold { change, .. }
            | Self::Continue { change, .. } => vec![change.as_str()],
            Self::Worktree { change }
            | Self::Result { change, .. }
            | Self::Depend { change, .. }
            | Self::Ask { change, .. }
            | Self::Log { change, .. } => change.iter().map(String::as_str).collect(),
            Self::HandIn { change, .. } => vec![change.as_str()],
            Self::Borrow { change, .. } => change.iter().map(String::as_str).collect(),
            Self::Declare { changes, .. } => changes.iter().map(String::as_str).collect(),
            _ => Vec::new(),
        }
    }
}
