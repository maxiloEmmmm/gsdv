//! 检查 Markdown 里的 ```` ```mermaid ```` 块，或单独的 .mmd 文件。
//!
//! ```sh
//! cargo run -q -p termdiagram --example validate -- docs/plan.md            # 检查每个 mermaid 块
//! cargo run -q -p termdiagram --example validate -- --strict a.md --render  # 警告也算失败，打印预览
//! cargo run -q -p termdiagram --example validate -- flow.mmd --width 60
//! ```
//!
//! 退出码：有错误（或 `--strict` 下有警告）时为 1。termchart 的 `validate` 示例也会检查 mermaid 块。

use termdiagram::validate::{BlockReport, check_markdown, check_source};

fn main() {
    let mut strict = false;
    let mut preview = 0u8;
    let mut width = 80usize;
    let mut quiet = false;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--strict" => strict = true,
            "--render" => preview = preview.max(1),
            "--ansi" => preview = 2,
            "--quiet" | "-q" => quiet = true,
            "--width" => {
                width = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
                    eprintln!("--width 需要一个数字");
                    std::process::exit(2)
                })
            }
            _ => files.push(a),
        }
    }
    if files.is_empty() {
        eprintln!(
            "用法：validate [--strict] [--render|--ansi] [--width N] [--quiet] <file.md|file.mmd>..."
        );
        std::process::exit(2);
    }
    let (mut checked, mut failed, mut warned) = (0, 0, 0);
    for file in &files {
        let text = match std::fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) => {
                println!("✗ {file}: {e}");
                failed += 1;
                continue;
            }
        };
        let reports: Vec<BlockReport> = if file.ends_with(".md") {
            check_markdown(&text, width, preview)
        } else {
            vec![check_source(&text, 0, width, preview)]
        };
        if reports.is_empty() && !quiet {
            println!("- {file}: 没有 ```mermaid 块");
        }
        for r in reports {
            checked += 1;
            let (st, w) = print_report(file, &r, quiet);
            failed += st as usize;
            warned += w as usize;
        }
    }
    if !quiet || failed > 0 || warned > 0 {
        println!("{checked} 个 mermaid 图：{failed} 个错误，{warned} 个警告");
    }
    if failed > 0 || (strict && warned > 0) {
        std::process::exit(1);
    }
}

/// 打印一个块的结果，返回 (是否失败, 是否有警告)。
fn print_report(file: &str, r: &BlockReport, quiet: bool) -> (bool, bool) {
    let label = if r.line > 0 {
        format!("{file}:{} (mermaid)", r.line)
    } else {
        file.to_string()
    };
    if let Some(e) = &r.error {
        println!("✗ {label}\n    {e}");
        return (true, false);
    }
    if !r.issues.is_empty() {
        println!("✗ {label}: layout self-check failed (termdiagram bug)");
        for i in r.issues.iter().take(5) {
            println!("    {i}");
        }
        return (true, false);
    }
    let fit = if r.fits {
        String::new()
    } else {
        format!(", needs {} columns", r.needed_width)
    };
    if r.warnings.is_empty() {
        if !quiet {
            println!("✓ {label}: {}{fit}", r.kind);
        }
    } else {
        println!("! {label}: {}{fit}", r.kind);
        for w in &r.warnings {
            println!("    {w}");
        }
    }
    if let Some(p) = &r.preview {
        print!("{p}");
    }
    (false, !r.warnings.is_empty())
}
