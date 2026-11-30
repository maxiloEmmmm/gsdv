//! 应用持有的浮层栈，用于即时渲染和按层分发输入。

/// 某次打开浮层的标识，作用域为创建它的栈。关闭后可安全忽略迟到的事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OverlayId(
    /// 栈内单调递增的打开序号。
    u64,
);

/// 当前打开的浮层，由应用的事件处理器修改、根视图读取。
///
/// ```
/// use uiloop::OverlayStack;
///
/// #[derive(PartialEq, Debug)]
/// enum Layer { Drawer, Confirm, Toast }
///
/// let mut overlays = OverlayStack::new();
/// let drawer = overlays.push(Layer::Drawer);
/// let confirm = overlays.push(Layer::Confirm);
/// let toast = overlays.push(Layer::Toast);
/// let (escape_target, _) = overlays.top_matching(|layer| *layer != Layer::Toast).unwrap();
/// assert_eq!(escape_target, confirm);
/// overlays.remove(escape_target);
/// overlays.remove(toast);
/// assert_eq!(overlays.iter().next(), Some((drawer, &Layer::Drawer)));
/// ```
#[derive(Debug)]
pub struct OverlayStack<L> {
    /// 由底到顶的绘制顺序，末尾为最近打开的浮层。
    layers: Vec<(OverlayId, L)>,
    /// 保留已发出的最大序号，以便定时关闭事件只命中原实例。
    last_id: u64,
}

impl<L> Default for OverlayStack<L> {
    /// 创建没有浮层的初始状态，例如用在 App 的 `Default` 实现中。
    fn default() -> Self {
        Self::new()
    }
}

impl<L> OverlayStack<L> {
    /// 创建空栈，例如 `OverlayStack::<Layer>::new()`。
    pub const fn new() -> Self {
        Self {
            layers: Vec::new(),
            last_id: 0,
        }
    }

    /// 打开一个实例并返回标识，例如用 `push(Toast)` 的结果安排超时事件。
    pub fn push(&mut self, layer: L) -> OverlayId {
        self.last_id = self.last_id.checked_add(1).expect("overlay IDs exhausted");
        let id = OverlayId(self.last_id);
        self.layers.push((id, layer));
        id
    }

    /// 按实例关闭浮层并取回其状态，例如重复的 `remove(toast_id)` 返回 `None`。
    pub fn remove(&mut self, id: OverlayId) -> Option<L> {
        let index = self.layers.iter().position(|(key, _)| *key == id)?;
        Some(self.layers.remove(index).1)
    }

    /// 从底到顶遍历，例如依次绘制抽屉、确认框和提示。
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (OverlayId, &L)> + ExactSizeIterator {
        self.layers.iter().map(|(id, layer)| (*id, layer))
    }

    /// 访问指定浮层的可变状态，例如在 drain 中更新抽屉的输入值。
    pub fn get_mut(&mut self, id: OverlayId) -> Option<&mut L> {
        let (_, layer) = self.layers.iter_mut().find(|(key, _)| *key == id)?;
        Some(layer)
    }

    /// 按原顺序保留匹配的实例，例如关闭文档时移除它的浮层。
    pub fn retain(&mut self, mut keep: impl FnMut(OverlayId, &L) -> bool) {
        self.retain_mut(|id, layer| keep(id, layer));
    }

    /// 原地更新并筛选浮层，例如关闭页签时移除其弹窗并修正其余弹窗的页签索引。
    pub fn retain_mut(&mut self, mut keep: impl FnMut(OverlayId, &mut L) -> bool) {
        self.layers.retain_mut(|(id, layer)| keep(*id, layer));
    }

    /// 从顶部寻找第一个匹配的浮层，例如 Esc 越过 Toast 命中确认框。
    pub fn top_matching(&self, mut accepts: impl FnMut(&L) -> bool) -> Option<(OverlayId, &L)> {
        self.iter().rfind(|(_, layer)| accepts(layer))
    }
}
