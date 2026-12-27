//! `gsdv chart-check <file.md|spec.json>...`：检查 Markdown 里每个 ```` ```chart ```` 块（或单个
//! spec 文件）能否在 gsdv 预览里画出来，给 agent 提交前自查。
//!
//! 识别、尺寸、解析与预览完全相同（[`chart_block`]）：块内容第一行的文件行号、JSON 语法错误位置、
//! termchart 的 spec 错误（带 JSON 路径与改法），按预览尺寸渲染后没有图元时给出警告。
//! 有错误时退出码为 1，用法错误为 2。```` ```mermaid ````、```` ```g6 ```` 与画板 ```` ```svg ```` 块（和单个 `.svg` 文件）
//! 一起检查。

use super::chart_block;
use std::io::Read;
use std::time::Instant;
use termchart::ChartState;

/// 默认预览宽度（列）。
const DEFAULT_COLUMNS: u16 = 80;
/// 检查时的行数上限（预览不限制滚动，这里只防止异常大的 `height`）。
const MAX_ROWS: u16 = 200;

/// Markdown 里的一个 chart 块。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartSource {
    /// 块内容第一行在文件里的行号（从 1 开始）。
    pub line: usize,
    /// 围栏 info（`chart file=charts/a.json`）。
    pub info: String,
    /// 块内容。
    pub source: String,
}

/// 取出 Markdown 里的 chart 块（与预览相同的围栏识别规则）。
///
/// 适用场景：`chart-check` 逐块检查。示例：第 3 行开始的 ```` ```chart ```` 块 -> `line: 4`。
pub fn chart_sources(markdown: &str) -> Vec<ChartSource> {
    use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
    let mut out = Vec::new();
    let mut current: Option<ChartSource> = None;
    for (event, range) in markdoc::parse::events_with_offsets(markdown) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if chart_block::is_chart_fence(&info) =>
            {
                // 内容从围栏行的下一行开始。
                let fence_line = markdown[..range.start].matches('\n').count() + 1;
                current = Some(ChartSource {
                    line: fence_line + 1,
                    info: info.trim().to_string(),
                    source: String::new(),
                });
            }
            Event::Text(text) => {
                if let Some(block) = &mut current {
                    block.source.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(block) = current.take() {
                    out.push(block);
                }
            }
            _ => {}
        }
    }
    out
}

/// 一个 spec 的检查结果。
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// 能画出来：类型、图元数、宽、高、纯文本预览。
    Ok {
        kind: String,
        elements: usize,
        width: u16,
        height: u16,
        preview: String,
        /// 不影响渲染的警告（例如 encode 里像是拼错的字段名；G2 把它当常量）。
        warnings: Vec<String>,
    },
    /// 没有错误，但一个图元都没画出来。
    Empty {
        kind: String,
        width: u16,
        height: u16,
        preview: String,
    },
    /// 错误说明（JSON 语法错误的行号已换算成文件行号）。
    Error(String),
}

/// 检查一个块：先解析它引用的外部文件（`file=`、fetch 数据，与预览相同的规则），再按预览规则检查
/// 合成后的 spec。块内容自己的 JSON 语法错误按文件行号报告。
///
/// 适用场景：`chart-check`。示例：`chart file=missing.json` -> `Error("missing.json: file not found")`。
pub fn check_block(
    block: &ChartSource,
    origin: Option<&termchart::source::Origin>,
    columns: u16,
) -> Verdict {
    let attrs = termchart::source::fence_attrs(&block.info);
    let body = block.source.trim();
    if !termchart::source::references_files(&block.source, &attrs)
        || (!body.is_empty() && serde_json::from_str::<serde_json::Value>(body).is_err())
    {
        return check_source(&block.source, block.line, columns);
    }
    match termchart::source::resolve(&block.source, &attrs, origin).result {
        Ok(spec) => check_source(&spec, block.line, columns),
        Err(message) => Verdict::Error(message),
    }
}

/// 按预览规则检查一个 spec。`first_line` 是内容第一行的文件行号，`columns` 是预览宽度。
///
/// 适用场景：`chart-check`。示例：`{"type":"bars"}` -> `Error("$.type: 未知的 mark 类型 …")`。
pub fn check_source(source: &str, first_line: usize, columns: u16) -> Verdict {
    let value: serde_json::Value = match serde_json::from_str(source) {
        Ok(value) => value,
        Err(error) => {
            return Verdict::Error(format!(
                "JSON 语法错误（文件第 {} 行第 {} 列）：{error}",
                first_line + error.line().saturating_sub(1),
                error.column()
            ));
        }
    };
    let mut chart = match chart_block::build_chart(source, None) {
        Ok(chart) => chart,
        Err(message) => return Verdict::Error(message),
    };
    let hint = chart_block::spec_size_hint(source);
    let width = chart_block::chart_columns(hint, columns);
    let height = chart_block::chart_rows(hint, MAX_ROWS);
    let preview = chart
        .render(width, height, &ChartState::default(), Instant::now())
        .to_plain();
    let elements = chart.plan().map_or(0, |plan| plan.elements.len());
    let kind = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("view")
        .to_string();
    if elements == 0 {
        Verdict::Empty {
            kind,
            width,
            height,
            preview,
        }
    } else {
        Verdict::Ok {
            kind,
            elements,
            width,
            height,
            preview,
            warnings: chart.warnings().iter().map(ToString::to_string).collect(),
        }
    }
}

const USAGE: &str = "usage: gsdv chart-check [--strict] [--render] [--width N] [--quiet] <file.md|spec.json|board.svg|->...";

/// `gsdv chart-check` 入口：打印报告，返回退出码。
pub fn run(args: impl IntoIterator<Item = String>) -> i32 {
    let mut render = false;
    let mut quiet = false;
    let mut strict = false;
    let mut columns = DEFAULT_COLUMNS;
    let mut files = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--render" => render = true,
            "--quiet" | "-q" => quiet = true,
            "--strict" => strict = true,
            "--width" => match args.next().and_then(|v| v.parse().ok()) {
                Some(width) => columns = width,
                None => {
                    eprintln!("--width needs a number\n{USAGE}");
                    return 2;
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return 0;
            }
            _ => files.push(arg),
        }
    }
    if files.is_empty() {
        eprintln!("{USAGE}");
        return 2;
    }
    let mut out = String::new();
    let code = report(&files, render, quiet, strict, columns, &mut out);
    print!("{out}");
    code
}

/// 检查画板：读 `file=` 与图片，按预览解析。画不出时 `Err(原因)`，否则返回不会显示的东西（警告）与尺寸；行号
/// 换成文件里的行号（`file=` 的块是那个文件里的行号）。
///
/// 示例：第 10 行的块里第 2 行有 `<foreignObject>` -> `Ok(["line 12: <foreignObject> is not drawn …"], (200, 100))`。
fn check_board(
    block: &diagram::markdown::Block,
    origin: Option<&termchart::source::Origin>,
) -> Result<(Vec<String>, (f32, f32)), String> {
    let place = crate::board::Place {
        document: origin.cloned(),
        workspace: None,
    };
    let before = match termchart::source::fence_attr(&block.info, "file") {
        Some(_) => 0,
        None => block.line,
    };
    let (source, _) = crate::board::source_of(&block.source, &block.info, &place);
    let source = source.map_err(|error| error.message)?;
    let read = crate::board::read(&source, &block.info, &place, [0; 3]);
    let scene = read
        .result
        .map_err(|error| crate::board::at_file_line(&error.to_string(), before))?;
    let notes = scene.notes.iter();
    let notes = notes.map(|note| crate::board::at_file_line(note, before));
    Ok((notes.collect(), (scene.width, scene.height)))
}

/// 检查文件并把报告写进 `out`，返回退出码。
fn report(
    files: &[String],
    render: bool,
    quiet: bool,
    strict: bool,
    columns: u16,
    out: &mut String,
) -> i32 {
    use std::fmt::Write;
    let (mut checked, mut failed, mut warned) = (0, 0, 0);
    for file in files {
        let text = if file == "-" {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text).map(|_| text)
        } else {
            std::fs::read_to_string(file)
        };
        let text = match text {
            Ok(text) => text,
            Err(error) => {
                let _ = writeln!(out, "✗ {file}: {error}");
                failed += 1;
                continue;
            }
        };
        let markdown = file.ends_with(".md")
            || file.ends_with(".markdown")
            || (file == "-" && !text.trim_start().starts_with('{'));
        let origin =
            (file != "-").then(|| termchart::source::Origin::for_cli(std::path::Path::new(file)));
        // ```mermaid / ```g6 块交给 `mermaid::validate` / `g6::validate` 检查（解析 → 布局 → 按宽度渲染；g6 的警告
        // 带块内位置）；警告只在这里报告，预览不显示。`file=` 的块按 chart 的引用规则读文件（工作区 / Markdown 目录内、
        // 大小上限、不读 URL）。
        let diagrams = if markdown {
            let resolve = |block: &diagram::markdown::Block| {
                let file = termchart::source::fence_attrs(&block.info).file?;
                let resolved = termchart::source::resolve_file_block(
                    &block.source,
                    &block.info,
                    origin.as_ref(),
                )?;
                Some(
                    resolved
                        .result
                        .map(|source| diagram::validate::External { name: file, source }),
                )
            };
            let (width, preview) = (usize::from(columns), u8::from(render));
            let mut all: Vec<(&str, diagram::validate::BlockReport)> =
                mermaid::validate::check_markdown_with(&text, width, preview, resolve)
                    .into_iter()
                    .map(|r| ("mermaid", r))
                    .collect();
            all.extend(
                g6::validate::check_markdown_with(&text, width, preview, resolve)
                    .into_iter()
                    .map(|r| ("g6", r)),
            );
            all.sort_by_key(|(_, r)| r.line);
            all
        } else {
            Vec::new()
        };
        // 画板：Markdown 里的 ```svg 块，或单个 .svg 文件。
        let boards = if markdown {
            diagram::markdown::fenced_blocks(&text, "svg")
        } else if file.ends_with(".svg") {
            vec![diagram::markdown::Block {
                line: 0,
                source: text.clone(),
                info: "svg".to_string(),
            }]
        } else {
            Vec::new()
        };
        let blocks = if markdown {
            chart_sources(&text)
        } else if !boards.is_empty() {
            Vec::new()
        } else if [".json5", ".js", ".mjs", ".cjs"]
            .iter()
            .any(|ext| file.ends_with(ext))
        {
            // 对象字面量 spec 文件：当作引用它自己的 `file=` 块（fetch 相对它）。
            let name = std::path::Path::new(file)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            vec![ChartSource {
                line: 1,
                info: format!("chart file=\"{name}\""),
                source: String::new(),
            }]
        } else {
            vec![ChartSource {
                line: 1,
                info: "chart".to_string(),
                source: text,
            }]
        };
        if blocks.is_empty() && diagrams.is_empty() && boards.is_empty() && !quiet {
            let _ = writeln!(
                out,
                "- {file}: no ```chart, ```mermaid, ```g6 or ```svg blocks"
            );
        }
        for board in &boards {
            checked += 1;
            let label = match markdown {
                true => format!("{file}:{} (svg)", board.line),
                false => file.clone(),
            };
            match check_board(board, origin.as_ref()) {
                Err(message) => {
                    failed += 1;
                    let _ = writeln!(out, "✗ {label}\n    {message}");
                }
                Ok((notes, (width, height))) if notes.is_empty() => {
                    if !quiet {
                        let _ = writeln!(out, "✓ {label}: {width}×{height}, seen in the GUI only");
                    }
                }
                Ok((notes, _)) => {
                    warned += 1;
                    let _ = writeln!(out, "! {label}");
                    for note in &notes {
                        let _ = writeln!(out, "    {note}");
                    }
                }
            }
        }
        for (lang, report) in &diagrams {
            checked += 1;
            let kind = if report.kind.is_empty() || *lang == "g6" {
                String::new()
            } else {
                format!(" {}", report.kind)
            };
            let label = format!("{file}:{} ({lang}{kind})", report.line);
            if let Some(error) = &report.error {
                failed += 1;
                let _ = writeln!(out, "✗ {label}\n    {error}");
            } else if !report.issues.is_empty() {
                failed += 1;
                let _ = writeln!(out, "✗ {label}: layout self-check failed (termdiagram bug)");
                for issue in report.issues.iter().take(5) {
                    let _ = writeln!(out, "    {issue}");
                }
            } else if !report.warnings.is_empty() {
                warned += 1;
                let _ = writeln!(out, "! {label}");
                for warning in &report.warnings {
                    let _ = writeln!(out, "    {warning}");
                }
            } else if !quiet {
                let fit = if report.fits {
                    String::new()
                } else {
                    format!(" (needs {} columns: scrolls sideways)", report.needed_width)
                };
                let _ = writeln!(out, "✓ {label}{fit}");
            }
            if render && let Some(preview) = &report.preview {
                indent(preview, out);
            }
        }
        for (index, block) in blocks.iter().enumerate() {
            checked += 1;
            let label = if markdown {
                format!("{file}:{} (chart #{})", block.line, index + 1)
            } else {
                file.clone()
            };
            match check_block(block, origin.as_ref(), columns) {
                Verdict::Ok {
                    kind,
                    elements,
                    width,
                    height,
                    preview,
                    warnings,
                } => {
                    if !warnings.is_empty() {
                        warned += 1;
                        let _ =
                            writeln!(out, "! {label}: {kind}, {elements} marks, {width}×{height}");
                        for warning in &warnings {
                            let _ = writeln!(out, "    {warning}");
                        }
                    } else if !quiet {
                        let _ =
                            writeln!(out, "✓ {label}: {kind}, {elements} marks, {width}×{height}");
                    }
                    if render {
                        indent(&preview, out);
                    }
                }
                Verdict::Empty {
                    kind,
                    width,
                    height,
                    preview,
                } => {
                    warned += 1;
                    let _ = writeln!(
                        out,
                        "! {label}: {kind} drew 0 marks at {width}×{height} (empty data, everything filtered, or y values are strings?)"
                    );
                    if render {
                        indent(&preview, out);
                    }
                }
                Verdict::Error(message) => {
                    failed += 1;
                    let _ = writeln!(out, "✗ {label}\n    {message}");
                }
            }
        }
    }
    if !quiet || failed > 0 || warned > 0 {
        let _ = writeln!(
            out,
            "{checked} block(s): {failed} error(s), {warned} warning(s)"
        );
    }
    // `--strict`：警告（多半是拼错的字段名、画不出图元）也算失败，agent 提交前自检用。
    i32::from(failed > 0 || (strict && warned > 0))
}

fn indent(text: &str, out: &mut String) {
    for line in text.lines() {
        out.push_str("    ");
        out.push_str(line.trim_end());
        out.push('\n');
    }
}

#[cfg(test)]
#[path = "chart_check_test.rs"]
mod tests;
