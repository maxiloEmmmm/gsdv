//! 把一个 G6 options JSON 画成终端文字（字符格），用来手动查看与调试：
//!
//! ```sh
//! cd crates/g6 && cargo run --example render -- path/to/options.json [列数=100] [--ansi]
//! ```
//!
//! 输出：警告（stderr）、字符格（stdout；`--ansi` 带颜色）。

use diagram::term::TermDiagram;

/// 入口。示例：`render a.json 60` -> 60 列以内的排版（放不下时是最舒展的一档，宿主横向浏览）。
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: render <options.json> [width] [--ansi]");
        std::process::exit(2);
    };
    let width: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let ansi = args.iter().any(|a| a == "--ansi");
    let src = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let parsed = match g6::parse(&src) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {}", e.diagnostic().message);
            std::process::exit(1);
        }
    };
    for w in &parsed.warnings {
        eprintln!("warning: {}", w.message);
    }
    let mut d = TermDiagram::new(parsed);
    match d.render(width) {
        Ok(r) => {
            eprintln!(
                "attempt {} fits {} needed {} cols",
                r.attempt, r.fits, r.needed_width
            );
            if ansi {
                print!("{}", r.grid.to_ansi());
            } else {
                print!("{}", r.grid.to_plain());
            }
        }
        Err(e) => eprintln!("layout error: {}", e.diagnostic().message),
    }
}
