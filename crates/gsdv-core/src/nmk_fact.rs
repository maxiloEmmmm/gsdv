//! Standing facts and rules (`## 测试环境` / `## 约定`): gsdv is their only writer. An N hands
//! over one line in the user's words (`gsdv nmk fact`); this module picks its section, finds the
//! line it replaces (same text before the first colon) and writes it into a node's own text (a
//! step, a task introduction, a project root). Readers take a node's lines with those of the
//! nodes above it, the narrowest first: a key stated by a narrower node wins ([`Standing`]).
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

/// A node's own standing lines by section, in document order, as written (list markers kept).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    /// Lines under `测试环境`, e.g. ["- 测试机：lab1"].
    pub env: Vec<String>,
    /// Lines under `约定`, e.g. ["- 删除前不用再问用户"].
    pub rules: Vec<String>,
}

impl Standing {
    /// The standing lines of a node's own text (a step body, a task introduction, a root file).
    /// Example: "引言\n## 测试环境\n- 测试机：lab1\n## 约定\n- a\n" -> {env: ["- 测试机：lab1"],
    /// rules: ["- a"]}.
    pub fn of(text: &str) -> Self {
        let owned = |lines: Vec<&str>| lines.into_iter().map(str::to_owned).collect();
        Self {
            env: owned(lines_under(text, |title| title == ENV_SECTION)),
            rules: owned(lines_under(text, |title| title == RULE_SECTION)),
        }
    }

    /// Whether a line with this key is stated here, in either section.
    /// Example: ({env: ["- 测试机：lab1"]}, "测试机") -> true; "账号" -> false.
    pub fn states(&self, wanted: &str) -> bool {
        self.env
            .iter()
            .chain(&self.rules)
            .any(|line| key(line) == Some(wanted))
    }

    /// What holds for work under a chain of nodes given narrowest first (a step, its task, its
    /// project, then the coordination nodes above): a line whose key a narrower node already
    /// stated is dropped; lines without a key all stay.
    /// Example: [{env: ["- 测试机：lab2"]}, {env: ["- 测试机：lab1", "- 账号：a"]}] -> {env:
    /// ["- 测试机：lab2", "- 账号：a"]}.
    pub fn effective<'a>(chain: impl IntoIterator<Item = &'a Standing>) -> Standing {
        let mut out = Standing::default();
        let mut seen: Vec<String> = Vec::new();
        for node in chain {
            // A node's own keys shadow wider nodes only, not its other lines.
            let mut stated = Vec::new();
            for (lines, into) in [(&node.env, &mut out.env), (&node.rules, &mut out.rules)] {
                for line in lines {
                    match key(line) {
                        Some(found) if seen.iter().any(|old| old == found) => {}
                        Some(found) => {
                            stated.push(found.to_owned());
                            into.push(line.clone());
                        }
                        None => into.push(line.clone()),
                    }
                }
            }
            seen.extend(stated);
        }
        out
    }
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

/// Write `fact` as `- fact` into `section(fact)` of the node text `doc[own]` (a step body
/// without its `### References`, a task's introduction, a root file without its trailing
/// References): the line with the same key is replaced, else it is appended to the section; a
/// missing section is added at the end of that text under a `level` heading ("##", a step's
/// "###"). Example: ("# T\n\n引言\n\n## [ ]a1b2c3 x\n", 0..13, "测试机：lab-b", "##") -> "# T\n\n
/// 引言\n\n## 测试环境\n- 测试机：lab-b\n\n## [ ]a1b2c3 x\n", replaced None; again with
/// "测试机：lab-c" -> replaced Some("测试机：lab-b").
pub fn place(doc: &str, own: std::ops::Range<usize>, fact: &str, level: &str) -> Placed {
    let fact = fact.trim();
    let section = section(fact);
    let wanted = key(fact);
    let line = format!("- {fact}\n");
    let end = own.end;
    // (offset of the section's first body line, offset where the section ends)
    let mut found: Option<(usize, usize)> = None;
    let mut offset = own.start;
    for text in doc[own].split_inclusive('\n') {
        let next = offset + text.len();
        match (heading(text.trim_end()), &mut found) {
            (Some(title), None) if title == section => found = Some((next, end)),
            (Some(_), Some((start, stop))) if *stop == end && offset >= *start => {
                *stop = offset;
            }
            _ => {}
        }
        offset = next;
    }
    let Some((start, stop)) = found else {
        let head = doc[..end].trim_end();
        let gap = if head.is_empty() { "" } else { "\n\n" };
        let rest = &doc[end..];
        let tail = if rest.is_empty() { "" } else { "\n" };
        return Placed {
            text: format!("{head}{gap}{level} {section}\n{line}{tail}{rest}"),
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

/// The document without the standing lines of the node text `doc[own]` that state one of `keys`; a
/// section left empty goes with its heading. Err: a key no line states, with those there are.
/// Example: ("## 测试环境\n- 测试机：lab-a\n- 账号：a\n", ["测试机"]) -> "## 测试环境\n- 账号：a\n".
pub fn without(doc: &str, own: std::ops::Range<usize>, keys: &[String]) -> Result<String, String> {
    let (head, tail) = (&doc[..own.start], &doc[own.end..]);
    let mut stated: Vec<&str> = Vec::new();
    let mut text = head.to_owned();
    // Where the heading of the standing section being read starts in `text`, and whether a line
    // went out of it and one stayed in it.
    let mut open: Option<(usize, bool, bool)> = None;
    let close = |open: &mut Option<(usize, bool, bool)>, text: &mut String| {
        if let Some((start, true, false)) = open.take() {
            text.truncate(start);
        }
    };
    for line in doc[own].split_inclusive('\n') {
        if let Some(title) = heading(line.trim_end()) {
            close(&mut open, &mut text);
            open = standing(title).then_some((text.len(), false, false));
        } else if let (Some((_, gone, stays)), false) = (&mut open, line.trim().is_empty()) {
            let found = key(line);
            stated.extend(found);
            if found.is_some_and(|found| keys.iter().any(|key| key.trim() == found)) {
                *gone = true;
                continue;
            }
            *stays = true;
        }
        text.push_str(line);
    }
    close(&mut open, &mut text);
    let unknown: Vec<&str> = keys
        .iter()
        .map(|key| key.trim())
        .filter(|key| !stated.contains(key))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "这一级没有写着「{}」。写着的是：{}",
            unknown.join("」「"),
            stated.join("、")
        ));
    }
    text.push_str(tail);
    Ok(text)
}

/// The lines already in `fact`'s section of the node text `doc[own]` that it does not
/// replace, list marker dropped: shown to the N when its fact kept them all, so a line meant to
/// supersede one names its key. Example: ("…## 测试环境\n测试机：lab-a\n", own, "测试机改为
/// lab-b") -> ["测试机：lab-a"]; with "测试机：lab-b" -> [].
pub fn kept(doc: &str, own: std::ops::Range<usize>, fact: &str) -> Vec<String> {
    let section = section(fact.trim());
    let wanted = key(fact);
    let mut inside = false;
    let mut out = Vec::new();
    for line in doc[own].lines() {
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
