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
/// "--case", "a1", "--cmd", "make t"] and ["--change", "c4", "done", …] -> Result {text: done,
/// cases: [(a1, Cmd("make t"))]}.
fn result(rest: &[&str]) -> Result<Command> {
    let (cases, rest) = case_claims(rest)?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let (change, words) = repeated(&rest, "--change");
    let (&[text], [] | [_]) = (words.as_slice(), change.as_slice()) else {
        bail!(
            "expected one `result` with every case of the step: `result TEXT --case ID1 --cmd CMD --case ID2 --on MACHINE --evidence FILE… --case ID3 --note TEXT … [--change C]` (TEXT is one quoted argument); got the text words {words:?}"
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

/// Read the `--case ID` groups of `result`, each with exactly one of `--cmd CMD`, `--on MACHINE
/// --evidence FILE...` or `--note TEXT`; evidence paths are made absolute here, in the K's own
/// directory. The other words are returned.
/// Example: ["--case","55b0","--cmd","make t","--change","c4"] -> ([("55b0", Cmd("make t"))],
/// ["--change","c4"]).
fn case_claims(args: &[&str]) -> Result<(Vec<(String, NmkCaseClaim)>, Vec<String>)> {
    let mut claims: Vec<(String, Option<NmkCaseClaim>)> = Vec::new();
    let mut rest = Vec::new();
    let mut at = 0;
    let value = |at: usize, flag: &str| -> Result<String> {
        args.get(at + 1)
            .map(|value| (*value).to_owned())
            .with_context(|| format!("{flag} needs a value"))
    };
    let open = |claims: &mut Vec<(String, Option<NmkCaseClaim>)>, flag: &str| -> Result<()> {
        match claims.last() {
            Some((_, None)) => Ok(()),
            Some((id, Some(_))) => bail!(
                "case {id} already has its way of verification; {flag} needs its own --case ID before it"
            ),
            None => bail!("{flag} goes after --case ID"),
        }
    };
    while at < args.len() {
        match args[at] {
            CASE_FLAG => {
                if let Some((id, None)) = claims.last() {
                    bail!("case {id} needs --cmd, --on or --note");
                }
                claims.push((value(at, CASE_FLAG)?, None));
                at += 2;
            }
            "--cmd" => {
                open(&mut claims, "--cmd")?;
                let command = value(at, "--cmd")?;
                claims.last_mut().expect("open case").1 = Some(NmkCaseClaim::Cmd(command));
                at += 2;
            }
            "--note" => {
                open(&mut claims, "--note")?;
                let note = value(at, "--note")?;
                claims.last_mut().expect("open case").1 = Some(NmkCaseClaim::Note(note));
                at += 2;
            }
            "--on" => {
                open(&mut claims, "--on")?;
                let machine = value(at, "--on")?;
                at += 2;
                let mut evidence = Vec::new();
                while args.get(at) == Some(&"--evidence") {
                    let file = value(at, "--evidence")?;
                    let path = std::fs::canonicalize(&file)
                        .with_context(|| format!("evidence file {file}"))?;
                    evidence.push(path);
                    at += 2;
                }
                if evidence.is_empty() {
                    bail!("--on {machine} needs --evidence FILE (repeatable) right after it");
                }
                claims.last_mut().expect("open case").1 =
                    Some(NmkCaseClaim::On { machine, evidence });
            }
            "--evidence" => bail!("--evidence goes right after --on MACHINE"),
            other => {
                rest.push(other.to_owned());
                at += 1;
            }
        }
    }
    let claims = claims
        .into_iter()
        .map(|(id, claim)| {
            claim
                .map(|claim| (id.clone(), claim))
                .ok_or_else(|| anyhow!("case {id} needs --cmd, --on or --note"))
        })
        .collect::<Result<_>>()?;
    Ok((claims, rest))
}
