use super::*;
#[derive(Default)]
pub struct DocumentState<D: Default> {
    /// Frontend-specific editor and preview buffers.
    pub native: D,
    pub path: Option<PathBuf>,
    /// 当前 Markdown 的绝对路径，用于解析本地图片相对地址。
    pub absolute_path: Option<PathBuf>,
    /// 正在后台加载的目标 Markdown，用于避免点击时出现半切换状态。
    pub loading_path: Option<PathBuf>,
    pub text: String,

    pub saved_text: String,
    /// `is_dirty` 的缓存（键：两段文本的地址与长度）。底栏每帧都问一次，大文档（几十 MB）逐字节比较要
    /// 好几毫秒；文本可能原地改动的地方（编辑器、放弃修改、加载）调用 `invalidate_dirty`。
    pub dirty_cache: std::cell::Cell<Option<(DirtyKey, bool)>>,
    pub load_error: Option<String>,
    pub save_error: Option<String>,
    pub markdown_scroll_y: f32,
    pub markdown_outline_collapsed: bool,
    /// Current heading outline rebuilt when Markdown text changes.
    pub markdown_outline_entries: Vec<MarkdownOutlineEntry>,

    /// Width used to compute the cached preview block positions.
    pub markdown_preview_metrics_width: f32,

    pub markdown_preview_heading_offsets: Vec<f32>,
    pub markdown_preview_max_scroll_y: f32,
    pub markdown_editor_max_scroll_y: f32,
}
/// `DocumentState::is_dirty` 缓存的键：当前文本与已保存文本的（地址，长度）。
type DirtyKey = (usize, usize, usize, usize);

impl<D: Default> DocumentState<D> {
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
    pub fn invalidate_dirty(&self) {
        self.dirty_cache.set(None);
    }
}

impl<D: Default> std::ops::Deref for DocumentState<D> {
    type Target = D;
    fn deref(&self) -> &D {
        &self.native
    }
}
impl<D: Default> std::ops::DerefMut for DocumentState<D> {
    fn deref_mut(&mut self) -> &mut D {
        &mut self.native
    }
}
