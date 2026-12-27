//! 外部 spec / 数据文件：```` ```chart file=charts/a.json ```` 与 G2 的
//! `"data": {"type": "fetch", "value": "data/a.csv"}`。
//!
//! 宿主（gsdv 预览、`chart-check`、`validate` 示例）在后台线程调用 [`resolve`]，把块内容与它引用的
//! 文件合成一份完整的 JSON spec 文本，再照常解析（[`crate::json::parse`]）。termchart 的 prepare /
//! render 本身仍然不做 IO。
//!
//! 规则（Markdown 文件不可信）：
//! - 只读本地普通文件：拒绝 URL、目录、FIFO、设备文件；打开时 `O_NONBLOCK`，最多读上限 + 1 字节；
//! - 路径相对引用它的文件（块里的相对 Markdown，spec 文件里的相对 spec 文件）；规范化（解开
//!   符号链接）后必须仍在 [`Origin`] 的根目录内（工作区根，或 Markdown 所在目录）；
//! - spec 文件不超过 [`MAX_SPEC_BYTES`]，每个数据文件不超过 [`MAX_DATA_BYTES`]；
//! - `.json5` / `.js` 只接受纯对象字面量（`export default {…}` / `module.exports = {…}` / `{…}`），
//!   不执行代码：遇到函数、变量、调用给出明确错误（回调用 termchart 表达式字符串）。
//!
//! 结果带上读过（或想读）的文件与版本戳（[`Dep`]），宿主轮询它们实现文件改动后自动刷新；
//! 出错时也带上，修好文件后同样会刷新。

use serde_json::{Map, Value};
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// spec 文件（`file=`）的大小上限。
pub const MAX_SPEC_BYTES: u64 = 2 * 1024 * 1024;
/// 单个数据文件（fetch）的大小上限。
pub const MAX_DATA_BYTES: u64 = 50 * 1024 * 1024;
/// 一个图表最多引用的数据文件数。
pub const MAX_FETCHES: usize = 16;

/// 文件版本戳：修改时间 + 长度（文件不存在时宿主记为 `None`）。
pub type Stamp = (Option<SystemTime>, u64);

/// 围栏 info 里的属性（```` ```chart file=charts/a.json ````）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FenceAttrs {
    /// `file=`：外部 spec 文件（相对 Markdown 文件）。
    pub file: Option<String>,
}

/// 读取围栏 info 的属性：第一个词之后的 `key=value`、`key="value"`、`key='value'`。
///
/// 不认识的词与键忽略（例如 ```` ```chart json ````）。示例：`chart file="my charts/a.json"` ->
/// `file = Some("my charts/a.json")`。
pub fn fence_attrs(info: &str) -> FenceAttrs {
    FenceAttrs {
        file: fence_attr(info, "file"),
    }
}

/// 围栏 info 里属性 `name` 的值（不分大小写，写了几次取最后一次；空的不算）。
///
/// 示例：`("svg file=a.svg base=\"my docs\"", "base")` -> `Some("my docs")`；`("svg", "base")` -> `None`。
pub fn fence_attr(info: &str, name: &str) -> Option<String> {
    let mut found = None;
    let rest = info.trim_start();
    let mut rest = rest.find(char::is_whitespace).map_or("", |at| &rest[at..]);
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let word_end = rest
            .find(|c: char| c.is_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let key = &rest[..word_end];
        rest = &rest[word_end..];
        if !rest.starts_with('=') {
            continue;
        }
        rest = &rest[1..];
        let value = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let body = &rest[1..];
                let end = body.find(quote).unwrap_or(body.len());
                rest = body.get(end + 1..).unwrap_or("");
                &body[..end]
            }
            _ => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let value = &rest[..end];
                rest = &rest[end..];
                value
            }
        };
        if key.eq_ignore_ascii_case(name) && !value.trim().is_empty() {
            found = Some(value.trim().to_string());
        }
    }
    found
}

/// 块内容或围栏属性是否可能引用外部文件（`file=` 或 fetch 数据）。没有时 [`resolve`] 原样返回内容。
pub fn references_files(source: &str, attrs: &FenceAttrs) -> bool {
    attrs.file.is_some() || source.contains("\"fetch\"")
}

/// 解析相对路径的起点：引用文件的 Markdown（或 spec 文件本身）与可选的工作区根。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// 块所在的 Markdown 文件（单独检查 spec 文件时为该 spec 文件）。
    pub file: PathBuf,
    /// 工作区根：Markdown 在它里面时，引用的文件可以在整个工作区内；否则只能在 Markdown 所在目录树内。
    pub workspace: Option<PathBuf>,
}

impl Origin {
    /// 命令行检查（`chart-check`、`validate` 示例）用的起点：工作区根取 `file` 最近的含 `.git` 的上级目录
    /// （与在 gsdv 里打开该仓库时一致），没有时只允许 `file` 所在目录树。
    pub fn for_cli(file: &Path) -> Self {
        let absolute = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        let workspace = absolute
            .ancestors()
            .skip(1)
            .find(|dir| dir.join(".git").exists())
            .map(Path::to_path_buf);
        Self {
            file: absolute,
            workspace,
        }
    }
}

/// 读过（或尝试读）的文件：宿主轮询版本戳，变了就重新 [`resolve`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dep {
    /// 文件路径（存在时为规范化路径）。
    pub path: PathBuf,
    /// 读取时的版本戳；文件不存在时为 `None`。
    pub stamp: Option<Stamp>,
}

/// 读取文件当前的版本戳（宿主轮询用；跟随符号链接）。
pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok(), meta.len()))
}

/// 依赖里有文件的版本戳变了（新建、删除、修改）。
pub fn deps_changed(deps: &[Dep]) -> bool {
    deps.iter().any(|dep| stamp_of(&dep.path) != dep.stamp)
}

/// [`resolve`] 的结果。
#[derive(Debug, Clone)]
pub struct Resolution {
    /// 完整的 JSON spec 文本，或可读错误（带文件名与原因）。
    pub result: Result<String, String>,
    /// 引用的文件（出错时也有，修好后宿主能自动刷新）。
    pub deps: Vec<Dep>,
}

/// 把块内容与引用的文件合成完整的 spec 文本（同步 IO，只在后台线程调用）。
///
/// - 没有 `file=`、内容里也没有 fetch：原样返回，不读任何文件；
/// - `file=`：读 spec 文件，块内容（可为空）是一个 JSON 对象，深合并到文件 spec 之上；
/// - fetch 数据换成 `{"type": "inline", "value": [...], "transform": [...]}`。
///
/// `origin` 为 `None`（例如 Live Panel 的块）时引用文件报错。
pub fn resolve(source: &str, attrs: &FenceAttrs, origin: Option<&Origin>) -> Resolution {
    if !references_files(source, attrs) {
        return Resolution {
            result: Ok(source.to_string()),
            deps: Vec::new(),
        };
    }
    let mut resolver = Resolver {
        origin,
        sandbox: None,
        deps: Vec::new(),
    };
    let result = resolver.run(source, attrs);
    Resolution {
        result,
        deps: resolver.deps,
    }
}

/// 读一个块引用的文本文件（```` ```mermaid file=diagrams/x.mmd ````），与 chart 的 `file=` 同一套安全规则：
/// 不读 URL；规范化后必须在工作区根（或 Markdown 所在目录树）内；只读普通文件（FIFO、设备不阻塞）；
/// 超过 `max` 字节报错；必须是 UTF-8。读过（或尝试读、文件还不存在）的文件记进 `deps`，宿主观察它们以便改动后刷新。
///
/// `origin` 为 `None`（Live Panel 的块没有 Markdown 路径）时报与 chart 相同的错误。
///
/// 示例：`resolve_text("d/x.mmd", Some(&origin), MAX_SPEC_BYTES, "diagram file")` -> 文件内容；
/// `"https://x/a.mmd"` -> `Err("https://x/a.mmd: remote data is not supported …")`。
pub fn resolve_text(file: &str, origin: Option<&Origin>, max: u64, what: &str) -> Resolution {
    let (result, deps) = resolve_bytes(file, origin, max, what);
    let result = result.and_then(|bytes| {
        String::from_utf8(bytes).map_err(|_| format!("{}: {what} is not UTF-8 text", file.trim()))
    });
    Resolution { result, deps }
}

/// 同 [`resolve_text`]，内容不限于文字（画板 ```` ```svg ```` 里的图片）；返回内容与读过的文件。
///
/// 示例：`("d/a.png", Some(&origin), 20 MB, "picture")` -> 它的字节；`"../../etc/passwd"` -> `Err(… outside …)`。
pub fn resolve_bytes(
    file: &str,
    origin: Option<&Origin>,
    max: u64,
    what: &str,
) -> (Result<Vec<u8>, String>, Vec<Dep>) {
    let mut resolver = Resolver {
        origin,
        sandbox: None,
        deps: Vec::new(),
    };
    let mut run = || {
        let base = resolver.sandbox()?.base.clone();
        let path = resolver.locate(file, &base)?;
        read_bounded(&path, max, file.trim(), what)
    };
    let result = run();
    (result, resolver.deps)
}

/// 文本块（```` ```mermaid ````）的 `file=`：没有 `file=` 时返回 `None`（用块内源码）；有时读文件
/// （[`resolve_text`]，上限 [`MAX_SPEC_BYTES`]）。块内还写了内容时报错：文本没法像 JSON spec 那样合并，
/// 两份源码同时存在只会让人以为改块内容有用。
///
/// 示例：`("", "mermaid file=d/x.mmd", origin)` -> `Some(文件内容)`；`("A-->B", "mermaid", _)` -> `None`；
/// `("A-->B", "mermaid file=d/x.mmd", _)` -> `Some(Err("d/x.mmd: … must be empty …"))`。
pub fn resolve_file_block(source: &str, info: &str, origin: Option<&Origin>) -> Option<Resolution> {
    let file = fence_attrs(info).file?;
    if !source.trim().is_empty() {
        return Some(Resolution {
            result: Err(format!(
                "{file}: a block with file= must be empty (the diagram comes from the file; edit it there)"
            )),
            deps: Vec::new(),
        });
    }
    Some(resolve_text(&file, origin, MAX_SPEC_BYTES, "diagram file"))
}

/// 深合并：`over` 的对象键递归合并进 `base`，其余值（数组、标量、类型不同的值）整体替换。
///
/// 示例：`{"a": {"x": 1, "y": 2}}` + `{"a": {"y": 3}}` -> `{"a": {"x": 1, "y": 3}}`。
pub fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(base), Value::Object(over)) => {
            for (key, value) in over {
                match base.get_mut(&key) {
                    Some(slot) => merge(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, over) => *base = over,
    }
}

/// 根目录（规范化）与解析相对路径用的目录。
struct Sandbox {
    root: PathBuf,
    base: PathBuf,
}

struct Resolver<'a> {
    origin: Option<&'a Origin>,
    sandbox: Option<Sandbox>,
    deps: Vec<Dep>,
}

/// fetch 节点上临时记录解析目录的键（合并后移除）。
const BASE_KEY: &str = "\u{0}termchart-base";
/// 序列化后替换成数据文本的占位前缀。
const SLOT_PREFIX: &str = "\u{0}termchart-data-";

impl Resolver<'_> {
    fn run(&mut self, source: &str, attrs: &FenceAttrs) -> Result<String, String> {
        let body = source.trim();
        let parsed: Option<Result<Value, _>> =
            (!body.is_empty()).then(|| serde_json::from_str::<Value>(body));
        if attrs.file.is_none() {
            // 只有内联 spec：没有 fetch 节点（或 JSON 本身有错）时原样交给常规解析，结果与以前完全相同。
            match &parsed {
                Some(Ok(value)) if has_fetch(value) => {}
                _ => return Ok(source.to_string()),
            }
        }
        let mut over = match parsed {
            None => None,
            Some(Err(e)) => {
                return Err(format!(
                    "block body (overrides for the spec file) is not valid JSON: {e}"
                ));
            }
            Some(Ok(value)) if !value.is_object() => {
                return Err("chart spec must be a JSON object".to_string());
            }
            Some(Ok(value)) => Some(value),
        };
        let base = self.sandbox()?.base.clone();
        if let Some(over) = &mut over {
            mark_fetch_bases(over, &base);
        }
        let mut spec = match &attrs.file {
            Some(file) => {
                let path = self.locate(file, &base)?;
                let bytes = read_bounded(&path, MAX_SPEC_BYTES, file, "spec file")?;
                let text = String::from_utf8(bytes)
                    .map_err(|_| format!("{file}: spec file is not UTF-8 text"))?;
                let mut value =
                    parse_spec_file(&text, &path).map_err(|e| format!("{file}: {e}"))?;
                if !value.is_object() {
                    return Err(format!("{file}: chart spec must be an object"));
                }
                let dir = path.parent().unwrap_or(&base).to_path_buf();
                mark_fetch_bases(&mut value, &dir);
                if let Some(over) = over {
                    merge(&mut value, over);
                }
                value
            }
            None => over.unwrap_or(Value::Object(Map::new())),
        };
        let mut fetches = Vec::new();
        collect_fetches(&mut spec, &base, &mut fetches)?;
        if fetches.len() > MAX_FETCHES {
            return Err(format!(
                "too many data files ({}); at most {MAX_FETCHES} per chart",
                fetches.len()
            ));
        }
        let mut slots = Vec::with_capacity(fetches.len());
        for fetch in &fetches {
            slots.push(self.load_data(fetch)?);
        }
        let text = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
        if slots.is_empty() {
            return Ok(text);
        }
        // 数据文本直接拼进 spec（不经过 serde_json::Value，大文件省掉逐行对象）。
        let mut out =
            String::with_capacity(text.len() + slots.iter().map(String::len).sum::<usize>());
        let mut rest = text.as_str();
        for (index, data) in slots.iter().enumerate() {
            let slot = serde_json::to_string(&format!("{SLOT_PREFIX}{index}")).expect("string");
            let Some(at) = rest.find(&slot) else {
                return Err("internal error: data slot lost".to_string());
            };
            out.push_str(&rest[..at]);
            out.push_str(data);
            rest = &rest[at + slot.len()..];
        }
        out.push_str(rest);
        Ok(out)
    }

    fn sandbox(&mut self) -> Result<&Sandbox, String> {
        if self.sandbox.is_none() {
            let origin = self.origin.ok_or_else(|| {
                "file references need a Markdown file on disk (Live Panel charts stay inline)"
                    .to_string()
            })?;
            // 规范化目录（文件本身可能还没保存）；越界检查比较的是规范化路径。
            let dir = origin
                .file
                .parent()
                .ok_or_else(|| "Markdown file has no directory".to_string())?;
            let base = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            let root = origin
                .workspace
                .as_ref()
                .and_then(|root| root.canonicalize().ok())
                .filter(|root| base.starts_with(root))
                .unwrap_or_else(|| base.clone());
            self.sandbox = Some(Sandbox { root, base });
        }
        Ok(self.sandbox.as_ref().expect("set above"))
    }

    /// 解析并检查一个引用路径：不是 URL、存在、规范化后在根目录内。文件不存在时也记依赖。
    fn locate(&mut self, written: &str, base: &Path) -> Result<PathBuf, String> {
        let trimmed = written.trim();
        if is_remote(trimmed) {
            return Err(format!(
                "{trimmed}: remote data is not supported (only local files next to the Markdown are read; save the data to a file or inline it)"
            ));
        }
        let path = trimmed.strip_prefix("file://").unwrap_or(trimmed);
        let joined = base.join(path);
        let root = self.sandbox()?.root.clone();
        let outside = || {
            format!(
                "{trimmed}: path is outside the allowed directory {} (references must stay inside the workspace, or the Markdown file's folder)",
                root.display()
            )
        };
        let inside = lexically_inside(&joined, &root);
        let canonical = match joined.canonicalize() {
            Ok(path) => path,
            // 根目录外的路径不报告存在与否。
            Err(_) if !inside => return Err(outside()),
            Err(error) => {
                // 根目录内缺失的文件也观察：创建后自动刷新。
                self.deps.push(Dep {
                    path: joined,
                    stamp: None,
                });
                return Err(match error.kind() {
                    std::io::ErrorKind::NotFound => format!("{trimmed}: file not found"),
                    _ => format!("{trimmed}: cannot open: {error}"),
                });
            }
        };
        if !canonical.starts_with(&root) {
            return Err(outside());
        }
        self.deps.push(Dep {
            stamp: stamp_of(&canonical),
            path: canonical.clone(),
        });
        Ok(canonical)
    }

    /// 读一个 fetch 数据文件，返回要拼进 spec 的 `value` JSON 文本。
    fn load_data(&mut self, fetch: &Fetch) -> Result<String, String> {
        let written = fetch.value.as_str();
        let path = self.locate(written, &fetch.base)?;
        let format = match fetch.format.as_deref() {
            Some(format) => format.to_ascii_lowercase(),
            None => match path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("json") => "json".to_string(),
                Some("csv") => "csv".to_string(),
                Some("tsv") => "tsv".to_string(),
                _ => {
                    return Err(format!(
                        "{written}: cannot infer the data format from the extension; add \"format\": \"csv\" or \"json\""
                    ));
                }
            },
        };
        let bytes = read_bounded(&path, MAX_DATA_BYTES, written, "data file")?;
        let text = String::from_utf8(bytes)
            .map_err(|_| format!("{written}: data file is not UTF-8 text"))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        match format.as_str() {
            "json" => {
                // 只校验语法（不建 Value），原文拼进 spec。
                serde_json::from_str::<serde::de::IgnoredAny>(text)
                    .map_err(|e| format!("{written}: invalid JSON data: {e}"))?;
                Ok(text.trim().to_string())
            }
            "csv" | "tsv" | "dsv" => {
                let delimiter = match &fetch.delimiter {
                    Some(d) => {
                        let mut chars = d.chars();
                        match (chars.next(), chars.next()) {
                            (Some(c), None) => c,
                            _ => {
                                return Err(format!(
                                    "{written}: \"delimiter\" must be a single character, got {d:?}"
                                ));
                            }
                        }
                    }
                    None if format == "tsv" => '\t',
                    None => ',',
                };
                Ok(csv_to_json(text, delimiter, fetch.auto_type))
            }
            other => Err(format!(
                "{written}: unsupported data format {other:?} (use \"csv\" or \"json\")"
            )),
        }
    }
}

/// `http://`、`https://`、`//host`、`data:` 等远程或内嵌地址。
fn is_remote(path: &str) -> bool {
    if path.starts_with("//") || path.starts_with("data:") {
        return true;
    }
    match path.find("://") {
        Some(at) => &path[..at] != "file",
        None => false,
    }
}

/// 不访问文件系统判断路径（解开 `..`）是否在 `root` 内。
fn lexically_inside(path: &Path, root: &Path) -> bool {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out.starts_with(root)
}

/// 有界读取本地普通文件：`O_NONBLOCK` 打开（FIFO 不阻塞），对打开的句柄确认是普通文件，
/// 最多读 `max + 1` 字节（`/dev/zero` 这类长度为 0 却读不完的文件也会停）。
pub fn read_bounded(path: &Path, max: u64, name: &str, what: &str) -> Result<Vec<u8>, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|e| format!("{name}: cannot open {what}: {e}"))?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("{name}: cannot inspect {what}: {e}"))?;
    if !metadata.is_file() {
        return Err(format!("{name}: not a regular file"));
    }
    let too_big = || {
        format!(
            "{name}: {what} is larger than the {} MiB limit",
            max / (1024 * 1024)
        )
    };
    if metadata.len() > max {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{name}: cannot read {what}: {e}"))?;
    if bytes.len() as u64 > max {
        return Err(too_big());
    }
    Ok(bytes)
}

/// 按扩展名解析 spec 文件：`.json` 严格 JSON，`.json5` / `.js` / `.mjs` / `.cjs` 为对象字面量。
fn parse_spec_file(text: &str, path: &Path) -> Result<Value, String> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("json") => serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}")),
        Some("json5" | "js" | "mjs" | "cjs") => parse_object_literal(text),
        _ => Err("unsupported spec file type (use .json, .json5 or .js)".to_string()),
    }
}

/// spec 里有 `{"type": "fetch"}` 节点。
fn has_fetch(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("type").and_then(Value::as_str) == Some("fetch") || map.values().any(has_fetch)
        }
        Value::Array(items) => items.iter().any(has_fetch),
        _ => false,
    }
}

/// 一个 fetch 数据节点（已从 spec 里换成占位）。
struct Fetch {
    value: String,
    base: PathBuf,
    format: Option<String>,
    delimiter: Option<String>,
    auto_type: bool,
}

/// 给每个可能是 fetch 的 `data` 对象（`type` 为 fetch 或缺省、`value` 是字符串）记下解析目录。
fn mark_fetch_bases(value: &mut Value, base: &Path) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if key == "data"
                    && let Value::Object(data) = child
                    && data.get("value").is_some_and(Value::is_string)
                    && data
                        .get("type")
                        .is_none_or(|ty| ty.as_str() == Some("fetch"))
                {
                    data.insert(
                        BASE_KEY.to_string(),
                        Value::String(base.to_string_lossy().into_owned()),
                    );
                }
                mark_fetch_bases(child, base);
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| mark_fetch_bases(item, base)),
        _ => {}
    }
}

/// 取出 fetch 节点，原地换成 `{"type": "inline", "value": <占位>, "transform": …}`；清掉临时键。
fn collect_fetches(
    value: &mut Value,
    default_base: &Path,
    out: &mut Vec<Fetch>,
) -> Result<(), String> {
    match value {
        Value::Object(map) => {
            let base = map.remove(BASE_KEY);
            let is_fetch = map.get("type").and_then(Value::as_str) == Some("fetch");
            if is_fetch {
                let Some(Value::String(path)) = map.get("value") else {
                    return Err(
                        "fetch data needs a file path: {\"type\": \"fetch\", \"value\": \"data/a.csv\"}"
                            .to_string(),
                    );
                };
                if map.contains_key("callback") {
                    return Err(format!(
                        "{path}: fetch \"callback\" is not supported (no JS engine); use data \"transform\" (map / filter expressions)"
                    ));
                }
                let auto_type = match map.get("autoType") {
                    None | Some(Value::Null) => true,
                    Some(Value::Bool(on)) => *on,
                    Some(_) => return Err(format!("{path}: \"autoType\" must be true or false")),
                };
                let text = |key: &str| -> Result<Option<String>, String> {
                    match map.get(key) {
                        None | Some(Value::Null) => Ok(None),
                        Some(Value::String(s)) => Ok(Some(s.clone())),
                        Some(_) => Err(format!("{path}: \"{key}\" must be a string")),
                    }
                };
                let fetch = Fetch {
                    value: path.clone(),
                    base: base
                        .as_ref()
                        .and_then(Value::as_str)
                        .map(PathBuf::from)
                        .unwrap_or_else(|| default_base.to_path_buf()),
                    format: text("format")?,
                    delimiter: text("delimiter")?,
                    auto_type,
                };
                let mut inline = Map::new();
                inline.insert("type".to_string(), Value::from("inline"));
                inline.insert(
                    "value".to_string(),
                    Value::String(format!("{SLOT_PREFIX}{}", out.len())),
                );
                if let Some(transform) = map.remove("transform") {
                    inline.insert("transform".to_string(), transform);
                }
                out.push(fetch);
                *map = inline;
                return Ok(());
            }
            for child in map.values_mut() {
                collect_fetches(child, default_base, out)?;
            }
            Ok(())
        }
        Value::Array(items) => items
            .iter_mut()
            .try_for_each(|item| collect_fetches(item, default_base, out)),
        _ => Ok(()),
    }
}

/// CSV / DSV 文本转成行对象数组的 JSON 文本（d3-dsv 规则：首行为列名，引号字段，`""` 转义）。
///
/// `auto_type`（G2 默认开启，同 d3 `autoType`）：空 -> null，`true`/`false` -> 布尔，数字 -> 数字，
/// 其余保持字符串（ISO 日期字符串由 termchart 识别成时间）。
pub fn csv_to_json(text: &str, delimiter: char, auto_type: bool) -> String {
    let mut rows = parse_dsv(text, delimiter).into_iter();
    let Some(header) = rows.next() else {
        return "[]".to_string();
    };
    let keys: Vec<String> = header
        .iter()
        .map(|name| serde_json::to_string(name).expect("string"))
        .collect();
    let mut out = String::with_capacity(text.len() * 2);
    out.push('[');
    let mut first = true;
    for row in rows {
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        if !first {
            out.push(',');
        }
        first = false;
        out.push('{');
        for (index, (key, cell)) in keys.iter().zip(row.iter()).enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str(key);
            out.push(':');
            write_cell(&mut out, cell, auto_type);
        }
        out.push('}');
    }
    out.push(']');
    out
}

fn write_cell(out: &mut String, cell: &str, auto_type: bool) {
    if auto_type {
        let value = cell.trim();
        if value.is_empty() {
            out.push_str("null");
            return;
        }
        if value == "true" || value == "false" {
            out.push_str(value);
            return;
        }
        if let Some(number) = js_number(value) {
            if number.fract() == 0.0 && number.abs() < 9.0e15 && !value.contains(['.', 'e', 'E']) {
                let _ = write!(out, "{}", number as i64);
            } else {
                let _ = write!(out, "{number}");
            }
            return;
        }
    }
    out.push_str(&serde_json::to_string(cell).expect("string"));
}

/// JS `+value` 能转成有限数字的文本（十进制、指数、`0x` 十六进制）。
fn js_number(value: &str) -> Option<f64> {
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return u64::from_str_radix(hex, 16).ok().map(|n| n as f64);
    }
    let first = value.as_bytes()[0];
    if !(first.is_ascii_digit() || matches!(first, b'-' | b'+' | b'.')) {
        return None;
    }
    if !value.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// RFC 4180 风格的 DSV 解析：引号字段可含分隔符、换行与 `""`；`\r\n` 与 `\n` 都是行尾。
fn parse_dsv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == delimiter => row.push(std::mem::take(&mut field)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            c => field.push(c),
        }
    }
    if any {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// 解析纯 JS 对象字面量（JSON5 子集 + `export default` / `module.exports =` 包装）。
///
/// 支持：`//` 与 `/* */` 注释、尾逗号、不带引号的键、单引号 / 反引号字符串（无 `${}`）、
/// 十六进制、前后省略的小数点。遇到函数、变量、调用等代码时报错（gsdv 不执行 JS）。
pub fn parse_object_literal(text: &str) -> Result<Value, String> {
    let mut p = Literal {
        src: text.as_bytes(),
        text,
        at: 0,
    };
    p.skip_space()?;
    if p.eat_word("export") {
        p.skip_space()?;
        if !p.eat_word("default") {
            return Err(p.error("expected `export default {…}`"));
        }
    } else if p.eat_word("module") {
        p.skip_space()?;
        if !p.eat(b'.') {
            return Err(p.error("expected `module.exports = {…}`"));
        }
        p.skip_space()?;
        if !p.eat_word("exports") {
            return Err(p.error("expected `module.exports = {…}`"));
        }
        p.skip_space()?;
        if !p.eat(b'=') {
            return Err(p.error("expected `module.exports = {…}`"));
        }
    }
    p.skip_space()?;
    if p.peek() != Some(b'{') {
        return Err(p.error(
            "expected an object literal: `export default {…}`, `module.exports = {…}` or `{…}` (variables, imports and code are not supported)",
        ));
    }
    let value = p.value(0)?;
    p.skip_space()?;
    p.eat(b';');
    p.skip_space()?;
    if p.at < p.src.len() {
        return Err(p.error(
            "unexpected code after the object (only one plain object literal is supported; gsdv does not run JavaScript)",
        ));
    }
    Ok(value)
}

struct Literal<'a> {
    src: &'a [u8],
    text: &'a str,
    at: usize,
}

const MAX_DEPTH: usize = 256;

impl Literal<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let end = self.at + word.len();
        if self.src.get(self.at..end) == Some(word.as_bytes())
            && !self.src.get(end).is_some_and(|b| is_ident(*b))
        {
            self.at = end;
            true
        } else {
            false
        }
    }

    fn error(&self, message: &str) -> String {
        let before = &self.text[..self.at.min(self.text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        format!("line {line} column {column}: {message}")
    }

    fn skip_space(&mut self) -> Result<(), String> {
        loop {
            match self.peek() {
                Some(b) if b.is_ascii_whitespace() => self.at += 1,
                Some(b'/') if self.src.get(self.at + 1) == Some(&b'/') => {
                    while self.peek().is_some_and(|b| b != b'\n') {
                        self.at += 1;
                    }
                }
                Some(b'/') if self.src.get(self.at + 1) == Some(&b'*') => {
                    let Some(end) = self.text[self.at + 2..].find("*/") else {
                        return Err(self.error("unterminated /* comment"));
                    };
                    self.at += 2 + end + 2;
                }
                _ if self.text[self.at..].starts_with('\u{feff}') => self.at += 3,
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_DEPTH {
            return Err(self.error("nesting is too deep"));
        }
        self.skip_space()?;
        match self.peek() {
            None => Err(self.error("unexpected end of file")),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"' | b'\'' | b'`') => self.string().map(Value::String),
            Some(b'(') => Err(self.error(FUNCTION_ERROR)),
            Some(b) if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.') => self.number(),
            Some(b) if is_ident(b) => {
                let word = self.ident();
                match word.as_str() {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    "null" | "undefined" => Ok(Value::Null),
                    "function" | "async" => Err(self.error(FUNCTION_ERROR)),
                    "Infinity" | "NaN" => {
                        Err(self.error("Infinity / NaN cannot be represented in a chart spec"))
                    }
                    _ => {
                        self.skip_space()?;
                        if self.text[self.at..].starts_with("=>") {
                            return Err(self.error(FUNCTION_ERROR));
                        }
                        Err(self.error(&format!(
                            "`{word}` is code, not a value: only plain literals are supported (no variables, calls or `new`); gsdv does not run JavaScript"
                        )))
                    }
                }
            }
            Some(_) => Err(self.error("unexpected character")),
        }
    }

    fn ident(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(|b| is_ident(b) || b >= 0x80) {
            self.at += 1;
        }
        self.text[start..self.at].to_string()
    }

    fn object(&mut self, depth: usize) -> Result<Value, String> {
        self.at += 1;
        let mut map = Map::new();
        loop {
            self.skip_space()?;
            if self.eat(b'}') {
                return Ok(Value::Object(map));
            }
            let key = match self.peek() {
                Some(b'"' | b'\'') => self.string()?,
                Some(b'[') => return Err(self.error("computed keys are code; write a plain key")),
                Some(b'.') => return Err(self.error("spread `...` is code; write the keys out")),
                Some(b) if is_ident(b) || b.is_ascii_digit() || b >= 0x80 => self.ident(),
                _ => return Err(self.error("expected a key")),
            };
            self.skip_space()?;
            if self.peek() == Some(b'(') {
                return Err(self.error(FUNCTION_ERROR));
            }
            if !self.eat(b':') {
                return Err(self.error(&format!(
                    "expected `:` after key `{key}` (shorthand properties and methods are code)"
                )));
            }
            let value = self.value(depth + 1)?;
            map.insert(key, value);
            self.skip_space()?;
            if self.eat(b',') {
                continue;
            }
            if self.eat(b'}') {
                return Ok(Value::Object(map));
            }
            if self.text[self.at..].starts_with("=>") {
                return Err(self.error(FUNCTION_ERROR));
            }
            return Err(self.error("expected `,` or `}`"));
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, String> {
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            items.push(self.value(depth + 1)?);
            self.skip_space()?;
            if self.eat(b',') {
                continue;
            }
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            if self.text[self.at..].starts_with("=>") {
                return Err(self.error(FUNCTION_ERROR));
            }
            return Err(self.error("expected `,` or `]`"));
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let quote = self.src[self.at];
        let start = self.at;
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.at..].chars().next() else {
                self.at = start;
                return Err(self.error("unterminated string"));
            };
            self.at += c.len_utf8();
            match c {
                c if c as u32 == u32::from(quote) => return Ok(out),
                '$' if quote == b'`' && self.peek() == Some(b'{') => {
                    return Err(self.error(
                        "template interpolation `${…}` is code; use a plain string or a termchart expression",
                    ));
                }
                '\n' if quote != b'`' => return Err(self.error("unterminated string")),
                '\\' => {
                    let Some(e) = self.text[self.at..].chars().next() else {
                        return Err(self.error("unterminated string"));
                    };
                    self.at += e.len_utf8();
                    match e {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'v' => out.push('\u{b}'),
                        '0' => out.push('\0'),
                        '\n' => {}
                        '\r' => {
                            self.eat(b'\n');
                        }
                        'u' => out.push(self.unicode_escape()?),
                        'x' => {
                            let hex = self.text.get(self.at..self.at + 2).unwrap_or("");
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| self.error("bad \\x escape"))?;
                            self.at += 2;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn unicode_escape(&mut self) -> Result<char, String> {
        let code = if self.eat(b'{') {
            let end = self.text[self.at..]
                .find('}')
                .ok_or_else(|| self.error("bad \\u{…} escape"))?;
            let code = u32::from_str_radix(&self.text[self.at..self.at + end], 16)
                .map_err(|_| self.error("bad \\u{…} escape"))?;
            self.at += end + 1;
            code
        } else {
            let hex = self.text.get(self.at..self.at + 4).unwrap_or("");
            let code = u32::from_str_radix(hex, 16).map_err(|_| self.error("bad \\u escape"))?;
            self.at += 4;
            if (0xd800..0xdc00).contains(&code) && self.text[self.at..].starts_with("\\u") {
                let low = self.text.get(self.at + 2..self.at + 6).unwrap_or("");
                if let Ok(low) = u32::from_str_radix(low, 16)
                    && (0xdc00..0xe000).contains(&low)
                {
                    self.at += 6;
                    return Ok(
                        char::from_u32(0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00))
                            .unwrap_or('\u{fffd}'),
                    );
                }
            }
            code
        };
        Ok(char::from_u32(code).unwrap_or('\u{fffd}'))
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.at;
        let negative = self.peek() == Some(b'-');
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.at += 1;
        }
        if self.eat_word("Infinity") || self.eat_word("NaN") {
            return Err(self.error("Infinity / NaN cannot be represented in a chart spec"));
        }
        if self.text[self.at..].starts_with("0x") || self.text[self.at..].starts_with("0X") {
            self.at += 2;
            let digits = self.at;
            while self.peek().is_some_and(|b| b.is_ascii_hexdigit()) {
                self.at += 1;
            }
            let n = i64::from_str_radix(&self.text[digits..self.at], 16)
                .map_err(|_| self.error("bad hex number"))?;
            return Ok(Value::from(if negative { -n } else { n }));
        }
        while self
            .peek()
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'_'))
            || (matches!(self.peek(), Some(b'-' | b'+'))
                && matches!(self.src.get(self.at - 1), Some(b'e' | b'E')))
        {
            self.at += 1;
        }
        let raw: String = self.text[start..self.at]
            .chars()
            .filter(|c| *c != '_')
            .collect();
        let raw = raw.strip_prefix('+').unwrap_or(&raw);
        if let Ok(n) = raw.parse::<i64>() {
            return Ok(Value::from(n));
        }
        raw.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| self.error(&format!("bad number `{}`", &self.text[start..self.at])))
    }
}

const FUNCTION_ERROR: &str = "functions are not supported: gsdv has no JavaScript engine. Use termchart expression strings instead, e.g. \"callback\": \"d.value > 0\" or \"formatter\": \"value + ' ms'\" (see docs/chart-authoring.md, Expressions)";

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

#[cfg(test)]
#[path = "source_test.rs"]
mod tests;
