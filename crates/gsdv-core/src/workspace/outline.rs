use std::path::PathBuf;

/// outline 行为向 app 层返回的动作。
pub enum OutlineAction {
    /// 在编辑器中打开 Markdown。
    OpenEditor(PathBuf),
    /// 在预览中打开 Markdown。
    OpenPreview(PathBuf),
    /// 在目录下创建 Markdown。
    CreateMarkdown(PathBuf),
    /// 在目录下创建文件夹。
    CreateFolder(PathBuf),
    /// 选择一个外部目录附加到当前 workspace outline。
    AttachDirectory,
    /// 从当前 workspace outline 移除一个附加目录记录。
    RemoveAttachedDirectory(PathBuf),
    /// 重命名路径。
    Rename(PathBuf),
    /// 删除普通文件或目录；Root 节点不会生成此动作。
    Delete { path: PathBuf, is_dir: bool },
    /// 复制绝对路径。
    CopyAbsolute(PathBuf),
    /// 复制 outline 相对路径。
    CopyRelative(PathBuf),
    /// 在文件管理器中定位路径。
    Reveal(PathBuf),
    /// 切换 Markdown 收藏状态。
    ToggleFavorite(PathBuf),
    /// 请求刷新 outline。
    Refresh,
}

/// tree row 左侧 marker。
pub enum TreeRowMarker<'a> {
    /// 目录 marker，携带展开状态。
    Dir { expanded: bool },
    /// 文件 marker，携带可选 badge。
    File { badge: Option<&'a str> },
}
