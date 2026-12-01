//! GUI 预览 / Live Panel 里每个 mermaid 块的浏览状态（`eguidiagram::view::Browse`：缩放、位置、小地图
//! 唤醒时间），归文档的 `MarkdownCharts` 所有，跨帧、跨重新解析保留。
//!
//! 标识与 chart 块相同（`termframe::markdown::fenced_block_id`）：只改其他段落时不变；同一位置的块被
//! 改动（标识变了）时沿用旧状态，宽度变化与新布局由 `Browse` 自己按 `Nav::Resize` 重新夹住。
//!
//! 只经 `MarkdownChartCommand::DiagramView`（`AppEvent`）修改；绘制路径只读一份副本。

use crate::gui::markdown_diagram::{self, DiagramBlock};
use crate::gui::markdown_preview::MarkdownBlock;
use eguidiagram::view::Browse;
use std::collections::HashMap;

/// 一篇文档（或一个 Live Panel md 块）里全部 mermaid 块的浏览状态。
#[derive(Debug, Default)]
pub(crate) struct DiagramViews {
    /// 文档顺序的块标识。
    order: Vec<u64>,
    /// 标识 -> 浏览状态（还没显示过的块没有）。
    views: HashMap<u64, Browse>,
}

impl DiagramViews {
    /// 按新解析的 blocks 同步：标识不变的保留；同一位置换了标识（块被编辑）的沿用旧状态；消失的丢弃。
    /// 返回块集合是否变化。
    ///
    /// 示例：`[a, b]` -> 编辑 b 成 b' -> `[a, b']`，b' 拿到 b 的状态。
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
                self.views.insert(*id, view);
            }
        }
        self.views.retain(|id, _| order.contains(id));
        self.order = order;
        true
    }

    /// 是否是这篇文档里的 mermaid 块。
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.order.contains(&id)
    }

    /// 块的浏览状态副本（没显示过时为初始状态）。
    ///
    /// 示例：新块 -> `Browse::default()`（第一帧按适应宽度初始化）。
    pub(crate) fn get(&self, id: u64) -> Browse {
        self.views.get(&id).copied().unwrap_or_default()
    }

    /// 换入绘制产生的新状态。返回块高度是否可能变了（缩放变了：浏览控件的高度跟着缩放走），
    /// 调用方据此让预览重新测量。
    ///
    /// 示例：只是平移 -> `false`；双击切到原尺寸 -> `true`。
    pub(crate) fn set(&mut self, id: u64, browse: Browse) -> bool {
        if !self.order.contains(&id) {
            return false;
        }
        let old = self.views.insert(id, browse);
        let scale = |b: Option<&Browse>| b.and_then(|b| b.view).map(|v| v.scale);
        scale(old.as_ref()) != scale(Some(&browse))
    }
}
