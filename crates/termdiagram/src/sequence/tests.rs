use super::*;
use crate::TermDiagram;

fn parse_ok(src: &str) -> (Sequence, Vec<Diagnostic>) {
    let parsed = crate::parse(src).unwrap_or_else(|e| panic!("{e}"));
    match parsed.diagram {
        crate::Diagram::Sequence(s) => (s, parsed.warnings),
        _ => panic!("not a sequence diagram"),
    }
}

fn plain(src: &str, width: usize) -> String {
    let mut d = TermDiagram::new(src).unwrap_or_else(|e| panic!("{e}"));
    let r = d.render(width).unwrap();
    r.grid.to_plain()
}

#[test]
fn smoke_renders() {
    let src = "sequenceDiagram\n  Alice->>Bob: Hello Bob\n  Bob-->>Alice: Hi";
    let (s, w) = parse_ok(src);
    assert_eq!(s.participants.len(), 2);
    assert!(w.is_empty(), "{w:?}");
    println!("{}", plain(src, 80));
}

/// 语料驱动：`SEQ_CORPUS=/tmp/mermaid-corpus/sequence cargo test -p termdiagram corpus -- --ignored --nocapture`。
#[test]
#[ignore]
fn corpus() {
    use crate::metrics::{CellMetrics, PixelMetrics};
    let Ok(dir) = std::env::var("SEQ_CORPUS") else {
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "mmd"))
        .collect();
    files.sort();
    let (mut ok, mut warned, mut failed, mut bad_layout) = (0, 0, 0, 0);
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        let res = std::panic::catch_unwind(|| {
            let parsed = crate::parse(&src)?;
            let mut issues = Vec::new();
            if let crate::Diagram::Sequence(seq) = &parsed.diagram {
                let opts = crate::LayoutOptions::default();
                for m in [
                    &CellMetrics::comfortable() as &dyn crate::metrics::Metrics,
                    &CellMetrics::compact(),
                    &PixelMetrics::new(14.0),
                ] {
                    let g = layout(seq, m, &opts)?;
                    issues.extend(check_layout(seq, &g));
                }
            }
            let mut d = TermDiagram::new(&src)?;
            d.render(100)?;
            d.render(60)?;
            Ok::<_, Error>((parsed.warnings, issues))
        });
        match res {
            Err(_) => panic!("{name}: panic"),
            Ok(Err(e)) => {
                failed += 1;
                println!("ERR {name}: {e}");
            }
            Ok(Ok((w, issues))) => {
                if w.is_empty() {
                    ok += 1;
                } else {
                    warned += 1;
                    for d in &w {
                        let key: String = d.message.chars().take(50).collect();
                        *kinds.entry(key).or_default() += 1;
                        if std::env::var("SEQ_VERBOSE").is_ok() {
                            println!("WARN {name}: {d}");
                        }
                    }
                }
                if !issues.is_empty() {
                    bad_layout += 1;
                    println!("LAYOUT {name}: {} (+{})", issues[0], issues.len() - 1);
                }
            }
        }
    }
    for (k, v) in &kinds {
        println!("{v:4} × {k}");
    }
    println!(
        "files {} ok {ok} warnings {warned} errors {failed} layout-issues {bad_layout}",
        files.len()
    );
}
