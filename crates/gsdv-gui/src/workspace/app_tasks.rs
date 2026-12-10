//! 后台任务派发和异步结果 glue。
//!
//! 本模块只负责把阻塞 IO、文件扫描、terminal 创建等工作派发到
//! 后台，并在完成后投递 `AppEvent`；不能直接从后台修改 UI 状态。

use super::*;
use crate::workspace::hook;
use std::fs;

impl GsdvGuiApp {
    /// 派发设置 UI 控件请求的持久化任务。
    pub(super) fn process_pending_settings_side_effects(&mut self, ctx: &egui::Context) {
        if self.common.pending_runtime_settings_save {
            self.common.pending_runtime_settings_save = false;
            // 设置编辑已入队；禁用时在同一 drain 内复位时钟并移除旧的休息浮层。
            if !self.common.runtime_settings.pomodoro_enabled {
                self.common.pomodoro.start_working(Instant::now());
            }
            self.sync_pomodoro_overlay();
            self.spawn_runtime_settings_save(self.common.runtime_settings.clone());
        }
        if self.common.pending_language_settings_save {
            self.common.pending_language_settings_save = false;
            self.spawn_app_language_save(self.common.app_language);
        }
        if self.pending_font_settings_save {
            self.pending_font_settings_save = false;
            self.spawn_runtime_fonts_apply_task(ctx, self.font_settings.clone());
            let settings = self.font_settings.clone();
            gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
                let _ =
                    gsdv_core::task::spawn_blocking(move || data::save_font_settings(&settings))
                        .await;
            });
        }
        if self.common.pending_network_settings_save {
            self.common.pending_network_settings_save = false;
            self.spawn_network_settings_save(self.common.workspace.network_settings.clone());
        }
        if self.common.pending_remote_server_restart {
            self.common.pending_remote_server_restart = false;
            self.restart_remote_server(ctx, true);
        }
        if self.common.pending_default_agent_kind_save {
            self.common.pending_default_agent_kind_save = false;
            self.spawn_default_agent_kind_save(self.common.default_agent_kind);
        }
    }

    /// 为 UI 输入中编辑过的文档重建 Markdown 派生数据。
    pub(super) fn process_pending_markdown_reparse(&mut self, ctx: &egui::Context) {
        let pending = std::mem::take(&mut self.pending_markdown_reparse);
        for ws in pending {
            let Some(text) = self
                .common
                .workspace
                .slots
                .iter()
                .find(|slot| slot.id == ws)
                .map(|slot| slot.document.text.clone())
            else {
                continue;
            };
            self.spawn_markdown_reparse_task(ctx, ws, text);
        }
    }

    /// 处理 UI 控件发出的 Markdown outline 折叠请求。
    pub(super) fn process_pending_markdown_outline_collapse(&mut self) {
        let pending = std::mem::take(&mut self.pending_markdown_outline_collapse);
        let mut changed = false;
        for ws in pending {
            if let Some(slot) = self
                .common
                .workspace
                .slots
                .iter_mut()
                .find(|slot| slot.id == ws)
            {
                slot.document.markdown_outline_collapsed = true;
                slot.data.markdown_outline_collapsed = true;
                changed = true;
            }
        }
        if changed {
            self.mark_workspace_store_dirty();
        }
    }

    /// 处理 IME fallback 请求的下一帧 repaint。
    pub(super) fn process_pending_input_repaint(&mut self, _ctx: &egui::Context) {
        if !self.pending_input_repaint {
            return;
        }
        self.pending_input_repaint = false;
        self.request_app_repaint();
    }

    /// 后台读取字体文件并构建 egui 字体定义。
    pub(super) fn spawn_runtime_fonts_apply_task(
        &self,
        ctx: &egui::Context,
        settings: FontSettings,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let event_settings = settings.clone();
            let fonts =
                gsdv_core::task::spawn_blocking(move || build_runtime_font_definitions(&settings))
                    .await;
            if let Ok(fonts) = fonts {
                let _ = tx.send(AppEvent::RuntimeFontsPrepared {
                    settings: event_settings,
                    fonts,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// 将 Markdown 解析派发到 egui update 路径之外。
    pub(super) fn spawn_markdown_reparse_task(
        &self,
        ctx: &egui::Context,
        ws: WorkspaceId,
        text: String,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let fonts = ctx.clone();
        let dark = self.common.workspace.theme_mode == theme::ThemeMode::Dark;
        let origin = self.markdown_origin(
            self.common
                .workspace
                .slots
                .iter()
                .find(|slot| slot.id == ws)
                .and_then(|slot| slot.document.absolute_path.as_deref()),
        );
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let result = gsdv_core::task::spawn_blocking(move || {
                let source_hash = markdown_text_hash(&text);
                let outline_entries = markdown_outline_entries(&text);
                let mut preview_blocks = markdown_preview::parse(&text);
                // mermaid 块在后台读 `file=`、布局（egui 字形测量），UI 线程只画。
                markdown_diagram::layout_blocks_themed(
                    &mut preview_blocks,
                    Some(&fonts),
                    origin.as_ref(),
                    dark,
                );
                (source_hash, outline_entries, preview_blocks)
            })
            .await;
            if let Ok((source_hash, outline_entries, preview_blocks)) = result {
                let _ = tx.send(AppEvent::MarkdownParsed {
                    ws,
                    source_hash,
                    outline_entries,
                    preview_blocks,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches Markdown file loading and parsing away from update.
    pub(super) fn spawn_document_load_task(
        &self,
        ws: WorkspaceId,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let fonts = self.common.app_repaint_ctx.clone();
        let dark = self.common.workspace.theme_mode == theme::ThemeMode::Dark;
        let origin = self.markdown_origin(Some(&absolute));
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let result = match tokio::fs::read_to_string(&absolute).await {
                Ok(text) => gsdv_core::task::spawn_blocking(move || {
                    let mut preview_blocks = markdown_preview::parse(&text);
                    markdown_diagram::layout_blocks_themed(
                        &mut preview_blocks,
                        fonts.as_ref(),
                        origin.as_ref(),
                        dark,
                    );
                    LoadedDocument {
                        text: shared::LoadedText {
                            outline_entries: markdown_outline_entries(&text),
                            text,
                        },
                        preview_blocks,
                    }
                })
                .await
                .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(AppEvent::DocumentLoaded {
                ws,
                path,
                absolute,
                markdown_outline_collapsed,
                result,
            });
            // The request is made by the task because completion may happen
            // after the dispatch-triggered frame has already been consumed.
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 派发最近 Markdown diff prompt 构建任务。
    pub(super) fn spawn_recent_markdown_diff_prompt_task(
        &self,
        ctx: &egui::Context,
        workspace_root: PathBuf,
        recent_paths: Vec<PathBuf>,
        since_ms: u128,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let result = gsdv_core::task::spawn_blocking(move || {
                build_recent_markdown_diff_prompt(&workspace_root, &recent_paths, since_ms)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::Workspace(
                WorkspaceEvent::MarkdownDiffPromptBuilt { result },
            ));
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches explicit filesystem mutations away from update.
    pub(super) fn spawn_file_mutation_task(&self, task: FileMutationTask) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let event = match task {
                FileMutationTask::CreateMarkdown {
                    ws,
                    absolute_dir,
                    absolute_file,
                    target,
                    content,
                } => {
                    let result = async {
                        tokio::fs::create_dir_all(&absolute_dir)
                            .await
                            .map_err(|error| error.to_string())?;
                        tokio::fs::write(&absolute_file, content)
                            .await
                            .map_err(|error| error.to_string())
                    }
                    .await;
                    FileMutationResult::CreateMarkdown { ws, target, result }
                }
                FileMutationTask::CreateFolder { ws, absolute_dir } => {
                    let result = tokio::fs::create_dir_all(absolute_dir)
                        .await
                        .map_err(|error| error.to_string());
                    FileMutationResult::CreateFolder { ws, result }
                }
                FileMutationTask::Rename {
                    ws,
                    absolute,
                    target,
                    old_relative,
                    new_relative,
                } => {
                    let result = tokio::fs::rename(absolute, target)
                        .await
                        .map_err(|error| error.to_string());
                    FileMutationResult::Rename {
                        ws,
                        old_relative,
                        new_relative,
                        result,
                    }
                }
                FileMutationTask::DeletePath {
                    ws,
                    path,
                    absolute,
                    is_dir,
                } => {
                    // 触发条件：outline 目录节点确认删除。
                    // 不能统一调用 remove_file：目录需要递归删除，文件则不应误删目录内容。
                    // 防止副作用：保持文件和目录删除语义分离，避免删除操作直接失败或越界。
                    let result = if is_dir {
                        tokio::fs::remove_dir_all(absolute).await
                    } else {
                        tokio::fs::remove_file(absolute).await
                    }
                    .map_err(|error| error.to_string());
                    FileMutationResult::DeletePath {
                        ws,
                        path,
                        is_dir,
                        result,
                    }
                }
            };
            let _ = tx.send(AppEvent::Workspace(WorkspaceEvent::FileMutationFinished(
                event,
            )));
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// Dispatches screenshot image persistence away from update.
    pub(super) fn spawn_screenshot_save_task(&self, path: PathBuf, image: Arc<egui::ColorImage>) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let event_path = path.clone();
            let result = gsdv_core::task::spawn_blocking(move || {
                save_color_image_png(&path, &image)?;
                fs::write(screenshot_latest_path(), path.to_string_lossy().as_ref())
                    .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ScreenshotSaved {
                path: event_path,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// Dispatches optional screenshot request file IO away from update.
    pub(super) fn spawn_screenshot_request_load_task(&mut self, ctx: &egui::Context) {
        self.screenshot_request_read_in_flight = true;
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let request_path = screenshot_request_path();
            let result = match tokio::fs::read_to_string(&request_path).await {
                Ok(command) => match tokio::fs::remove_file(&request_path).await {
                    Ok(()) => Ok(Some(command)),
                    Err(error) => Err(error.to_string()),
                },
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(AppEvent::ScreenshotRequestLoaded { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }
}

/// Builds the text pasted to Agent for recent Markdown diff context.
fn build_recent_markdown_diff_prompt(
    workspace_root: &Path,
    recent_paths: &[PathBuf],
    since_ms: u128,
) -> Result<String, String> {
    let candidates = recent_markdown_diff_candidates(workspace_root, recent_paths);
    if candidates.is_empty() {
        return Ok(String::new());
    }
    let Some(dir) = data::workspace_markdown_diffs_dir(workspace_root) else {
        return Ok(String::new());
    };
    let mut entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(format!("Failed to read {}: {error}", dir.display())),
    };

    let mut groups = BTreeMap::<String, Vec<(u128, String, String)>>::new();
    while let Some(entry) = entries
        .next()
        .transpose()
        .map_err(|error| format!("Failed to read {}: {error}", dir.display()))?
    {
        let file_type = entry
            .file_type()
            .map_err(|error| format!("Failed to inspect {}: {error}", entry.path().display()))?;
        if !file_type.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        let Some((path, timestamp)) =
            parse_markdown_diff_file_name(&file_name, &candidates, since_ms)
        else {
            continue;
        };
        let content = fs::read_to_string(entry.path())
            .map_err(|error| format!("Failed to read {}: {error}", file_name))?;
        if content.trim().is_empty() {
            continue;
        }
        groups
            .entry(path)
            .or_default()
            .push((timestamp, file_name, content));
    }
    Ok(format_recent_markdown_diff_prompt(groups))
}

/// Maps recent Markdown paths to their absolute-path hash prefixes.
fn recent_markdown_diff_candidates(
    workspace_root: &Path,
    recent_paths: &[PathBuf],
) -> BTreeMap<String, String> {
    let mut candidates = BTreeMap::new();
    for path in recent_paths {
        let absolute = resolve_workspace_path(workspace_root, path);
        let hash = data::stable_path_hash(&absolute);
        candidates.insert(hash, path.to_string_lossy().to_string());
    }
    candidates
}

/// Parses a diff filename and returns its recent Markdown path plus timestamp.
fn parse_markdown_diff_file_name(
    file_name: &str,
    candidates: &BTreeMap<String, String>,
    since_ms: u128,
) -> Option<(String, u128)> {
    let stem = file_name.strip_suffix(".diff")?;
    let (hash, rest) = stem.split_once('-')?;
    let path = candidates.get(hash)?.clone();
    let timestamp_text = rest
        .split_once('-')
        .map_or(rest, |(timestamp, _)| timestamp);
    let timestamp = timestamp_text.parse::<u128>().ok()?;
    (timestamp > since_ms).then_some((path, timestamp))
}

/// Formats Markdown diff groups for direct Agent input.
fn format_recent_markdown_diff_prompt(
    mut groups: BTreeMap<String, Vec<(u128, String, String)>>,
) -> String {
    let mut output = String::new();
    for (path, entries) in &mut groups {
        entries.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(path);
        output.push('\n');
        for (timestamp, _file_name, content) in entries {
            output.push_str("\ntime: ");
            output.push_str(&timestamp.to_string());
            output.push('\n');
            output.push_str(content.trim_end());
            output.push('\n');
        }
    }
    output
}

#[cfg(all(test, unix))]
#[path = "app_tasks_test.rs"]
mod app_tasks_test;

pub(super) use shared::tasks::*;
