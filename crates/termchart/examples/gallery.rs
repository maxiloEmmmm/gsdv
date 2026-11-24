//! 批量渲染一个目录里的 JSON spec（G2 官方示例验收）：
//! `cargo run --release -p termchart --example gallery -- <spec 目录> <输出目录> [宽] [高]`
//!
//! 每个 spec 输出 `<名字>.txt`（纯文本）与 `<名字>.ansi`（带颜色），并生成 `report.md`：
//! 成功 / 空图 / spec 错误 / 崩溃，以及错误原因统计。

use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;
use termchart::{Chart, ChartState, color::ColorDepth};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.first().expect("spec 目录");
    let out = args.get(1).expect("输出目录");
    let w: u16 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let h: u16 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(30);
    fs::create_dir_all(out).expect("创建输出目录");
    std::panic::set_hook(Box::new(|_| {}));
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("读取目录")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    entries.sort();
    let mut rows = Vec::new();
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    let (mut ok, mut components, mut empty, mut error, mut panic) = (0, 0, 0, 0, 0);
    for path in &entries {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let text = fs::read_to_string(path).unwrap_or_default();
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(
            || -> Result<(String, String, usize), String> {
                let mut chart = Chart::from_json(&text).map_err(|e| e.to_string())?;
                chart.render(w, h, &ChartState::default(), Instant::now());
                // 图片由宿主加载（库不做 IO）：本地文件直接读，远程 URL 从
                // `TERMCHART_IMAGE_CACHE` 目录找（文件名是把 URL 的非字母数字换成 `_`）。
                let sources = chart.image_sources();
                for src in &sources {
                    let cached = std::env::var("TERMCHART_IMAGE_CACHE").ok().map(|dir| {
                        let name: String = src
                            .chars()
                            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                            .collect();
                        format!("{dir}/{name}")
                    });
                    let bytes = termchart::image::read_local(src)
                        .ok()
                        .or_else(|| cached.and_then(|f| fs::read(f).ok()));
                    if let Some(bytes) = bytes {
                        let _ = chart.provide_image(src, bytes);
                    }
                }
                let raster = chart.render(w, h, &ChartState::default(), Instant::now());
                let plain = raster.to_plain();
                let ansi = raster.to_ansi(ColorDepth::TrueColor);
                let n = chart.plan().map_or(0, |p| p.elements.len());
                Ok((plain, ansi, n))
            },
        ));
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let status = match result {
            Ok(Ok((plain, ansi, n))) => {
                fs::write(format!("{out}/{name}.txt"), &plain).ok();
                fs::write(format!("{out}/{name}.ansi"), &ansi).ok();
                // 没有图元时看画面上有没有东西：单独的坐标轴 / 图例组件、只有视图底色的空数据图
                // 算"只有组件"，什么都没画才是空图。
                let ink =
                    !plain.trim().is_empty() || ansi.contains(";48;") || ansi.contains("[48;");
                if n == 0 && ink {
                    components += 1;
                    "components".to_string()
                } else if n == 0 {
                    empty += 1;
                    "empty".to_string()
                } else {
                    ok += 1;
                    format!("ok ({n})")
                }
            }
            Ok(Err(e)) => {
                error += 1;
                // 原因归类：去掉路径，只留说明的前半段。
                let reason = e
                    .split_once(": ")
                    .map_or(e.as_str(), |(_, m)| m)
                    .chars()
                    .take(60)
                    .collect::<String>();
                *reasons.entry(reason).or_default() += 1;
                fs::write(format!("{out}/{name}.err"), &e).ok();
                format!("error: {}", e.chars().take(120).collect::<String>())
            }
            Err(p) => {
                panic += 1;
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                *reasons
                    .entry(format!(
                        "panic: {}",
                        msg.chars().take(50).collect::<String>()
                    ))
                    .or_default() += 1;
                format!("panic: {msg}")
            }
        };
        rows.push(format!("| {name} | {status} | {ms:.1} |"));
    }
    let mut report = format!(
        "# G2 示例渲染报告\n\n共 {} 个：成功 {ok}，只有组件 {components}，空图 {empty}，spec 错误 {error}，崩溃 {panic}。画布 {w}×{h}。\n\n## 错误原因\n\n| 原因 | 数量 |\n|---|---|\n",
        entries.len()
    );
    let mut sorted: Vec<_> = reasons.into_iter().collect();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.1));
    for (r, n) in sorted {
        report.push_str(&format!("| {} | {n} |\n", r.replace('|', "\\|")));
    }
    report.push_str("\n## 明细\n\n| 示例 | 结果 | 耗时 ms |\n|---|---|---|\n");
    report.push_str(&rows.join("\n"));
    report.push('\n');
    fs::write(format!("{out}/report.md"), &report).expect("写报告");
    println!(
        "共 {}：成功 {ok}，只有组件 {components}，空图 {empty}，错误 {error}，崩溃 {panic}",
        entries.len()
    );
}
