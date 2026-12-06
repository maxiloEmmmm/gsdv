//! 帧时间诊断（只在 `GSDV_FRAME_STATS=<文件路径>` 时启用）。
//!
//! 用于对比渲染后端的非图表 UI 帧时间：每帧记录 eframe 报告的上一帧 CPU 时间
//! （`Frame::info().cpu_usage`，已扣除 vsync / present 等待），减去 uiloop 帧闸门的等待，
//! 得到"这一帧真正干活的时间"；再减去 `logic` + `ui` 本身，得到 tessellate + 渲染器的时间。
//! 每 2 秒向文件追加一行汇总。启用时每帧请求重绘，让帧连续产生（仅测量用）。

use eframe::egui;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const FRAME_STATS_ENV: &str = "GSDV_FRAME_STATS";
const WINDOW: Duration = Duration::from_secs(2);

static PROCESS_START: OnceLock<Instant> = OnceLock::new();

/// 记录进程启动时刻；`run()` 一开始调用，用来报告启动到首帧的耗时。
pub(crate) fn mark_process_start() {
    let _ = PROCESS_START.get_or_init(Instant::now);
}

/// 帧时间诊断状态。
#[derive(Default)]
pub(crate) struct FrameStats {
    /// 输出文件；`None` 表示未启用。
    path: Option<PathBuf>,
    /// 当前窗口的开始时间。
    window_started_at: Option<Instant>,
    /// 每帧工作时间（cpu_usage - 闸门等待），毫秒。
    work_ms: Vec<f32>,
    /// 每帧 tessellate + 渲染器时间（cpu_usage - logic - ui），毫秒。
    render_ms: Vec<f32>,
    /// 每帧 `ui` 扣除闸门等待后的时间，毫秒。
    ui_ms: Vec<f32>,
    /// 上一帧 `logic` 的耗时。
    prev_logic: Duration,
    /// 上一帧 `ui` 的总耗时（含闸门等待）。
    prev_ui: Duration,
    /// 上一帧闸门等待。
    prev_wait: Duration,
    /// 本帧 `logic` 累计耗时。
    logic: Duration,
    /// 已经看到的帧数。
    frames: u64,
}

impl FrameStats {
    /// 按环境变量创建；未设置时所有方法都是空操作。
    pub(crate) fn from_env() -> Self {
        let path = std::env::var_os(FRAME_STATS_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        Self {
            path,
            ..Self::default()
        }
    }

    /// 是否启用。
    pub(crate) fn enabled(&self) -> bool {
        self.path.is_some()
    }

    /// 累计一次 `logic` 耗时。
    pub(crate) fn add_logic(&mut self, elapsed: Duration) {
        if self.enabled() {
            self.logic += elapsed;
        }
    }

    /// `ui` 开头：用 eframe 报告的上一帧 CPU 时间结算上一帧。
    pub(crate) fn begin_frame(&mut self, prev_cpu_usage: Option<f32>) {
        if !self.enabled() {
            return;
        }
        self.frames += 1;
        if self.frames == 1 {
            self.write_line(&format!(
                "startup first_ui_ms={:.1}",
                since_process_start_ms()
            ));
        } else if self.frames == 2 {
            self.write_line(&format!(
                "startup first_frame_done_ms={:.1}",
                since_process_start_ms()
            ));
        }
        if let Some(cpu) = prev_cpu_usage
            && self.frames > 2
        {
            let cpu_ms = cpu * 1000.0;
            let wait_ms = self.prev_wait.as_secs_f32() * 1000.0;
            let ui_ms = self.prev_ui.as_secs_f32() * 1000.0;
            let logic_ms = self.prev_logic.as_secs_f32() * 1000.0;
            self.work_ms.push((cpu_ms - wait_ms).max(0.0));
            self.render_ms.push((cpu_ms - ui_ms - logic_ms).max(0.0));
            self.ui_ms.push((ui_ms - wait_ms).max(0.0));
        }
    }

    /// `ui` 结尾：记下本帧的耗时，必要时写汇总，并请求下一帧。
    pub(crate) fn end_frame(&mut self, ctx: &egui::Context, ui: Duration, wait: Duration) {
        if !self.enabled() {
            return;
        }
        if ctx.current_pass_index() == 0 {
            self.prev_ui = ui;
            self.prev_wait = wait;
            self.prev_logic = std::mem::take(&mut self.logic);
        } else {
            self.prev_ui += ui;
        }
        let now = Instant::now();
        let started = *self.window_started_at.get_or_insert(now);
        if now.duration_since(started) >= WINDOW && !self.work_ms.is_empty() {
            let line = format!(
                "frames={} work_ms avg={:.3} p50={:.3} p95={:.3} | render_ms avg={:.3} p50={:.3} p95={:.3} | ui_ms avg={:.3} p50={:.3}",
                self.work_ms.len(),
                average(&self.work_ms),
                percentile(&mut self.work_ms, 0.50),
                percentile(&mut self.work_ms, 0.95),
                average(&self.render_ms),
                percentile(&mut self.render_ms, 0.50),
                percentile(&mut self.render_ms, 0.95),
                average(&self.ui_ms),
                percentile(&mut self.ui_ms, 0.50),
            );
            self.write_line(&line);
            self.work_ms.clear();
            self.render_ms.clear();
            self.ui_ms.clear();
            self.window_started_at = Some(now);
        }
        // 仅测量用：持续出帧。
        ctx.request_repaint();
    }

    fn write_line(&self, line: &str) {
        let Some(path) = &self.path else {
            return;
        };
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

fn since_process_start_ms() -> f64 {
    PROCESS_START
        .get()
        .map(|start| start.elapsed().as_secs_f64() * 1000.0)
        .unwrap_or_default()
}

fn average(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f32>() / values.len() as f32
}

fn percentile(values: &mut [f32], q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let index = ((values.len() - 1) as f32 * q).round() as usize;
    values[index.min(values.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_picks_nearest_rank() {
        let mut values = vec![5.0, 1.0, 3.0, 2.0, 4.0];
        assert_eq!(percentile(&mut values, 0.5), 3.0);
        assert_eq!(percentile(&mut values, 0.95), 5.0);
        assert_eq!(average(&values), 3.0);
    }

    #[test]
    fn disabled_stats_are_inert() {
        let mut stats = FrameStats::default();
        stats.begin_frame(Some(0.01));
        stats.add_logic(Duration::from_millis(1));
        assert!(!stats.enabled());
        assert!(stats.work_ms.is_empty());
    }
}
