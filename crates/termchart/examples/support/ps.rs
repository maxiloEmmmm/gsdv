//! 进程 CPU 快照（使用者代码示例）：解析 `ps -A -o %cpu= -o comm=` 的输出，按进程名汇总。

/// 解析 ps 输出：每行 `<cpu> <命令路径>`，命令取文件名。
pub fn parse(output: &str) -> Vec<(String, f64)> {
    let mut by_name: Vec<(String, f64)> = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some((cpu, cmd)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(cpu) = cpu.trim().replace(',', ".").parse::<f64>() else {
            continue;
        };
        let name = cmd
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(cmd)
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        match by_name.iter_mut().find(|(n, _)| *n == name) {
            Some((_, c)) => *c += cpu,
            None => by_name.push((name, cpu)),
        }
    }
    by_name
}

/// 模拟一组进程（`--demo` 与测试用）：第 `tick` 次采样，排名会变化。
pub fn demo(tick: u32) -> Vec<(String, f64)> {
    let names = [
        "kernel_task",
        "WindowServer",
        "cargo",
        "rustc",
        "rust-analyzer",
        "node",
        "chrome",
        "Safari",
        "mds_stores",
        "Finder",
        "iTerm2",
        "gsdv",
        "postgres",
        "redis-server",
        "nginx",
        "dockerd",
        "python3",
        "java",
        "zsh",
        "Spotlight",
        "bluetoothd",
        "coreaudiod",
        "syslogd",
        "launchd",
        "sshd",
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let phase = f64::from(tick) * 0.4 + i as f64 * 1.7;
            let cpu = (40.0 / (1.0 + i as f64 * 0.35)) * (1.0 + 0.6 * phase.sin()) + (i % 3) as f64;
            (n.to_string(), (cpu * 10.0).round() / 10.0)
        })
        .collect()
}
