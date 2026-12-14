//! `gsdv-typst`：gsdv 的 Typst 侧车进程。gsdv 在第一个 ```` ```typst ```` 块出现时启动它，在 stdin / stdout 上
//! 按 `typst-protocol` 对话（握手，然后一问一答），空闲或超时时关掉 / 杀掉它。gsdv 本身不链接 Typst。
//!
//! 只有 [`serve`](serve::serve) 一个入口：没有命令行参数，没有文件、网络与系统字体访问（`world`）。

mod compile;
mod render;
mod serve;
mod world;

use std::io::{self, BufReader, BufWriter};

/// 对话线程的栈：深层嵌套的内容在 Typst 里递归排版（Windows 主线程默认只有 1 MB）。
const SERVE_STACK: usize = 16 << 20;

/// 在大栈线程上对话到 stdin 关闭；协议错误或 IO 错误时退出码 1。
/// 示例：`gsdv-typst < requests > responses`（gsdv 用管道驱动它）。
fn main() {
    let served = std::thread::Builder::new()
        .name("gsdv-typst".to_string())
        .stack_size(SERVE_STACK)
        .spawn(|| {
            let mut input = BufReader::new(io::stdin().lock());
            let mut output = BufWriter::new(io::stdout().lock());
            serve::serve(&mut input, &mut output)
        })
        .expect("spawn the serve thread")
        .join();
    match served {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            eprintln!("gsdv-typst: {error}");
            std::process::exit(1);
        }
        Err(_) => std::process::exit(1),
    }
}
