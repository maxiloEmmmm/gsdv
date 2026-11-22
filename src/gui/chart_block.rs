//! Markdown ```` ```chart ```` 围栏块：识别、尺寸推断与 spec 解析。
//!
//! 与前端无关（不依赖 termframe / egui）：TUI 预览用它决定预留行数并在后台构建
//! `termchart::Chart`；egui 预览以后可以复用同一套识别与解析。

use termchart::{Chart, Opt};

/// spec 没写 `height` 时图表占用的行数。
pub(crate) const DEFAULT_CHART_ROWS: u16 = 16;
/// 图表最少行数（再小坐标轴与图例都放不下）。
pub(crate) const MIN_CHART_ROWS: u16 = 4;
/// G2 的像素尺寸换算成字符格：约 8px 一列、16px 一行（与 termchart 的 padding 换算一致）。
const PX_PER_ROW: f64 = 16.0;
const PX_PER_COLUMN: f64 = 8.0;

/// 判断围栏 info 是否为图表块：第一个词是 `chart`（例如 ```` ```chart ```` 或 ```` ```chart json ````）。
///
/// 适用场景：Markdown 解析时决定是否接管围栏块。示例：`chart` -> true，`json` -> false。
pub(crate) fn is_chart_fence(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("chart"))
}

/// spec 顶层声明的像素尺寸。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SpecSizeHint {
    /// 顶层 `width`（px）。
    pub width: Option<f64>,
    /// 顶层 `height`（px）。
    pub height: Option<f64>,
}

/// 不完整解析 JSON，只取顶层 `width` / `height` 数字。
///
/// 线性扫描、不分配：布局阶段每次解析 Markdown 都会调用，大 spec（内联大量数据）也只是一次遍历。
/// 非法 JSON 返回已经读到的部分（通常为空），完整校验交给后台构建。
pub(crate) fn spec_size_hint(source: &str) -> SpecSizeHint {
    let bytes = source.as_bytes();
    let mut hint = SpecSizeHint::default();
    let mut depth = 0_usize;
    let mut index = 0_usize;
    // 顶层对象里上一个读完的字符串（可能是 key），等待冒号确认。
    let mut pending_key: Option<(usize, usize)> = None;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                let start = index + 1;
                index = start;
                while index < bytes.len() && bytes[index] != b'"' {
                    if bytes[index] == b'\\' {
                        index += 1;
                    }
                    index += 1;
                }
                pending_key = (depth == 1).then_some((start, index.min(bytes.len())));
            }
            b':' => {
                if let Some((start, end)) = pending_key.take() {
                    let key = &source[start..end];
                    let slot = match key {
                        "height" => Some(&mut hint.height),
                        "width" => Some(&mut hint.width),
                        _ => None,
                    };
                    if let Some(slot) = slot {
                        let rest = source[index + 1..].trim_start();
                        let number: String = rest
                            .chars()
                            .take_while(|ch| {
                                ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E')
                            })
                            .collect();
                        *slot = number.parse::<f64>().ok().filter(|value| value.is_finite());
                    }
                }
            }
            b'{' | b'[' => {
                depth += 1;
                pending_key = None;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                pending_key = None;
            }
            b',' => pending_key = None,
            _ => {}
        }
        index += 1;
    }
    hint
}

/// 图表占用的行数：spec `height`（px / 16）或默认 16 行，夹在 `[4, max_rows]`。
///
/// 适用场景：Markdown 预览预留行数。示例：`"height": 320` -> 20 行。
pub(crate) fn chart_rows(hint: SpecSizeHint, max_rows: u16) -> u16 {
    let rows = hint
        .height
        .filter(|height| *height > 0.0)
        .map_or(DEFAULT_CHART_ROWS, |height| {
            (height / PX_PER_ROW)
                .round()
                .clamp(1.0, f64::from(u16::MAX)) as u16
        });
    rows.clamp(MIN_CHART_ROWS, max_rows.max(MIN_CHART_ROWS))
}

/// 图表宽度：预览宽度；spec 显式写了更窄的 `width`（px / 8）时取它。
///
/// 适用场景：Markdown 预览。示例：预览 100 列、`"width": 400` -> 50 列。
pub(crate) fn chart_columns(hint: SpecSizeHint, available: u16) -> u16 {
    hint.width
        .filter(|width| *width > 0.0)
        .map_or(available, |width| {
            ((width / PX_PER_COLUMN)
                .round()
                .clamp(1.0, f64::from(u16::MAX)) as u16)
                .min(available)
        })
        .max(1)
}

/// 解析图表 spec；没有指定主题背景时补上宿主背景，让半透明混色与空白格和正文一致。
///
/// 适用场景：后台构建图表。示例：缺 `theme` -> `{"type":"gsdv","background":bg}`。
pub(crate) fn parse_chart_spec(source: &str, background: Option<&str>) -> Result<Opt, String> {
    let mut value: serde_json::Value =
        serde_json::from_str(source).map_err(|error| format!("invalid JSON: {error}"))?;
    let Some(object) = value.as_object_mut() else {
        return Err("chart spec must be a JSON object".to_string());
    };
    if let Some(background) = background {
        apply_default_theme(object, background);
    }
    Ok(Opt::from_json(&value))
}

/// 没有背景的主题补上宿主背景；显式写了背景（或自带背景的 light/dark 等主题）时不动。
fn apply_default_theme(object: &mut serde_json::Map<String, serde_json::Value>, background: &str) {
    use serde_json::{Value, json};
    let without_background = |name: &str| matches!(name, "terminal" | "default" | "gsdv");
    match object.get_mut("theme") {
        None | Some(Value::Null) => {
            object.insert(
                "theme".to_string(),
                json!({"type": "gsdv", "background": background}),
            );
        }
        Some(theme @ Value::String(_)) => {
            let name = theme.as_str().unwrap_or_default().to_string();
            if without_background(&name) {
                *theme = json!({"type": name, "background": background});
            }
        }
        Some(Value::Object(theme)) => {
            let has_background = theme.contains_key("background")
                || theme
                    .get("view")
                    .and_then(|view| view.get("viewFill"))
                    .is_some();
            let base = theme
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("default");
            if !has_background && without_background(base) {
                theme.insert("background".to_string(), Value::from(background));
            }
        }
        Some(_) => {}
    }
}

/// 构建并 prepare 图表（可能较慢，只在后台线程调用）。
///
/// 关闭稳定颜色：Markdown 里的 spec 是静态的，而开启时 `set_prepared` 会整体克隆 prepare 结果。
pub(crate) fn build_chart(source: &str, background: Option<&str>) -> Result<Chart, String> {
    let spec = parse_chart_spec(source, background)?;
    let mut chart = Chart::new(spec);
    chart.set_stable_colors(false);
    chart.prepare().map_err(|error| error.to_string())?;
    Ok(chart)
}

#[cfg(test)]
#[path = "chart_block_test.rs"]
mod tests;
