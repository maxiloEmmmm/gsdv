//! TUI Markdown 工作台。
//!
//! 该模块只持有终端编辑草稿；真正保存仍通过 `TuiAppAction -> AppEvent` 进入 app 保存链。

use super::*;
use pulldown_cmark::{Event, Tag};

/// Markdown 工作台对应的业务目标。
///
/// 适用场景：Dir 文件、Workflow task/step 共用编辑器。示例：Step -> 片段保存链。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MarkdownWorkbenchTarget {
    /// 普通 Markdown 文件路径。
    Document(PathBuf),
    /// Workflow task 或 step 片段。
    Workflow(WorkflowSelectionTarget),
    /// The document of a node in the NMK view.
    Spec {
        /// Its workspace, e.g. "/w".
        workspace: PathBuf,
        /// Its spec ID, e.g. "shop#p1/t1/a1b2c3".
        node: String,
    },
}

/// Markdown 工作台模式。
///
/// 适用场景：保存后保持 Edit，Preview 只能显式切换。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum MarkdownWorkbenchMode {
    /// 渲染 Markdown。
    #[default]
    Preview,
    /// 编辑原始 Markdown。
    Edit,
}

/// 单个 Markdown 工作台的草稿状态。
///
/// 适用场景：task 与 step 同时显示时各自保持独立草稿。
#[derive(Debug)]
pub(super) struct MarkdownWorkbench {
    /// 业务保存目标。
    pub target: MarkdownWorkbenchTarget,
    /// 编辑器：文本、光标、滚动。
    pub editor: termframe::widgets::TextArea,
    /// 预览的 Markdown 解析缓存。
    pub markdown_cache: termframe::markdown::MarkdownCache,
    /// 最近确认已保存文本（草稿基线）。
    pub saved_text: String,
    /// Preview 或 Edit。
    pub mode: MarkdownWorkbenchMode,
    /// 保存已发出、等待共享状态回显。
    pub saving: bool,
    /// 最近一次共享保存链返回的错误。
    pub save_error: Option<String>,
    /// 当前目标是否允许编辑；Remote Workflow 为 false。
    pub editable: bool,
    /// 当前 Markdown 文件绝对路径，用于解析相对图片。
    pub markdown_file: Option<PathBuf>,
    /// 已从当前文本解析出的本地图片绝对路径。
    pub image_paths: Vec<PathBuf>,
    /// 预览里的 ```chart 块：后台构建结果、交互状态与渲染缓存。
    pub charts: ChartBlocks,
}

impl MarkdownWorkbench {
    /// 判断草稿是否有未保存修改。
    ///
    /// 适用场景：切换节点前提示。示例：text != saved -> true。
    pub(super) fn dirty(&self) -> bool {
        self.editor.text != self.saved_text
    }

    /// What saves the draft: each target through its shared save chain. Example: a node of the
    /// NMK view -> Nmk(SaveDoc {base: the text the draft began from, …}).
    pub(super) fn save_action(&self, app: &WorkspaceApp) -> TuiAppAction {
        let index = app.ctl.active_workspace();
        let text = self.editor.text.clone();
        match self.target.clone() {
            MarkdownWorkbenchTarget::Document(path) => {
                TuiAppAction::SaveMarkdown { index, path, text }
            }
            MarkdownWorkbenchTarget::Workflow(target) => TuiAppAction::SaveWorkflowMarkdown {
                index,
                target,
                text,
            },
            MarkdownWorkbenchTarget::Spec { workspace, node } => TuiAppAction::Nmk(
                workspace,
                gsdv_core::nmk_view::NmkAction::SaveDoc {
                    node,
                    base: self.saved_text.clone(),
                    text,
                },
            ),
        }
    }
}

/// 全部 Markdown 工作台，key 由视图和 target 共同确定。
///
/// 适用场景：Workflow 上下两个编辑器与 Dir 编辑器并存。
#[derive(Debug, Default)]
pub(super) struct MarkdownWorkbenches {
    /// 稳定 key 到工作台状态。
    pub items: BTreeMap<String, MarkdownWorkbench>,
    /// 当前页面里接收键盘输入的工作台；只在路由画出它时生效（见 `editing`）。
    pub focused: Option<String>,
    /// 预览图表的悬停、焦点与拖动。
    pub chart_pointer: ChartPointer,
}

impl MarkdownWorkbenches {
    /// 同步一个工作台，脏草稿不会被后台刷新覆盖。
    ///
    /// 适用场景：Workflow tree 或 DocumentState 更新。示例：保存回显 -> 清 dirty。
    pub(super) fn sync(
        &mut self,
        key: String,
        target: MarkdownWorkbenchTarget,
        text: &str,
        saved_text: &str,
        editable: bool,
        markdown_file: Option<PathBuf>,
        save_error: Option<&str>,
    ) -> bool {
        let Some(item) = self.items.get_mut(&key) else {
            self.items.insert(
                key,
                MarkdownWorkbench {
                    target,
                    editor: termframe::widgets::TextArea {
                        text: text.to_string(),
                        cursor: text.len(),
                        follow_cursor: true,
                        ..termframe::widgets::TextArea::default()
                    },
                    markdown_cache: termframe::markdown::MarkdownCache::default(),
                    saved_text: saved_text.to_string(),
                    mode: MarkdownWorkbenchMode::Preview,
                    saving: false,
                    save_error: save_error.map(str::to_string),
                    editable,
                    markdown_file: markdown_file.clone(),
                    image_paths: collect_markdown_image_paths(text, markdown_file.as_deref()),
                    charts: ChartBlocks::default(),
                },
            );
            return true;
        };
        let mut changed = false;
        if item.editable != editable {
            item.editable = editable;
            changed = true;
        }
        if item.save_error.as_deref() != save_error {
            item.save_error = save_error.map(str::to_string);
            changed = true;
        }
        if item.target != target {
            if item.dirty() {
                return changed;
            }
            item.target = target;
            item.editor.text = text.to_string();
            item.saved_text = saved_text.to_string();
            item.editor.cursor = item.editor.text.len();
            item.editor.scroll = 0;
            item.editor.horizontal_scroll = 0;
            item.editor.preferred_column = None;
            item.editor.follow_cursor = true;
            item.saving = false;
            item.markdown_file = markdown_file;
            item.image_paths =
                collect_markdown_image_paths(&item.editor.text, item.markdown_file.as_deref());
            return true;
        }
        let markdown_file_changed = item.markdown_file != markdown_file;
        if markdown_file_changed {
            item.markdown_file = markdown_file;
            changed = true;
        }
        if item.saving && save_error.is_some() {
            item.saving = false;
            return true;
        }
        if !item.dirty() || (item.saving && item.editor.text == saved_text) {
            let text_changed = item.editor.text != text;
            let saved_text_changed = item.saved_text != saved_text;
            let saving_changed = item.saving;
            if text_changed {
                item.editor.text = text.to_string();
                // The new text may have another character across the old byte position.
                item.editor.cursor = item.editor.text.floor_char_boundary(item.editor.cursor);
            }
            if saved_text_changed {
                item.saved_text = saved_text.to_string();
            }
            item.saving = false;
            if text_changed || markdown_file_changed {
                item.image_paths =
                    collect_markdown_image_paths(&item.editor.text, item.markdown_file.as_deref());
            }
            changed |= text_changed || saved_text_changed || saving_changed;
        }
        changed
    }

    /// 移除已切走且没有草稿的工作台，避免加载期间继续显示旧文件。
    ///
    /// 适用场景：Dir 从 A 切到尚未加载的 B。示例：A 工作台 -> 空白等待 B。
    pub(super) fn remove_clean_target(
        &mut self,
        key: &str,
        target: &MarkdownWorkbenchTarget,
    ) -> bool {
        let should_remove = self
            .items
            .get(key)
            .is_some_and(|item| &item.target != target && !item.dirty());
        if !should_remove {
            return false;
        }
        self.items.remove(key);
        if self.focused.as_deref() == Some(key) {
            self.focused = None;
        }
        true
    }

    /// 判断当前路由画出的键盘目标是否处于编辑态；路由（页面）是焦点的唯一来源，
    /// 切走后留下的 `focused` 不会再抢按键。
    ///
    /// 适用场景：路由字符输入。示例：Dir 里编辑 -> true；切到 Agent 页（`shown` 为空）-> false。
    pub(super) fn editing(&self, shown: &[&str]) -> bool {
        self.focused
            .as_deref()
            .filter(|key| shown.contains(key))
            .and_then(|key| self.items.get(key))
            .is_some_and(|item| item.mode == MarkdownWorkbenchMode::Edit && item.editable)
    }

    /// 当前路由画出、且处于编辑态的键盘目标。
    ///
    /// 适用场景：按键与粘贴。示例：Dir 编辑 README -> Some(README 工作台)。
    fn editing_item(&mut self, shown: &[&str]) -> Option<&mut MarkdownWorkbench> {
        if !self.editing(shown) {
            return None;
        }
        self.focused
            .as_ref()
            .and_then(|focused| self.items.get_mut(focused))
    }

    /// 当前路由画出的工作台：未保存确认只看它们，保存、放弃也只作用于它们。
    ///
    /// 适用场景：离开拦截。示例：Agent 页 -> 空；Dir 页 -> README 草稿。
    pub(super) fn shown<'a>(
        &'a self,
        shown: &'a [&str],
    ) -> impl Iterator<Item = &'a MarkdownWorkbench> + 'a {
        shown.iter().filter_map(|key| self.items.get(*key))
    }

    /// `shown` 的可变版本。
    ///
    /// 适用场景：未保存确认里的 Save / Discard。示例：Dir 页 -> 只改 README 草稿。
    pub(super) fn shown_mut<'a>(
        &'a mut self,
        shown: &'a [&str],
    ) -> impl Iterator<Item = &'a mut MarkdownWorkbench> + 'a {
        self.items
            .iter_mut()
            .filter(move |(key, _)| shown.contains(&key.as_str()))
            .map(|(_, item)| item)
    }

    /// 编辑当前路由画出的键盘目标的文本与光标。
    ///
    /// 适用场景：无 modal 时的键盘输入。示例：Enter -> 插入换行；Agent 页 -> false（不吞键）。
    pub(super) fn handle_key(&mut self, key: KeyEvent, shown: &[&str]) -> bool {
        let Some(item) = self.editing_item(shown) else {
            return false;
        };
        match item.editor.handle_key(&key) {
            termframe::widgets::TextEvent::Escape => return true,
            termframe::widgets::TextEvent::Ignored => return false,
            termframe::widgets::TextEvent::Edited | termframe::widgets::TextEvent::Moved => {}
        }
        item.image_paths =
            collect_markdown_image_paths(&item.editor.text, item.markdown_file.as_deref());
        item.editor.follow_cursor = true;
        true
    }

    /// 粘贴到当前路由画出的编辑工作台。
    ///
    /// 适用场景：bracketed paste。示例：多行文本保持换行；Terminal 页 -> false（交给终端）。
    pub(super) fn paste(&mut self, text: &str, shown: &[&str]) -> bool {
        let Some(item) = self.editing_item(shown) else {
            return false;
        };
        item.editor.text.insert_str(item.editor.cursor, text);
        item.editor.cursor += text.len();
        item.editor.preferred_column = None;
        item.image_paths =
            collect_markdown_image_paths(&item.editor.text, item.markdown_file.as_deref());
        item.editor.follow_cursor = true;
        true
    }

    /// 把鼠标所在终端单元格换算为 UTF-8 文本光标。
    ///
    /// 适用场景：编辑态点击正文。示例：第 2 个可见字符 -> 对应字节边界。
    pub(super) fn place_cursor(&mut self, key: &str, column: u16, row: u16) -> bool {
        let Some(item) = self.items.get_mut(key) else {
            return false;
        };
        if item.mode != MarkdownWorkbenchMode::Edit || !item.editable {
            return false;
        }
        let target_line = item.editor.scroll.saturating_add(usize::from(row));
        let mut line_start = 0_usize;
        let mut selected = None;
        for (line_index, line) in item.editor.text.split('\n').enumerate() {
            if line_index == target_line {
                selected = Some(
                    line_start
                        + termframe::widgets::textarea::byte_index_at_column(
                            line,
                            usize::from(column),
                        ),
                );
                break;
            }
            line_start = line_start.saturating_add(line.len()).saturating_add(1);
        }
        item.editor.cursor = selected.unwrap_or(item.editor.text.len());
        item.editor.preferred_column = None;
        item.editor.follow_cursor = true;
        self.focused = Some(key.to_string());
        true
    }

    /// 滚动鼠标所在的 Markdown 工作台。
    ///
    /// 适用场景：Preview 与 Edit 共用滚轮。示例：向下 3 行 -> scroll + 3。
    pub(super) fn scroll(&mut self, key: &str, delta: i32) -> bool {
        let Some(item) = self.items.get_mut(key) else {
            return false;
        };
        item.editor.scroll = if delta.is_negative() {
            item.editor
                .scroll
                .saturating_sub(delta.unsigned_abs() as usize)
        } else {
            item.editor.scroll.saturating_add(delta as usize)
        };
        // 鼠标滚动用于浏览光标之外的内容，下一帧不能立刻弹回光标。
        item.editor.follow_cursor = false;
        true
    }
}

/// 绘制一个带工具栏的 Markdown 工作台。
///
/// 适用场景：Dir 右侧、Workflow task/step 工作台。示例：Edit 时绘制原文和光标。
pub(super) fn draw_markdown_workbench(
    language: AppLanguage,
    workbenches: &mut MarkdownWorkbenches,
    key: &str,
    frame: &mut [RenderLine],
    rect: TuiRect,
    hit_regions: &mut Vec<HitRegion>,
    images: &local_image::LocalImageStore,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    let focused_chart = workbenches
        .chart_pointer
        .focused
        .as_ref()
        .filter(|(focused_key, _)| focused_key == key)
        .map(|(_, id)| *id);
    let hovered_chart = workbenches
        .chart_pointer
        .hovered
        .as_ref()
        .filter(|(hovered_key, _)| hovered_key == key)
        .map(|(_, id)| *id);
    let Some(item) = workbenches.items.get_mut(key) else {
        return;
    };
    let toolbar = [
        (
            "Preview",
            HitAction::MarkdownPreview(key.to_string()),
            item.mode == MarkdownWorkbenchMode::Preview,
        ),
        (
            "Edit",
            HitAction::MarkdownEdit(key.to_string()),
            item.mode == MarkdownWorkbenchMode::Edit,
        ),
        ("Save", HitAction::MarkdownSave(key.to_string()), false),
        (
            "Discard",
            HitAction::MarkdownDiscard(key.to_string()),
            false,
        ),
        (
            "Exit Markdown",
            HitAction::MarkdownExit(key.to_string()),
            false,
        ),
    ];
    let mut x = rect.x;
    for (label, action, active) in toolbar {
        let text = format!("[{}]", i18n::text(language, label));
        let width = display_width(&text) as u16;
        styled_overlay_text(
            frame,
            rect.y,
            x,
            &text,
            if active {
                (255, 255, 255)
            } else {
                (148, 163, 184)
            },
            if active { (37, 99, 235) } else { (15, 23, 42) },
            active,
        );
        hit_regions.push(HitRegion {
            rect: TuiRect {
                x,
                y: rect.y,
                width,
                height: 1,
            },
            left: if label == "Edit" && !item.editable {
                None
            } else {
                Some(action)
            },
            right: None,
        });
        x = x.saturating_add(width).saturating_add(1);
    }
    if item.dirty() && rect.width > 2 {
        styled_overlay_text(
            frame,
            rect.y,
            rect.x + rect.width - 2,
            "*",
            (250, 204, 21),
            (11, 16, 22),
            true,
        );
    }
    if let Some(error) = item.save_error.as_deref() {
        let status = clip_text(error, rect.width.saturating_sub(2));
        let status_width = display_width(&status) as u16;
        styled_overlay_text(
            frame,
            rect.y,
            rect.x + rect.width.saturating_sub(status_width),
            &status,
            (254, 202, 202),
            (127, 29, 29),
            true,
        );
    }
    let content = TuiRect {
        x: rect.x,
        y: rect.y.saturating_add(1),
        width: rect.width,
        height: rect.height.saturating_sub(1),
    };
    // Preview 也需要同一命中区承接滚轮；点击定位仅在 Edit 内生效。
    // 先登记：预览里的图表区域后登记，鼠标命中时位于上层。
    hit_regions.push(HitRegion {
        rect: content,
        left: Some(HitAction::MarkdownPlaceCursor {
            key: key.to_string(),
            origin_x: content.x,
            origin_y: content.y,
        }),
        right: None,
    });
    match item.mode {
        MarkdownWorkbenchMode::Preview => {
            let mut charts = TuiChartRenderer {
                workbench: key,
                charts: &mut item.charts,
                viewport_rows: 0,
                focused: focused_chart,
                hovered: hovered_chart,
                hit_regions,
                now: Instant::now(),
            };
            draw_markdown_preview(
                &item.editor.text,
                &mut item.editor.scroll,
                &mut item.markdown_cache,
                &item.image_paths,
                &mut charts,
                frame,
                content,
                images,
            );
            if let Some(document) = &item.markdown_file
                && item.editor.text.contains(gsdv_core::panel::refs::MARK)
            {
                for (rect, uuid) in super::panel_refs::link(frame, content) {
                    let document = document.clone();
                    hit_regions.push(HitRegion {
                        rect,
                        left: Some(HitAction::OpenPanelRef { document, uuid }),
                        right: None,
                    });
                }
            }
        }
        MarkdownWorkbenchMode::Edit => {
            draw_markdown_editor(item, frame, content);
        }
    }
}

/// 绘制带本地图片的 Markdown 预览。
///
/// 适用场景：TUI 没有 Kitty/Sixel 时使用 TrueColor 半块字符。示例：PNG -> ANSI 预览。
#[allow(clippy::too_many_arguments)]
fn draw_markdown_preview(
    text: &str,
    scroll: &mut usize,
    markdown_cache: &mut termframe::markdown::MarkdownCache,
    image_paths: &[PathBuf],
    charts: &mut TuiChartRenderer<'_>,
    frame: &mut [RenderLine],
    rect: TuiRect,
    images: &local_image::LocalImageStore,
) {
    let mut y = rect.y;
    let mut remaining = rect.height;
    for path in image_paths {
        let Some(image) = images.ready(path) else {
            continue;
        };
        if remaining < 4 {
            break;
        }
        let image_height = remaining.min(10);
        let used = draw_decoded_image(
            frame,
            TuiRect {
                x: rect.x,
                y,
                width: rect.width,
                height: image_height,
            },
            image,
        );
        y = y.saturating_add(used).saturating_add(1);
        remaining = rect.y.saturating_add(rect.height).saturating_sub(y);
    }
    charts.viewport_rows = remaining;
    termframe::markdown::draw_with(
        frame,
        markdown_cache,
        text,
        TuiRect {
            x: rect.x,
            y,
            width: rect.width,
            height: remaining,
        },
        scroll,
        &tui_markdown_palette().to_termframe(),
        charts,
    );
}

/// 用 ANSI TrueColor 半块字符绘制一张已解码图片。
///
/// 适用场景：TUI Markdown 和 socket gallery。示例：上下两个像素 -> 一个 `▀` 字符。
pub(super) fn draw_decoded_image(
    frame: &mut [RenderLine],
    rect: TuiRect,
    image: &local_image::DecodedLocalImage,
) -> u16 {
    termframe::image::draw_halfblocks(
        frame,
        rect,
        termframe::image::RgbaImage {
            width: image.width,
            height: image.height,
            rgba: &image.rgba,
        },
        termframe::Rgb(11, 16, 22),
    )
}

/// 解析 Markdown 图片地址并转换成本地绝对路径。
///
/// 适用场景：文本或基准文件变化时更新，不在 draw 中解析。示例：`![x](a.png)` -> 绝对路径。
fn collect_markdown_image_paths(markdown: &str, markdown_file: Option<&Path>) -> Vec<PathBuf> {
    let Some(markdown_file) = markdown_file else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for event in markdoc::parse::events(markdown) {
        if let Event::Start(Tag::Image { dest_url, .. }) = event
            && let Some(path) = local_image::resolve_markdown_image(markdown_file, &dest_url)
            && !paths.contains(&path)
        {
            paths.push(path);
        }
    }
    paths
}

/// 绘制纯文本 Markdown 编辑器。
///
/// 适用场景：终端输入只修改本地草稿。示例：光标所在字符使用反色背景。
fn draw_markdown_editor(item: &mut MarkdownWorkbench, frame: &mut [RenderLine], rect: TuiRect) {
    let palette = tui_markdown_palette();
    item.editor.draw(
        frame,
        rect,
        termframe::Style::new()
            .fg(palette.body)
            .bg(palette.background),
        termframe::Style::new()
            .fg(palette.background)
            .bg(palette.body)
            .bold(),
    );
}
