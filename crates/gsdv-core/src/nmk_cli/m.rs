//! Parsing of M's commands (inbox, ask, withdraw and halt are shared with its K): inbox, start,
//! declare, declarations, ask, withdraw, accept, return, block, continue, halt.
use super::{Command, DETAIL_LIMIT, bounded_text, flags, repeated, round, tests, text_of};
use anyhow::{Result, anyhow, bail};

/// Parse an M command; None when the verb is not one. Example: ["declare", "k13", "c34",
/// "c40"] -> Some(Ok(Declare {k13, [c34, c40]})); ["whoami"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    let text = |word: &str| word.to_owned();
    Some(match (*verb, rest) {
        ("inbox", []) => Ok(Command::Inbox),
        ("inbox", _) => Err(anyhow!("`inbox` takes no arguments")),
        ("start", [node]) => Ok(Command::Start { node: text(node) }),
        ("start", _) => Err(anyhow!("expected `start NODE` (a step)")),
        ("declare", rest) => declare(rest),
        ("declarations", []) => Ok(Command::Declarations),
        ("declarations", _) => Err(anyhow!("`declarations` takes no arguments")),
        ("ask", [question, rest @ ..]) if !question.starts_with("--") => ask(question, rest),
        ("ask", _) => Err(anyhow!(
            "expected `ask QUESTION [--option A]… [--recommend A] [--detail-file F] [--change C]`"
        )),
        ("withdraw", [id, reason]) => Ok(Command::Withdraw {
            id: text(id),
            reason: text(reason),
        }),
        ("withdraw", _) => Err(anyhow!("expected `withdraw D REASON`")),
        ("accept", [change, number, rest @ ..]) => round(number).and_then(|round| {
            Ok(Command::Accept {
                change: text(change),
                round,
                tests: tests(rest)?,
            })
        }),
        ("accept", _) => Err(anyhow!(
            "expected `accept C ROUND [--run TEST [--machine M]…]…`"
        )),
        ("return", [change, number, feedback]) => round(number).map(|round| Command::Return {
            change: text(change),
            round,
            feedback: text(feedback),
        }),
        ("return", _) => Err(anyhow!("expected `return C ROUND FEEDBACK`")),
        ("block", rest) => block(rest),
        ("continue", [change, rest @ ..]) => tests(rest).map(|tests| Command::Continue {
            change: text(change),
            tests,
        }),
        ("continue", _) => Err(anyhow!(
            "expected `continue C [--run TEST [--machine M]…]…`"
        )),
        ("halt", [reason]) => Ok(Command::Halt {
            reason: text(reason),
        }),
        ("halt", _) => Err(anyhow!("expected `halt REASON`")),
        _ => return None,
    })
}

/// `declare kNN C…` or `declare kNN --none`. Example: ["k13", "--none"] -> Declare {k13, []};
/// ["k13"] -> Err (say --none to drop it).
fn declare(rest: &[&str]) -> Result<Command> {
    let (k, changes) = match rest {
        [k, "--none"] => (*k, Vec::new()),
        [k, changes @ ..] if !changes.is_empty() => {
            if let Some(flag) = changes.iter().find(|word| word.starts_with("--")) {
                bail!("unexpected {flag}: `declare kNN C…` or `declare kNN --none`");
            }
            (
                *k,
                changes.iter().map(|change| (*change).to_owned()).collect(),
            )
        }
        _ => bail!("expected `declare kNN C…` or `declare kNN --none`"),
    };
    if !crate::nmk_ledger::is_k_label(k) {
        bail!("bad K name {k:?}: use k and digits, e.g. k13");
    }
    Ok(Command::Declare {
        k: k.to_owned(),
        changes,
    })
}

/// `ask QUESTION [--option A]… [--recommend A] [--detail-file F] [--change C]`; the detail
/// file is read here. Example: ("要 Excel 吗？", ["--option", "要", "--option", "不要"]) ->
/// Ask {options: [要, 不要]}.
fn ask(question: &str, rest: &[&str]) -> Result<Command> {
    let (options, rest) = repeated(rest, "--option");
    let named = flags(&rest, &["--recommend", "--detail-file", "--change"])?;
    Ok(Command::Ask {
        question: question.to_owned(),
        options: options.into_iter().map(str::to_owned).collect(),
        recommend: text_of(&named, "--recommend"),
        detail: named
            .get("--detail-file")
            .map(|path| bounded_text(path, DETAIL_LIMIT, "--detail-file"))
            .transpose()?,
        change: text_of(&named, "--change"),
    })
}

/// `block C REASON --wait ID…` or `block C --hold land --wait ID…`.
/// Example: ["c12", "--hold", "land", "--wait", "c2"] -> BlockHold {c12, [c2]};
/// ["c12", "等接口", "--wait", "c3"] -> Block {c12, "等接口", [c3]}.
fn block(rest: &[&str]) -> Result<Command> {
    let text = |word: &str| word.to_owned();
    match rest {
        [change, "--hold", hold, rest @ ..] => {
            if *hold != "land" {
                bail!("gsdv holds only the landing: `block C --hold land --wait ID…`");
            }
            let (waits, other) = repeated(rest, "--wait");
            if !other.is_empty() || waits.is_empty() {
                bail!("block C --hold land takes one or more --wait ID and nothing else");
            }
            Ok(Command::BlockHold {
                change: text(change),
                waits: waits.into_iter().map(text).collect(),
            })
        }
        [change, reason, rest @ ..] if !reason.starts_with("--") => {
            let (waits, other) = repeated(rest, "--wait");
            if !other.is_empty() || waits.is_empty() {
                bail!(
                    "expected `block C REASON --wait ID…` (one or more --wait, nothing else); only the user can do it -> `ask` the user"
                );
            }
            Ok(Command::Block {
                change: text(change),
                reason: text(reason),
                waits: waits.into_iter().map(text).collect(),
            })
        }
        _ => bail!("expected `block C REASON --wait ID…` or `block C --hold land --wait ID…`"),
    }
}
