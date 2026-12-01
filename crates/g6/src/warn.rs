//! 警告收集：同一条警告（类别 + 文字）只报一次，附上出现次数（几千个节点用同一个不支持的样式时
//! 不刷屏）。

use diagram::diag::{Diagnostic, WarningKind};
use std::collections::BTreeMap;

/// 去重的警告表（按首次出现的顺序输出）。
#[derive(Debug, Default)]
pub struct Warnings {
    /// (类别, 文字) → (首次出现的序号, 次数)。
    seen: BTreeMap<(WarningKind, String), (usize, usize)>,
}

impl Warnings {
    /// 记一条警告。示例：同一文字记两次 -> 输出一条，带 "(×2)"。
    pub fn push(&mut self, kind: WarningKind, message: impl Into<String>) {
        let n = self.seen.len();
        let e = self.seen.entry((kind, message.into())).or_insert((n, 0));
        e.1 += 1;
    }

    /// 输出诊断（与位置无关，行列为 0）。示例：`push(Ignored, "x")` ×3 -> `["x (×3)"]`。
    pub fn into_diagnostics(self) -> Vec<Diagnostic> {
        let mut v: Vec<_> = self.seen.into_iter().collect();
        v.sort_by_key(|(_, (order, _))| *order);
        v.into_iter()
            .map(|((kind, msg), (_, count))| {
                let msg = if count > 1 {
                    format!("{msg} (×{count})")
                } else {
                    msg
                };
                Diagnostic::warning(kind, 0, 0, msg)
            })
            .collect()
    }
}
