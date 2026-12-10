use super::*;
/// Open Markdown document of one workspace: text, paths and outline shared by every frontend.
///
/// Frontend render state (GUI editor, preview blocks, scroll metrics) lives in the frontend,
/// keyed by the slot's `WorkspaceId`. Example: GUI `docs[&ws].editor` next to `slot.document.text`.
#[derive(Default)]
pub struct DocumentState {
    /// Workspace-relative path of the shown document; `None` before the first load.
    pub path: Option<PathBuf>,
    /// 当前 Markdown 的绝对路径，用于解析本地图片相对地址。
    pub absolute_path: Option<PathBuf>,
    /// 正在后台加载的目标 Markdown，用于避免点击时出现半切换状态。
    pub loading_path: Option<PathBuf>,
    /// Current (possibly edited) Markdown text.
    pub text: String,
    /// Text as last read from or written to disk.
    pub saved_text: String,
    /// `is_dirty` 的缓存（键：两段文本的地址与长度）。底栏每帧都问一次，大文档（几十 MB）逐字节比较要
    /// 好几毫秒；文本可能原地改动的地方（编辑器、放弃修改、加载）调用 `invalidate_dirty`。
    pub dirty_cache: std::cell::Cell<Option<(DirtyKey, bool)>>,
    /// Last read failure shown instead of the document.
    pub load_error: Option<String>,
    /// Last write failure shown in the bottom bar.
    pub save_error: Option<String>,
    /// Markdown-local outline is collapsed for this workspace.
    pub markdown_outline_collapsed: bool,
    /// Current heading outline rebuilt when Markdown text changes.
    pub markdown_outline_entries: Vec<MarkdownOutlineEntry>,
}
/// `DocumentState::is_dirty` 缓存的键：当前文本与已保存文本的（地址，长度）。
type DirtyKey = (usize, usize, usize, usize);

impl DocumentState {
    /// Whether the text differs from the saved text; `false` with no open document.
    ///
    /// Example: typed one character into a loaded file -> `true`.
    pub fn is_dirty(&self) -> bool {
        if self.path.is_none() {
            return false;
        }
        let key = (
            self.text.as_ptr() as usize,
            self.text.len(),
            self.saved_text.as_ptr() as usize,
            self.saved_text.len(),
        );
        if let Some((k, dirty)) = self.dirty_cache.get()
            && k == key
        {
            return dirty;
        }
        let dirty = self.text != self.saved_text;
        self.dirty_cache.set(Some((key, dirty)));
        dirty
    }

    /// 文本可能原地改动之后调用（同地址同长度的改动不会让缓存键变化）。
    ///
    /// Example: editor replaced one byte in place -> the next `is_dirty` compares again.
    pub fn invalidate_dirty(&self) {
        self.dirty_cache.set(None);
    }

    /// Apply a finished background read of `path`; the caller writes the returned text.
    ///
    /// The GUI routes the text through its editor to keep the selection on a reload; the TUI
    /// assigns it. Example: `loading_path = docs/a.md`, `Ok("# A")` ->
    /// `Loaded { text: "# A", same_document: false }` with `saved_text = "# A"`;
    /// a result for a file no longer requested -> `Stale`.
    pub fn finish_load(
        &mut self,
        path: PathBuf,
        absolute: PathBuf,
        outline_collapsed: bool,
        result: Result<LoadedText, String>,
    ) -> DocumentLoad {
        let wanted = self.loading_path.as_ref().map_or_else(
            // 文件监视器在后台读盘期间，用户可能刚输入了新的修改。
            || self.path.as_ref() == Some(&path) && !self.is_dirty(),
            // 有更新的请求在途时，旧结果作废（否则会清掉 loading_path，让新结果反被当成过期）。
            |loading| loading == &path,
        );
        if !wanted {
            return DocumentLoad::Stale;
        }
        let same_document = self.path.as_ref() == Some(&path);
        self.markdown_outline_collapsed = outline_collapsed;
        self.path = Some(path);
        self.loading_path = None;
        self.invalidate_dirty();
        let load = match result {
            Ok(loaded) => {
                self.saved_text.clone_from(&loaded.text);
                self.markdown_outline_entries = loaded.outline_entries;
                self.load_error = None;
                DocumentLoad::Loaded {
                    text: loaded.text,
                    same_document,
                }
            }
            Err(error) => {
                self.text.clear();
                self.saved_text.clear();
                self.markdown_outline_entries.clear();
                self.load_error = Some(format!("Failed to read {}: {error}", absolute.display()));
                DocumentLoad::Failed
            }
        };
        self.absolute_path = Some(absolute);
        load
    }
}

/// Text and heading outline read off the UI thread by a frontend's document load task.
///
/// Example: reading `# A` -> `{ text: "# A", outline_entries: [A] }`.
#[derive(Debug)]
pub struct LoadedText {
    /// File text read from disk.
    pub text: String,
    /// Heading outline parsed off the UI thread.
    pub outline_entries: Vec<MarkdownOutlineEntry>,
}

/// Outcome of [`DocumentState::finish_load`]; tells the frontend what to do with its buffers.
///
/// Example: reload of the open file -> `Loaded { same_document: true, .. }` keeps the selection.
#[derive(Debug)]
pub enum DocumentLoad {
    /// The result is for a file no longer requested; nothing changed.
    Stale,
    /// Read succeeded; the caller stores `text` into `DocumentState::text`.
    Loaded {
        /// New document text, not yet written into the state.
        text: String,
        /// The state already showed this path (a reload, not a switch).
        same_document: bool,
    },
    /// Read failed; text and outline are cleared and `load_error` is set.
    Failed,
}
