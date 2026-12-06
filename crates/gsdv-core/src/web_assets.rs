//! Embedded assets served by both workspace frontends.
/// 内嵌 remote 前端静态资源。
pub struct RemoteWebAsset {
    /// HTTP 请求路径。
    path: &'static str,
    /// HTTP Content-Type。
    pub mime: &'static str,
    /// 编译进二进制的文件内容。
    pub bytes: &'static [u8],
}

/// Looks up an embedded remote web asset by request path.
pub fn remote_web_asset(path: &str) -> Option<&'static RemoteWebAsset> {
    REMOTE_WEB_ASSETS.iter().find(|asset| asset.path == path)
}

include!(concat!(env!("OUT_DIR"), "/remote_web_assets.rs"));
