//! Parsing of the main dialogue's own commands: propose, answer, assign, `m stop|start`.
use super::{AnswerBody, Command, Proposal};
use anyhow::{Result, anyhow};

/// Parse a main-dialogue command; None when the verb is not one. Example: ["m", "stop", "m1"]
/// -> Some(Ok(MStop {m1})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    Some(match *verb {
        "propose" => propose(rest),
        "answer" => answer(rest),
        "assign" => match rest {
            [node, m] => Ok(Command::Assign {
                node: (*node).to_owned(),
                m: (*m).to_owned(),
            }),
            _ => Err(anyhow!("expected `assign NODE M`, e.g. assign shop#p1/t1 m2")),
        },
        "m" => match rest {
            ["stop", m] => Ok(Command::MStop {
                m: (*m).to_owned(),
            }),
            ["start", m] => Ok(Command::MStart {
                m: (*m).to_owned(),
            }),
            _ => Err(anyhow!("expected `m stop M` or `m start M`")),
        },
        _ => return None,
    })
}

/// `propose ns|n|m NAME REASON` or `propose bind|unbind N M REASON`.
/// Example: ["bind", "n1", "m2", "导出归 m2"] -> Propose {Bind {n1, m2}, "导出归 m2"}.
fn propose(rest: &[&str]) -> Result<Command> {
    let name = |name: &str| name.to_owned();
    let (what, reason) = match rest {
        ["ns", id, reason] => (Proposal::Ns { name: name(id) }, reason),
        ["n", label, reason] => (Proposal::N { name: name(label) }, reason),
        ["m", label, reason] => (Proposal::M { name: name(label) }, reason),
        ["bind", n, m, reason] => (
            Proposal::Bind {
                n: name(n),
                m: name(m),
            },
            reason,
        ),
        ["unbind", n, m, reason] => (
            Proposal::Unbind {
                n: name(n),
                m: name(m),
            },
            reason,
        ),
        _ => {
            return Err(anyhow!(
                "expected `propose ns|n|m NAME REASON` or `propose bind|unbind N M REASON` (REASON is one quoted argument)"
            ));
        }
    };
    Ok(Command::Propose {
        what,
        reason: (*reason).to_owned(),
    })
}

/// `answer D TEXT`, `answer D --yes` or `answer D --no REASON`.
/// Example: ["d7", "--no", "先不加 M"] -> Answer {d7, No("先不加 M")}.
fn answer(rest: &[&str]) -> Result<Command> {
    let (id, body) = match rest {
        [id, "--yes"] => (id, AnswerBody::Yes),
        [id, "--no", reason] => (id, AnswerBody::No((*reason).to_owned())),
        [id, text] if !text.starts_with("--") => (id, AnswerBody::Text((*text).to_owned())),
        _ => {
            return Err(anyhow!(
                "expected `answer D TEXT`, `answer D --yes` or `answer D --no REASON`"
            ));
        }
    };
    Ok(Command::Answer {
        id: (*id).to_owned(),
        body,
    })
}
