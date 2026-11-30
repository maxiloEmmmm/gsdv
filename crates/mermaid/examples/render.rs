//! 渲染 mermaid 源码（.mmd 文件，或 Markdown 里的每个 ```` ```mermaid ```` 块）到终端。
//!
//! ```sh
//! cargo run -q -p termdiagram --example render -- diagram.mmd            # 按终端宽度
//! cargo run -q -p termdiagram --example render -- diagram.mmd --width 60 # 指定宽度
//! cargo run -q -p termdiagram --example render -- doc.md --plain         # 不带颜色
//! cat a.mmd | cargo run -q -p termdiagram --example render -- -
//! ```

use std::io::Read;

fn main() {
    let mut width: usize = std::env::var("COLUMNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let mut plain = false;
    let mut dump = false;
    let mut warnings = true;
    let mut files = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--width" | "-w" => {
                width = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--width 需要数字")
            }
            "--plain" => plain = true,
            "--dump" => dump = true,
            "--quiet" | "-q" => warnings = false,
            _ => files.push(a),
        }
    }
    if files.is_empty() {
        eprintln!("用法: render <file.mmd|file.md|-> [--width N] [--plain] [--quiet]");
        std::process::exit(2);
    }
    let mut failed = false;
    for file in files {
        let text = if file == "-" {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).expect("读标准输入");
            s
        } else {
            std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("读 {file}: {e}"))
        };
        let sources: Vec<(String, String)> = if file.ends_with(".md") {
            mermaid::markdown::mermaid_blocks(&text)
                .into_iter()
                .map(|b| (format!("{file}:{}", b.line), b.source))
                .collect()
        } else {
            vec![(file.clone(), text)]
        };
        for (label, src) in sources {
            match mermaid::parse(&src).map(diagram::term::TermDiagram::new) {
                Ok(mut d) => {
                    if warnings {
                        for w in d.warnings() {
                            eprintln!("{label}: {w}");
                        }
                    }
                    match d.render(width) {
                        Ok(r) => {
                            if !r.fits {
                                eprintln!(
                                    "{label}: needs {} columns (asked for {width})",
                                    r.needed_width
                                );
                            }
                            let attempt = r.attempt;
                            if dump {
                                // 打印几何 IR（调试用）。
                                let r = r.clone();
                                if let Ok(g) = d.geometry(attempt) {
                                    println!("size {}x{}", g.width, g.height);
                                    for p in &g.prims {
                                        println!("{p:?}");
                                    }
                                }
                                print!("{}", r.grid.to_plain());
                                continue;
                            }
                            if plain {
                                print!("{}", r.grid.to_plain());
                            } else {
                                print!("{}", r.grid.to_ansi());
                            }
                        }
                        Err(e) => {
                            failed = true;
                            eprintln!("{label}: {e}");
                        }
                    }
                }
                Err(e) => {
                    failed = true;
                    eprintln!("{label}: {e}");
                }
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
}
