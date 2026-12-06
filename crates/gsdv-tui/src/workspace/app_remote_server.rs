//! remote server listener 和 HTTP API 接入。
//!
//! HTTP handler 只能解析协议、投递 `AppEvent` 并等待结果；所有影响 GUI
//! 状态或 terminal host 的动作都必须回到 app event drain。

use super::*;
pub(super) use gsdv_core::workspace::remote::*;

impl WorkspaceApp {
    /// 处理 remote agent 图片输入。
    pub(super) fn handle_remote_agent_image(
        &mut self,
        ctx: &FrontendWake,
        input: RemoteAgentImage,
    ) -> RemoteApiResult {
        let RemoteAgentImage::Paste(target, paste) = input else {
            return RemoteApiResult::Err(remote_bad_request(
                "image",
                "expected terminal clipboard",
            ));
        };
        let bytes = if paste {
            REMOTE_AGENT_IMAGE_PASTE_BYTES
        } else {
            &[]
        };
        self.handle_remote_agent_bytes(ctx, target, bytes, paste)
    }
}

impl WorkspaceApp {
    /// Select the clipboard owner for browser attachments.
    pub(super) fn remote_clipboard(&self, ctx: &FrontendWake) -> RemoteClipboard {
        RemoteClipboard::System(ctx.clipboard.clone())
    }
}

pub(super) use shared::remote_server::*;
