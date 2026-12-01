//! 检查图表 spec：Markdown 里每个 ```` ```chart ```` 块，或单独的 spec JSON 文件。
//!
//! ```sh
//! cargo run -q -p termchart --example validate -- docs/plan.md            # 检查每个 ```chart 块
//! cargo run -q -p termchart --example validate -- spec.json --render      # 另外打印预览
//! cat spec.json | cargo run -q -p termchart --example validate -- -       # 从标准输入读
//! ```
//!
//! 每个 spec 依次检查：JSON 语法 → JSON Schema（`schema/spec.schema.json`）→ termchart prepare
//! （字段、变换、表达式；错误带 JSON 路径和改法）→ 按 gsdv 预览的尺寸渲染（`height` px / 16 行，
//! 缺省 16 行；宽度取 `--width`，缺省 80 列），渲染不出任何图元时给出警告。
//! 有错误时退出码为 1。
//!
//! ```` ```mermaid ```` 与 ```` ```g6 ```` 块一起检查：mermaid 解析 + 布局；g6 先按 `crates/g6/schema/options.schema.json`
//! 校验结构（错误带文件行号），再解析、布局、按宽度渲染。
//!
//! 选项：`--render` 打印纯文本预览，`--ansi` 打印彩色预览，`--width N` 预览宽度，`--quiet` 只打印问题。
//!
//! 外部文件：```` ```chart file=charts/a.json ```` 与 `"data": {"type": "fetch", "value": "data/a.csv"}`
//! 与 gsdv 预览相同地解析（相对 Markdown / spec 文件，限制在最近的 git 仓库或 Markdown 所在目录内），
//! 检查的是合成后的 spec。单独给出的 `.json5` / `.js` spec 文件按对象字面量读取。

#[path = "support/specs.rs"]
mod specs;

use std::io::Read;

struct Options {
    render: bool,
    ansi: bool,
    quiet: bool,
    strict: bool,
    width: u16,
    files: Vec<String>,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options {
        render: false,
        ansi: false,
        quiet: false,
        strict: false,
        width: 80,
        files: Vec::new(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--render" => o.render = true,
            "--ansi" => {
                o.render = true;
                o.ansi = true;
            }
            "--quiet" | "-q" => o.quiet = true,
            // 警告（例如 encode 里像是拼错的字段名）也算失败：agent 自检时用。
            "--strict" => o.strict = true,
            "--width" => {
                let v = args.next().ok_or("--width 需要一个数字")?;
                o.width = v.parse().map_err(|_| format!("--width 不是数字：{v}"))?;
            }
            "-h" | "--help" => {
                return Err(
                    "用法：validate [--strict] [--render|--ansi] [--width N] [--quiet] <file.md|spec.json|->..."
                        .into(),
                );
            }
            _ => o.files.push(a),
        }
    }
    if o.files.is_empty() {
        return Err(
            "用法：validate [--strict] [--render|--ansi] [--width N] [--quiet] <file.md|spec.json|->..."
                .into(),
        );
    }
    Ok(o)
}

/// 一个待检查的 spec：显示名、内容第一行在文件里的行号、源码。
struct Item {
    label: String,
    line: usize,
    source: String,
    /// 围栏 info（`file=`）。
    info: String,
    /// 解析外部文件的起点（标准输入没有）。
    origin: Option<termchart::source::Origin>,
}

fn items_of(file: &str) -> Result<Vec<Item>, String> {
    let text = if file == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| format!("读取标准输入：{e}"))?;
        s
    } else {
        std::fs::read_to_string(file).map_err(|e| format!("{file}: 读取失败：{e}"))?
    };
    let markdown = file.ends_with(".md") || file.ends_with(".markdown") || {
        // 标准输入：不是以 { 开头就按 Markdown 处理。
        file == "-" && !text.trim_start().starts_with('{')
    };
    let origin =
        (file != "-").then(|| termchart::source::Origin::for_cli(std::path::Path::new(file)));
    if !markdown {
        // `.json5` / `.js` spec 文件：当作引用它自己的 `file=` 块读取（对象字面量，fetch 相对它）。
        let literal = [".json5", ".js", ".mjs", ".cjs"]
            .iter()
            .any(|ext| file.ends_with(ext));
        let name = std::path::Path::new(file)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (info, source) = if literal {
            (format!("chart file=\"{name}\""), String::new())
        } else {
            ("chart".to_string(), text)
        };
        return Ok(vec![Item {
            label: file.to_string(),
            line: 1,
            source,
            info,
            origin,
        }]);
    }
    Ok(specs::chart_blocks(&text)
        .into_iter()
        .enumerate()
        .map(|(i, b)| Item {
            label: format!("{file}:{} (chart #{})", b.line, i + 1),
            line: b.line,
            source: b.source,
            info: b.info,
            origin: origin.clone(),
        })
        .collect())
}

fn main() {
    let options = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let validator = specs::validator();
    let (mut checked, mut failed, mut warned) = (0, 0, 0);
    for file in &options.files {
        let items = match items_of(file) {
            Ok(items) => items,
            Err(e) => {
                println!("✗ {e}");
                failed += 1;
                continue;
            }
        };
        // ```mermaid 块交给 termdiagram 检查（解析 → 布局 → 按宽度渲染）；`file=` 按 chart 的引用规则读文件。
        let mermaid = if file.ends_with(".md") {
            let origin = termchart::source::Origin::for_cli(std::path::Path::new(file));
            std::fs::read_to_string(file)
                .map(|t| {
                    let preview = if options.ansi {
                        2
                    } else {
                        options.render as u8
                    };
                    mermaid::validate::check_markdown_with(
                        &t,
                        options.width as usize,
                        preview,
                        |block| {
                            let name = termchart::source::fence_attrs(&block.info).file?;
                            let resolved = termchart::source::resolve_file_block(
                                &block.source,
                                &block.info,
                                Some(&origin),
                            )?;
                            Some(
                                resolved
                                    .result
                                    .map(|source| mermaid::validate::External { name, source }),
                            )
                        },
                    )
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        // ```g6 块：JSON Schema（`g6::validate::SCHEMA`，错误带块内位置）+ g6 检查（解析 → 布局 → 终端渲染）。
        let g6_blocks = if file.ends_with(".md") {
            std::fs::read_to_string(file)
                .map(|t| check_g6(file, &t, &options))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if items.is_empty() && mermaid.is_empty() && g6_blocks.is_empty() && !options.quiet {
            println!("- {file}: 没有 ```chart 块");
        }
        for (label, report, schema) in &g6_blocks {
            checked += 1;
            if let Some(e) = &report.error {
                failed += 1;
                println!("✗ {label}\n    {e}");
            } else if !schema.is_empty() || !report.issues.is_empty() {
                failed += 1;
                println!("✗ {label}");
                let problems = schema.iter().chain(report.issues.iter().take(5));
                for p in problems.chain(report.warnings.iter()) {
                    println!("    {p}");
                }
            } else if !report.warnings.is_empty() {
                warned += 1;
                println!("! {label}");
                for w in &report.warnings {
                    println!("    {w}");
                }
            } else if !options.quiet {
                println!("✓ {label}");
            }
            if let Some(p) = &report.preview {
                print!("{p}");
            }
        }
        for r in &mermaid {
            checked += 1;
            let label = format!("{file}:{} (mermaid {})", r.line, r.kind);
            if let Some(e) = &r.error {
                failed += 1;
                println!("✗ {label}\n    {e}");
            } else if !r.issues.is_empty() {
                failed += 1;
                println!("✗ {label}: 布局自检失败（termdiagram 的 bug）");
                for i in r.issues.iter().take(5) {
                    println!("    {i}");
                }
            } else if !r.warnings.is_empty() {
                warned += 1;
                println!("! {label}");
                for w in &r.warnings {
                    println!("    {w}");
                }
            } else if !options.quiet {
                println!("✓ {label}");
            }
            if let Some(p) = &r.preview {
                print!("{p}");
            }
        }
        for item in items {
            checked += 1;
            match check(&item, &validator, &options) {
                Outcome::Ok(summary, preview) => {
                    if !options.quiet {
                        println!("✓ {}: {summary}", item.label);
                    }
                    if let Some(p) = preview {
                        print!("{p}");
                    }
                }
                Outcome::Warn(message, preview) => {
                    warned += 1;
                    println!("! {}: {message}", item.label);
                    if let Some(p) = preview {
                        print!("{p}");
                    }
                }
                Outcome::Fail(problems) => {
                    failed += 1;
                    println!("✗ {}", item.label);
                    for p in problems {
                        println!("    {p}");
                    }
                }
            }
        }
    }
    if !options.quiet || failed > 0 || warned > 0 {
        println!("{checked} 个 spec：{failed} 个错误，{warned} 个警告");
    }
    if failed > 0 || (options.strict && warned > 0) {
        std::process::exit(1);
    }
}

/// 检查 Markdown 里的 ```g6 块：每块（`file=` 按 chart 的引用规则读）先按 JSON Schema 校验（位置换算成文件行号），
/// 再交给 `g6::validate::check_source`。返回（标签, g6 报告, schema 问题）。
///
/// 示例：块里 `"layout": {"type": "forcee"}` -> schema 问题 `line 7:13 · $.layout.type: …`。
fn check_g6(
    file: &str,
    text: &str,
    options: &Options,
) -> Vec<(String, g6::validate::BlockReport, Vec<String>)> {
    let origin = termchart::source::Origin::for_cli(std::path::Path::new(file));
    let preview = if options.ansi {
        2
    } else {
        options.render as u8
    };
    let schema: serde_json::Value =
        serde_json::from_str(g6::validate::SCHEMA).expect("g6 schema 是合法 JSON");
    let validator = jsonschema::validator_for(&schema).expect("g6 schema 能编译");
    g6::validate::g6_blocks(text)
        .into_iter()
        .map(|b| {
            let label = format!("{file}:{} (g6)", b.line);
            let resolved = termchart::source::resolve_file_block(&b.source, &b.info, Some(&origin));
            let (source, fence, name) = match resolved {
                None => (b.source.clone(), b.line, None),
                Some(r) => match r.result {
                    Ok(src) => (src, 0, termchart::source::fence_attrs(&b.info).file),
                    Err(e) => {
                        let mut report = g6::validate::check_source("", b.line, 1, 0);
                        report.error = Some(e);
                        return (label, report, Vec::new());
                    }
                },
            };
            let mut report =
                g6::validate::check_source(&source, fence, options.width as usize, preview);
            report.line = b.line;
            let prefix = |s: String| match &name {
                Some(n) => format!("{n}: {s}"),
                None => s,
            };
            let problems: Vec<String> = match serde_json::from_str::<serde_json::Value>(&source) {
                Ok(value) => validator
                    .iter_errors(&value)
                    .map(|e| {
                        let pointer = e.instance_path().to_string();
                        let at = g6::locate::locate(&source, &pointer)
                            .map(|(l, c)| format!("line {}:{c} · ", l + fence))
                            .unwrap_or_default();
                        let mut message = e.to_string();
                        if message.chars().count() > 240 {
                            message = format!("{}…", message.chars().take(240).collect::<String>());
                        }
                        prefix(format!("{at}{}: {message}", specs::json_path(&pointer)))
                    })
                    .collect(),
                Err(_) => Vec::new(),
            };
            if let Some(e) = report.error.take() {
                report.error = Some(prefix(e));
            }
            report.warnings = report.warnings.into_iter().map(prefix).collect();
            (label, report, problems)
        })
        .collect()
}

enum Outcome {
    Ok(String, Option<String>),
    Warn(String, Option<String>),
    Fail(Vec<String>),
}

fn check(item: &Item, validator: &jsonschema::Validator, options: &Options) -> Outcome {
    let attrs = termchart::source::fence_attrs(&item.info);
    let body_ok = item.source.trim().is_empty()
        || serde_json::from_str::<serde_json::Value>(&item.source).is_ok();
    // 先报块内容自己的 JSON 语法错误（行号换算成文件行号），再解析外部文件。
    let resolved = if body_ok && termchart::source::references_files(&item.source, &attrs) {
        match termchart::source::resolve(&item.source, &attrs, item.origin.as_ref()).result {
            Ok(spec) => spec,
            Err(e) => return Outcome::Fail(vec![e]),
        }
    } else {
        item.source.clone()
    };
    let source = &resolved;
    let value: serde_json::Value = match serde_json::from_str(source) {
        Ok(v) => v,
        Err(e) => {
            return Outcome::Fail(vec![format!(
                "JSON 语法错误（文件第 {} 行第 {} 列）：{e}",
                item.line + e.line().saturating_sub(1),
                e.column()
            )]);
        }
    };
    let mut problems: Vec<String> = Vec::new();
    // termchart 自己的检查信息更具体（改法、可用字段），放在前面。
    let (width, height) = specs::gsdv_size(&value, options.width);
    let rendered = match specs::render(source, width, height) {
        Ok(r) => Some(r),
        Err(e) => {
            problems.push(format!("termchart: {e}"));
            None
        }
    };
    problems.extend(
        specs::schema_errors(validator, &value)
            .into_iter()
            .map(|e| format!("schema: {e}")),
    );
    if !problems.is_empty() {
        return Outcome::Fail(problems);
    }
    let Some(r) = rendered else {
        return Outcome::Fail(problems);
    };
    let preview = options.render.then(|| {
        let text = if options.ansi { &r.ansi } else { &r.plain };
        let mut out = String::new();
        for line in text.lines() {
            out.push_str("    ");
            out.push_str(line.trim_end());
            out.push('\n');
        }
        if options.ansi {
            out.push_str("\x1b[0m");
        }
        out
    });
    let kind = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("view");
    if !r.warnings.is_empty() {
        return Outcome::Warn(format!("{kind}：{}", r.warnings.join("；")), preview);
    }
    if r.elements == 0 {
        return Outcome::Warn(
            format!(
                "{kind}：渲染出 0 个图元（数据为空？filter 全部过滤掉了？字段值都不是数字？），{width}×{height}"
            ),
            preview,
        );
    }
    Outcome::Ok(
        format!("{kind}，{} 个图元，{width}×{height}", r.elements),
        preview,
    )
}
