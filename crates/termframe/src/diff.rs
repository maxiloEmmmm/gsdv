//! 行级差量输出。
//!
//! 输入上一帧与下一帧，输出把屏幕从前者变成后者所需的最少字节：
//! - 行相同：跳过；
//! - 底图与 overlay 布局相同：只重画变化的 overlay，以及之后绘制且与已重画区域列重叠的 overlay；
//! - 整行垂直平移：用 `DECSTBM` + `SU`/`SD` 让终端移动已有内容，只补画新露出的行；
//! - 其他：整行重画。
//!
//! 所有临时缓冲区跨帧复用，稳态不分配。

use crate::frame::{Frame, Line, WIDE_FILL};
use std::io::{self, Write};
use std::time::{Duration, Instant};

/// 差量输出选项，通常由 [`crate::caps::Capabilities`] 推导。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOptions {
    /// 允许用滚动区域（DECSTBM + SU/SD）移动整行。
    pub scroll_regions: bool,
    /// 用 DEC mode 2026 包裹每帧输出，避免撕裂。
    pub synchronized: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            scroll_regions: true,
            synchronized: false,
        }
    }
}

/// 一次输出的统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrameStats {
    /// 写出的字节数。
    pub bytes: usize,
    /// 整行重画的行数。
    pub redrawn_lines: usize,
    /// 只重画部分 overlay 的行数。
    pub patched_lines: usize,
    /// 本帧是否使用了滚动区域。
    pub scrolled: bool,
    /// 计算差量耗时。
    pub encode_time: Duration,
    /// 写出耗时（含终端背压）。
    pub write_time: Duration,
}

/// 一次可由宿主终端滚动区域完成的整行平移。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticalScroll {
    /// 滚动区域首行（含）。
    pub top: usize,
    /// 滚动区域末行（不含）。
    pub bottom: usize,
    /// 正数：内容上移（SU）；负数：内容下移（SD）。满足 `next[y] == previous[y + shift]`。
    pub shift: isize,
}

/// 至少能复用这么多行才使用滚动区域。
const MIN_SCROLL_REUSED_ROWS: usize = 3;
/// 最多验证的候选平移数量。
const MAX_SCROLL_CANDIDATES: usize = 4;

/// 差量渲染器：持有上一帧和全部复用缓冲区。
#[derive(Debug, Default)]
pub struct Renderer {
    options: DiffOptions,
    previous: Vec<Line>,
    previous_width: u16,
    /// 上一帧的行哈希；`None` 表示需要重新计算。
    previous_hashes: Option<Vec<u64>>,
    next_hashes: Vec<u64>,
    sorted_sources: Vec<(u64, u32)>,
    votes: Vec<u32>,
    candidates: Vec<(isize, u32)>,
    shifted: Vec<Option<u32>>,
    repaint: Vec<bool>,
    spans: Vec<(u16, u16)>,
    out: Vec<u8>,
}

impl Renderer {
    /// 创建渲染器；第一帧会整屏绘制。
    pub fn new(options: DiffOptions) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// 当前选项。
    pub fn options(&self) -> DiffOptions {
        self.options
    }

    /// 修改选项。
    pub fn set_options(&mut self, options: DiffOptions) {
        self.options = options;
    }

    /// 已提交到终端的上一帧（可用于命中测试等）。
    pub fn previous(&self) -> &[Line] {
        &self.previous
    }

    /// 让下一帧整屏重画（resize、外部程序弄脏屏幕后调用）。
    pub fn invalidate(&mut self) {
        self.previous.clear();
        self.previous_hashes = None;
    }

    /// 计算差量、写出并提交帧。
    ///
    /// 提交后 `frame` 持有上上帧的内存，调用方下次绘制前应先 [`Frame::reset`]，从而复用内存。
    pub fn present<W: Write>(
        &mut self,
        out: &mut W,
        frame: &mut Frame,
        cursor: Option<(u16, u16)>,
    ) -> io::Result<FrameStats> {
        let started = Instant::now();
        let mut stats = self.encode(frame, cursor);
        let encoded = Instant::now();
        out.write_all(&self.out)?;
        out.flush()?;
        stats.encode_time = encoded - started;
        stats.write_time = encoded.elapsed();
        self.commit(frame);
        Ok(stats)
    }

    /// 只计算差量字节，不写出、不提交。结果见 [`Renderer::output`]。
    pub fn encode(&mut self, frame: &Frame, cursor: Option<(u16, u16)>) -> FrameStats {
        let (width, height) = frame.size();
        if width != self.previous_width || self.previous.len() != usize::from(height) {
            self.invalidate();
        }
        let next = frame.lines();
        let mut stats = FrameStats::default();
        self.out.clear();
        if self.options.synchronized {
            self.out.extend_from_slice(b"\x1b[?2026h");
        }
        let mut cursor_hidden = false;
        if self.previous.is_empty() {
            self.out.extend_from_slice(b"\x1b[?25l\x1b[0m\x1b[2J");
            cursor_hidden = true;
        }

        // 每一行在终端上的"当前内容"来源：原位旧行、平移后的旧行或空白。
        self.shifted.clear();
        self.shifted
            .extend((0..self.previous.len()).map(|row| Some(row as u32)));
        if self.options.scroll_regions
            && let Some(scroll) = self.detect_vertical_scroll(next)
        {
            if !cursor_hidden {
                self.out.extend_from_slice(b"\x1b[?25l");
                cursor_hidden = true;
            }
            // reset 后滚动：新露出的行按默认背景擦除，随后整行重画。
            let amount = scroll.shift.unsigned_abs();
            let direction = if scroll.shift > 0 { 'S' } else { 'T' };
            let _ = write!(
                self.out,
                "\x1b[0m\x1b[{};{}r\x1b[{amount}{direction}\x1b[r",
                scroll.top + 1,
                scroll.bottom
            );
            for row in scroll.top..scroll.bottom {
                let source = row as isize + scroll.shift;
                self.shifted[row] = (source >= scroll.top as isize
                    && source < scroll.bottom as isize)
                    .then_some(source as u32);
            }
            stats.scrolled = true;
        }

        for (row, line) in next.iter().enumerate() {
            let previous = self
                .shifted
                .get(row)
                .copied()
                .flatten()
                .map(|source| &self.previous[source as usize]);
            if previous == Some(line) {
                continue;
            }
            if let Some(previous) = previous
                && plan_overlay_repaint(previous, line, &mut self.repaint, &mut self.spans)
            {
                if self.repaint.iter().any(|needed| *needed) {
                    if !cursor_hidden {
                        self.out.extend_from_slice(b"\x1b[?25l");
                        cursor_hidden = true;
                    }
                    for (overlay, _) in line
                        .overlays
                        .iter()
                        .zip(&self.repaint)
                        .filter(|(_, needed)| **needed)
                    {
                        move_to(&mut self.out, overlay.x, row as u16);
                        self.out.extend_from_slice(overlay.text.as_bytes());
                    }
                    stats.patched_lines += 1;
                }
                continue;
            }
            if !cursor_hidden {
                self.out.extend_from_slice(b"\x1b[?25l");
                cursor_hidden = true;
            }
            move_to(&mut self.out, 0, row as u16);
            // 底图无样式：先 reset，避免擦行和底图继承上一个 overlay 的样式。
            self.out.extend_from_slice(b"\x1b[0m\x1b[2K");
            let mut buffer = [0_u8; 4];
            for ch in &line.base {
                if *ch != WIDE_FILL {
                    self.out
                        .extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
                }
            }
            for overlay in &line.overlays {
                move_to(&mut self.out, overlay.x, row as u16);
                self.out.extend_from_slice(overlay.text.as_bytes());
            }
            stats.redrawn_lines += 1;
        }
        // 无论子 terminal 是否隐藏视觉 cursor，宿主都回到稳定输入锚点。
        match cursor {
            Some((x, y)) => {
                move_to(&mut self.out, x, y);
                self.out.extend_from_slice(b"\x1b[?25h");
            }
            None => {
                move_to(
                    &mut self.out,
                    width.saturating_sub(1),
                    height.saturating_sub(1),
                );
                self.out.extend_from_slice(b"\x1b[?25l");
            }
        }
        if self.options.synchronized {
            self.out.extend_from_slice(b"\x1b[?2026l");
        }
        stats.bytes = self.out.len();
        stats
    }

    /// 最近一次 [`Renderer::encode`] 的输出字节。
    pub fn output(&self) -> &[u8] {
        &self.out
    }

    /// 取走最近一次 [`Renderer::encode`] 的输出字节，换进一块可复用的内存（内容不管）。
    ///
    /// 适用于由别的任务写终端：编码、取走、[`Renderer::commit`]，写完把内存换回来。
    /// 示例：`encode(..)` 后 `take_output(Vec::new())` -> 整帧字节。
    pub fn take_output(&mut self, spare: Vec<u8>) -> Vec<u8> {
        std::mem::replace(&mut self.out, spare)
    }

    /// 把帧作为"已在终端上"的状态提交；与 `frame` 交换内存以便复用。
    pub fn commit(&mut self, frame: &mut Frame) {
        let (width, _) = frame.size();
        std::mem::swap(&mut self.previous, frame.lines_vec_mut());
        self.previous_width = width;
        // 若本帧算过哈希，下一帧直接复用为旧哈希。
        if self.next_hashes.len() == self.previous.len() && !self.next_hashes.is_empty() {
            let hashes = self.previous_hashes.get_or_insert_with(Vec::new);
            std::mem::swap(hashes, &mut self.next_hashes);
        } else {
            self.previous_hashes = None;
        }
        self.next_hashes.clear();
    }

    /// 寻找能复用最多旧行的整行垂直平移。
    ///
    /// 用行哈希给候选平移投票，只验证票数最多的几个候选。
    // 行循环多走一步（`row == height` 作为哨兵收尾），用下标比迭代器清楚。
    #[allow(clippy::needless_range_loop)]
    fn detect_vertical_scroll(&mut self, next: &[Line]) -> Option<VerticalScroll> {
        let height = next.len();
        self.next_hashes.clear();
        if self.previous.len() != height || height < MIN_SCROLL_REUSED_ROWS + 1 {
            return None;
        }
        let changed = self
            .previous
            .iter()
            .zip(next)
            .filter(|(old, new)| old != new)
            .count();
        if changed < MIN_SCROLL_REUSED_ROWS {
            return None;
        }
        if self
            .previous_hashes
            .as_ref()
            .is_none_or(|hashes| hashes.len() != height)
        {
            let hashes = self.previous_hashes.get_or_insert_with(Vec::new);
            hashes.clear();
            hashes.extend(self.previous.iter().map(line_hash));
        }
        self.next_hashes.extend(next.iter().map(line_hash));
        let previous_hashes = self.previous_hashes.as_deref().unwrap_or_default();

        self.sorted_sources.clear();
        self.sorted_sources.extend(
            previous_hashes
                .iter()
                .enumerate()
                .map(|(row, hash)| (*hash, row as u32)),
        );
        self.sorted_sources.sort_unstable();
        // votes[shift + height]：next[row] 与 previous[row + shift] 哈希相同的次数。
        self.votes.clear();
        self.votes.resize(height * 2, 0);
        for (row, hash) in self.next_hashes.iter().enumerate() {
            if *hash == previous_hashes[row] {
                continue;
            }
            let start = self.sorted_sources.partition_point(|(h, _)| h < hash);
            for (_, source) in self.sorted_sources[start..]
                .iter()
                .take_while(|(h, _)| h == hash)
            {
                let shift = *source as isize - row as isize;
                if shift != 0 {
                    self.votes[(shift + height as isize) as usize] += 1;
                }
            }
        }
        self.candidates.clear();
        self.candidates.extend(
            self.votes
                .iter()
                .enumerate()
                .filter(|(_, count)| **count >= MIN_SCROLL_REUSED_ROWS as u32)
                .map(|(index, count)| (index as isize - height as isize, *count)),
        );
        // 票数多者优先；同票时平移距离小者优先。
        self.candidates.sort_unstable_by_key(|(shift, count)| {
            (std::cmp::Reverse(*count), shift.unsigned_abs())
        });

        let mut best: Option<(usize, VerticalScroll)> = None;
        for &(shift, _) in self.candidates.iter().take(MAX_SCROLL_CANDIDATES) {
            let distance = shift.unsigned_abs();
            let mut run_start = None;
            for row in 0..=height {
                let source = row as isize + shift;
                let matched = row < height
                    && (0..height as isize).contains(&source)
                    && self.next_hashes[row] == previous_hashes[source as usize]
                    && next[row] == self.previous[source as usize];
                match (matched, run_start) {
                    (true, None) => run_start = Some(row),
                    (false, Some(start)) => {
                        run_start = None;
                        let reused = row - start;
                        if reused >= MIN_SCROLL_REUSED_ROWS
                            && best.is_none_or(|(best_reused, _)| reused > best_reused)
                        {
                            let (top, bottom) = if shift > 0 {
                                (start, row + distance)
                            } else {
                                (start - distance, row)
                            };
                            best = Some((reused, VerticalScroll { top, bottom, shift }));
                        }
                    }
                    _ => {}
                }
            }
        }
        best.map(|(_, scroll)| scroll)
    }
}

/// 规划同一行内需要重新输出的 overlay；无法原位覆盖时返回 false（需整行重画）。
///
/// 底图不同、overlay 数量/坐标不同，或变化 overlay 宽度不同（会留下旧字符）时整行重画。
fn plan_overlay_repaint(
    previous: &Line,
    next: &Line,
    repaint: &mut Vec<bool>,
    spans: &mut Vec<(u16, u16)>,
) -> bool {
    repaint.clear();
    spans.clear();
    if previous.base != next.base || previous.overlays.len() != next.overlays.len() {
        return false;
    }
    // 不能只重画变化项：后画的变化层会覆盖与它列重叠的上层 Modal。
    // 不能重画全部后续层：并排 pane 互不重叠，连带重发会让输出量翻倍。
    for (old, new) in previous.overlays.iter().zip(&next.overlays) {
        if old.x != new.x {
            return false;
        }
        let (start, end) = new.span();
        let needed = if old == new {
            !spans.is_empty()
                && spans
                    .iter()
                    .any(|(span_start, span_end)| start < *span_end && *span_start < end)
        } else {
            if old.width != new.width {
                return false;
            }
            true
        };
        if needed {
            spans.push((start, end));
        }
        repaint.push(needed);
    }
    true
}

/// 计算一行完整内容的哈希。
fn line_hash(line: &Line) -> u64 {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    let mut buffer = [0_u8; 4];
    for ch in &line.base {
        hasher.update(ch.encode_utf8(&mut buffer).as_bytes());
    }
    for overlay in &line.overlays {
        hasher.update(&overlay.x.to_le_bytes());
        hasher.update(&(overlay.text.len() as u64).to_le_bytes());
        hasher.update(overlay.text.as_bytes());
    }
    hasher.digest()
}

/// 写入 CUP 光标定位（0 基坐标）。
fn move_to(out: &mut Vec<u8>, x: u16, y: u16) {
    out.extend_from_slice(b"\x1b[");
    push_decimal(out, u32::from(y) + 1);
    out.push(b';');
    push_decimal(out, u32::from(x) + 1);
    out.push(b'H');
}

/// 不经过 fmt 机制写十进制数字。
fn push_decimal(out: &mut Vec<u8>, mut value: u32) {
    let mut digits = [0_u8; 10];
    let mut len = 0;
    loop {
        digits[len] = b'0' + (value % 10) as u8;
        len += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend(digits[..len].iter().rev());
}

#[cfg(test)]
#[path = "diff_test.rs"]
mod tests;
