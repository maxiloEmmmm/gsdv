//! 一份 Markdown 文档（预览或 Live Panel）的一种排版产物的状态：每一项（按文档序号）的键与排版结果。
//! 公式（`MarkdownMath<Formula>`，默认）、TikZ 图（`MarkdownMath<Picture>`）与 Typst 块
//! （`MarkdownMath<TypstDoc>`）各是一份：公式与图的快照不同，`\newcommand` 不跨这两份 TeX 文档；
//! Typst 块之间互不相干（每块一份 Typst 文档）。
//!
//! - TeX 的键是链式哈希 `k_i = h(k_{i-1}, 源码_i, 模式_i)`：同一文档里前面的 `\newcommand`、
//!   公式编号都影响后面的结果，键把这层上下文带上，所以同一个键的结果到哪儿都一样。Typst 块
//!   （`Typeset::CHAINED` 为假）的键是 `h(0, 源码, 模式)`：只看自己。
//! - `MarkdownParsed` 后 [`MarkdownMath::sync`]：键没变的条目保留；变了的进入 `Pending`，
//!   留着同一序号的旧结果（排完前照旧显示，不闪成源码）；键列表有变化时代数加一并返回排版任务。
//! - 排版结果（`AppEvent::MathTypeset`）按键合并（[`MarkdownMath::apply_typeset`]）：
//!   旧代数的结果只要键对得上也是对的；资源不可用（`AppEvent::MathUnavailable`）只收当前代数。
//! - 绘制路径只读 [`MarkdownMath::view`]。

use crate::workspace::markdown_preview::MathSource;
use crate::workspace::math_paint::Formula;
use crate::workspace::math_service::{FormulaKey, MathFormula, Typeset, TypesetResult};
use std::sync::Arc;
use texmath::Mode;
use xxhash_rust::xxh3::Xxh3;

/// 一项的状态。
#[derive(Debug)]
enum MathState<T: Typeset> {
    /// 排版中；`stale` 是同一序号上一次的结果（排完前继续显示）。
    Pending {
        /// 旧结果。
        stale: Option<Arc<T>>,
    },
    /// 排好了。
    Ready(Arc<T>),
    /// 排不出来（TeX：未写完 / 错误 / 致命；Typst：编译错误）。
    Failed(T::Error),
}

/// 文档里一个序号上的项。
#[derive(Debug)]
struct MathSlot<T: Typeset> {
    /// 链式键。
    key: FormulaKey,
    /// 排版状态。
    state: MathState<T>,
}

/// 绘制路径看到的一项。
#[derive(Debug)]
pub(crate) enum MathView<'a, T: Typeset = Formula> {
    /// 有盒子可画（排好的，或排版中沿用的旧结果）。
    Ready(&'a Arc<T>),
    /// 还没有结果：显示淡色源码。
    Pending,
    /// 排版错误（公式：未写完显示淡色源码加 `…`，错误显示红色源码）。
    Failed(&'a T::Error),
    /// 排版资源不可用：显示源码，提示原因。
    Unavailable(&'a str),
}

impl<T: Typeset> Clone for MathView<'_, T> {
    /// 只复制引用。示例：`view.clone()` -> 同一结果。
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Typeset> Copy for MathView<'_, T> {}

/// 一份文档的一种排版产物的状态（公式、TikZ 图或 Typst 块）。
#[derive(Debug)]
pub(crate) struct MarkdownMath<T: Typeset = Formula> {
    /// 键列表每变一次加一。
    generation: u64,
    /// 按项的序号。
    slots: Vec<MathSlot<T>>,
    /// 排版资源不可用的原因（当前代数收到 `MathUnavailable` 或 `Tikz` / `Typst` 的不可用结果后）。
    unavailable: Option<Arc<str>>,
}

impl<T: Typeset> Default for MarkdownMath<T> {
    /// 空文档。示例：`MarkdownMath::<Formula>::default().view(0)` -> `Pending`。
    fn default() -> Self {
        MarkdownMath {
            generation: 0,
            slots: Vec::new(),
            unavailable: None,
        }
    }
}

/// 链式公式键。示例：`chain_key(0, "x^2", Mode::Inline)` 与 `chain_key(k1, "x^2", Mode::Inline)` 不同。
pub(crate) fn chain_key(prev: FormulaKey, source: &str, mode: Mode) -> FormulaKey {
    let mut hasher = Xxh3::with_seed(prev);
    hasher.update(&[mode as u8]);
    hasher.update(source.as_bytes());
    hasher.digest()
}

impl<T: Typeset> MarkdownMath<T> {
    /// 按新解析出的项（文档顺序）同步；键列表变了、或当前代数报告过资源不可用时返回 `(代数, 待排项)`，
    /// 否则 `None`。
    /// 键沿文档链下去（[`Typeset::CHAINED`]）或只看本项源码。
    /// 示例：第一次 `[x^2]` -> `Some((1, [x^2]))`；同样内容再来一次 -> `None`。
    pub(crate) fn sync(&mut self, sources: &[MathSource]) -> Option<(u64, Vec<MathFormula>)> {
        let mut prev = 0;
        let formulas: Vec<MathFormula> = sources
            .iter()
            .map(|source| {
                let base = if T::CHAINED { prev } else { 0 };
                prev = chain_key(base, &source.source, source.mode);
                MathFormula {
                    key: prev,
                    source: Arc::from(source.source.as_str()),
                    mode: source.mode,
                }
            })
            .collect();
        let same = formulas.len() == self.slots.len()
            && formulas
                .iter()
                .zip(&self.slots)
                .all(|(formula, slot)| formula.key == slot.key);
        // 资源不可用（例如 Typst 组件还没装好）时同样的内容也重新提交：组件就绪后的同步会把块编出来。
        if same && self.unavailable.is_none() {
            return None;
        }
        let mut old = std::mem::take(&mut self.slots).into_iter();
        self.slots = formulas
            .iter()
            .map(|formula| {
                let previous = old.next();
                match previous {
                    Some(slot) if slot.key == formula.key => slot,
                    previous => MathSlot {
                        key: formula.key,
                        state: MathState::Pending {
                            stale: previous.and_then(|slot| match slot.state {
                                MathState::Ready(formula) => Some(formula),
                                MathState::Pending { stale } => stale,
                                MathState::Failed(_) => None,
                            }),
                        },
                    },
                }
            })
            .collect();
        self.generation += 1;
        self.unavailable = None;
        if formulas.is_empty() {
            return None;
        }
        Some((self.generation, formulas))
    }

    /// 合并排版结果：键与序号上的键相同且还在排版中的条目换成结果。盒子与旧结果相同时沿用旧的
    /// `Arc`（同一个 `Formula::id`，纹理不用重新光栅）。返回是否有条目变化
    /// （变化可能改变行高与块高，调用方让预览重新测量）。
    /// 示例：`[(k1, Ok(f))]`，序号 0 的键是 k1 且 Pending -> Ready，返回 `true`。
    pub(crate) fn apply_typeset(&mut self, results: Vec<(FormulaKey, TypesetResult<T>)>) -> bool {
        let mut changed = false;
        for (slot, (key, result)) in self.slots.iter_mut().zip(results) {
            let MathState::Pending { stale } = &mut slot.state else {
                continue;
            };
            if slot.key != key {
                continue;
            }
            let stale = stale.take();
            slot.state = match result {
                Ok(formula) => MathState::Ready(match stale {
                    Some(old) if old.same(&formula) => old,
                    _ => formula,
                }),
                Err(error) => MathState::Failed(error),
            };
            changed = true;
        }
        changed
    }

    /// 当前代数的任务报告排版资源不可用：之后没有结果的公式显示源码。返回是否接收。
    /// 示例：`apply_unavailable(1, "LaTeX sources: …")`，当前代数 1 -> `true`。
    pub(crate) fn apply_unavailable(&mut self, generation: u64, reason: Arc<str>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.unavailable = Some(reason);
        true
    }

    /// 文档里有没有 id 为 `id` 的结果（排好的，或排版中沿用的旧结果）：纹理结果按它找归属文档。
    /// 示例：图 7 排好在序号 0 -> `holds(7)` 为 `true`；`holds(8)` 为 `false`。
    pub(crate) fn holds(&self, id: u64) -> bool {
        self.slots.iter().any(|slot| match &slot.state {
            MathState::Ready(item) | MathState::Pending { stale: Some(item) } => item.id() == id,
            MathState::Pending { stale: None } | MathState::Failed(_) => false,
        })
    }

    /// 序号 `ordinal` 的公式怎么画。示例：排好的 -> `Ready`；没有这条（解析与状态不同步） -> `Pending`。
    pub(crate) fn view(&self, ordinal: usize) -> MathView<'_, T> {
        match self.slots.get(ordinal).map(|slot| &slot.state) {
            Some(MathState::Ready(formula)) => MathView::Ready(formula),
            Some(MathState::Pending {
                stale: Some(formula),
            }) => MathView::Ready(formula),
            Some(MathState::Failed(error)) => MathView::Failed(error),
            Some(MathState::Pending { stale: None }) | None => match &self.unavailable {
                Some(reason) => MathView::Unavailable(reason),
                None => MathView::Pending,
            },
        }
    }
}
