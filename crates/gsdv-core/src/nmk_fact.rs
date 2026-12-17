//! Standing facts and rules (`## 测试环境` / `## 约定`): gsdv is their only writer. An N hands
//! over one line in the user's words (`gsdv nmk fact`); this module picks its section, finds the
//! line it replaces (same text before the first colon) and writes it into a node's own text.
//! A `spec edit` that changes these lines is refused ([`standing_lines`]).

/// Section of machines, accounts, addresses and temporary setup.
pub const ENV_SECTION: &str = "测试环境";
/// Section of standing permissions and rules.
pub const RULE_SECTION: &str = "约定";
/// Words that put a fact into [`ENV_SECTION`]; anything else is a rule.
const ENV_WORDS: [&str; 16] = [
    "测试机",
    "机器",
    "设备",
    "环境",
    "联调",
    "账号",
    "帐号",
    "密码",
    "服务器",
    "网关",
    "端口",
    "地址",
    "临时",
    "部署",
    "lab",
    "host",
];

/// The section a fact goes into. Example: "测试机：lab-b" -> "测试环境"; "test_ 开头的账号可随时
/// 清理" -> "测试环境"; "导出只给管理员" -> "约定".
pub fn section(text: &str) -> &'static str {
    let lower = text.to_lowercase();
    if ENV_WORDS.iter().any(|word| lower.contains(word)) {
        ENV_SECTION
    } else {
        RULE_SECTION
    }
}

/// The key that identifies a fact: its text before the first colon (ASCII or full-width), list
/// marker dropped; None without a colon. Example: "- 测试机：lab-a" -> Some("测试机"); "随便用"
/// -> None.
pub fn key(line: &str) -> Option<&str> {
    let text = line.trim().trim_start_matches(['-', '*']).trim_start();
    let at = text.find([':', '：'])?;
    Some(text[..at].trim()).filter(|key| !key.is_empty())
}

/// The section title of a heading line of any level, e.g. "## 测试环境" -> Some("测试环境");
/// "正文" -> None.
fn heading(line: &str) -> Option<&str> {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &line[level..];
    rest.starts_with([' ', '\t'])
        .then(|| rest.trim())
        .filter(|title| !title.is_empty())
}

/// Whether a heading title names a standing section. Example: "测试环境" -> true.
fn standing(title: &str) -> bool {
    title == ENV_SECTION || title == RULE_SECTION
}

/// Every non-blank line under a `测试环境` / `约定` heading (any level) of a document, in order;
/// a section ends at the next heading. Example: "引言\n## 测试环境\n- 测试机：lab-a\n## [ ]a1b2c3
/// x\n" -> ["- 测试机：lab-a"].
pub fn standing_lines(doc: &str) -> Vec<&str> {
    lines_under(doc, standing)
}

/// Every non-blank line under a `测试环境` heading (any level) of a document, in order.
/// Example: "## 测试环境\n- lab1：测试机\n## 约定\n- a\n" -> ["- lab1：测试机"].
pub fn env_lines(doc: &str) -> Vec<&str> {
    lines_under(doc, |title| title == ENV_SECTION)
}

/// Every non-blank line under a heading whose title `wanted` accepts; a section ends at the next
/// heading. Example: ("## 约定\n- a\n## 背景\nb\n", 约定) -> ["- a"].
fn lines_under(doc: &str, wanted: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut inside = false;
    let mut out = Vec::new();
    for line in doc.lines() {
        if let Some(title) = heading(line) {
            inside = wanted(title);
            continue;
        }
        if inside && !line.trim().is_empty() {
            out.push(line.trim_end());
        }
    }
    out
}

/// Whether a fragment has a standing section heading. Example: "## 约定\n- a" -> true.
pub fn has_standing_heading(text: &str) -> bool {
    text.lines().filter_map(heading).any(standing)
}

/// A fact written into a document: the new text and the line it replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The whole document after the write.
    pub text: String,
    /// The section it went into, e.g. "测试环境".
    pub section: &'static str,
    /// The old line with the same key, without its list marker, e.g. Some("测试机：lab-a").
    pub replaced: Option<String>,
}

/// Write `fact` as `- fact` into `section(fact)` of the node text `doc[..end]` (a task's
/// introduction, a root file without its trailing References): the line with the same key is
/// replaced, else it is appended to the section; a missing section is added at the end of that
/// text. Example: ("# T\n\n引言\n\n## [ ]a1b2c3 x\n", 13, "测试机：lab-b") -> "# T\n\n引言\n\n##
/// 测试环境\n- 测试机：lab-b\n\n## [ ]a1b2c3 x\n", replaced None; again with "测试机：lab-c" ->
/// replaced Some("测试机：lab-b").
pub fn place(doc: &str, end: usize, fact: &str) -> Placed {
    let fact = fact.trim();
    let section = section(fact);
    let wanted = key(fact);
    let line = format!("- {fact}\n");
    let region = &doc[..end];
    // (offset of the section's first body line, offset where the section ends)
    let mut found: Option<(usize, usize)> = None;
    let mut offset = 0;
    for text in region.split_inclusive('\n') {
        let next = offset + text.len();
        match (heading(text.trim_end()), &mut found) {
            (Some(title), None) if title == section => found = Some((next, region.len())),
            (Some(_), Some((start, stop))) if *stop == region.len() && offset >= *start => {
                *stop = offset;
            }
            _ => {}
        }
        offset = next;
    }
    let Some((start, stop)) = found else {
        let head = region.trim_end();
        let gap = if head.is_empty() { "" } else { "\n\n" };
        let rest = &doc[end..];
        let tail = if rest.is_empty() { "" } else { "\n" };
        return Placed {
            text: format!("{head}{gap}## {section}\n{line}{tail}{rest}"),
            section,
            replaced: None,
        };
    };
    // The same key replaces its line; the last non-blank line is where a new one goes after.
    let mut offset = start;
    let mut after = start;
    for text in doc[start..stop].split_inclusive('\n') {
        if wanted.is_some() && key(text) == wanted {
            let old = text
                .trim()
                .trim_start_matches(['-', '*'])
                .trim_start()
                .to_owned();
            return Placed {
                text: format!("{}{line}{}", &doc[..offset], &doc[offset + text.len()..]),
                section,
                replaced: Some(old),
            };
        }
        offset += text.len();
        if !text.trim().is_empty() {
            after = offset;
        }
    }
    let needs_break = after > 0 && !doc[..after].ends_with('\n');
    let lead = if needs_break { "\n" } else { "" };
    Placed {
        text: format!("{}{lead}{line}{}", &doc[..after], &doc[after..]),
        section,
        replaced: None,
    }
}

/// The lines already in `fact`'s section of the node text `doc[..end]` that it does not
/// replace, list marker dropped: shown to the N when its fact kept them all, so a line meant to
/// supersede one names its key. Example: ("…## 测试环境\n测试机：lab-a\n", end, "测试机改为
/// lab-b") -> ["测试机：lab-a"]; with "测试机：lab-b" -> [].
pub fn kept(doc: &str, end: usize, fact: &str) -> Vec<String> {
    let section = section(fact.trim());
    let wanted = key(fact);
    let mut inside = false;
    let mut out = Vec::new();
    for line in doc[..end].lines() {
        if let Some(title) = heading(line) {
            inside = title == section;
            continue;
        }
        if inside && !line.trim().is_empty() {
            if wanted.is_some() && key(line) == wanted {
                return Vec::new();
            }
            out.push(
                line.trim()
                    .trim_start_matches(['-', '*'])
                    .trim_start()
                    .to_owned(),
            );
        }
    }
    out
}
