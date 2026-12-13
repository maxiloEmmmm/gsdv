//! GUI 预览 / Live Panel 里每个 ```` ```mermaid ```` / ```` ```g6 ```` 块的状态，归文档的 `MarkdownCharts` 所有，
//! 跨帧、跨重新解析保留：
//!
//! - app 状态（只经 `MarkdownChartCommand::DiagramView` / `AppEvent::DiagramRelaid` 修改，绘制只读副本）：
//!   浏览（`eguidiagram::view::Browse`：缩放、位置、小地图唤醒时间）、g6 图的交互状态（`vizcomp::graph::State`：
//!   选中、悬停、折叠、按下中的手势）、拖动 / 折叠后重排出的几何。
//! - 绘制缓存（绘制路径就地维护，不影响可见状态的语义）：GPU 场景（`GpuDiagram`）、没有 GPU 时 mermaid 的
//!   动画时间线（`CpuAnim`）与 g6 控件（`GraphView`：命中索引、小地图贴图、GPU 元素状态）。
//!
//! 标识与 chart 块相同（`markdoc::fence::fenced_block_id`）：只改其他段落时不变。块被改动（标识变了）时按
//! [`inherit`] 认出"同一块"（两边都有的块作锚点，同一段里同语言的第 k 个消失 / 新出现的块）：沿用浏览状态
//! 与绘制缓存（GPU 场景 / g6 控件里的动画时间线），于是新几何到达时从旧几何过渡；交互状态与重排结果作废（内容变了，元素下标不再对应）。

use crate::workspace::diagram::{DiagramLang, DiagramLayout, RelayoutJob, RelayoutKind};
use crate::workspace::markdown_diagram::{self, DiagramBlock};
use crate::workspace::markdown_preview::MarkdownBlock;
use eguidiagram::cpu_anim::CpuAnim;
use eguidiagram::gpu::GpuDiagram;
use eguidiagram::graph_view::GraphView;
use eguidiagram::view::Browse;
use std::collections::HashMap;
use std::sync::Arc;

/// 一个块的 app 状态（绘制读副本，变化经命令合并）。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DiagramView {
    /// 浏览（视图）。
    pub browse: Browse,
    /// g6 图的交互状态（mermaid 不用）。
    pub graph: vizcomp::graph::State,
}

/// 一个块的绘制缓存。
pub(crate) enum DiagramCache {
    /// mermaid：GPU 场景缓存（外观键变了就作废）。
    Gpu(Box<GpuDiagram>, StyleKey),
    /// mermaid、没有 GPU 设备：CPU 动画时间线（换几何时同样过渡）。
    Cpu(Box<CpuAnim>),
    /// g6：控件（命中索引、贴图、GPU 场景、动画时间线）。
    Graph {
        /// 控件（跨源码变化保留：换几何时从旧几何过渡）。
        view: Box<GraphView>,
        /// 外观键（变了就作废 GPU 场景）。
        key: StyleKey,
        /// 控件的交互配置（behaviors / plugins / 树）取自哪个模型（`Arc` 地址；变了就按新模型重配）。
        model: usize,
    },
}

/// 影响 GPU 场景的外观：主题与底色（Live Panel 的面板底色）。
pub(crate) type StyleKey = (bool, [u8; 4]);

/// 一篇文档（或一个 Live Panel md 块）里全部图块的状态。
#[derive(Default)]
pub(crate) struct DiagramViews {
    /// 文档顺序的块（标识、语言）。
    order: Vec<(u64, DiagramLang)>,
    /// 标识 -> app 状态（还没显示过的块没有）。
    views: HashMap<u64, DiagramView>,
    /// 标识 -> 交互后重排出的布局（基于哪个解析结果，按 `Arc` 地址认）。
    relaid: HashMap<u64, (usize, Arc<DiagramLayout>)>,
    /// 标识 -> 最近派发的重排代数（只换入最新的）。
    relayout_gen: HashMap<u64, u64>,
    /// 标识 -> 绘制缓存。
    caches: HashMap<u64, DiagramCache>,
}

impl std::fmt::Debug for DiagramViews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagramViews")
            .field("order", &self.order)
            .field("views", &self.views.len())
            .finish_non_exhaustive()
    }
}

impl DiagramViews {
    /// 按新解析的 blocks 同步：标识不变的保留；被改动的块（[`inherit`] 认出的同一块）沿用旧的浏览状态与绘制缓存
    /// （新几何到达时过渡），交互状态与重排结果作废；消失的丢弃。返回块集合是否变化。
    ///
    /// 示例：`[a, b]` -> 编辑 b 成 b' -> `[a, b']`，b' 拿到 b 的缩放、位置与 GPU 缓存，选中清空。
    pub(crate) fn sync(&mut self, blocks: &[MarkdownBlock]) -> bool {
        let mut found: Vec<&DiagramBlock> = Vec::new();
        markdown_diagram::collect_diagram_blocks(blocks, &mut found);
        let order: Vec<(u64, DiagramLang)> =
            found.iter().map(|block| (block.id, block.lang)).collect();
        if order == self.order {
            return false;
        }
        for (new, old) in inherit(&self.order, &order) {
            if let Some(view) = self.views.remove(&old) {
                self.views.insert(
                    new,
                    DiagramView {
                        browse: view.browse,
                        graph: Default::default(),
                    },
                );
            }
            if let Some(cache) = self.caches.remove(&old) {
                self.caches.insert(new, cache);
            }
        }
        let alive = |id: &u64| order.iter().any(|(live, _)| live == id);
        self.views.retain(|id, _| alive(id));
        self.relaid.retain(|id, _| alive(id));
        self.relayout_gen.retain(|id, _| alive(id));
        self.caches.retain(|id, _| alive(id));
        self.order = order;
        true
    }

    /// 换了一篇文档（同一 workspace 打开另一个文件）：丢掉全部块状态，新文档的图按首次显示画（g6 播 enter），
    /// 不从上一篇的图过渡。示例：`a.md` 的第一个 g6 块 -> 打开 `b.md` -> `b.md` 的第一个 g6 块从空白 enter。
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }

    /// 是否是这篇文档里的图块。
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.order.iter().any(|(live, _)| *live == id)
    }

    /// 块的 app 状态副本（没显示过时为初始状态）。
    ///
    /// 示例：新块 -> `DiagramView::default()`（第一帧按适应宽度初始化）。
    pub(crate) fn get(&self, id: u64) -> DiagramView {
        self.views.get(&id).cloned().unwrap_or_default()
    }

    /// 换入绘制产生的新状态。返回块高度是否可能变了（缩放变了：浏览控件的高度跟着缩放走），
    /// 调用方据此让预览重新测量。
    ///
    /// 示例：只是平移或选中 -> `false`；双击切到原尺寸 -> `true`。
    pub(crate) fn set(&mut self, id: u64, view: DiagramView) -> bool {
        if !self.contains(id) {
            return false;
        }
        let scale = |v: Option<&DiagramView>| v.and_then(|v| v.browse.view).map(|v| v.scale);
        let before = scale(self.views.get(&id));
        let after = scale(Some(&view));
        self.views.insert(id, view);
        before != after
    }

    /// 交互后重排出的布局：只有它出自 `base` 这份解析结果时才用（`file=` 改了、块被重新布局时作废）。
    ///
    /// 示例：拖动过节点 -> `Some(新布局)`；同一块的源码换了 -> `None`。
    pub(crate) fn relaid(&self, id: u64, base: &Arc<DiagramLayout>) -> Option<Arc<DiagramLayout>> {
        self.relaid
            .get(&id)
            .filter(|(from, _)| *from == Arc::as_ptr(base) as usize)
            .map(|(_, layout)| layout.clone())
    }

    /// 派发重排前编号（AppEvent 处理里调用）。块已消失时返回 `None`。
    ///
    /// 示例：连续两次 -> 代数 1、2，只有 2 的结果会被换入。
    pub(crate) fn begin_relayout(&mut self, id: u64, job: &mut RelayoutJob) -> Option<u64> {
        if !self.contains(id) {
            return None;
        }
        let generation = self.relayout_gen.entry(id).or_default();
        *generation += 1;
        job.generation = *generation;
        Some(*generation)
    }

    /// 换入重排结果（只收最新代数，`job.base` 是重排基于的解析结果）。折叠 / 展开后元素下标变了：选中与光标
    /// 按 id 迁移，其余清空；拖动只清掉手势。返回是否换入。
    ///
    /// 示例：折叠 combo 的结果到达 -> 换入新几何，选中清空。
    pub(crate) fn accept_relayout(
        &mut self,
        id: u64,
        job: &RelayoutJob,
        layout: Arc<DiagramLayout>,
    ) -> bool {
        let (generation, kind, base) = (job.generation, &job.kind, job.base);
        if self.relayout_gen.get(&id) != Some(&generation) {
            return false;
        }
        let old_model = Some(job.model.as_ref());
        if let Some(view) = self.views.get_mut(&id) {
            match kind {
                RelayoutKind::Collapse(_) => {
                    // 下标变了：选中与光标按 id 换到新模型，其余（悬停、手势）清掉。
                    let old = &view.graph;
                    let mut next = vizcomp::graph::State::default();
                    if let (Some(from), Some(to)) = (old_model, layout.graph.as_deref()) {
                        let map = |e| g6::migrate(&from.net, &to.net, e);
                        next.selected = old.selected.iter().filter_map(|e| map(*e)).collect();
                        next.cursor = old.cursor.and_then(map);
                        // 被点的图例项按分类名接上（折叠可能让分类消失、下标前移）。
                        next.legend = old
                            .legend
                            .iter()
                            .filter_map(|k| g6::migrate_legend(&from.net, &to.net, *k))
                            .collect();
                    }
                    view.graph = next;
                }
                RelayoutKind::Moved { .. } => {
                    view.graph.press = None;
                    view.graph.drag = None;
                }
            }
        }
        self.relaid.insert(id, (base, layout));
        true
    }

    /// 绘制缓存（绘制路径就地维护）。
    pub(crate) fn cache_mut(&mut self, id: u64) -> Option<&mut DiagramCache> {
        self.caches.get_mut(&id)
    }

    /// 放入绘制缓存。示例：第一次画 g6 块 -> 放入新建的控件。
    pub(crate) fn put_cache(&mut self, id: u64, cache: DiagramCache) -> &mut DiagramCache {
        self.caches.insert(id, cache);
        self.caches.get_mut(&id).expect("刚放入")
    }
}

/// 块身份（与 TUI `pair_blocks` 同一规则）：新旧都有的标识是锚点，把文档切成段；没配上的新块在同一段（前面的
/// 锚点数相同）里找同语言、还没配过的第 k 个旧块。返回（新标识，旧标识）对。
///
/// 为什么：块源码一变标识就变；锚点之间消失了几个、又出现了几个同语言块，就是这几个块被改写了。在别处插入
/// 段落、图表或另一种语言的图不影响配对；在锚点之间新插入同语言块时，旧块都还在，新块按首次显示画。
///
/// 示例：旧 `[(a, G6), (m, Mermaid), (b, G6)]`，新 `[(a, G6), (m', Mermaid), (b', G6)]` ->
/// `[(m', m), (b', b)]`；新 `[(c, G6), (a, G6), (b', G6)]`（前面插入 c、改了 b）-> `[(b', b)]`。
pub(crate) fn inherit(old: &[(u64, DiagramLang)], new: &[(u64, DiagramLang)]) -> Vec<(u64, u64)> {
    // 没配上的块：（所在段 = 前面的锚点数，语言，标识）。
    let gaps = |blocks: &[(u64, DiagramLang)], other: &[(u64, DiagramLang)]| {
        let mut anchors = 0usize;
        let mut out = Vec::new();
        for (id, lang) in blocks {
            if other.iter().any(|(seen, _)| seen == id) {
                anchors += 1;
            } else {
                out.push((anchors, *lang, *id));
            }
        }
        out
    };
    let mut free = gaps(old, new);
    let mut out = Vec::new();
    for (gap, lang, id) in gaps(new, old) {
        if let Some(at) = free.iter().position(|(g, l, _)| *g == gap && *l == lang) {
            out.push((id, free.remove(at).2));
        }
    }
    out
}

#[cfg(test)]
#[path = "diagram_view_test.rs"]
mod tests;
