//! Parsing of the main dialogue's own commands: `ns|n|m new`, bind, unbind, answer, assign,
//! `activate|deactivate`, `unlist|relist`, `m stop|start` (an N shares all but the first and last).
use super::{AnswerBody, AssignTo, Command, NewWhat};
use anyhow::{Result, anyhow};

/// Parse a main-dialogue command; None when the verb is not one. Example: ["m", "stop", "m1"]
/// -> Some(Ok(MStop {m1, force: false})); ["assign", "shop#p1", "--new", "billing"] ->
/// Some(Ok(Assign {shop#p1, New("billing")})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    let text = |word: &str| word.to_owned();
    let new = |what| match rest {
        ["new", name] => Ok(Command::New {
            what,
            name: text(name),
        }),
        _ => Err(anyhow!("expected `{verb} new NAME`")),
    };
    Some(match (*verb, rest) {
        ("answer", _) => answer(rest),
        ("ns", _) => new(NewWhat::Ns),
        ("n", _) => new(NewWhat::N),
        ("m", ["new", ..]) => new(NewWhat::M),
        ("m", ["stop", m]) => Ok(Command::MStop {
            m: text(m),
            force: false,
        }),
        ("m", ["stop", m, "--force"]) => Ok(Command::MStop {
            m: text(m),
            force: true,
        }),
        ("m", ["start", m]) => Ok(Command::MStart { m: text(m) }),
        ("m", _) => Err(anyhow!(
            "expected `m new NAME`, `m stop M [--force]` or `m start M`"
        )),
        ("bind", [n, m]) => Ok(Command::Bind {
            n: text(n),
            m: text(m),
        }),
        ("unbind", [n, m]) => Ok(Command::Unbind {
            n: text(n),
            m: text(m),
        }),
        ("bind" | "unbind", _) => Err(anyhow!("expected `{verb} N M`, e.g. {verb} n1 m2")),
        ("activate", [node]) => Ok(Command::Activate {
            node: text(node),
            on: true,
        }),
        ("deactivate", [node]) => Ok(Command::Activate {
            node: text(node),
            on: false,
        }),
        ("activate" | "deactivate", _) => {
            Err(anyhow!("expected `{verb} NODE`, e.g. {verb} shop#p1/t1"))
        }
        ("unlist" | "relist", items @ [_, ..]) if !items.iter().any(|one| one.starts_with('-')) => {
            Ok(Command::Listing {
                items: items.iter().map(|one| text(one)).collect(),
                on: *verb == "relist",
            })
        }
        ("unlist" | "relist", _) => Err(anyhow!(
            "expected `{verb} NODE|N…`, e.g. {verb} shop shop#p1/t1 n4"
        )),
        ("assign", [node, "--new", name]) => Ok(Command::Assign {
            node: text(node),
            to: AssignTo::New(text(name)),
        }),
        ("assign", [node, m]) if !m.starts_with("--") => Ok(Command::Assign {
            node: text(node),
            to: AssignTo::M(text(m)),
        }),
        ("assign", _) => Err(anyhow!(
            "expected `assign NODE M` or `assign NODE --new NAME`, e.g. assign shop#p1/t1 m2"
        )),
        _ => return None,
    })
}

/// `answer D TEXT`, `answer D --yes [NAME]` or `answer D --no REASON`.
/// Example: ["d7", "--no", "先不加 M"] -> Answer {d7, No("先不加 M")}; ["d1", "--yes", "billing"]
/// -> Answer {d1, Yes(Some("billing"))}.
fn answer(rest: &[&str]) -> Result<Command> {
    let (id, body) = match rest {
        [id, "--yes"] => (id, AnswerBody::Yes(None)),
        [id, "--yes", name] => (id, AnswerBody::Yes(Some((*name).to_owned()))),
        [id, "--no", reason] => (id, AnswerBody::No((*reason).to_owned())),
        [id, text] if !text.starts_with("--") => (id, AnswerBody::Text((*text).to_owned())),
        _ => {
            return Err(anyhow!(
                "expected `answer D TEXT`, `answer D --yes [NAME]` or `answer D --no REASON`"
            ));
        }
    };
    Ok(Command::Answer {
        id: (*id).to_owned(),
        body,
    })
}
