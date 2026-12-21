use super::{HELP, parse};
use std::collections::{BTreeMap, BTreeSet};

/// The gsdv-wf-view skill files, as installed and served by `rules`.
const SKILLS: [(&str, &str); 5] = [
    (
        "SKILL.md",
        include_str!("../../../../assets/skills/gsdv-wf-view/SKILL.md"),
    ),
    (
        "c.md",
        include_str!("../../../../assets/skills/gsdv-wf-view/c.md"),
    ),
    (
        "n.md",
        include_str!("../../../../assets/skills/gsdv-wf-view/n.md"),
    ),
    (
        "m.md",
        include_str!("../../../../assets/skills/gsdv-wf-view/m.md"),
    ),
    (
        "k.md",
        include_str!("../../../../assets/skills/gsdv-wf-view/k.md"),
    ),
];

/// Lowercase words that start a code span in the skills without being an nmk command.
const NOT_COMMANDS: [&str; 4] = ["c", "n", "k", "make"];

/// One verb of the CLI: its sub-words (`spec edit`, `m stop`) and the flags HELP shows for it.
#[derive(Default)]
struct Verb {
    /// Sub-words, e.g. spec -> {edit, add-step, …}; empty for most verbs.
    subs: BTreeSet<String>,
    /// Flags, e.g. changes -> {--ns, --m, --n, --state}.
    flags: BTreeSet<String>,
}

/// A plain command word, e.g. "add-step" -> true; "kNN", "c34", "[C" -> false.
fn is_word(word: &str) -> bool {
    word.starts_with(|c: char| c.is_ascii_lowercase())
        && word.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// Every `--flag` inside a token, e.g. "[--change" -> ["--change"]; "(--cmd" -> ["--cmd"].
fn flags_in(token: &str) -> Vec<String> {
    token
        .split("--")
        .skip(1)
        .filter_map(|piece| {
            let name: String = piece
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '-')
                .collect();
            let name = name.trim_end_matches('-');
            (!name.is_empty()).then(|| format!("--{name}"))
        })
        .collect()
}

/// The CLI's command list from HELP: verbs with sub-words and flags, and the global flags.
/// Example: "  m stop M | m start M" -> m {stop, start}; "  --json …" -> global --json.
fn cli() -> (BTreeMap<String, Verb>, BTreeSet<String>) {
    let mut verbs: BTreeMap<String, Verb> = BTreeMap::new();
    let mut global = BTreeSet::new();
    for line in HELP.lines() {
        // A command line is indented by exactly two spaces; deeper lines continue a description.
        let Some(body) = line
            .strip_prefix("  ")
            .filter(|body| !body.starts_with(' '))
        else {
            continue;
        };
        // Two spaces part the command from its description.
        let body = body.split("  ").next().unwrap_or(body);
        if body.starts_with("--") {
            global.extend(flags_in(body.split_whitespace().next().unwrap_or("")));
            continue;
        }
        let mut current: Option<String> = None;
        for part in body.split(" | ") {
            let words: Vec<&str> = part.split_whitespace().collect();
            if let Some(first) = words.first().filter(|word| is_word(word)) {
                current = Some((*first).to_owned());
                let verb = verbs.entry((*first).to_owned()).or_default();
                if let Some(sub) = words
                    .get(1)
                    .filter(|sub| is_word(&sub.replace('|', "")) && !sub.starts_with('|'))
                {
                    verb.subs.extend(sub.split('|').map(str::to_owned));
                }
            }
            let Some(verb) = current.as_ref().and_then(|name| verbs.get_mut(name)) else {
                continue;
            };
            for word in &words {
                verb.flags.extend(flags_in(word));
            }
        }
    }
    (verbs, global)
}

/// The inline code spans of a Markdown text, e.g. "run `inbox` now" -> ["inbox"].
fn spans(text: &str) -> impl Iterator<Item = &str> {
    text.split('`').skip(1).step_by(2)
}

/// 验证 gsdv-wf-view 各文件里写到的 nmk 命令、子命令和参数都在 CLI 的命令表里，CLI 的每个命令也都写到了。
/// 例：skill 写 `submit development …` -> 失败（CLI 没有这个子命令）；HELP 加了新命令而 skill 没写 -> 失败。
#[test]
fn skill_commands_match_the_cli_command_list() {
    let (verbs, global) = cli();
    assert!(verbs.contains_key("inbox") && global.contains("--as"));
    let mut problems = Vec::new();
    // Every verb of HELP is one the parser knows (help is answered before parsing).
    for name in verbs.keys().filter(|name| *name != "help") {
        if let Err(error) = parse(&[name.as_str()])
            && error.to_string().starts_with("unknown command")
        {
            problems.push(format!("HELP lists `{name}`, the parser does not know it"));
        }
    }
    let mut mentioned = BTreeSet::new();
    for (file, text) in SKILLS {
        for span in spans(text) {
            let tokens: Vec<&str> = span.split_whitespace().collect();
            let mut at = 0;
            // `gsdv nmk …` must name a command; another gsdv command is not checked here.
            let mut strict = false;
            match tokens.first().copied() {
                Some("\"${GSDV_BIN:-gsdv}\"" | "gsdv") => {
                    if tokens.get(1) != Some(&"nmk") {
                        continue;
                    }
                    (at, strict) = (2, true);
                }
                Some("nmk") => (at, strict) = (1, true),
                _ => {}
            }
            loop {
                match tokens.get(at).copied() {
                    Some("--as") => at += 2,
                    Some("--json") => at += 1,
                    _ => break,
                }
                strict = true;
            }
            let Some(name) = tokens.get(at).copied().filter(|word| is_word(word)) else {
                continue;
            };
            let Some(verb) = verbs.get(name) else {
                if strict || !NOT_COMMANDS.contains(&name) {
                    problems.push(format!("{file}: `{span}`: no command `{name}`"));
                }
                continue;
            };
            mentioned.insert(name.to_owned());
            if let Some(sub) = tokens.get(at + 1).filter(|_| !verb.subs.is_empty())
                && is_word(&sub.replace('|', ""))
            {
                for word in sub.split('|') {
                    if !verb.subs.contains(word) {
                        problems.push(format!("{file}: `{span}`: no `{name} {word}`"));
                    }
                }
            }
            for flag in tokens[at + 1..].iter().flat_map(|token| flags_in(token)) {
                if !verb.flags.contains(&flag) && !global.contains(&flag) {
                    problems.push(format!("{file}: `{span}`: `{name}` takes no {flag}"));
                }
            }
        }
    }
    for name in verbs.keys().filter(|name| !mentioned.contains(*name)) {
        problems.push(format!("no skill file mentions `{name}`"));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
