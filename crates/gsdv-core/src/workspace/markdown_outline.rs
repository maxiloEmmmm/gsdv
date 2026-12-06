#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownOutlineEntry {
    /// Heading depth from one to six, used for visual indentation.
    pub level: usize,
    /// Zero-based source line used as a stable scroll target.
    pub line: usize,
    /// Heading text shown in the Markdown-local outline.
    pub title: String,
}

/// Extracts ATX headings for the current Markdown document outline.
pub fn markdown_outline_entries(markdown: &str) -> Vec<MarkdownOutlineEntry> {
    let mut entries = Vec::new();
    let mut fenced = false;
    for (line_index, line) in markdown.lines().enumerate() {
        let trimmed_start = line.trim_start();
        if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let Some((level, title)) = markdown_heading_from_line(trimmed_start) else {
            continue;
        };
        entries.push(MarkdownOutlineEntry {
            level,
            line: line_index,
            title,
        });
    }
    entries
}

/// Parses one ATX heading line into its depth and visible title.
pub fn markdown_heading_from_line(line: &str) -> Option<(usize, String)> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = line.get(level..)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim_end().to_string();
    if title.is_empty() {
        return None;
    }
    Some((level, title))
}
