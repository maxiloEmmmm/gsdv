//! GUI 预览 / Live Panel 里每个 ```` ```mermaid ```` / ```` ```g6 ```` 块的状态，归文档的 `MarkdownCharts` 所有，
//! 跨帧、跨重新解析保留：
//!
//! - app 状态（只经 `MarkdownChartCommand::DiagramView` / `AppEvent::DiagramRelaid` 修改，绘制只读副本）：
//!   浏览（`eguidiagram::view::Browse`：缩放、位置、小地图唤醒时间）、g6 图的交互状态（`vizcomp::graph::State`：
//!   选中、悬停、折叠、按下中的手势）、拖动 / 折叠后重排出的几何。
//! - 绘制缓存（绘制路径就地维护，不影响可见状态的语义）：GPU 场景（`GpuDiagram`）与 g6 控件
//!   （`GraphView`：命中索引、小地图贴图、GPU 元素状态）。
//!
//! 标识与 chart 块相同（`termframe::markdown::fenced_block_id`）：只改其他段落时不变；同一位置的块被改动（标识变了）
//! 时沿用旧的浏览状态，交互状态与重排结果作废（内容变了，元素下标不再对应）。

use crate::workspace::diagram::{DiagramLayout, RelayoutJob, RelayoutKind};
use crate::workspace::markdown_diagram::{self, DiagramBlock};
use crate::workspace::markdown_preview::MarkdownBlock;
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
    /// g6：控件（命中索引、贴图、GPU 场景）与外观键。
    Graph(Box<GraphView>, StyleKey),
}

/// 影响 GPU 场景的外观：主题与底色（Live Panel 的面板底色）。
pub(crate) type StyleKey = (bool, [u8; 4]);

/// 一篇文档（或一个 Live Panel md 块）里全部图块的状态。
#[derive(Default)]
pub(crate) struct DiagramViews {
    /// 文档顺序的块标识。
    order: Vec<u64>,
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
    /// 按新解析的 blocks 同步：标识不变的保留；同一位置换了标识（块被编辑）的沿用旧的浏览状态，交互状态、
    /// 重排结果与绘制缓存作废；消失的丢弃。返回块集合是否变化。
    ///
    /// 示例：`[a, b]` -> 编辑 b 成 b' -> `[a, b']`，b' 拿到 b 的缩放与位置，选中清空。
    pub(crate) fn sync(&mut self, blocks: &[MarkdownBlock]) -> bool {
        let mut found: Vec<&DiagramBlock> = Vec::new();
        markdown_diagram::collect_diagram_blocks(blocks, &mut found);
        let order: Vec<u64> = found.iter().map(|block| block.id).collect();
        if order == self.order {
            return false;
        }
        for (index, id) in order.iter().enumerate() {
            if self.views.contains_key(id) {
                continue;
            }
            if let Some(view) = self
                .order
                .get(index)
                .filter(|old| !order.contains(old))
                .and_then(|old| self.views.remove(old))
            {
                self.views.insert(
                    *id,
                    DiagramView {
                        browse: view.browse,
                        graph: Default::default(),
                    },
                );
            }
        }
        self.views.retain(|id, _| order.contains(id));
        self.relaid.retain(|id, _| order.contains(id));
        self.relayout_gen.retain(|id, _| order.contains(id));
        self.caches.retain(|id, _| order.contains(id));
        self.order = order;
        true
    }

    /// 是否是这篇文档里的图块。
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.order.contains(&id)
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
        if !self.order.contains(&id) {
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
        if !self.order.contains(&id) {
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
