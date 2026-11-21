//! TUI 字符布局、终端快照和 ANSI 差量渲染。

use super::*;
use std::collections::HashMap;

/// TUI Markdown 内容使用的低亮暗色色板。
///
/// 适用场景：Workflow、Dir 预览和 Markdown 编辑器共享颜色。示例：正文 -> GUI dark markdown text。
#[derive(Debug, Clone, Copy)]
pub(super) struct TuiMarkdownPalette {
    /// Markdown 内容区域背景。
    pub background: (u8, u8, u8),
    /// 普通正文和编辑器原文。
    pub body: (u8, u8, u8),
    /// 一级、二级标题。
    pub heading: (u8, u8, u8),
    /// 三级及以下标题。
    pub subheading: (u8, u8, u8),
    /// 引用、空状态等次要内容。
    pub muted: (u8, u8, u8),
    /// 代码块文字。
    pub code: (u8, u8, u8),
    /// Markdown 分隔线。
    pub rule: (u8, u8, u8),
}

/// 返回与 GUI dark Markdown 一致的终端色板。
///
/// 适用场景：TUI 固定深色表面。示例：body -> `#A3AEBB`。
pub(super) fn tui_markdown_palette() -> TuiMarkdownPalette {
    let mode = theme::ThemeMode::Dark;
    let background = color32_rgb(theme::bg_for(mode));
    let body = color32_rgb(theme::markdown_text_for(mode));
    let heading = color32_rgb(theme::primary_for(mode));
    let muted = color32_rgb(theme::muted_for(mode));
    TuiMarkdownPalette {
        background,
        body,
        heading,
        subheading: mix_rgb(body, heading, 0.55),
        muted,
        code: mix_rgb(body, heading, 0.24),
        rule: mix_rgb(background, muted, 0.32),
    }
}

/// 把 egui RGB 颜色转换成终端 RGB 元组。
///
/// 适用场景：TUI 复用 GUI 色板。示例：`Color32(1,2,3)` -> `(1,2,3)`。
fn color32_rgb(color: egui::Color32) -> (u8, u8, u8) {
    (color.r(), color.g(), color.b())
}

/// 按比例混合两种终端 RGB 颜色。
///
/// 适用场景：从正文与 primary 派生代码色。示例：amount=0 -> from。
fn mix_rgb(from: (u8, u8, u8), to: (u8, u8, u8), amount: f32) -> (u8, u8, u8) {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) * (1.0 - amount) + f32::from(to) * amount).round() as u8
    };
    (
        channel(from.0, to.0),
        channel(from.1, to.1),
        channel(from.2, to.2),
    )
}

/// 按权重把总字符数分配给可见 row/column。
///
/// 适用场景：TUI 复用 GUI 布局权重。示例：100 与 [1,1] -> [50,50]。
pub(super) fn weighted_lengths(total: u16, weights: &[f32]) -> Vec<u16> {
    if weights.is_empty() {
        return Vec::new();
    }
    let sum = weights
        .iter()
        .copied()
        .map(|value| value.max(0.01))
        .sum::<f32>();
    let mut used = 0_u16;
    weights
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            if index + 1 == weights.len() {
                return total.saturating_sub(used);
            }
            let value = ((f32::from(total) * weight.max(0.01) / sum).round() as u16).max(1);
            let value = value.min(total.saturating_sub(used));
            used = used.saturating_add(value);
            value
        })
        .collect()
}

/// 生成 pane 布局的低成本比较摘要。
///
/// 适用场景：避免每轮无意义重绘。示例：tab 变化 -> 不同字符串。
pub(super) fn pane_layout_fingerprint(panes: &[PaneLayout]) -> String {
    panes
        .iter()
        .map(|pane| {
            format!(
                "{}:{:?}:{}:{}:{}:{}:{}:{}",
                pane.target.workspace_index,
                pane.target.slot,
                pane.rect.x,
                pane.rect.y,
                pane.rect.width,
                pane.rect.height,
                pane.row_index,
                pane.column_index
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// 返回响应终端宽度的 sidebar 宽度。
///
/// 适用场景：窄 SSH 终端。示例：80 cols -> 19。
pub(super) fn sidebar_width(width: u16, collapsed: bool) -> u16 {
    if collapsed {
        0
    } else if width < 100 {
        TUI_COMPACT_SIDEBAR_WIDTH
    } else {
        TUI_SIDEBAR_WIDTH
    }
}

/// 生成 Agent 状态单字符。
///
/// 适用场景：rail 与 tab。示例：Busy -> `●`，Stopped -> `■`。
pub(super) fn status_marker(
    activity: WorkspaceActivity,
    stopped: bool,
    busy_frame: usize,
) -> &'static str {
    if stopped {
        return "■";
    }
    match activity {
        WorkspaceActivity::Busy => ["◐", "◓", "◑", "◒"][busy_frame % 4],
        WorkspaceActivity::Idle => "○",
        WorkspaceActivity::Error => "!",
        WorkspaceActivity::Unknown => "·",
    }
}

/// 返回 activity 在深色 xterm 表面上的语义前景色。
///
/// 适用场景：workspace、专注列表和 tab。示例：Busy -> bright green。
pub(super) fn activity_color(activity: WorkspaceActivity, stopped: bool) -> (u8, u8, u8) {
    if stopped {
        return (250, 204, 21);
    }
    match activity {
        WorkspaceActivity::Busy => (74, 222, 128),
        WorkspaceActivity::Idle => (34, 211, 238),
        WorkspaceActivity::Error => (248, 113, 113),
        WorkspaceActivity::Unknown => (148, 163, 184),
    }
}

/// 返回 Busy 动画当前帧的交替语义色。
///
/// 适用场景：Busy marker 与 pane header。示例：偶数帧绿色，奇数帧青色。
pub(super) fn busy_animation_color(busy_frame: usize) -> (u8, u8, u8) {
    if busy_frame % 2 == 0 {
        (74, 222, 128)
    } else {
        (34, 211, 238)
    }
}

/// 返回 current Busy 的高对比文字色。
///
/// 适用场景：蓝色 current 背景会吞掉绿/青状态色。示例：偶数帧亮黄，奇数帧白色。
pub(super) fn current_busy_color(busy_frame: usize) -> (u8, u8, u8) {
    if busy_frame % 2 == 0 {
        (250, 204, 21)
    } else {
        (255, 255, 255)
    }
}

/// 裁剪并补齐固定显示宽度，保证 ANSI 背景完整覆盖 hit region。
///
/// 适用场景：彩色 rail 行和 tab。示例：`abc`, width 5 -> `abc  `。
pub(super) fn pad_display_text(text: &str, width: u16) -> String {
    let clipped = clip_text(text, width);
    let padding = usize::from(width).saturating_sub(display_width(&clipped));
    format!("{clipped}{}", " ".repeat(padding))
}

/// 绘制一个具有选择背景和 activity 语义色的左侧导航行。
///
/// 适用场景：普通 workspace rail 与专注列表。示例：selected -> 蓝底白字。
pub(super) fn draw_navigation_row(
    frame: &mut [RenderLine],
    y: u16,
    width: u16,
    text: &str,
    activity: WorkspaceActivity,
    stopped: bool,
    selected: bool,
    busy_frame: usize,
) {
    let background = if selected {
        (37, 99, 235)
    } else {
        (11, 16, 22)
    };
    set_base_text(frame, y, 0, &" ".repeat(width as usize), width);
    styled_overlay_text(
        frame,
        y,
        0,
        &pad_display_text(text, width),
        if selected && !stopped && activity == WorkspaceActivity::Busy {
            current_busy_color(busy_frame)
        } else if selected {
            (255, 255, 255)
        } else {
            activity_color(activity, stopped)
        },
        background,
        selected || activity == WorkspaceActivity::Busy,
    );
    if !stopped && activity == WorkspaceActivity::Busy && width > 1 {
        let marker_color = busy_animation_color(busy_frame);
        styled_overlay_text(
            frame,
            y,
            1,
            status_marker(activity, stopped, busy_frame),
            if selected {
                current_busy_color(busy_frame)
            } else {
                marker_color
            },
            background,
            true,
        );
    }
}

/// 绘制具有稳定宽度、active 背景和 activity 颜色的 Agent tab。
///
/// 适用场景：多 tab pane header。示例：active -> 蓝底；Busy inactive -> 绿字。
pub(super) fn draw_agent_tab(
    frame: &mut [RenderLine],
    y: u16,
    x: u16,
    width: u16,
    text: &str,
    activity: WorkspaceActivity,
    stopped: bool,
    active: bool,
    busy_frame: usize,
) {
    let background = if active {
        (37, 99, 235)
    } else if stopped {
        (66, 49, 12)
    } else {
        (30, 41, 59)
    };
    set_base_text(frame, y, x, &" ".repeat(width as usize), width);
    styled_overlay_text(
        frame,
        y,
        x,
        &pad_display_text(text, width),
        if active && !stopped && activity == WorkspaceActivity::Busy {
            current_busy_color(busy_frame)
        } else if active {
            (255, 255, 255)
        } else {
            activity_color(activity, stopped)
        },
        background,
        active || activity == WorkspaceActivity::Busy,
    );
    if !stopped && activity == WorkspaceActivity::Busy && width > 1 {
        let marker_color = busy_animation_color(busy_frame);
        styled_overlay_text(
            frame,
            y,
            x.saturating_add(1),
            status_marker(activity, stopped, busy_frame),
            if active {
                current_busy_color(busy_frame)
            } else {
                marker_color
            },
            background,
            true,
        );
    }
}

/// 返回 Agent 显示名。
///
/// 适用场景：pane tab。示例：Main -> workspace name，subagent -> 自定义名称。
pub(super) fn agent_title(app: &GsdvGuiApp, target: &AgentTarget) -> String {
    let Some(workspace) = app.workspaces.get(target.workspace_index) else {
        return "missing".to_string();
    };
    match &target.slot {
        AgentSlotId::Main => workspace.name.clone(),
        AgentSlotId::Subagent(id) => workspace
            .subagents
            .iter()
            .find(|item| &item.id == id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| id.clone()),
    }
}

/// 把本机 terminal viewport 的 ANSI 行写入完整 TUI frame。
///
/// 适用场景：Agent pane 与 workspace terminal。示例：viewport 第 0 行 -> rect 第 0 行。
pub(super) fn draw_terminal_tui_frame(
    frame: &mut [RenderLine],
    rect: TuiRect,
    terminal: &TerminalTuiFrame,
    underline: Option<(usize, usize, usize)>,
) {
    for (offset, ansi) in terminal
        .rows
        .iter()
        .take(usize::from(rect.height))
        .enumerate()
    {
        let y = rect.y.saturating_add(offset as u16);
        if let Some(line) = frame.get_mut(usize::from(y)) {
            let ansi = match underline {
                Some((row, start, end)) if row == offset => {
                    underline_ansi_columns(ansi, start, end)
                }
                _ => ansi.clone(),
            };
            line.overlays.push((rect.x, ansi));
        }
    }
}

/// 给 ANSI 行指定字符列注入下划线，同时保留原有颜色和样式切换。
///
/// 适用场景：Agent 输出 hover。示例：列 3..8 -> 只给路径 token 加下划线。
fn underline_ansi_columns(ansi: &str, start: usize, end: usize) -> String {
    if start >= end {
        return ansi.to_string();
    }
    /// ANSI 扫描状态。
    #[derive(Clone, Copy)]
    enum EscapeState {
        /// 可见字符。
        Text,
        /// 已读取 ESC。
        Escape,
        /// 正在读取 CSI。
        Csi,
    }

    let mut output = String::with_capacity(ansi.len() + 16);
    let mut state = EscapeState::Text;
    let mut column = 0_usize;
    let mut underlined = false;
    // 行编码只输出样式差量：hover 结束时必须恢复原文自身的下划线状态。
    let mut source_underline = false;
    let mut csi_start = 0;
    for ch in ansi.chars() {
        match state {
            EscapeState::Text if ch == '\u{1b}' => {
                output.push(ch);
                state = EscapeState::Escape;
            }
            EscapeState::Text => {
                if !underlined && (start..end).contains(&column) {
                    if !source_underline {
                        output.push_str("\x1b[4m");
                    }
                    underlined = true;
                }
                output.push(ch);
                column = column.saturating_add(ch.width().unwrap_or(1));
                if underlined && column >= end {
                    if !source_underline {
                        output.push_str("\x1b[24m");
                    }
                    underlined = false;
                }
            }
            EscapeState::Escape => {
                output.push(ch);
                state = if ch == '[' {
                    csi_start = output.len();
                    EscapeState::Csi
                } else {
                    EscapeState::Text
                };
            }
            EscapeState::Csi => {
                output.push(ch);
                if ('@'..='~').contains(&ch) {
                    state = EscapeState::Text;
                    if ch == 'm' {
                        let params = &output[csi_start..output.len() - 1];
                        source_underline = sgr_underline_after(params, source_underline);
                        if underlined && !source_underline {
                            output.push_str("\x1b[4m");
                        }
                    }
                }
            }
        }
    }
    if underlined && !source_underline {
        output.push_str("\x1b[24m");
    }
    output
}

/// 计算一条 SGR 参数序列执行后的下划线状态。
///
/// 适用场景：hover 注入下划线时跟踪原文样式。示例：`0;38;2;4;4;4` -> false，`4` -> true。
fn sgr_underline_after(params: &str, underline: bool) -> bool {
    let mut underline = underline;
    let mut codes = params.split(';');
    while let Some(code) = codes.next() {
        match code.parse::<u16>().unwrap_or(0) {
            0 | 24 => underline = false,
            4 => underline = true,
            // 扩展色的 RGB/索引参数不能被误读成 0 或 4。
            38 | 48 | 58 => match codes.next() {
                Some("2") => {
                    codes.nth(2);
                }
                Some("5") => {
                    codes.next();
                }
                _ => {}
            },
            _ => {}
        }
    }
    underline
}

/// 把本机 terminal viewport 光标映射到完整 TUI 坐标。
///
/// 适用场景：当前 pane 获得输入焦点。示例：cell=(2,3) -> rect 偏移后坐标。
pub(super) fn terminal_tui_cursor_position(
    rect: TuiRect,
    terminal: &TerminalTuiFrame,
) -> Option<(u16, u16)> {
    let (col, row) = terminal.cursor?.position;
    Some((
        rect.x.saturating_add(
            u16::try_from(col)
                .unwrap_or(u16::MAX)
                .min(rect.width.saturating_sub(1)),
        ),
        rect.y.saturating_add(
            u16::try_from(row)
                .unwrap_or(u16::MAX)
                .min(rect.height.saturating_sub(1)),
        ),
    ))
}

/// 写出与上一帧不同的行，避免 SSH 反复传完整屏幕。
///
/// 适用场景：最多 fps 次每秒。示例：等宽 ANSI 动画 -> 原位覆盖 overlay。
pub(super) fn write_frame_diff(
    stdout: &mut Stdout,
    previous: &[RenderLine],
    next: &[RenderLine],
    size: (u16, u16),
    cursor: Option<(u16, u16)>,
) -> Result<usize> {
    let output = encode_frame_diff(previous, next, size, cursor)?;
    stdout.write_all(&output)?;
    stdout.flush()?;
    Ok(output.len())
}

/// 在内存中编译前后两帧的终端差量字节。
///
/// 适用场景：`write_frame_diff` 与渲染回归测试共用。示例：仅右侧 pane 变化 -> 不重发左侧 pane。
pub(super) fn encode_frame_diff(
    previous: &[RenderLine],
    next: &[RenderLine],
    size: (u16, u16),
    cursor: Option<(u16, u16)>,
) -> Result<Vec<u8>> {
    // 先在内存编译完整差量，减少 PTY 系统调用和可见撕裂。
    let mut output = Vec::with_capacity(4096);
    // 终端仍会处理内部 MoveTo，但只在最终输入锚点恢复后提交画面和 IME cursor。
    queue!(output, BeginSynchronizedUpdate)?;
    let mut cursor_hidden_for_diff = false;
    if previous.is_empty() {
        queue!(output, Hide, Clear(ClearType::All))?;
        cursor_hidden_for_diff = true;
    }
    // 整行垂直平移交给宿主终端滚动区域完成，只补画新露出的行。
    let mut shifted_previous: Vec<Option<&RenderLine>> = previous.iter().map(Some).collect();
    if let Some(scroll) = detect_vertical_scroll(previous, next) {
        if !cursor_hidden_for_diff {
            queue!(output, Hide)?;
            cursor_hidden_for_diff = true;
        }
        // reset 后滚动：新露出的行按默认背景擦除，随后整行重画。
        let amount = scroll.shift.unsigned_abs();
        let direction = if scroll.shift > 0 { 'S' } else { 'T' };
        write!(
            output,
            "\x1b[0m\x1b[{};{}r\x1b[{amount}{direction}\x1b[r",
            scroll.top + 1,
            scroll.bottom
        )?;
        for row in scroll.top..scroll.bottom {
            let source = row as isize + scroll.shift;
            shifted_previous[row] = (source >= scroll.top as isize
                && source < scroll.bottom as isize)
                .then(|| &previous[source as usize]);
        }
    }
    let mut repaint = Vec::new();
    for (index, line) in next.iter().enumerate() {
        let previous_line = shifted_previous.get(index).copied().flatten();
        if previous_line == Some(line) {
            continue;
        }
        if let Some(previous_line) = previous_line
            && plan_overlay_repaint(previous_line, line, &mut repaint)
        {
            if repaint.iter().any(|needed| *needed) {
                if !cursor_hidden_for_diff {
                    // 差量写入期间隐藏光标，避免终端绘制移动中的瞬时位置。
                    queue!(output, Hide)?;
                    cursor_hidden_for_diff = true;
                }
                for ((x, overlay), _) in line
                    .overlays
                    .iter()
                    .zip(&repaint)
                    .filter(|(_, needed)| **needed)
                {
                    queue!(output, MoveTo(*x, index as u16), Print(overlay))?;
                }
            }
            continue;
        }
        if !cursor_hidden_for_diff {
            queue!(output, Hide)?;
            cursor_hidden_for_diff = true;
        }
        queue!(
            output,
            MoveTo(0, index as u16),
            Clear(ClearType::CurrentLine),
            Print(&line.base)
        )?;
        for (x, overlay) in &line.overlays {
            queue!(output, MoveTo(*x, index as u16), Print(overlay))?;
        }
    }
    // 无论子 terminal 是否隐藏视觉 cursor，宿主都回到稳定输入锚点。
    match cursor {
        Some((x, y)) => queue!(output, MoveTo(x, y), Show)?,
        None => queue!(
            output,
            MoveTo(size.0.saturating_sub(1), size.1.saturating_sub(1)),
            Hide
        )?,
    }
    queue!(output, EndSynchronizedUpdate)?;
    Ok(output)
}

/// 一次可由宿主终端滚动区域完成的整行平移。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct VerticalScroll {
    /// 滚动区域首行（含）。
    pub top: usize,
    /// 滚动区域末行（不含）。
    pub bottom: usize,
    /// 正数：内容上移（SU）；负数：内容下移（SD）。`next[y] == previous[y + shift]`。
    pub shift: isize,
}

/// 至少有这么多行能靠平移复用时才使用滚动区域。
const MIN_SCROLL_REUSED_ROWS: usize = 3;

/// 寻找能复用最多旧行的整行垂直平移。
///
/// 适用场景：全宽 terminal / Helix 输出滚动。示例：日志新增 2 行 -> shift=2，只重画底部 2 行。
/// 并排 pane 只有一侧滚动时整行不相等，不会触发。
pub(super) fn detect_vertical_scroll(
    previous: &[RenderLine],
    next: &[RenderLine],
) -> Option<VerticalScroll> {
    let height = next.len();
    if previous.len() != height || height < MIN_SCROLL_REUSED_ROWS + 1 {
        return None;
    }
    let previous_hashes = previous.iter().map(render_line_hash).collect::<Vec<_>>();
    let next_hashes = next.iter().map(render_line_hash).collect::<Vec<_>>();
    let changed = previous_hashes
        .iter()
        .zip(&next_hashes)
        .filter(|(old, new)| old != new)
        .count();
    if changed < MIN_SCROLL_REUSED_ROWS {
        return None;
    }
    // 用哈希给候选平移投票：next[y] 与 previous[source] 相同 -> shift = source - y。
    let mut sources: HashMap<u64, Vec<usize>> = HashMap::with_capacity(height);
    for (row, hash) in previous_hashes.iter().enumerate() {
        sources.entry(*hash).or_default().push(row);
    }
    let mut votes: HashMap<isize, usize> = HashMap::new();
    for (row, hash) in next_hashes.iter().enumerate() {
        if next_hashes[row] == previous_hashes[row] {
            continue;
        }
        for source in sources.get(hash).into_iter().flatten() {
            let shift = *source as isize - row as isize;
            if shift != 0 {
                *votes.entry(shift).or_default() += 1;
            }
        }
    }
    let mut candidates = votes
        .into_iter()
        .filter(|(_, count)| *count >= MIN_SCROLL_REUSED_ROWS)
        .collect::<Vec<_>>();
    // 票数多者优先；同票时平移距离小者优先，减少需要补画的行。
    candidates.sort_by_key(|(shift, count)| (std::cmp::Reverse(*count), shift.unsigned_abs()));
    let mut best: Option<(usize, VerticalScroll)> = None;
    for (shift, _) in candidates.into_iter().take(MAX_SCROLL_CANDIDATES) {
        let distance = shift.unsigned_abs();
        let mut run_start = None;
        for row in 0..=height {
            let source = row as isize + shift;
            let matched = row < height
                && (0..height as isize).contains(&source)
                && next_hashes[row] == previous_hashes[source as usize]
                && next[row] == previous[source as usize];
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

/// 最多验证的候选平移数量；正常输出滚动只有一个主导平移。
const MAX_SCROLL_CANDIDATES: usize = 4;

/// 计算一行完整渲染内容的哈希，用于滚动检测的快速匹配。
fn render_line_hash(line: &RenderLine) -> u64 {
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    hasher.update(line.base.as_bytes());
    for (x, overlay) in &line.overlays {
        hasher.update(&x.to_le_bytes());
        hasher.update(&(overlay.len() as u64).to_le_bytes());
        hasher.update(overlay.as_bytes());
    }
    hasher.digest()
}

/// 规划同一行内需要重新输出的 overlay；无法原位覆盖时返回 false。
///
/// 适用场景：Agent pane 局部变化。示例：左 pane 变化 -> 只重画左 pane 和压在其上的 Modal。
/// 底图不同、overlay 数量/坐标不同或变化 overlay 宽度不同（会留下旧字符）时需要整行重画。
fn plan_overlay_repaint(previous: &RenderLine, next: &RenderLine, repaint: &mut Vec<bool>) -> bool {
    repaint.clear();
    if previous.base != next.base || previous.overlays.len() != next.overlays.len() {
        return false;
    }
    // 触发条件：底层 terminal overlay 变化，上层 Modal 保持不变。
    // 不能只重画变化项：后画的变化层会覆盖与它列重叠的上层 Modal。
    // 不能重画全部后续层：并排 pane 互不重叠，连带重发会让 SSH 输出量翻倍。
    let mut repainted_spans: Vec<(usize, usize)> = Vec::new();
    for ((previous_x, previous_overlay), (x, overlay)) in
        previous.overlays.iter().zip(&next.overlays)
    {
        if previous_x != x {
            return false;
        }
        let start = usize::from(*x);
        let needed = if previous_overlay == overlay {
            // 未变化 overlay 只有与已重画区域重叠时才需要宽度。
            !repainted_spans.is_empty() && {
                let end = start + ansi_display_width(overlay);
                let overlaps = repainted_spans
                    .iter()
                    .any(|(span_start, span_end)| start < *span_end && *span_start < end);
                if overlaps {
                    repainted_spans.push((start, end));
                }
                overlaps
            }
        } else {
            let width = ansi_display_width(overlay);
            if width != ansi_display_width(previous_overlay) {
                return false;
            }
            repainted_spans.push((start, start + width));
            true
        };
        repaint.push(needed);
    }
    true
}

/// 计算忽略 CSI ANSI 控制序列后的显示宽度。
///
/// 适用场景：判断新 overlay 是否会留下旧字符。示例：红色 `abc` -> 3。
/// 热路径：按字节扫描，ASCII 直接计 1 列，只有非 ASCII 才解码并查宽度表。
fn ansi_display_width(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut width = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == 0x1b {
            if bytes.get(index + 1) != Some(&b'[') {
                // 非 CSI 转义只跳过 ESC 后一个字符。
                index += 1;
                if let Some(next) = text[index..].chars().next() {
                    index += next.len_utf8();
                }
                continue;
            }
            index += 2;
            let mut param = 0_usize;
            while index < bytes.len() {
                let byte = bytes[index];
                index += 1;
                if (0x40..=0x7e).contains(&byte) {
                    // terminal 行尾 ECH 不移动光标，但会覆盖对应列；Modal 重叠判断必须计入。
                    if byte == b'X' {
                        width += param.max(1);
                    }
                    break;
                }
                param = if byte.is_ascii_digit() {
                    param
                        .saturating_mul(10)
                        .saturating_add(usize::from(byte - b'0'))
                } else {
                    0
                };
            }
            continue;
        }
        if byte < 0x80 {
            if !byte.is_ascii_control() {
                width += 1;
            }
            index += 1;
            continue;
        }
        let ch = text[index..].chars().next().unwrap_or('\u{fffd}');
        if !ch.is_control() {
            width += UnicodeWidthChar::width(ch).unwrap_or(0);
        }
        index += ch.len_utf8();
    }
    width
}

/// 在基础行写入限定宽度文本。
///
/// 适用场景：chrome。示例：长 workspace 名被截断。
pub(super) fn set_base_text(frame: &mut [RenderLine], y: u16, x: u16, text: &str, width: u16) {
    let Some(line) = frame.get_mut(usize::from(y)) else {
        return;
    };
    let target_len = usize::from(x.saturating_add(width));
    let mut chars = line.base.chars().collect::<Vec<_>>();
    if chars.len() < target_len {
        chars.resize(target_len, ' ');
    }
    let clipped = clip_text(text, width);
    let mut cursor = usize::from(x);
    for ch in clipped.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        if cursor + ch_width > target_len {
            break;
        }
        chars[cursor] = ch;
        for fill in 1..ch_width {
            chars[cursor + fill] = ' ';
        }
        cursor += ch_width;
    }
    line.base = chars.into_iter().collect();
}

/// 写一个 chrome 分隔字符。
///
/// 适用场景：sidebar 边界。示例：x=27 -> `│`。
pub(super) fn put_char(frame: &mut [RenderLine], y: u16, x: u16, value: char) {
    set_base_text(frame, y, x, &value.to_string(), 1);
}

/// 添加覆盖文字，不改变基础字符坐标。
///
/// 适用场景：菜单和弹框。示例：box 覆盖 terminal。
pub(super) fn overlay_text(frame: &mut [RenderLine], y: u16, x: u16, text: &str) {
    if let Some(line) = frame.get_mut(usize::from(y)) {
        line.overlays.push((
            x,
            format!("\x1b[0;38;2;230;237;243;48;2;24;33;43m{text}\x1b[0m"),
        ));
    }
}

/// 添加指定前景、背景和粗体状态的 ANSI 覆盖文字。
///
/// 适用场景：tab、状态和层级菜单。示例：active tab -> 蓝底白字。
pub(super) fn styled_overlay_text(
    frame: &mut [RenderLine],
    y: u16,
    x: u16,
    text: &str,
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) {
    if let Some(line) = frame.get_mut(usize::from(y)) {
        let weight = if bold { "1;" } else { "" };
        line.overlays.push((
            x,
            format!(
                "\x1b[0;{weight}38;2;{};{};{};48;2;{};{};{}m{text}\x1b[0m",
                fg.0, fg.1, fg.2, bg.0, bg.1, bg.2
            ),
        ));
    }
}

/// 绘制简单 modal 边框。
///
/// 适用场景：表单与确认。示例：title 放在顶边。
pub(super) fn draw_box(
    frame: &mut [RenderLine],
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    title: &str,
) {
    let title = clip_text(title, width.saturating_sub(4));
    let top_fill = width
        .saturating_sub(3)
        .saturating_sub(display_width(&title) as u16);
    overlay_text(
        frame,
        y,
        x,
        &format!("┌ {title}{}┐", "─".repeat(top_fill as usize)),
    );
    for row in 1..height.saturating_sub(1) {
        overlay_text(
            frame,
            y + row,
            x,
            &format!("│{}│", " ".repeat(width.saturating_sub(2) as usize)),
        );
    }
    overlay_text(
        frame,
        y + height.saturating_sub(1),
        x,
        &format!("└{}┘", "─".repeat(width.saturating_sub(2) as usize)),
    );
}

/// 按终端显示宽度裁剪文本。
///
/// 适用场景：所有固定布局标签。示例：CJK 宽字符不切半。
pub(super) fn clip_text(text: &str, width: u16) -> String {
    clip_text_from_width(text, usize::from(width))
}

/// 按 usize 显示宽度裁剪文本。
///
/// 适用场景：terminal run。示例：width=3 保留一个中文和一个 ASCII。
pub(super) fn clip_text_from_width(text: &str, width: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|ch| {
            let next = UnicodeWidthChar::width(*ch).unwrap_or(0);
            if used + next > width {
                false
            } else {
                used += next;
                true
            }
        })
        .collect()
}

/// 返回 pane header 下方的 terminal 正文矩形。
///
/// 适用场景：绘制、命中和文本选择共用。示例：pane y=1,h=10 -> body y=2,h=9。
pub(super) fn pane_body_rect(pane: &PaneLayout) -> TuiRect {
    TuiRect {
        x: pane.rect.x,
        y: pane.rect.y.saturating_add(1),
        width: pane.rect.width,
        height: pane.rect.height.saturating_sub(1),
    }
}

#[cfg(test)]
#[path = "render_test.rs"]
mod render_test;
