//! 后台任务派发和异步结果 glue。
//!
//! 本模块只负责把阻塞 IO、文件扫描、terminal/reviewer 创建等工作派发到
//! 后台，并在完成后投递 `AppEvent`；不能直接从后台修改 UI 状态。

use super::*;
use crate::gui::hook;
use similar::TextDiff;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

/// Prompt used for the quick Agent input translation helper.
const AGENT_INPUT_TRANSLATION_PROMPT: &str = "I’m a software developer. Please translate the following content into English. Don’t make it too stiff; just give me a natural translation quickly, with no extra output. Preserve the full structure, line order, bullets, indentation, and line breaks. If the input has multiple lines, the output must also have multiple corresponding lines, not one merged sentence. Keep existing English lines unchanged unless small grammar cleanup is needed. The final answer must be entirely English except image markers. Markers like {#1}, {#2}, etc. are image placeholders. Keep those markers exactly as-is, do not translate or remove them.";
/// Fast translation model used only by the Agent input helper.
const AGENT_INPUT_TRANSLATION_MODEL: &str = "gpt-5.4-mini";

impl GsdvGuiApp {
    /// 启动 app 级 hook server，接收 Helix 等外部 hook 数据。
    pub(super) fn spawn_external_hook_server(&self, repaint_ctx: egui::Context) {
        let tx = self.app_event_tx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            if let Err(error) = run_external_hook_server(tx, repaint_ctx, repaint_controller).await
            {
                eprintln!("gsdv hook server failed: {error}");
            }
        });
    }

    /// 派发未提交文件变化触发的 reviewer 刷新任务。
    pub(super) fn spawn_reviewer_uncommitted_refresh_tasks(
        &mut self,
        ctx: &egui::Context,
        dirty_workspaces: BTreeSet<usize>,
    ) {
        for index in dirty_workspaces {
            self.spawn_indexed_reviewer_adapter_task(
                ctx,
                index,
                ReviewerAdapterTask::RefreshUncommitted,
                ReviewerAdapterTaskEffect::None,
            );
        }
    }

    /// workspace 文件变化后重载未被本地编辑污染的 Markdown 文档。
    pub(super) fn reload_clean_selected_documents(
        &mut self,
        ctx: &egui::Context,
        dirty_workspaces: &BTreeSet<usize>,
    ) {
        for index in dirty_workspaces {
            let Some(workspace) = self.workspaces.get(*index) else {
                continue;
            };
            let Some(path) = workspace.selected_file.clone() else {
                continue;
            };
            let clean_selected_document = self.documents.get(*index).is_some_and(|document| {
                document.path.as_ref() == Some(&path) && !document.is_dirty()
            });
            if !clean_selected_document {
                continue;
            }
            // 触发条件: notify 只知道 workspace 有文件变化。
            // 不能走常规路径: 当前文档路径没变，ensure 不会重读。
            // 防止: 外部保存后 editor/preview 继续显示旧内容。
            let absolute = resolve_workspace_path(&workspace.path, &path);
            let markdown_outline_collapsed = workspace.markdown_outline_collapsed;
            self.spawn_document_load_task(*index, path, absolute, markdown_outline_collapsed);
        }
        self.request_app_repaint();
    }

    /// Dispatches outline refreshes whose workspace roots emitted filesystem events.
    pub(super) fn spawn_outline_refresh_tasks(
        &mut self,
        ctx: &egui::Context,
        dirty_workspaces: BTreeSet<usize>,
    ) {
        for index in dirty_workspaces {
            if !self.outline_refreshes_in_flight.insert(index) {
                self.pending_outline_refreshes.insert(index);
                continue;
            }
            let Some(workspace) = self.workspaces.get(index) else {
                self.outline_refreshes_in_flight.remove(&index);
                continue;
            };
            let workspace_path = workspace.path.clone();
            let attached_outline_dirs = workspace.attached_outline_dirs.clone();
            let selected_file = workspace.selected_file.clone();
            let outline = workspace.outline.clone();
            let tx = self.app_event_tx.clone();
            let repaint_ctx = ctx.clone();
            let repaint_controller = self.repaint_controller.clone();
            self.background_runtime.spawn(async move {
                let result = tokio::task::spawn_blocking(move || {
                    data::refresh_workspace_outline_parts(
                        &workspace_path,
                        &attached_outline_dirs,
                        &outline,
                        selected_file,
                    )
                })
                .await;
                if let Ok((workspace_path, outline, selected_file)) = result {
                    let _ = tx.send(AppEvent::WorkspaceOutlineRefreshed {
                        index,
                        workspace_path,
                        outline,
                        selected_file,
                    });
                }
                repaint_controller.request_repaint(&repaint_ctx);
            });
        }
    }

    /// 将 reviewer adapter 加载派发到 render 之外。
    pub(super) fn process_pending_reviewer_loads(&mut self, ctx: &egui::Context) {
        let pending = std::mem::take(&mut self.pending_reviewer_loads);
        for index in pending {
            if self
                .reviewer_adapters
                .get(index)
                .is_some_and(Option::is_some)
                || self.reviewer_loads_in_flight.contains(&index)
                || self.reviewer_adapter_tasks_in_flight.contains(&index)
            {
                continue;
            }
            let Some(workspace) = self.workspaces.get(index) else {
                continue;
            };
            self.spawn_reviewer_adapter_load_task(ctx, index, workspace.path.clone());
        }
    }

    /// 派发设置 UI 控件请求的持久化任务。
    pub(super) fn process_pending_settings_side_effects(&mut self, ctx: &egui::Context) {
        if self.pending_runtime_settings_save {
            self.pending_runtime_settings_save = false;
            // 设置编辑已入队；禁用时在同一 drain 内复位时钟并移除旧的休息浮层。
            if !self.runtime_settings.pomodoro_enabled {
                self.pomodoro.start_working(Instant::now());
            }
            self.sync_pomodoro_overlay();
            self.spawn_runtime_settings_save(self.runtime_settings.clone());
        }
        if self.pending_language_settings_save {
            self.pending_language_settings_save = false;
            self.spawn_app_language_save(self.app_language);
        }
        if self.pending_font_settings_save {
            self.pending_font_settings_save = false;
            self.spawn_runtime_fonts_apply_task(ctx, self.font_settings.clone());
            self.spawn_font_settings_save(self.font_settings.clone());
        }
        if self.pending_network_settings_save {
            self.pending_network_settings_save = false;
            self.spawn_network_settings_save(self.network_settings.clone());
        }
        if self.pending_remote_server_restart {
            self.pending_remote_server_restart = false;
            self.restart_remote_server(ctx, true);
        }
        if self.pending_default_agent_kind_save {
            self.pending_default_agent_kind_save = false;
            self.spawn_default_agent_kind_save(self.default_agent_kind);
        }
    }

    /// 为 UI 输入中编辑过的文档重建 Markdown 派生数据。
    pub(super) fn process_pending_markdown_reparse(&mut self, ctx: &egui::Context) {
        let pending = std::mem::take(&mut self.pending_markdown_reparse);
        for index in pending {
            let Some(text) = self
                .documents
                .get(index)
                .map(|document| document.text.clone())
            else {
                continue;
            };
            self.spawn_markdown_reparse_task(ctx, index, text);
        }
    }

    /// 处理 UI 控件发出的 Markdown outline 折叠请求。
    pub(super) fn process_pending_markdown_outline_collapse(&mut self, ctx: &egui::Context) {
        let pending = std::mem::take(&mut self.pending_markdown_outline_collapse);
        let mut changed = false;
        for index in pending {
            if let Some(document) = self.documents.get_mut(index) {
                document.markdown_outline_collapsed = true;
                changed = true;
            }
            if let Some(workspace) = self.workspaces.get_mut(index) {
                workspace.markdown_outline_collapsed = true;
                changed = true;
            }
        }
        if changed {
            self.mark_workspace_store_dirty();
        }
    }

    /// 保存 memo 编辑器请求的 memo 修改。
    pub(super) fn process_pending_memo_saves(&mut self, ctx: &egui::Context) {
        let pending = std::mem::take(&mut self.pending_memo_saves);
        for index in pending {
            let Some(workspace) = self.workspaces.get(index) else {
                continue;
            };
            self.spawn_memo_save_task(ctx, index, workspace.path.clone(), workspace.memo.clone());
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
        self.background_runtime.spawn(async move {
            let event_settings = settings.clone();
            let fonts =
                tokio::task::spawn_blocking(move || build_runtime_font_definitions(&settings))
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

    /// 后台规范化并加载待添加的 workspace。
    pub(super) fn spawn_workspace_add_task(
        &self,
        ctx: &egui::Context,
        path: PathBuf,
        agent_kind: AgentKind,
        existing_paths: Vec<PathBuf>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let path = path.canonicalize().unwrap_or(path);
                if let Some((index, existing_path)) =
                    existing_paths
                        .into_iter()
                        .enumerate()
                        .find(|(_, existing_path)| {
                            existing_path
                                .canonicalize()
                                .unwrap_or_else(|_| existing_path.clone())
                                == path
                        })
                {
                    return WorkspaceAddTaskResult::Existing {
                        index,
                        path: existing_path,
                    };
                }
                WorkspaceAddTaskResult::New {
                    workspace: Box::new(data::new_workspace(path, agent_kind)),
                }
            })
            .await
            .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::WorkspaceAddPrepared { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// 后台规范化并加载本地 workspace 切换目录结果。
    ///
    /// 适用场景：右键 workspace rail 切换当前槽位的 root。
    /// 例：`/repo/a -> /repo/b` 会生成新 root 的目录派生状态。
    pub(super) fn spawn_workspace_directory_change_task(
        &self,
        ctx: &egui::Context,
        index: usize,
        old_path: PathBuf,
        new_path: PathBuf,
        agent_kind: AgentKind,
        existing_paths: Vec<(usize, PathBuf)>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let canonical_new = new_path.canonicalize().unwrap_or(new_path);
                let canonical_old = old_path.canonicalize().unwrap_or_else(|_| old_path.clone());
                if canonical_new == canonical_old {
                    return WorkspaceDirectoryChangeTaskResult::Unchanged { index, old_path };
                }
                if let Some((existing_index, existing_path)) =
                    existing_paths.into_iter().find(|(_, existing_path)| {
                        existing_path
                            .canonicalize()
                            .unwrap_or_else(|_| existing_path.clone())
                            == canonical_new
                    })
                {
                    return WorkspaceDirectoryChangeTaskResult::Existing {
                        index: existing_index,
                        path: existing_path,
                    };
                }
                WorkspaceDirectoryChangeTaskResult::Changed {
                    index,
                    old_path,
                    directory: Box::new(data::new_workspace(canonical_new, agent_kind)),
                }
            })
            .await
            .map_err(|error| error.to_string());
            let _ = tx.send(AppEvent::WorkspaceDirectoryChangePrepared { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Markdown 文件里 `file=` 引用的解析起点（文件路径 + 最深的 workspace 根）。只比较路径、不做 IO，
    /// 规范化与越界检查在后台解析时做。
    ///
    /// 示例：`/ws/docs/a.md`、workspace `/ws` -> `Origin { file: /ws/docs/a.md, workspace: Some(/ws) }`；
    /// 没有磁盘路径 -> `None`。
    pub(super) fn markdown_origin(
        &self,
        file: Option<&std::path::Path>,
    ) -> Option<termchart::source::Origin> {
        crate::gui::chart_block::chart_origin(
            file,
            self.workspaces
                .iter()
                .map(|workspace| workspace.path.as_path()),
        )
    }

    /// 将 Markdown 解析派发到 egui update 路径之外。
    pub(super) fn spawn_markdown_reparse_task(
        &self,
        ctx: &egui::Context,
        index: usize,
        text: String,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let fonts = ctx.clone();
        let dark = self.theme_mode == theme::ThemeMode::Dark;
        let origin = self.markdown_origin(
            self.documents
                .get(index)
                .and_then(|document| document.absolute_path.as_deref()),
        );
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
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
                    index,
                    source_hash,
                    outline_entries,
                    preview_blocks,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches memo persistence away from the egui update path.
    pub(super) fn spawn_memo_save_task(
        &self,
        ctx: &egui::Context,
        index: usize,
        workspace_path: PathBuf,
        memo: String,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let error = async {
                let path = data::workspace_memo_path(&workspace_path)?;
                if let Some(parent) = path.parent()
                    && let Err(error) = tokio::fs::create_dir_all(parent).await
                {
                    return Some(error.to_string());
                }
                tokio::fs::write(path, memo)
                    .await
                    .err()
                    .map(|error| error.to_string())
            }
            .await;
            let _ = tx.send(AppEvent::MemoSaved { index, error });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches Markdown file loading and parsing away from update.
    pub(super) fn spawn_document_load_task(
        &self,
        index: usize,
        path: PathBuf,
        absolute: PathBuf,
        markdown_outline_collapsed: bool,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let fonts = self.app_repaint_ctx.clone();
        let dark = self.theme_mode == theme::ThemeMode::Dark;
        let origin = self.markdown_origin(Some(&absolute));
        self.background_runtime.spawn(async move {
            let result = match tokio::fs::read_to_string(&absolute).await {
                Ok(text) => tokio::task::spawn_blocking(move || {
                    let mut preview_blocks = markdown_preview::parse(&text);
                    markdown_diagram::layout_blocks_themed(
                        &mut preview_blocks,
                        fonts.as_ref(),
                        origin.as_ref(),
                        dark,
                    );
                    LoadedDocument {
                        outline_entries: markdown_outline_entries(&text),
                        preview_blocks,
                        text,
                    }
                })
                .await
                .map_err(|error| error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = tx.send(AppEvent::DocumentLoaded {
                index,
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

    /// Dispatches Markdown file saving away from update.
    pub(super) fn spawn_document_save_task(
        &self,
        index: usize,
        workspace_root: PathBuf,
        path: PathBuf,
        absolute: PathBuf,
        previous_text: String,
        text: String,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::fs::write(&absolute, text.as_bytes())
                .await
                .map_err(|error| format!("Failed to save {}: {error}", absolute.display()));
            let diff_history_error = if result.is_ok() {
                save_markdown_diff_history(&workspace_root, &path, &absolute, &previous_text, &text)
                    .await
                    .err()
            } else {
                None
            };
            let _ = tx.send(AppEvent::DocumentSaved {
                index,
                path,
                text,
                result,
                diff_history_error,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 将关闭 workspace 的 sidecar 删除派发到后台。
    pub(super) fn spawn_workspace_close_sidecar_delete_task(
        &self,
        ctx: &egui::Context,
        index: usize,
        workspace_path: PathBuf,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let event_workspace_path = workspace_path.clone();
            let result = tokio::task::spawn_blocking(move || {
                delete_workspace_close_sidecars(&workspace_path)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::WorkspaceCloseSidecarsDeleted {
                index,
                workspace_path: event_workspace_path,
                result,
            });
            repaint_controller.request_repaint(&repaint_ctx);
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
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                build_recent_markdown_diff_prompt(&workspace_root, &recent_paths, since_ms)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::MarkdownDiffPromptBuilt { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches current Agent input translation through the configured AI backend.
    pub(super) fn spawn_agent_input_translation_task(
        &mut self,
        popup_id: uiloop::OverlayId,
        ctx: &egui::Context,
        workspace_index: usize,
        agent_slot: AgentSlotId,
        source_text: String,
        content: String,
        source_has_images: bool,
    ) {
        let client = match self.agent_input_translation_client() {
            Ok(client) => client,
            Err(error) => {
                self.queue_app_event(AppEvent::AgentInputTranslationFinished {
                    popup_id,
                    workspace_index,
                    agent_slot,
                    source_text,
                    source_has_images,
                    result: Err(error),
                });
                return;
            }
        };
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = translate_agent_input_with_ai(client, content).await;
            let _ = tx.send(AppEvent::AgentInputTranslationFinished {
                popup_id,
                workspace_index,
                agent_slot,
                source_text,
                source_has_images,
                result,
            });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Returns the reusable Codex client used by quick Agent input translation.
    fn agent_input_translation_client(&mut self) -> Result<crate::ai::CodexClient, String> {
        let allow_http_fallback = self.runtime_settings.codex_responses_http_fallback_enabled;
        let cache_valid = self
            .agent_input_translation_client
            .as_ref()
            .is_some_and(|cache| {
                cache.network_settings == self.network_settings
                    && cache.allow_http_fallback == allow_http_fallback
            });
        if !cache_valid {
            let http = codex_auth_client(&self.network_settings)?;
            let mut remote = crate::ai::CodexRemote::new("gsdv-agent-input-translation");
            // 触发条件：快捷翻译需要低延迟，而不是默认 Agent 的重模型。
            // 不能复用 Codex 默认模型：默认模型服务长任务和复杂编码判断。
            // 防止回归：一次短翻译占用过高延迟/额度，影响输入流畅度。
            remote.model = AGENT_INPUT_TRANSLATION_MODEL.to_string();
            if self.network_settings.proxy_enabled && !self.network_settings.proxy.trim().is_empty()
            {
                remote.proxy = self.network_settings.proxy.clone();
                remote.no_proxy = self.network_settings.effective_no_proxy();
            }
            remote.allow_http_fallback = allow_http_fallback;
            self.agent_input_translation_client = Some(AgentInputTranslationClientCache {
                network_settings: self.network_settings.clone(),
                allow_http_fallback,
                client: crate::ai::CodexClient::with_http(remote, http),
            });
        }
        self.agent_input_translation_client
            .as_ref()
            .map(|cache| cache.client.clone())
            .ok_or_else(|| "failed to initialize Codex translation client".to_string())
    }

    /// Dispatches explicit filesystem mutations away from update.
    pub(super) fn spawn_file_mutation_task(&self, task: FileMutationTask) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let event = match task {
                FileMutationTask::CreateMarkdown {
                    index,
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
                    FileMutationResult::CreateMarkdown {
                        index,
                        target,
                        result,
                    }
                }
                FileMutationTask::CreateFolder {
                    index,
                    absolute_dir,
                } => {
                    let result = tokio::fs::create_dir_all(absolute_dir)
                        .await
                        .map_err(|error| error.to_string());
                    FileMutationResult::CreateFolder { index, result }
                }
                FileMutationTask::Rename {
                    index,
                    absolute,
                    target,
                    old_relative,
                    new_relative,
                } => {
                    let result = tokio::fs::rename(absolute, target)
                        .await
                        .map_err(|error| error.to_string());
                    FileMutationResult::Rename {
                        index,
                        old_relative,
                        new_relative,
                        result,
                    }
                }
                FileMutationTask::DeletePath {
                    index,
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
                        index,
                        path,
                        is_dir,
                        result,
                    }
                }
            };
            let _ = tx.send(AppEvent::FileMutationFinished(event));
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// Dispatches screenshot image persistence away from update.
    pub(super) fn spawn_screenshot_save_task(&self, path: PathBuf, image: Arc<egui::ColorImage>) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let event_path = path.clone();
            let result = tokio::task::spawn_blocking(move || {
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
        self.background_runtime.spawn(async move {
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

    /// Dispatches reviewer script scanning away from the egui update path.
    pub(super) fn spawn_reviewer_scripts_refresh_task(&mut self, ctx: &egui::Context) {
        self.reviewer_scripts.last_refresh = Some(Instant::now());
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(|| {
                load_reviewer_scripts().map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerScriptsLoaded { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches terminal host creation away from render paths.
    pub(super) fn spawn_terminal_host_task(
        &mut self,
        ctx: &egui::Context,
        key: TerminalSpawnKey,
        workspace: TerminalWorkspaceMetadata,
    ) {
        // NMK agents start through their provider runtime when opened. Route restores and
        // deferred work must not start a hidden legacy Agent for this workspace.
        if key.kind == TerminalSurfaceKind::Agent
            && self
                .workspaces
                .get(key.index)
                .is_some_and(|ws| ws.nmk.enabled)
        {
            return;
        }
        if !self.pending_terminal_spawns.insert(key.clone()) {
            return;
        }
        let agent_launch = self.agent_launch.clone();
        let network_settings = self.network_settings.clone();
        let spawn_ctx = ctx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let theme_mode = self.theme_mode;
        let terminal_runtime_handle = self.background_runtime.handle().clone();
        let terminal_event_sink = self.terminal_runtime_event_sink(ctx);
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let terminal_repaint_controller = repaint_controller.clone();
            let result = tokio::task::spawn_blocking(move || {
                GuiTerminalHost::spawn(
                    &spawn_ctx,
                    &workspace,
                    key.kind,
                    &agent_launch,
                    &network_settings,
                    terminal_repaint_controller,
                    theme_mode,
                    terminal_runtime_handle,
                    terminal_event_sink,
                )
                .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::TerminalHostSpawned { key, result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Applies a completed terminal host creation result.
    pub(super) fn apply_terminal_spawn_result(
        &mut self,
        key: TerminalSpawnKey,
        result: Result<GuiTerminalHost, String>,
    ) {
        let current_path_matches = self
            .workspaces
            .get(key.index)
            .is_some_and(|workspace| workspace.path == key.workspace_path);
        if key.kind == TerminalSurfaceKind::Agent && !current_path_matches {
            return;
        }
        let Some(hosts) = self.terminal_hosts.get_mut(key.index) else {
            return;
        };
        match result {
            Ok(host) => match key.kind {
                TerminalSurfaceKind::Agent => {
                    let slot = hosts.agents.entry(key.agent_slot).or_default();
                    if slot.manually_stopped {
                        return;
                    }
                    slot.host = Some(host);
                    slot.error = None;
                }
                TerminalSurfaceKind::Workspace => {
                    hosts.workspace = Some(host);
                    hosts.workspace_error = None;
                }
                TerminalSurfaceKind::Helix => {
                    hosts.helix = Some(host);
                    hosts.helix_error = None;
                }
            },
            Err(error) => match key.kind {
                TerminalSurfaceKind::Agent => {
                    let slot = hosts.agents.entry(key.agent_slot).or_default();
                    if !slot.manually_stopped {
                        slot.error = Some(error);
                    }
                }
                TerminalSurfaceKind::Workspace => hosts.workspace_error = Some(error),
                TerminalSurfaceKind::Helix => hosts.helix_error = Some(error),
            },
        }
    }

    /// Dispatches Helix terminal creation away from render paths.
    pub(super) fn spawn_helix_host_task(
        &mut self,
        ctx: &egui::Context,
        key: TerminalSpawnKey,
        workspace: TerminalWorkspaceMetadata,
        spec: HelixLaunchSpec,
    ) {
        if !self.pending_terminal_spawns.insert(key.clone()) {
            return;
        }
        let network_settings = self.network_settings.clone();
        let spawn_ctx = ctx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let theme_mode = self.theme_mode;
        let terminal_runtime_handle = self.background_runtime.handle().clone();
        let terminal_event_sink = self.terminal_runtime_event_sink(ctx);
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let terminal_repaint_controller = repaint_controller.clone();
            let result = tokio::task::spawn_blocking(move || {
                GuiTerminalHost::spawn_helix(
                    &spawn_ctx,
                    &workspace,
                    spec,
                    &network_settings,
                    terminal_repaint_controller,
                    theme_mode,
                    terminal_runtime_handle,
                    terminal_event_sink,
                )
                .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::TerminalHostSpawned { key, result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// 创建 terminal runtime 向唯一 AppEvent 队列投递事件的出口。
    pub(super) fn terminal_runtime_event_sink(
        &self,
        ctx: &egui::Context,
    ) -> TerminalRuntimeEventSink {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        Arc::new(move |event| {
            crate::gui::perf_log::count(terminal_runtime_sink_event_label(event.kind));
            let _ = tx.send(AppEvent::TerminalRuntime(event));
            repaint_controller.request_repaint(&repaint_ctx);
        })
    }

    /// 后台构建终端文件点击需要的 Helix 启动参数。
    pub(super) fn spawn_terminal_file_helix_spec_task(
        &self,
        ctx: &egui::Context,
        workspace_index: usize,
        workspace_dir: PathBuf,
        file: PathBuf,
        line: usize,
        helix_work_dir: Option<PathBuf>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let spec = tokio::task::spawn_blocking(move || HelixLaunchSpec {
                // 触发条件：Agent 输出文件被点击且配置了 Code work-dir。
                // 不能只使用文件所在仓库：用户可能需要从指定目录加载编辑器上下文。
                // 防止回归：未配置时保留原有仓库根目录回退行为。
                workdir: helix_work_dir
                    .filter(|path| path.is_dir())
                    .unwrap_or_else(|| terminal_file_helix_workdir(&workspace_dir, &file)),
                file: Some(file),
                line: Some(line),
            })
            .await;
            if let Ok(spec) = spec {
                let _ = tx.send(AppEvent::TerminalFileHelixSpecBuilt {
                    workspace_index,
                    spec,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// 后台分类终端路径点击，避免 render 路径读取文件 metadata。
    pub(super) fn spawn_terminal_output_path_classify_task(
        &self,
        ctx: &egui::Context,
        workspace_index: usize,
        click: TerminalFileLineClick,
        helix_work_dir: Option<PathBuf>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let click =
                tokio::task::spawn_blocking(move || classify_terminal_output_path_click(click))
                    .await;
            if let Ok(Some(click)) = click {
                let _ = tx.send(AppEvent::TerminalOutputPathClassified {
                    workspace_index,
                    click,
                    helix_work_dir,
                    origin: TerminalOutputClickOrigin::Gui,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// 后台解析并分类 TUI Agent 输出里的相对路径点击。
    ///
    /// 适用场景：TUI 点击 `src/main.rs:12`。示例：Agent 根目录 -> 绝对文件目标。
    pub(super) fn spawn_tui_terminal_output_path_classify_task(
        &self,
        ctx: &egui::Context,
        workspace_index: usize,
        click: TerminalFileLineClick,
        helix_work_dir: Option<PathBuf>,
        workspace: TerminalWorkspaceMetadata,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let click = tokio::task::spawn_blocking(move || {
                classify_tui_terminal_output_path_click(click, workspace)
            })
            .await;
            if let Ok(Some(click)) = click {
                let _ = tx.send(AppEvent::TerminalOutputPathClassified {
                    workspace_index,
                    click,
                    helix_work_dir,
                    origin: TerminalOutputClickOrigin::Tui,
                });
            }
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches `hx` availability detection away from event handling.
    pub(super) fn spawn_helix_binary_check_task(
        &mut self,
        ctx: &egui::Context,
        request: HelixOpenRequest,
    ) {
        self.pending_helix_open_request = Some(request);
        if self.helix_binary_check_in_flight {
            return;
        }
        self.helix_binary_check_in_flight = true;
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let available = tokio::task::spawn_blocking(|| {
                Command::new("hx")
                    .arg("--version")
                    .output()
                    .is_ok_and(|output| output.status.success())
            })
            .await
            .unwrap_or(false);
            let _ = tx.send(AppEvent::HelixBinaryChecked { available });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches file-manager reveal command away from event handling.
    pub(super) fn spawn_reveal_path_task(&self, ctx: &egui::Context, absolute: PathBuf) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || reveal_path_command(&absolute))
                .await
                .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::RevealPathFinished { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches Codex OAuth browser flow away from render and input paths.
    pub(super) fn spawn_codex_auth_task(&mut self, ctx: &egui::Context) {
        if self.codex_auth.in_flight {
            return;
        }
        let flow = crate::ai::start_browser_auth_flow();
        self.codex_auth.in_flight = true;
        self.codex_auth.auth_url = Some(flow.url.clone());
        self.codex_auth.error = None;
        self.codex_auth.started_at = Some(Instant::now());

        let network_settings = self.network_settings.clone();
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = match codex_auth_client(&network_settings) {
                Ok(client) => crate::ai::complete_browser_auth_flow(&client, flow)
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error),
            };
            let _ = tx.send(AppEvent::CodexAuthFinished { result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches reviewer branch list loading away from UI actions.
    pub(super) fn spawn_reviewer_branch_choices_task(
        &self,
        ctx: &egui::Context,
        repo: ReviewerBranchTarget,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let task_repo = repo.clone();
            let result = tokio::task::spawn_blocking(move || {
                crate::reviewer::app::ensure_clean_repo(&task_repo.root)
                    .map_err(|error| error.to_string())?;
                crate::reviewer::app::load_branch_choices(&task_repo.root)
                    .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerBranchChoicesLoaded { repo, result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches reviewer branch checkout and reload away from UI actions.
    pub(super) fn spawn_reviewer_branch_switch_task(
        &self,
        ctx: &egui::Context,
        repo: ReviewerBranchTarget,
        branch: BranchInfo,
    ) {
        let Some(project_dir) = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        let target = branch.label.clone();
        let checkout = branch.checkout.clone();
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let task_repo = repo.clone();
            let result = tokio::task::spawn_blocking(move || {
                crate::reviewer::app::checkout_branch(&task_repo.root, &checkout)
                    .map_err(|error| error.to_string())?;
                ReviewerAdapter::new(project_dir).map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerBranchSwitchFinished {
                repo,
                target,
                result,
            });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches reviewer adapter construction away from render paths.
    pub(super) fn spawn_reviewer_adapter_load_task(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        project_dir: PathBuf,
    ) {
        if !self.reviewer_loads_in_flight.insert(index) {
            return;
        }
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                ReviewerAdapter::new(project_dir).map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerAdapterLoaded { index, result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches reviewer adapter mutation away from render and input paths.
    pub(super) fn spawn_reviewer_adapter_task(
        &mut self,
        ctx: &egui::Context,
        task: ReviewerAdapterTask,
        effect: ReviewerAdapterTaskEffect,
    ) {
        let index = self.active_workspace();
        self.spawn_indexed_reviewer_adapter_task(ctx, index, task, effect);
    }

    /// 派发当前 workspace 的轻量 git 数据加载。
    pub(super) fn spawn_reviewer_git_data_task(
        &mut self,
        ctx: &egui::Context,
        row_budget: usize,
        load_more: bool,
    ) {
        let index = self.active_workspace();
        self.spawn_indexed_reviewer_git_data_task(ctx, index, row_budget, load_more);
    }

    /// 派发指定 workspace 的轻量 git 数据加载。
    pub(super) fn spawn_indexed_reviewer_git_data_task(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        row_budget: usize,
        load_more: bool,
    ) {
        if !self.reviewer_git_data_in_flight.insert(index) {
            let entry = self
                .pending_reviewer_git_data_budget
                .entry(index)
                .or_insert((row_budget, load_more));
            entry.0 = entry.0.max(row_budget);
            entry.1 |= load_more;
            return;
        }
        let request = self
            .reviewer_adapters
            .get(index)
            .and_then(|adapter| adapter.as_ref())
            .and_then(|adapter| adapter.git_data_request(row_budget, load_more));
        let Some(request) = request else {
            self.reviewer_git_data_in_flight.remove(&index);
            return;
        };
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                crate::reviewer::app::load_reviewer_git_data(request)
                    .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerGitDataLoaded { index, result });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Dispatches one indexed reviewer adapter mutation away from UI paths.
    pub(super) fn spawn_indexed_reviewer_adapter_task(
        &mut self,
        ctx: &egui::Context,
        index: usize,
        task: ReviewerAdapterTask,
        effect: ReviewerAdapterTaskEffect,
    ) {
        if !self.reviewer_adapter_tasks_in_flight.insert(index) {
            self.queue_reviewer_adapter_task(index, task, effect);
            return;
        }
        let adapter = self.reviewer_adapters.get_mut(index).and_then(Option::take);
        let Some(adapter) = adapter else {
            self.reviewer_adapter_tasks_in_flight.remove(&index);
            if self.reviewer_loads_in_flight.contains(&index) {
                self.queue_reviewer_adapter_task(index, task, effect);
            }
            return;
        };
        let tx = self.app_event_tx.clone();
        let repaint_ctx = ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let mut adapter = adapter;
                match task {
                    ReviewerAdapterTask::Reload => adapter.reload(),
                    ReviewerAdapterTask::RefreshUncommitted => adapter.refresh_uncommitted(),
                    ReviewerAdapterTask::ToggleFullDiff => adapter.toggle_full_diff(),
                    ReviewerAdapterTask::RefreshRepoDirty(row) => adapter.refresh_repo_dirty(row),
                    ReviewerAdapterTask::EnsureSelectedGitData { row_budget } => {
                        adapter.ensure_selected_git_data(row_budget)
                    }
                    ReviewerAdapterTask::LoadMoreSelectedRepoCommits { row_budget } => {
                        adapter.load_more_selected_repo_commits(row_budget)
                    }
                    ReviewerAdapterTask::SelectDiffRow(row) => {
                        adapter.select_diff_row(row);
                        Ok(())
                    }
                    ReviewerAdapterTask::ClickRow {
                        column,
                        row,
                        commit_row_budget,
                    } => adapter
                        .click_row(column, row, commit_row_budget)
                        .map(|_| ()),
                    ReviewerAdapterTask::JumpFullBlock { reverse } => {
                        adapter.jump_full_block(reverse);
                        Ok(())
                    }
                    ReviewerAdapterTask::PreviousItem => adapter.previous_item(),
                    ReviewerAdapterTask::NextItem => adapter.next_item(),
                }
                .map(|()| adapter)
                .map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::ReviewerAdapterTaskFinished {
                index,
                result,
                effect,
            });
            repaint_controller.request_repaint(&repaint_ctx);
        });
    }

    /// Queues a reviewer mutation while its adapter is owned by a worker.
    pub(super) fn queue_reviewer_adapter_task(
        &mut self,
        index: usize,
        task: ReviewerAdapterTask,
        effect: ReviewerAdapterTaskEffect,
    ) {
        let queue = self
            .pending_reviewer_adapter_tasks
            .entry(index)
            .or_default();
        if task == ReviewerAdapterTask::RefreshUncommitted
            && queue
                .iter()
                .any(|(queued, _)| *queued == ReviewerAdapterTask::RefreshUncommitted)
        {
            return;
        }
        if matches!(
            task,
            ReviewerAdapterTask::LoadMoreSelectedRepoCommits { .. }
        ) && queue.iter().any(|(queued, _)| {
            matches!(
                queued,
                ReviewerAdapterTask::LoadMoreSelectedRepoCommits { .. }
            )
        }) {
            return;
        }
        queue.push_back((task, effect));
    }

    /// Takes the next queued reviewer mutation for a workspace.
    pub(super) fn pop_pending_reviewer_adapter_task(
        &mut self,
        index: usize,
    ) -> Option<(ReviewerAdapterTask, ReviewerAdapterTaskEffect)> {
        let queue = self.pending_reviewer_adapter_tasks.get_mut(&index)?;
        let next = queue.pop_front();
        if queue.is_empty() {
            self.pending_reviewer_adapter_tasks.remove(&index);
        }
        next
    }
}

/// 返回 terminal runtime sink 事件的性能日志标签。
fn terminal_runtime_sink_event_label(kind: TerminalRuntimeEventKind) -> &'static str {
    match kind {
        TerminalRuntimeEventKind::Output => "terminal.sink.output",
        TerminalRuntimeEventKind::StateChanged => "terminal.sink.state_changed",
        TerminalRuntimeEventKind::Repaint => "terminal.sink.repaint",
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

/// 删除关闭 workspace 时需要清理的 app sidecar。
fn delete_workspace_close_sidecars(workspace_path: &Path) -> Result<(), String> {
    data::delete_workspace_memo(workspace_path)
        .map_err(|error| format!("Memo file could not be deleted: {error}"))?;
    data::delete_workspace_subagents(workspace_path)
        .map_err(|error| format!("Subagent file could not be deleted: {error}"))?;
    data::delete_workspace_outline_favorites(workspace_path)
        .map_err(|error| format!("Favorite file could not be deleted: {error}"))?;
    data::delete_workspace_recent_markdowns(workspace_path)
        .map_err(|error| format!("Recent markdown file could not be deleted: {error}"))?;
    data::delete_workspace_markdown_diffs(workspace_path)
        .map_err(|error| format!("Markdown diff history could not be deleted: {error}"))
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

/// Saves one unified diff file for a successful Markdown save.
async fn save_markdown_diff_history(
    workspace_root: &Path,
    path: &Path,
    absolute: &Path,
    previous_text: &str,
    text: &str,
) -> Result<(), String> {
    if previous_text == text {
        return Ok(());
    }
    let diff = markdown_save_diff(path, previous_text, text);
    if diff.is_empty() {
        return Ok(());
    }
    let Some(dir) = data::workspace_markdown_diffs_dir(workspace_root) else {
        return Ok(());
    };
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| format!("Failed to create {}: {error}", dir.display()))?;
    let file_prefix = data::stable_path_hash(absolute);
    let path = next_markdown_diff_path(&dir, &file_prefix).await?;
    tokio::fs::write(&path, diff.as_bytes())
        .await
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))?;
    prune_markdown_diff_history(&dir).await
}

/// Builds the unified diff body stored for one Markdown save.
fn markdown_save_diff(path: &Path, previous_text: &str, text: &str) -> String {
    let label = path.to_string_lossy();
    TextDiff::from_lines(previous_text, text)
        .unified_diff()
        .header(&format!("a/{label}"), &format!("b/{label}"))
        .to_string()
}

/// Creates a path-hash-prefixed diff path without overwriting same-millisecond saves.
async fn next_markdown_diff_path(dir: &Path, file_prefix: &str) -> Result<PathBuf, String> {
    let timestamp = current_markdown_diff_timestamp();
    for suffix in 0..1000usize {
        let name = if suffix == 0 {
            format!("{file_prefix}-{timestamp}.diff")
        } else {
            format!("{file_prefix}-{timestamp}-{suffix}.diff")
        };
        let path = dir.join(name);
        if !tokio::fs::try_exists(&path)
            .await
            .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?
        {
            return Ok(path);
        }
    }
    Err(format!(
        "Failed to allocate Markdown diff file under {}",
        dir.display()
    ))
}

/// Returns a millisecond timestamp used as the primary diff filename.
fn current_markdown_diff_timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

/// Translates Agent input through Codex without enabling reasoning mode.
async fn translate_agent_input_with_ai(
    client: crate::ai::CodexClient,
    content: String,
) -> Result<String, String> {
    let mut request = crate::ai::ChatRequest::new(vec![crate::ai::Message::user(format!(
        "{AGENT_INPUT_TRANSLATION_PROMPT}\n\n{content}"
    ))]);
    request.thinking = crate::ai::ThinkingMode::Disabled;
    request.max_completion_tokens = Some(1024);
    let response = client
        .chat(&request)
        .await
        .map_err(|error| error.to_string())?;
    Ok(response.content.trim().to_string())
}

/// Keeps only the newest workspace-level Markdown diff files.
async fn prune_markdown_diff_history(dir: &Path) -> Result<(), String> {
    let mut entries = tokio::fs::read_dir(dir)
        .await
        .map_err(|error| format!("Failed to read {}: {error}", dir.display()))?;
    let mut diff_paths = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| format!("Failed to read {}: {error}", dir.display()))?
    {
        let path = entry.path();
        let is_diff = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("diff"));
        if is_diff {
            diff_paths.push(path);
        }
    }
    if diff_paths.len() <= MARKDOWN_DIFF_HISTORY_LIMIT {
        return Ok(());
    }
    diff_paths.sort();
    let remove_count = diff_paths.len() - MARKDOWN_DIFF_HISTORY_LIMIT;
    for path in diff_paths.into_iter().take(remove_count) {
        tokio::fs::remove_file(&path)
            .await
            .map_err(|error| format!("Failed to remove {}: {error}", path.display()))?;
    }
    Ok(())
}

/// 运行平台相关 hook server。
async fn run_external_hook_server(
    tx: AppEventSender,
    repaint_ctx: egui::Context,
    repaint_controller: repaint_gate::RepaintController,
) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixListener;

        use std::os::unix::fs::PermissionsExt;

        let socket_dir = hook::app_hook_socket_dir();
        hook::ensure_private_dir(&socket_dir)?;
        let endpoint = hook::app_hook_endpoint();
        let _ = std::fs::remove_file(&endpoint);
        let swept = hook::sweep_stale_sockets(&socket_dir);
        if swept > 0 {
            hook::hook_info(format_args!("server removed {swept} stale sockets"));
        }
        let listener = UnixListener::bind(&endpoint)?;
        std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600))?;
        hook::hook_info(format_args!("server listen endpoint={endpoint}"));
        let _ = tx.send(AppEvent::NmkSocketReady);
        loop {
            let (mut stream, _) = listener.accept().await?;
            if !hook::peer_is_same_user(&stream) {
                hook::hook_info(format_args!("server rejected connection from another uid"));
                continue;
            }
            hook::hook_info(format_args!(
                "server accepted connection endpoint={endpoint}"
            ));
            let tx = tx.clone();
            let repaint_ctx = repaint_ctx.clone();
            let repaint_controller = repaint_controller.clone();
            tokio::spawn(async move {
                let mut len = [0_u8; 4];
                if let Err(error) = stream.read_exact(&mut len).await {
                    hook::hook_info(format_args!("server read length failed error={error}"));
                    return;
                }
                let len = u32::from_be_bytes(len) as usize;
                if len > hook::MAX_HOOK_PAYLOAD_LEN {
                    hook::hook_info(format_args!("server rejected payload len={len}"));
                    return;
                }
                let mut payload = vec![0_u8; len];
                if let Err(error) = stream.read_exact(&mut payload).await {
                    hook::hook_info(format_args!(
                        "server read payload failed len={len} error={error}"
                    ));
                    return;
                }
                match hook::parse_hook_payload(&payload) {
                    Ok(event) if event.key == crate::gui::nmk_socket::KEY => {
                        crate::gui::nmk_socket::serve(stream, &event.data, |request, reply| {
                            if tx.send(AppEvent::NmkRequest(request, reply)).is_err() {
                                return false;
                            }
                            repaint_controller.request_repaint(&repaint_ctx);
                            true
                        })
                        .await;
                    }
                    Ok(event) if event.key == crate::gui::panel::client::PANEL_KEY => {
                        // 面板长连接：之后连续读取帧，按批投递。
                        serve_panel_stream(stream, &event.data, tx).await;
                    }
                    Ok(event) => {
                        hook::hook_info(format_args!(
                            "server parsed key={} data={}",
                            event.key, event.data
                        ));
                        match tx.send(AppEvent::ExternalHook(event)) {
                            Ok(()) => repaint_controller.request_repaint(&repaint_ctx),
                            Err(error) => {
                                hook::hook_info(format_args!(
                                    "server enqueue failed error={error}"
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        hook::hook_info(format_args!("server parse failed error={error:#}"));
                    }
                }
            });
        }
    }

    #[cfg(windows)]
    {
        use tokio::io::AsyncReadExt;
        use tokio::net::windows::named_pipe::ServerOptions;

        let endpoint = hook::app_hook_endpoint();
        hook::hook_info(format_args!("server listen endpoint={endpoint}"));
        loop {
            let mut pipe = ServerOptions::new().create(&endpoint)?;
            pipe.connect().await?;
            hook::hook_info(format_args!(
                "server accepted connection endpoint={endpoint}"
            ));
            let tx = tx.clone();
            let repaint_ctx = repaint_ctx.clone();
            let repaint_controller = repaint_controller.clone();
            tokio::spawn(async move {
                let mut len = [0_u8; 4];
                if let Err(error) = pipe.read_exact(&mut len).await {
                    hook::hook_info(format_args!("server read length failed error={error}"));
                    return;
                }
                let len = u32::from_be_bytes(len) as usize;
                if len > hook::MAX_HOOK_PAYLOAD_LEN {
                    hook::hook_info(format_args!("server rejected payload len={len}"));
                    return;
                }
                let mut payload = vec![0_u8; len];
                if let Err(error) = pipe.read_exact(&mut payload).await {
                    hook::hook_info(format_args!(
                        "server read payload failed len={len} error={error}"
                    ));
                    return;
                }
                match hook::parse_hook_payload(&payload) {
                    Ok(event) => {
                        hook::hook_info(format_args!(
                            "server parsed key={} data={}",
                            event.key, event.data
                        ));
                        match tx.send(AppEvent::ExternalHook(event)) {
                            Ok(()) => repaint_controller.request_repaint(&repaint_ctx),
                            Err(error) => {
                                hook::hook_info(format_args!(
                                    "server enqueue failed error={error}"
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        hook::hook_info(format_args!("server parse failed error={error:#}"));
                    }
                }
            });
        }
    }

    #[allow(unreachable_code)]
    Ok(())
}

/// 单批最多合并的帧数：防止一个快速生产者独占一个事件。
#[cfg(unix)]
const PANEL_BATCH_MAX_FRAMES: usize = 256;

/// app 应用完事件后交回回执的最长等待：客户端只等 ~2 s，超过后没人读了。
#[cfg(unix)]
const PANEL_ACK_WAIT: Duration = Duration::from_secs(3);

/// 面板长连接：hello 之后连续读取长度前缀帧，同一批已到达的帧合并成一个 `AppEvent::Panel`。
/// 事件在这里（后台）完成 JSON 与协议解析，drain 只做合并。
///
/// hello 请求回执（`ack: true`，单次命令）时：立即写回 hello 回执行；读到 EOF 后随
/// `Disconnected` 附上回执通道，等 app 在 drain 里应用完事件交回结果（不阻塞 UI 线程），
/// 再把每个事件一行写回连接。
#[cfg(unix)]
async fn serve_panel_stream(stream: tokio::net::UnixStream, hello: &str, tx: AppEventSender) {
    let (read, write) = stream.into_split();
    serve_panel_connection(read, write, hello, tx, PANEL_ACK_WAIT).await;
}

/// [`serve_panel_stream`] 的传输无关部分（便于测试）。
#[cfg(unix)]
pub(super) async fn serve_panel_connection<R, W>(
    read: R,
    mut write: W,
    hello: &str,
    tx: AppEventSender,
    ack_wait: Duration,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use crate::gui::panel::ack::{self, AckSender};
    use crate::gui::panel::client::PanelHello;
    use crate::gui::panel::host::PanelAppEvent;
    use std::sync::atomic::AtomicU64;
    use tokio::io::AsyncWriteExt;

    static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
    let Some(hello) = serde_json::from_str::<serde_json::Value>(hello)
        .ok()
        .as_ref()
        .and_then(PanelHello::from_value)
    else {
        hook::hook_info(format_args!("panel stream rejected invalid hello"));
        return;
    };
    let conn = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
    let wants_ack = hello.ack;
    if tx
        .send(AppEvent::Panel(PanelAppEvent::Connected { conn, hello }))
        .is_err()
    {
        return;
    }
    if wants_ack {
        let line = format!("{}\n", ack::HELLO_ACK_LINE);
        if write.write_all(line.as_bytes()).await.is_err() {
            hook::hook_info(format_args!("panel stream hello ack write failed"));
        }
    }
    let send = |event| tx.send(AppEvent::Panel(event)).is_ok();
    let Some(clean) = pump_panel_frames(read, conn, send).await else {
        return;
    };
    let (ack, reply) = if wants_ack {
        let (sender, receiver) = AckSender::channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let _ = tx.send(AppEvent::Panel(PanelAppEvent::Disconnected {
        conn,
        clean,
        ack,
    }));
    let Some(reply) = reply else {
        return;
    };
    match tokio::time::timeout(ack_wait, reply).await {
        Ok(Ok(acks)) => {
            let _ = write.write_all(ack::encode_acks(&acks).as_bytes()).await;
            let _ = write.flush().await;
        }
        Ok(Err(_)) => hook::hook_info(format_args!("panel stream ack dropped conn={conn}")),
        Err(_) => hook::hook_info(format_args!("panel stream ack timed out conn={conn}")),
    }
    let _ = write.shutdown().await;
}

/// 面板帧循环（与传输无关，便于测试）：按批投递 `Batch`。返回是否收到 bye；`send` 失败
/// （app 已退出）时返回 `None`。读错误或超长帧结束循环，但本批已解析的事件先投递。
#[cfg(unix)]
pub(super) async fn pump_panel_frames<R: tokio::io::AsyncRead + Unpin>(
    stream: R,
    conn: u64,
    mut send: impl FnMut(crate::gui::panel::host::PanelAppEvent) -> bool,
) -> Option<bool> {
    use crate::gui::panel::client::PANEL_KEY;
    use crate::gui::panel::host::PanelAppEvent;
    use crate::gui::panel::protocol;
    use tokio::io::{AsyncReadExt, BufReader};

    let mut reader = BufReader::with_capacity(256 * 1024, stream);
    let mut clean = false;
    let mut closed = false;
    while !closed {
        let mut events = Vec::new();
        let mut frames = 0;
        loop {
            // 第一帧等待；之后只读已经完整缓冲的帧。
            if frames > 0 {
                let buffered = reader.buffer();
                if frames >= PANEL_BATCH_MAX_FRAMES || buffered.len() < 4 {
                    break;
                }
                let len = u32::from_be_bytes([buffered[0], buffered[1], buffered[2], buffered[3]]);
                if buffered.len() < 4 + len as usize {
                    break;
                }
            }
            // 读错误 / 超长帧结束连接，但本批已经解析好的事件先送达。
            let mut len = [0_u8; 4];
            if reader.read_exact(&mut len).await.is_err() {
                closed = true;
                break;
            }
            let len = u32::from_be_bytes(len) as usize;
            if len > hook::MAX_HOOK_PAYLOAD_LEN {
                hook::hook_info(format_args!("panel stream rejected frame len={len}"));
                closed = true;
                break;
            }
            let mut payload = vec![0_u8; len];
            if reader.read_exact(&mut payload).await.is_err() {
                closed = true;
                break;
            }
            frames += 1;
            let Ok(frame) = hook::parse_hook_payload(&payload) else {
                continue;
            };
            if frame.key != PANEL_KEY {
                continue;
            }
            match serde_json::from_str::<serde_json::Value>(&frame.data) {
                Ok(value) if value.get("bye").is_some() => clean = true,
                Ok(serde_json::Value::Array(items)) => {
                    events.extend(items.iter().map(protocol::parse_event));
                }
                Ok(value) => events.push(protocol::parse_event(&value)),
                Err(error) => events.push(Err(protocol::ProtocolError(format!(
                    "invalid panel frame JSON: {error}"
                )))),
            }
        }
        if !events.is_empty() && !send(PanelAppEvent::Batch { conn, events }) {
            return None;
        }
    }
    Some(clean)
}

#[cfg(all(test, unix))]
#[path = "app_tasks_test.rs"]
mod app_tasks_test;
