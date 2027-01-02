//! Parsing of the main dialogue's own commands: `ns|n|m new|rename`, `ns remove`, bind, unbind, answer, assign,
//! `activate|deactivate`, `joint`, `queue --first|--stop|--go`, `unlist|relist`, `m stop|start` (an N shares all but the first and last).
use super::{AnswerBody, AssignTo, Command, NewWhat};
use anyhow::{Result, anyhow};

/// Parse a main-dialogue command; None when the verb is not one. Example: ["m", "stop", "m1"]
/// -> Some(Ok(MStop {m1, force: false})); ["assign", "shop#p1", "--new", "billing"] ->
/// Some(Ok(Assign {shop#p1, New("billing")})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    let text = |word: &str| word.to_owned();
    // `new` and `rename` of an NS, N or M; `usage` lists what else the verb takes.
    let named = |what, usage: &str| match rest {
        ["new", name] => Ok(Command::New {
            what,
            name: text(name),
        }),
        ["rename", id, name] => Ok(Command::Rename {
            what,
            id: text(id),
            name: text(name),
        }),
        _ => Err(anyhow!("expected {usage}")),
    };
    Some(match (*verb, rest) {
        ("answer", _) => answer(rest),
        ("ns", ["remove", ns]) => Ok(Command::NsRemove { ns: text(ns) }),
        ("ns", _) => named(
            NewWhat::Ns,
            "`ns new NAME`, `ns rename NS NAME` or `ns remove NS`",
        ),
        ("n", _) => named(NewWhat::N, "`n new NAME` or `n rename N NAME`"),
        ("m", ["stop", m]) => Ok(Command::MStop {
            m: text(m),
            force: false,
        }),
        ("m", ["stop", m, "--force"]) => Ok(Command::MStop {
            m: text(m),
            force: true,
        }),
        ("m", ["start", m]) => Ok(Command::MStart { m: text(m) }),
        ("m", _) => named(
            NewWhat::M,
            "`m new NAME`, `m rename M NAME`, `m stop M [--force]` or `m start M`",
        ),
        ("bind", [n, m]) => Ok(Command::Bind {
            n: text(n),
            m: text(m),
        }),
        ("unbind", [n, m]) => Ok(Command::Unbind {
            n: text(n),
            m: text(m),
        }),
        ("bind" | "unbind", _) => Err(anyhow!("expected `{verb} N M`, e.g. {verb} n1 m2")),
        ("queue", ["--first", job]) => Ok(Command::QueueFirst { job: text(job) }),
        ("queue", ["--stop"]) => Ok(Command::QueueStop { stop: true }),
        ("queue", ["--go"]) => Ok(Command::QueueStop { stop: false }),
        ("queue", _) => Err(anyhow!(
            "expected `queue`, `queue --first T`, `queue --stop` or `queue --go`"
        )),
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
        ("joint", [step, "--off"]) => Ok(Command::Joint {
            step: text(step),
            parts: Vec::new(),
        }),
        ("joint", [step, "--wait", parts @ ..]) if !step.starts_with('-') => joint(step, parts),
        ("joint", _) => Err(anyhow!(
            "expected `joint STEP --wait STEP…` or `joint STEP --off`, e.g. joint web#a1b2c3 --wait api#d4e5f6"
        )),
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

/// `joint STEP --wait STEP…`, `--wait` before the first and, if one likes, before each. Example:
/// ("web#a1b2c3", ["api#d4e5f6", "--wait", "dev#g7h8i9"]) -> two parts; [] -> Err.
fn joint(step: &str, rest: &[&str]) -> Result<Command> {
    let words = rest.iter().filter(|word| **word != "--wait");
    let parts: Vec<String> = words.map(|part| (*part).to_owned()).collect();
    if parts.is_empty() || parts.iter().any(|part| part.starts_with("--")) {
        return Err(anyhow!(
            "`joint STEP --wait STEP…` takes the steps it waits for; `joint STEP --off` takes it away"
        ));
    }
    Ok(Command::Joint {
        step: step.to_owned(),
        parts,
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
