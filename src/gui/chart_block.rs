//! Markdown ```` ```chart ```` 围栏块：识别、尺寸推断与 spec 解析。
//!
//! 与前端无关（不依赖 termframe / egui）：TUI 与 GUI 的 Markdown 预览都用它识别围栏块、推断尺寸，
//! 并在后台解析 spec（补宿主主题背景）、构建 `termchart::Chart`；Live Panel 的图表块经
//! `panel::sync::build_panel_chart` 复用同一个 spec 解析。

use termchart::json::map_insert;
use termchart::opts::Obj;
use termchart::{Chart, Opt};

/// spec 没写 `height` 时图表占用的行数。
pub(crate) const DEFAULT_CHART_ROWS: u16 = 16;
/// 源码超过该长度时 Markdown 数据更新不做 morph：沿用旧图表需要在 drain 里换入新 spec（TUI 与 GUI 共用）。
pub(crate) const MORPH_SOURCE_LIMIT: usize = 64 * 1024;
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
/// 直接解析成 `Opt`（`termchart::json::parse`：大块内联行数据直接建成列式表），主题补在 `Opt` 上，
/// 结果与先解析成 `serde_json::Value`、改完再转换相同。
///
/// 适用场景：后台构建图表。示例：缺 `theme` -> `{"type":"gsdv","background":bg}`。
pub(crate) fn parse_chart_spec(source: &str, background: Option<&str>) -> Result<Opt, String> {
    let mut spec =
        termchart::json::parse(source).map_err(|error| format!("invalid JSON: {error}"))?;
    let Opt::Obj(object) = &mut spec else {
        return Err("chart spec must be a JSON object".to_string());
    };
    if let Some(background) = background {
        apply_default_theme(object, background);
    }
    Ok(spec)
}

/// 没有背景的主题补上宿主背景；显式写了背景（或自带背景的 light/dark 等主题）时不动。
/// 键按 `serde_json::Map::insert` 的规则插入（[`termchart::json::map_insert`]）。
fn apply_default_theme(object: &mut Obj, background: &str) {
    let without_background = |name: &str| matches!(name, "terminal" | "default" | "gsdv");
    let themed = |name: &str| {
        let mut theme = Obj::default();
        map_insert(&mut theme, "type", Opt::from(name));
        map_insert(&mut theme, "background", Opt::from(background));
        Opt::Obj(theme)
    };
    let slot = object
        .0
        .iter_mut()
        .find(|(key, _)| &**key == "theme")
        .map(|(_, value)| value);
    match slot {
        None => map_insert(object, "theme", themed("gsdv")),
        Some(theme @ Opt::Null) => *theme = themed("gsdv"),
        Some(theme @ Opt::Str(_)) => {
            let name = theme.str().unwrap_or_default().to_string();
            if without_background(&name) {
                *theme = themed(&name);
            }
        }
        Some(Opt::Obj(theme)) => {
            let has_background = theme.get("background").is_some()
                || theme
                    .get("view")
                    .and_then(Opt::as_obj)
                    .and_then(|view| view.get("viewFill"))
                    .is_some();
            let base = theme.get("type").and_then(Opt::str).unwrap_or("default");
            if !has_background && without_background(base) {
                map_insert(theme, "background", Opt::from(background));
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
