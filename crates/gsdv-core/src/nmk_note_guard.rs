//! Which cases may not be delivered with `--note`. A note is only K's word; a case about a test
//! machine needs a test run there (`--run … --machine`), so a note may not stand in for it. One
//! rule, decided here: `--note` is refused for a case that a delivery of this change already
//! verified on a machine, and for a case whose text names a test machine of the `## 测试环境`
//! lines holding for its step (its own and those above it, a narrower key winning).
//! The runtime gathers the names and the history; nobody's judgment is involved.
use std::collections::BTreeSet;

/// Words of a `## 测试环境` key that make its value a machine, e.g. "测试机：lab-b".
const MACHINE_KEYS: [&str; 6] = ["测试机", "机器", "服务器", "主机", "host", "machine"];

/// Whether a byte belongs to a machine name, e.g. b'l', b'1', b'-' -> true; b'(' -> false.
fn name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
}

/// Whether a byte continues a word around a name (a dot ends a sentence, so it does not), e.g.
/// b'0' -> true; b'.' -> false.
fn word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
}

/// The machine name a text starts with (after list markers and emphasis): ASCII letters,
/// digits, `.`, `_`, `-`, starting with a letter or digit, at least 2 long, and followed by a
/// colon or an opening parenthesis (or nothing), as a line about that machine reads.
/// Example: "- lab1（http://10.0.0.5）：主测试机" -> Some("lab1"); "**lab-b**：测试机" ->
/// Some("lab-b"); "http://x" -> None; "test_ 开头的账号可随时清理" -> None; "测试机：lab1" -> None.
fn leading_name(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let text = text
        .strip_prefix(['-', '*', '+'])
        .map_or(text, str::trim_start);
    let text = text.trim_start_matches(['*', '`']);
    let len = text.bytes().take_while(|byte| name_byte(*byte)).count();
    let name = &text[..len];
    let rest = text[len..].trim_start_matches(['*', '`']).trim_start();
    let starts = name
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric());
    let ends = name
        .bytes()
        .last()
        .is_some_and(|b| b.is_ascii_alphanumeric());
    let introduced = rest.is_empty() || rest.starts_with([':', '：', '(', '（']);
    (starts && ends && name.len() >= 2 && introduced && !rest.starts_with("://")).then_some(name)
}

/// The machines a step's `## 测试环境` lines name: a line naming a machine starts with it
/// ("lab1：…") or keys a machine word ("测试机：lab-b").
/// Example: ["- lab1（http://…）：主测试机", "测试机：lab-b", "测试账号：test_dl"] -> {"lab1", "lab-b"}.
pub fn machines(env_lines: &[&str]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in env_lines {
        if let Some(name) = leading_name(line) {
            names.insert(name.to_owned());
            continue;
        }
        let Some(key) = crate::nmk_fact::key(line) else {
            continue;
        };
        let lower = key.to_lowercase();
        if !MACHINE_KEYS.iter().any(|word| lower.contains(word)) {
            continue;
        }
        let value = line.split_once([':', '：']).map_or("", |(_, value)| value);
        if let Some(name) = leading_name(value) {
            names.insert(name.to_owned());
        }
    }
    names
}

/// The first machine of `machines` a case text names as a whole word, in text order.
/// Example: ("在 lab1 上经 /apps/download/tasks 新建任务", {"lab1", "lab2"}) -> Some("lab1");
/// ("GET /tasks?account=test_a", {"lab1"}) -> None; "lab10" does not name "lab1".
pub fn named<'a>(text: &str, machines: &'a BTreeSet<String>) -> Option<&'a str> {
    let bytes = text.as_bytes();
    machines
        .iter()
        .filter_map(|machine| {
            text.match_indices(machine.as_str())
                .find(|(at, _)| {
                    let end = at + machine.len();
                    let before = *at == 0 || !word_byte(bytes[at - 1]);
                    let after = end == bytes.len() || !word_byte(bytes[end]);
                    before && after
                })
                .map(|(at, _)| (at, machine.as_str()))
        })
        .min()
        .map(|(_, machine)| machine)
}

/// Why `--note` is refused for a case, or None. `before` is the machine an earlier delivery of
/// the change verified it on; else the case text (title and body) is matched to `machines`.
/// Example: ("rt03", "在 lab1 上新建任务", {"lab1"}, None) -> Some("case rt03 写的是测试机 lab1 上的
/// 行为，不能用 --note：…"); ("ct01", "POST /tasks 返回 201", {"lab1"}, None) -> None.
pub fn refusal(
    case: &str,
    text: &str,
    machines: &BTreeSet<String>,
    before: Option<&str>,
) -> Option<String> {
    let (machine, why) = match before {
        Some(machine) => (
            machine,
            format!("case {case} 在这个变更里已经在 {machine} 上验过"),
        ),
        None => {
            let machine = named(text, machines)?;
            (
                machine,
                format!("case {case} 写的是测试机 {machine} 上的行为"),
            )
        }
    };
    Some(format!(
        "{why}，不能用 --note：写成能反复跑的测试，用 `--case {case} --run 测试 --machine {machine}` 交付；是 UI 用例就用 `--case {case} --ui \"怎么看的，看到什么\"`"
    ))
}
