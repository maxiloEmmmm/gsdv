//! 对 pulldown-cmark 事件的修正（字段行保持分行、任务项序号）与任务标记字形：GUI 与 TUI 共用。

use pulldown_cmark::{Event, Tag, TagEnd};

/// 段落里连续的「键: 值」短行（如状态文件的 `Phase: …` / `Plan: …`）保持分行：把这两行之间的软换行
/// 改成硬换行。其余软换行按 CommonMark 当作空格。前后两行都得像字段行才算，单独一行的冒号不受影响。
pub fn keep_field_line_breaks(mut events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    // 每个软换行的位置，以及它前后两行的纯文本（同一段落内）。
    let mut line = String::new();
    let mut breaks: Vec<(usize, String)> = Vec::new();
    let mut flips: Vec<usize> = Vec::new();
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Text(text) | Event::Code(text) => line.push_str(text),
            Event::SoftBreak => breaks.push((index, std::mem::take(&mut line))),
            Event::HardBreak | Event::Start(Tag::Paragraph) => {
                breaks.clear();
                line.clear();
            }
            Event::End(TagEnd::Paragraph) => {
                let lines: Vec<&str> = breaks
                    .iter()
                    .map(|(_, text)| text.as_str())
                    .chain(std::iter::once(line.as_str()))
                    .collect();
                for (k, (at, _)) in breaks.iter().enumerate() {
                    if is_field_line(lines[k]) && is_field_line(lines[k + 1]) {
                        flips.push(*at);
                    }
                }
                breaks.clear();
                line.clear();
            }
            _ => {}
        }
    }
    for at in flips {
        events[at] = Event::HardBreak;
    }
    events
}

/// 「键: 值」形式的短行：键是 1～3 个词（≤ 24 个字符，不含 URL），后跟半角或全角冒号。
pub fn is_field_line(line: &str) -> bool {
    let line = line.trim();
    let Some(colon) = line.find([':', '：']) else {
        return false;
    };
    // 键可能带强调标记（`**Status:** done` 的原文形式），比较前去掉。
    let key = line[..colon]
        .trim()
        .trim_matches(|c| matches!(c, '*' | '_' | '`'));
    let rest = &line[colon..];
    let after = rest.chars().skip(1).find(|c| !matches!(c, '*' | '_' | '`'));
    !key.is_empty()
        && key.chars().count() <= 24
        && key.split_whitespace().count() <= 3
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '/' | '.' | '(' | ')'))
        && after.is_none_or(|c| c.is_whitespace() || rest.starts_with('：'))
}

/// 修正 pulldown-cmark 0.12 对 `- [x] 1. step` 的解析：它把 `1. step` 当成嵌套的有序列表，任务标记落在
/// 内层项里（外层只剩一个空的 `•`）。GFM（GitHub）把它渲染成外层任务项、文字为 `1. step`。
///
/// 匹配 `Start(Item) Start(List) Start(Item) [Start(Paragraph)] TaskListMarker … End(Item) End(List) End(Item)`
/// （内层列表只有这一项）时，去掉内层列表与内层项，把序号（`1. `，无序为 `- `）作为文字放回任务标记之后。
///
/// 示例：`- [x] 1. step` -> `Start(Item) TaskListMarker(true) Text("1. ") Text("step") End(Item)`。
pub fn fix_task_items(events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    let mut drop = vec![false; events.len()];
    let mut insert: Vec<(usize, String)> = Vec::new();
    for start in 0..events.len() {
        let (
            Some(Event::Start(Tag::Item)),
            Some(Event::Start(Tag::List(first))),
            Some(Event::Start(Tag::Item)),
        ) = (
            events.get(start),
            events.get(start + 1),
            events.get(start + 2),
        )
        else {
            continue;
        };
        let marker = match (events.get(start + 3), events.get(start + 4)) {
            (Some(Event::TaskListMarker(_)), _) => start + 3,
            (Some(Event::Start(Tag::Paragraph)), Some(Event::TaskListMarker(_))) => start + 4,
            _ => continue,
        };
        // 内层项的结束位置（按嵌套深度）。
        let mut depth = 0_usize;
        let mut inner_end = None;
        for (index, event) in events.iter().enumerate().skip(start + 2) {
            match event {
                Event::Start(_) => depth += 1,
                Event::End(_) => {
                    depth -= 1;
                    if depth == 0 {
                        inner_end = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(inner_end) = inner_end else {
            continue;
        };
        if !matches!(events.get(inner_end + 1), Some(Event::End(TagEnd::List(_))))
            || !matches!(events.get(inner_end + 2), Some(Event::End(TagEnd::Item)))
        {
            continue;
        }
        for index in [start + 1, start + 2, inner_end, inner_end + 1] {
            drop[index] = true;
        }
        let prefix = match first {
            Some(number) => format!("{number}. "),
            None => "- ".to_string(),
        };
        insert.push((marker, prefix));
    }
    if insert.is_empty() {
        return events;
    }
    let mut out = Vec::with_capacity(events.len() + insert.len());
    for (index, event) in events.into_iter().enumerate() {
        if drop[index] {
            continue;
        }
        out.push(event);
        if let Some((_, prefix)) = insert.iter().find(|(at, _)| *at == index) {
            out.push(Event::Text(prefix.clone().into()));
        }
    }
    out
}

/// GFM 任务列表标记：单格宽的 ☑ / ☐（East Asian Width 为 Neutral，终端里占 1 列）后跟一个空格。
///
/// 示例：`- [x] done` -> `• ☑ done`。
pub fn task_marker(checked: bool) -> &'static str {
    if checked { "☑ " } else { "☐ " }
}

#[cfg(test)]
#[path = "events_test.rs"]
mod tests;
