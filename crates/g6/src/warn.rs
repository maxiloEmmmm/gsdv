//! 警告收集：同一条警告（类别 + 文字）只报一次，附上出现次数（几千个节点用同一个不支持的样式时
//! 不刷屏）。能指出位置的警告带第一次出现处的 JSON 指针，输出时换成源码里的行列（[`crate::locate`]）。

use diagram::diag::{Diagnostic, WarningKind};
use std::collections::BTreeMap;

/// 去重的警告表（按首次出现的顺序输出）。
#[derive(Debug, Default)]
pub struct Warnings {
    /// (类别, 文字) → (首次出现的序号, 次数, 首次出现处的 JSON 指针)。
    seen: BTreeMap<(WarningKind, String), (usize, usize, Option<String>)>,
}

impl Warnings {
    /// 记一条警告。示例：同一文字记两次 -> 输出一条，带 "(×2)"。
    pub fn push(&mut self, kind: WarningKind, message: impl Into<String>) {
        self.push_inner(kind, None, message.into());
    }

    /// 记一条带位置的警告：`pointer` 是 JSON 指针（`/node/style/fooo`）。示例：`push_at(Unknown, "/foo", "…")`。
    pub fn push_at(&mut self, kind: WarningKind, pointer: String, message: impl Into<String>) {
        self.push_inner(kind, Some(pointer), message.into());
    }

    fn push_inner(&mut self, kind: WarningKind, pointer: Option<String>, message: String) {
        let n = self.seen.len();
        let e = self.seen.entry((kind, message)).or_insert((n, 0, None));
        e.1 += 1;
        if e.2.is_none() {
            e.2 = pointer;
        }
    }

    /// 输出诊断：带指针的按 `src` 换成行列，其余行列为 0。示例：`push(Ignored, "x")` ×3 -> `["x (×3)"]`。
    pub fn into_diagnostics(self, src: &str) -> Vec<Diagnostic> {
        let mut v: Vec<_> = self.seen.into_iter().collect();
        v.sort_by_key(|(_, (order, _, _))| *order);
        v.into_iter()
            .map(|((kind, msg), (_, count, pointer))| {
                let msg = if count > 1 {
                    format!("{msg} (×{count})")
                } else {
                    msg
                };
                let (line, col) = pointer
                    .as_deref()
                    .and_then(|p| crate::locate::locate(src, p))
                    .unwrap_or((0, 0));
                Diagnostic::warning(kind, line, col, msg)
            })
            .collect()
    }
}
