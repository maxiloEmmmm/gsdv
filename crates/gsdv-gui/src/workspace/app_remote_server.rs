//! remote server listener 和 HTTP API 接入。
//!
//! HTTP handler 只能解析协议、投递 `AppEvent` 并等待结果；所有影响 GUI
//! 状态或 terminal host 的动作都必须回到 app event drain。

use super::*;
pub(super) use gsdv_core::workspace::remote::*;

impl GsdvGuiApp {
    /// 处理 remote agent 图片输入。
    pub(super) fn handle_remote_agent_image(
        &mut self,
        ctx: &egui::Context,
        input: RemoteAgentImage,
    ) -> RemoteApiResult {
        let RemoteAgentImage::Decoded(target, image) = input else {
            return RemoteApiResult::Err(remote_bad_request("image", "expected desktop image"));
        };
        let Some((workspace_index, slot_id)) = self.remote_agent_slot(&target) else {
            return RemoteApiResult::Err(remote_not_found());
        };
        self.ensure_agent_terminal_host(ctx, workspace_index, &slot_id);
        ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ));
        let Some(host) = self.remote_agent_host_mut(workspace_index, &slot_id) else {
            if self.remote_agent_spawn_pending(workspace_index, &slot_id) {
                return RemoteApiResult::Err(remote_agent_starting());
            }
            return RemoteApiResult::Err(remote_not_found());
        };
        // 触发条件：remote API 已把图片写入系统剪贴板，需要通知 Agent TUI。
        // 不能走文本 bracketed paste：图片 attachment 不是 PTY 文本。
        // 防止回归：HTTP 返回成功但 Agent composer 没有收到图片。
        host.write_bytes(REMOTE_AGENT_IMAGE_PASTE_BYTES);
        host.submit_current_input();
        RemoteApiResult::Ok(RemoteApiPayload::AgentOk)
    }
}

impl GsdvGuiApp {
    /// Select the clipboard owner for browser attachments.
    pub(super) fn remote_clipboard(&self, ctx: &FrontendWake) -> RemoteClipboard {
        RemoteClipboard::Window
    }
}

pub(super) use shared::remote_server::*;
