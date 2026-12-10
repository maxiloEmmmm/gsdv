//! Terminal 和 Helix 抽屉 surface。
//!
//! 该模块负责 terminal host 的绘制、点击输出处理和 Helix 抽屉启动 glue。

use super::*;

impl WorkspaceApp {
    /// 应用 TUI 后台分类后的终端输出点击，并请求对应字符视图导航。
    ///
    /// 适用场景：TUI 点击文件引用。示例：`.md` -> Dir，`.rs` -> Helix。
    pub(super) fn apply_classified_tui_terminal_output_click(
        &mut self,
        ctx: &FrontendWake,
        click: TerminalOutputClick,
        helix_work_dir: Option<PathBuf>,
    ) -> Option<PathBuf> {
        match click {
            TerminalOutputClick::FileLine(click) => {
                let (file, target) = self.ctl.terminal_file_line_click_target(&click)?;
                if terminal_file_line_is_markdown(&file) {
                    let path = self.ctl.workspace_relative_or_absolute(&file);
                    self.ctl.open_terminal_markdown_file(file);
                    self.set_tui_page(Page::Directory);
                    return Some(path);
                }
                self.ctl
                    .open_terminal_file_line_in_helix(click, file, target, helix_work_dir);
                self.set_tui_page(Page::Helix);
            }
            TerminalOutputClick::RevealPath(path) => self.ctl.spawn_reveal_path_task(path),
            TerminalOutputClick::Url(url) => self.ctl.open_terminal_url_in_browser(&url),
            TerminalOutputClick::PathCandidate(_) => {}
        }
        None
    }
}

pub(super) use shared::terminal_ui::*;
