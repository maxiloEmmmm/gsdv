//! What a document refers to and gsdv opens itself: another Markdown file (`docs/x.md`, a link to
//! one, `repo/docs/x.md` in a reference list) and a saved panel (`panel:<uuid>`). Both front ends
//! find them here, so the same text is clickable in both; the app looks the target up when it is
//! clicked.
use std::ops::Range;

/// How a panel reference starts, e.g. `panel:0b8e…`.
pub const PANEL: &str = "panel:";
/// How a Markdown file ends.
const DOCUMENT: &str = ".md";
/// How a web address starts.
const SCHEMES: [&str; 2] = ["https://", "http://"];
/// Lengths of a UUID's groups.
const GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
/// Characters of a UUID.
const UUID_LEN: usize = 36;

/// Whether `text` is a UUID in lower case. Example: "0b8e6f0e-3c55-…" -> true; "plan" -> false.
pub fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == GROUPS.len()
        && groups.iter().zip(GROUPS).all(|(group, len)| {
            group.len() == len
                && group
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// The UUID of a whole panel reference. Example: "panel:0b8e…" -> Some("0b8e…"); "docs/x.md" ->
/// None.
pub fn uuid_of(text: &str) -> Option<&str> {
    text.strip_prefix(PANEL).filter(|uuid| is_uuid(uuid))
}

/// Every panel reference in `text` as (byte offset, UUID). Example: "see panel:0b8e… now" ->
/// [(4, "0b8e…")].
pub fn panels(text: &str) -> Vec<(usize, &str)> {
    text.match_indices(PANEL)
        .filter_map(|(at, _)| {
            let start = at + PANEL.len();
            let uuid = text.get(start..start + UUID_LEN)?;
            is_uuid(uuid).then_some((at, uuid))
        })
        .collect()
}

/// The file a link names, without its anchor, when it is a Markdown file by relative path.
/// Example: "docs/x.md#a" -> Some("docs/x.md"); "https://a/x.md", "/x.md", "docs/x.png" -> None.
pub fn document_of(link: &str) -> Option<&str> {
    let path = link.split(['#', '?']).next().unwrap_or(link);
    let local = !path.contains(':') && !path.starts_with(['/', '~', '\\']);
    let file = path.rsplit('/').next().unwrap_or(path);
    let name = file.strip_suffix(DOCUMENT)?;
    (local && !name.is_empty()).then_some(path)
}

/// Whether gsdv opens the link itself. Example: "panel:0b8e…", "docs/x.md" -> true;
/// "https://example.com" -> false.
pub fn opens(link: &str) -> bool {
    uuid_of(link).is_some() || document_of(link).is_some()
}

/// Whether the link is an address for the browser. Example: "https://example.com" -> true;
/// "docs/x.md" -> false.
pub fn is_web(link: &str) -> bool {
    SCHEMES.iter().any(|scheme| {
        let rest = link.strip_prefix(scheme);
        rest.is_some_and(|rest| rest.starts_with(|ch: char| ch.is_ascii_alphanumeric()))
    })
}

/// The web addresses written in running text. Example: "见 https://a.b/c（说明）。" -> the range of
/// "https://a.b/c"; "(https://a.b)." -> without ")." .
pub fn addresses(text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for (at, _) in text.match_indices("http") {
        let rest = &text[at..];
        if !is_web(rest) || found.last().is_some_and(|last| at < last.end) {
            continue;
        }
        let end = rest
            .find(|ch: char| !ch.is_ascii() || ch.is_ascii_whitespace() || "<>\"`|\\".contains(ch));
        let mut address = &rest[..end.unwrap_or(rest.len())];
        // What closes the sentence or the bracket around it is not part of it.
        while let Some(last) = address.chars().last() {
            let closes = last == ')' && address.matches(')').count() > address.matches('(').count();
            if !closes && !".,;:!?'*_]}".contains(last) {
                break;
            }
            address = &address[..address.len() - 1];
        }
        if is_web(address) {
            found.push(at..at + address.len());
        }
    }
    found
}

/// [`pieces`] with the web addresses in `text` as links too, for a front end that opens them.
/// Example: "见 https://a.b" -> [("见 ", false), ("https://a.b", true)].
pub fn pieces_with_web(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut out = Vec::new();
    for (range, reference) in pieces(text) {
        if reference {
            out.push((range, true));
            continue;
        }
        let mut at = range.start;
        for address in addresses(&text[range.clone()]) {
            let address = range.start + address.start..range.start + address.end;
            if address.start > at {
                out.push((at..address.start, false));
            }
            at = address.end;
            out.push((address, true));
        }
        if at < range.end || (at == range.start && range.is_empty()) {
            out.push((at..range.end, false));
        }
    }
    out
}

/// `text` cut at the references written in it, each piece with whether it is one: panels, and
/// paths of Markdown files with a folder. Example: "见 docs/x.md。" -> [("见 ", false),
/// ("docs/x.md", true), ("。", false)]; "x.md" -> [("x.md", false)].
pub fn pieces(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut found: Vec<Range<usize>> = panels(text)
        .into_iter()
        .map(|(at, uuid)| at..at + PANEL.len() + uuid.len())
        .collect();
    found.extend(documents(text));
    found.sort_by_key(|range| range.start);
    let mut pieces = Vec::new();
    let mut at = 0;
    for range in found {
        if range.start > at {
            pieces.push((at..range.start, false));
        }
        at = range.end;
        pieces.push((range, true));
    }
    if at < text.len() || pieces.is_empty() {
        pieces.push((at..text.len(), false));
    }
    pieces
}

/// The paths of Markdown files in `text`. Example: "[x](docs/a.md) 和 repo/docs/b.md:12" ->
/// ["docs/a.md", "repo/docs/b.md"]; "docs/*.md", "https://a.b/c.md" -> none.
fn documents(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    if !text.contains(DOCUMENT) {
        return found;
    }
    let mut start = 0;
    for word in text.split(ends_path) {
        let at = start;
        start += word.len();
        start += text[start..].chars().next().map_or(0, char::len_utf8);
        let Some(end) = path_end(word) else {
            continue;
        };
        let word = &word[..end];
        // Written without a space after Chinese, "见docs/x.md": the path is what follows it.
        let folder = &word[..word.find('/').unwrap_or(0)];
        let lead = folder
            .char_indices()
            .rfind(|(_, ch)| !ch.is_ascii())
            .map_or(0, |(at, ch)| at + ch.len_utf8());
        let lead = if lead < folder.len() { lead } else { 0 };
        let path = &word[lead..];
        let pattern = path.contains(['*', '{', '}', '$', '…', '\\']);
        if path.contains('/') && !pattern && document_of(path).is_some() {
            found.push(at + lead..at + end);
        }
    }
    found
}

/// Whether `ch` cannot be in a path written in running text, e.g. ' ', '（', '`' -> true.
fn ends_path(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || "()[]<>\"'`,;:|!?=@，。；：、！？（）【】《》「」『』“”‘’→".contains(ch)
}

/// Where the path in `word` ends: after the first `.md` that ends a name. Example: "docs/x.md里" ->
/// Some(9); "docs/x.mdx", "docs/x.md.bak" -> None.
fn path_end(word: &str) -> Option<usize> {
    word.match_indices(DOCUMENT).find_map(|(at, _)| {
        let end = at + DOCUMENT.len();
        let mut rest = word[end..].chars();
        let goes_on = match rest.next() {
            Some('.') => rest.next().is_some_and(|ch| ch.is_ascii_alphanumeric()),
            Some(ch) => ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '/'),
            None => false,
        };
        (!goes_on).then_some(end)
    })
}
