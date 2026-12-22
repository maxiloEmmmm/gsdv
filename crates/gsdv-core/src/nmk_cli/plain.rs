//! Parsing of a plain agent's `gsdv spec` writes (`add-step`, `submit`), sent with its spec
//! capability rather than an NMK identity.
use super::{Command, flags, spec_fragment, text_of};
use anyhow::{Context, Result, bail};

/// Parse a plain agent's `gsdv spec` write. Example: ["add-step", "api#p1/t1", "--title", "X",
/// "--file", "f.md"] -> PlainAddStep; ["submit", "api#k3f9aa", "修复", "--m", "m2"] ->
/// PlainSubmit {m: Some("m2")}.
pub fn parse_agent(args: &[&str]) -> Result<Command> {
    if args.iter().any(|arg| arg.trim().is_empty()) {
        bail!("arguments must contain text");
    }
    Ok(match args {
        ["add-step", task, rest @ ..] => {
            let options = flags(rest, &["--title", "--file"])?;
            Command::PlainAddStep {
                task: (*task).to_owned(),
                title: text_of(&options, "--title").context("--title TITLE is required")?,
                body: spec_fragment(options.get("--file").context("--file FILE is required")?)?,
            }
        }
        ["submit", step, text, rest @ ..] => Command::PlainSubmit {
            step: (*step).to_owned(),
            text: (*text).to_owned(),
            m: text_of(&flags(rest, &["--m"])?, "--m"),
        },
        _ => bail!(
            "expected `add-step REPO#PPPP/TTTT --title T --file F` or `submit REPO#STEP TEXT [--m M]`"
        ),
    })
}
