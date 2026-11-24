//! spec 语料工具（`validate` 示例与测试共用）：从 Markdown 取 ```` ```chart ```` 块、按 JSON Schema
//! 校验、按 gsdv 预览的尺寸规则渲染检查。
#![allow(dead_code)]

use std::time::Instant;
use termchart::{Chart, ChartState};

/// spec 的 JSON Schema（`schema/spec.schema.json`）。
pub const SCHEMA: &str = include_str!("../../schema/spec.schema.json");

/// Markdown 里的一个围栏块。
#[derive(Debug, Clone)]
pub struct Block {
    /// 内容第一行在文件里的行号（从 1 开始）。
    pub line: usize,
    /// 围栏 info（`chart file=charts/a.json`）。
    pub info: String,
    /// 块内容。
    pub source: String,
}

/// 取 info 第一个词为 `lang`（不分大小写）的围栏块：```` ``` ```` 或 `~~~`，结束围栏的字符相同、
/// 长度不短于开始围栏（CommonMark）。`lang` 为 `chart` 时与 gsdv 预览的识别规则一致。
pub fn fenced_blocks(markdown: &str, lang: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open: Option<(char, usize, bool, usize, String, String)> = None;
    for (i, line) in markdown.lines().enumerate() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let fence_char = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        let fence_len = fence_char.map_or(0, |c| trimmed.chars().take_while(|x| *x == c).count());
        match &mut open {
            None => {
                if indent <= 3 && fence_len >= 3 {
                    let c = fence_char.unwrap_or('`');
                    let info = trimmed[fence_len..].trim();
                    let wanted = info
                        .split_whitespace()
                        .next()
                        .is_some_and(|w| w.eq_ignore_ascii_case(lang));
                    open = Some((c, fence_len, wanted, i + 2, String::new(), info.to_string()));
                }
            }
            Some((c, len, wanted, start, body, info)) => {
                let closes = indent <= 3
                    && fence_char == Some(*c)
                    && fence_len >= *len
                    && trimmed[fence_len..].trim().is_empty();
                if closes {
                    if *wanted {
                        out.push(Block {
                            line: *start,
                            info: std::mem::take(info),
                            source: std::mem::take(body),
                        });
                    }
                    open = None;
                } else {
                    body.push_str(line);
                    body.push('\n');
                }
            }
        }
    }
    out
}

/// ```` ```chart ```` 块。
pub fn chart_blocks(markdown: &str) -> Vec<Block> {
    fenced_blocks(markdown, "chart")
}

/// 编译 schema。
pub fn validator() -> jsonschema::Validator {
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).expect("schema 是合法 JSON");
    jsonschema::validator_for(&schema).expect("schema 能编译")
}

/// 按 schema 校验，返回 `$.json.path: 说明` 列表（空表示通过）。
pub fn schema_errors(validator: &jsonschema::Validator, spec: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = validator
        .iter_errors(spec)
        .map(|e| {
            let pointer = e.instance_path().to_string();
            let message = e.to_string();
            let message = if message.chars().count() > 240 {
                format!("{}…", message.chars().take(240).collect::<String>())
            } else {
                message
            };
            format!("{}: {message}", json_path(&pointer))
        })
        .collect();
    out.dedup();
    out
}

/// JSON Pointer（`/children/0/encode`）→ 与 termchart 错误一致的 `$.children[0].encode`。
pub fn json_path(pointer: &str) -> String {
    let mut out = String::from("$");
    for part in pointer.split('/').skip(1) {
        let part = part.replace("~1", "/").replace("~0", "~");
        if !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()) {
            out.push_str(&format!("[{part}]"));
        } else {
            out.push('.');
            out.push_str(&part);
        }
    }
    out
}

/// gsdv 预览给图表的大小（与 `src/gui/chart_block.rs` 相同）：`height` px / 16 行（缺省 16 行，
/// 至少 4 行），`width` px / 8 列（不超过可用宽度）。
pub fn gsdv_size(spec: &serde_json::Value, columns: u16) -> (u16, u16) {
    let px = |k: &str| {
        spec.get(k)
            .and_then(serde_json::Value::as_f64)
            .filter(|v| *v > 0.0)
    };
    let rows = px("height")
        .map_or(16.0, |h| (h / 16.0).round())
        .clamp(4.0, 200.0) as u16;
    let cols = px("width")
        .map_or(f64::from(columns), |w| {
            (w / 8.0).round().min(f64::from(columns))
        })
        .max(1.0) as u16;
    (cols, rows)
}

/// 渲染结果。
pub struct Rendered {
    /// 图元数（0 表示什么数据都没画出来）。
    pub elements: usize,
    /// 纯文本画面。
    pub plain: String,
    /// 带颜色的画面。
    pub ansi: String,
    /// 不影响渲染的警告（例如 encode 里像是拼错的字段名），已格式化成 `路径: 说明`。
    pub warnings: Vec<String>,
}

/// 按给定尺寸 prepare + 渲染；spec 错误返回 termchart 的错误信息（带 JSON 路径）。
pub fn render(source: &str, width: u16, height: u16) -> Result<Rendered, String> {
    let mut chart = Chart::from_json(source).map_err(|e| e.to_string())?;
    let raster = chart.render(width, height, &ChartState::default(), Instant::now());
    let plain = raster.to_plain();
    let ansi = raster.to_ansi(termchart::color::ColorDepth::TrueColor);
    let elements = chart.plan().map_or(0, |p| p.elements.len());
    let warnings = chart.warnings().iter().map(ToString::to_string).collect();
    Ok(Rendered {
        elements,
        plain,
        ansi,
        warnings,
    })
}
