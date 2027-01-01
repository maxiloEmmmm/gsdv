//! Parsing of K's own commands (always run with `--as kNN`): worktree, result, depend.
use super::{Command, flags, positionals, repeated, text_of};
use crate::nmk_verify::NmkCaseClaim;
use anyhow::{Context, Result, anyhow, bail};

/// Parse a K command; None when the verb is not one. Example: ["worktree", "c34"] ->
/// Some(Ok(Worktree {c34})); ["inbox"] -> None.
pub(super) fn parse(args: &[&str]) -> Option<Result<Command>> {
    let (verb, rest) = args.split_first()?;
    Some(match (*verb, rest) {
        ("worktree", rest) => worktree(rest),
        ("result", rest) => result(rest),
        ("depend", rest) => depend(rest),
        _ => return None,
    })
}

/// `worktree [C | --change C]`. Example: [] -> Worktree {None}; ["--change", "c34"] ->
/// Worktree {c34}.
fn worktree(rest: &[&str]) -> Result<Command> {
    let change = match rest {
        [] => None,
        ["--change", change] | [change] if !change.starts_with("--") => Some((*change).to_owned()),
        _ => bail!("expected `worktree [C | --change C]`"),
    };
    Ok(Command::Worktree { change })
}

/// `result TEXT (--case ID WAY)… [--change C]`, the parts in any order. Example: ["done",
/// "--case", "a1", "--run", "tasks"] and ["--change", "c4", "done", …] -> Result {text: done,
/// cases: [(a1, Run {tasks})]}.
fn result(rest: &[&str]) -> Result<Command> {
    let (cases, rest) = case_claims(rest)?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let (change, words) = repeated(&rest, "--change");
    let (&[text], [] | [_]) = (words.as_slice(), change.as_slice()) else {
        bail!(
            "expected one `result` with every case of the step: `result TEXT --case ID1 --run TEST [--machine M] --case ID2 --ui TEXT [--evidence FILE]… --case ID3 --note TEXT … [--change C]` (TEXT is one quoted argument); got the text words {words:?}"
        );
    };
    if text.starts_with("--") {
        bail!("result has no flag {text}");
    }
    Ok(Command::Result {
        text: text.to_owned(),
        cases,
        change: change.first().map(|change| (*change).to_owned()),
    })
}

/// `depend [ID…] [--change C]`. Example: ["c7", "d24"] -> Depend {[c7, d24]}.
fn depend(rest: &[&str]) -> Result<Command> {
    let (ids, rest) = positionals(rest);
    let options = flags(rest, &["--change"])?;
    Ok(Command::Depend {
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        change: text_of(&options, "--change"),
    })
}

/// `result` flag naming one case; repeatable, each followed by how it was verified.
const CASE_FLAG: &str = "--case";

/// Read the `--case ID` groups of `result`, each with exactly one of `--run TEST [--machine M]`,
/// `--ui TEXT [--evidence FILE]…` or `--note TEXT`; evidence paths are made absolute here, in the
/// K's own directory. The other words are returned.
/// Example: ["--case","55b0","--run","tasks","--change","c4"] -> ([("55b0", Run {tasks})],
/// ["--change","c4"]).
fn case_claims(args: &[&str]) -> Result<(Vec<(String, NmkCaseClaim)>, Vec<String>)> {
    const WAYS: &str = "--run, --ui or --note";
    let mut claims: Vec<(String, Option<NmkCaseClaim>)> = Vec::new();
    let mut rest = Vec::new();
    let mut at = 0;
    while at < args.len() {
        let flag = args[at];
        let known = matches!(
            flag,
            CASE_FLAG | "--run" | "--ui" | "--note" | "--machine" | "--evidence"
        );
        if !known {
            if matches!(flag, "--cmd" | "--on") {
                bail!("result has no flag {flag}; give each case {WAYS} (`gsdv nmk rules`)");
            }
            rest.push(flag.to_owned());
            at += 1;
            continue;
        }
        let value = args
            .get(at + 1)
            .map(|value| (*value).to_owned())
            .with_context(|| format!("{flag} needs a value"))?;
        at += 2;
        if flag == CASE_FLAG {
            if let Some((id, None)) = claims.last() {
                bail!("case {id} needs {WAYS}");
            }
            claims.push((value, None));
            continue;
        }
        let (id, claim) = claims
            .last_mut()
            .with_context(|| format!("{flag} goes after --case ID"))?;
        match (flag, claim) {
            ("--run", claim @ None) => {
                *claim = Some(NmkCaseClaim::Run {
                    test: value,
                    machine: None,
                });
            }
            ("--ui", claim @ None) => {
                *claim = Some(NmkCaseClaim::Ui {
                    text: value,
                    evidence: Vec::new(),
                });
            }
            ("--note", claim @ None) => *claim = Some(NmkCaseClaim::Note(value)),
            ("--machine", Some(NmkCaseClaim::Run { machine, .. })) if machine.is_none() => {
                *machine = Some(value);
            }
            ("--machine", _) => bail!("--machine goes once after --run TEST"),
            ("--evidence", Some(NmkCaseClaim::Ui { evidence, .. })) => evidence.push(
                std::fs::canonicalize(&value).with_context(|| format!("evidence file {value}"))?,
            ),
            ("--evidence", _) => bail!("--evidence goes after --ui TEXT"),
            _ => bail!(
                "case {id} already has its way of verification; {flag} needs its own --case ID before it"
            ),
        }
    }
    let claims = claims
        .into_iter()
        .map(|(id, claim)| {
            claim
                .map(|claim| (id.clone(), claim))
                .ok_or_else(|| anyhow!("case {id} needs {WAYS}"))
        })
        .collect::<Result<_>>()?;
    Ok((claims, rest))
}
