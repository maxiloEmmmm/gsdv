//! 一张排好的 TikZ 图：texmath 的盒子与 PGF 绘制指令（`texmath::pgf::parse`，在 `texmath-tikz`
//! 工作线程上解析），以及它在 `math_service` 里的排版设置（TikZ 快照、一台引擎、每张图 2 秒）。
//!
//! 时限：语料（241 + 15 张，release）每张平均约 9 ms、p95 约 25 ms、最慢约 0.1 s；2 秒是最慢的约 20 倍，
//! 只拦失控的源码（死循环、巨量 `\foreach`），图在自己的线程上排，不耽误公式。

use crate::workspace::math_paint::FormulaSize;
use crate::workspace::math_raster::next_item_id;
use crate::workspace::math_service::{MathTarget, Typeset};
use std::time::Duration;
use texmath::{MathBox, pgf};

/// 每 pt 的 sp 数（TeX 的定点单位）。
const SP_PER_PT: f32 = 65536.0;

/// 一张排好的 TikZ 图。
#[derive(Debug)]
pub(crate) struct Picture {
    /// 唯一 id（与公式共用计数器，见 `math_raster::next_item_id`）；盒子相同的新结果沿用旧 `Arc`
    /// （见 `MarkdownMath::apply_typeset`），纹理随之保留。
    pub(crate) id: u64,
    /// texmath 的盒子（尺寸、字体、文字节点的字形）。
    pub(crate) mbox: MathBox,
    /// 盒子里的 PGF 绘制指令（容器嵌套，坐标见 texmath README「Instruction model」）。
    pub(crate) ops: Vec<pgf::Op>,
}

impl Picture {
    /// 解析盒子里的 PGF 指令并分配 id。示例：`\tikz\draw(0,0)--(1,0);` 的盒子 -> `ops: [Picture { .. }]`。
    pub(crate) fn new(mbox: MathBox) -> Picture {
        let ops = pgf::parse(&mbox.draw_list(), &mbox.specials);
        Picture {
            id: next_item_id(),
            mbox,
            ops,
        }
    }

    /// 外盒尺寸乘以 `scale`（每 TeX pt 的 egui point 数）。
    /// 示例：宽 57.3pt、`scale = 1.5` -> `width ≈ 85.9`。
    pub(crate) fn size(&self, scale: f32) -> FormulaSize {
        let pt = |sp: i32| sp as f32 / SP_PER_PT * scale;
        FormulaSize {
            width: pt(self.mbox.width()),
            height: pt(self.mbox.height()),
            depth: pt(self.mbox.depth()),
        }
    }
}

impl Typeset for Picture {
    const THREAD: &'static str = "texmath-tikz";
    /// 一台：文档预览与 Live Panel 共用（引擎只记键，换文档时恢复快照重排）。
    const ENGINES: usize = 1;
    const TIME_LIMIT: Duration = Duration::from_secs(2);

    /// TikZ 快照（`TIKZ_PREAMBLE`）。示例：-> `texbundle::tikz_snapshot()`。
    fn snapshot() -> Result<texmath::Snapshot, texbundle::BundleError> {
        texbundle::tikz_snapshot()
    }

    /// 示例：任何归属 -> 0。
    fn engine(_: &MathTarget) -> usize {
        0
    }

    /// 示例：`from_box(b)` -> `Picture::new(b)`。
    fn from_box(mbox: MathBox) -> Picture {
        Picture::new(mbox)
    }

    /// 示例：`p.mbox()` -> `&p.mbox`。
    fn mbox(&self) -> &MathBox {
        &self.mbox
    }

    /// 示例：`p.id()` -> `p.id`。
    fn id(&self) -> u64 {
        self.id
    }
}
