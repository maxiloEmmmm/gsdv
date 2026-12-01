//! 批量渲染一个或多个目录里的 .mmd 文件：每个文件按几个宽度渲染成文本 / ANSI 快照，
//! 统计解析成功 / 警告 / 错误 / panic，并对布局结果跑自检（框重叠、子图包含、边接边框）。
//!
//! ```sh
//! cd crates/mermaid && cargo run --release --example gallery -- ~/.cache/gsdv-work/mermaid/corpus/flowchart ~/.cache/gsdv-work/mermaid/corpus/sequence \
//!     --out ~/.cache/gsdv-work/mermaid/gallery --widths 100,60
//! ```
//!
//! 报告写到 `<out>/report.txt`；快照写到 `<out>/<目录名>/<文件名>.w<宽度>.{txt,ansi}`。

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use diagram::term::TermDiagram;
use diagram::{Diagram, check};

/// 把错误 / 警告消息归类：反引号里的内容与数字换成占位符。
fn class_of(msg: &str) -> String {
    let mut out = String::new();
    let mut in_tick = false;
    for c in msg.chars() {
        if c == '`' {
            if !in_tick {
                out.push_str("`…`");
            }
            in_tick = !in_tick;
            continue;
        }
        if in_tick {
            continue;
        }
        if c.is_ascii_digit() {
            if !out.ends_with('N') {
                out.push('N');
            }
            continue;
        }
        out.push(c);
    }
    out.split(" (hint").next().unwrap_or("").trim().to_string()
}

fn message(d: &diagram::diag::Diagnostic) -> String {
    d.message.clone()
}

fn main() {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut out = PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join(".cache/gsdv-work/mermaid/gallery");
    let mut widths = vec![100usize, 60];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = PathBuf::from(args.next().expect("--out 需要目录")),
            "--widths" => {
                widths = args
                    .next()
                    .expect("--widths 需要列表")
                    .split(',')
                    .map(|w| w.parse().expect("宽度是数字"))
                    .collect()
            }
            _ => dirs.push(PathBuf::from(a)),
        }
    }
    std::panic::set_hook(Box::new(|_| {}));
    let mut report = String::new();
    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    let mut error_classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut warning_classes: BTreeMap<String, usize> = BTreeMap::new();
    let mut issues: Vec<String> = Vec::new();
    let mut not_fit: Vec<String> = Vec::new();
    let mut slowest: Vec<(f64, String)> = Vec::new();
    for dir in &dirs {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("corpus");
        let sub = out.join(name);
        std::fs::create_dir_all(&sub).expect("建输出目录");
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("读目录")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "mmd"))
            .collect();
        files.sort();
        for file in files {
            let id = format!("{name}/{}", file.file_name().unwrap().to_string_lossy());
            let src = std::fs::read_to_string(&file).unwrap_or_default();
            *totals.entry("files").or_default() += 1;
            let t0 = Instant::now();
            let result = catch_unwind(AssertUnwindSafe(|| run(&src, &widths, &sub, &file)));
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            slowest.push((ms, id.clone()));
            match result {
                Err(_) => {
                    *totals.entry("panic").or_default() += 1;
                    issues.push(format!("{id}: PANIC"));
                }
                Ok(Err(e)) => {
                    *totals.entry("error").or_default() += 1;
                    error_classes
                        .entry(class_of(&e))
                        .or_default()
                        .push(format!("{id}: {e}"));
                }
                Ok(Ok(r)) => {
                    if r.warnings.is_empty() {
                        *totals.entry("ok").or_default() += 1;
                    } else {
                        *totals.entry("ok_with_warnings").or_default() += 1;
                    }
                    for w in &r.warnings {
                        *warning_classes.entry(class_of(w)).or_default() += 1;
                    }
                    for i in r.issues {
                        issues.push(format!("{id}: {i}"));
                    }
                    for (w, need) in r.too_wide {
                        not_fit.push(format!("{id}: width {w} needs {need}"));
                    }
                }
            }
        }
    }
    report.push_str("# termdiagram gallery report\n\n## totals\n");
    for (k, v) in &totals {
        report.push_str(&format!("- {k}: {v}\n"));
    }
    report.push_str(&format!(
        "\n## errors by class ({})\n",
        error_classes.values().map(Vec::len).sum::<usize>()
    ));
    for (k, v) in &error_classes {
        report.push_str(&format!("- [{}] {k}\n", v.len()));
        for e in v.iter().take(3) {
            report.push_str(&format!("    - {e}\n"));
        }
    }
    report.push_str("\n## warnings by class\n");
    let mut wc: Vec<_> = warning_classes.into_iter().collect();
    wc.sort_by_key(|w| std::cmp::Reverse(w.1));
    for (k, v) in &wc {
        report.push_str(&format!("- [{v}] {k}\n"));
    }
    report.push_str(&format!("\n## layout check issues ({})\n", issues.len()));
    for i in issues.iter().take(200) {
        report.push_str(&format!("- {i}\n"));
    }
    report.push_str(&format!("\n## did not fit ({})\n", not_fit.len()));
    for i in not_fit.iter().take(100) {
        report.push_str(&format!("- {i}\n"));
    }
    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    report.push_str("\n## slowest (parse + all widths, ms)\n");
    for (ms, id) in slowest.iter().take(5) {
        report.push_str(&format!("- {ms:.1} {id}\n"));
    }
    std::fs::create_dir_all(&out).expect("建输出目录");
    std::fs::write(out.join("report.txt"), &report).expect("写报告");
    let summary: Vec<String> = totals.iter().map(|(k, v)| format!("{k}={v}")).collect();
    println!(
        "{} | errors classes={} issues={} not_fit={}",
        summary.join(" "),
        error_classes.len(),
        issues.len(),
        not_fit.len()
    );
}

struct RunResult {
    warnings: Vec<String>,
    issues: Vec<String>,
    too_wide: Vec<(usize, usize)>,
}

fn run(src: &str, widths: &[usize], out: &Path, file: &Path) -> Result<RunResult, String> {
    let mut d = mermaid::parse(src)
        .map(TermDiagram::new)
        .map_err(|e| e.to_string())?;
    let warnings: Vec<String> = d.warnings().iter().map(message).collect();
    let mut issues = Vec::new();
    let mut too_wide = Vec::new();
    let stem = file.file_stem().unwrap().to_string_lossy().to_string();
    for &w in widths {
        let (grid, attempt, fits, needed) = {
            let r = d.render(w).map_err(|e| e.to_string())?;
            (r.grid.clone(), r.attempt, r.fits, r.needed_width)
        };
        if !fits {
            too_wide.push((w, needed));
        }
        let geom = d.geometry(attempt).map_err(|e| e.to_string())?.clone();
        let mut found = match &d.parsed().diagram {
            Diagram::Flowchart(f) => check::flowchart_issues(f, &geom),
            Diagram::Sequence(s) => {
                let mut v = check::geometry_issues(&geom);
                v.extend(diagram::sequence::check_layout(s, &geom));
                v
            }
            Diagram::Network(_) => check::geometry_issues(&geom),
        };
        found.extend(check::grid_issues(&geom));
        for i in found.into_iter().take(5) {
            issues.push(format!("w{w}: {i}"));
        }
        std::fs::write(out.join(format!("{stem}.w{w}.txt")), grid.to_plain()).ok();
        std::fs::write(out.join(format!("{stem}.w{w}.ansi")), grid.to_ansi()).ok();
    }
    Ok(RunResult {
        warnings,
        issues,
        too_wide,
    })
}
