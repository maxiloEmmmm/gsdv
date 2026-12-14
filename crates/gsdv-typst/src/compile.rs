//! 编一个块：Typst 的分页文档与警告，或带块内行列的错误（协议的 [`Diagnostic`]）。
//!
//! Typst 不能被打断（0.15 的 `compile` 不接受取消信号）：失控的源码由 gsdv 按时限杀掉整个进程。
//! Typst 自己的 comemo 缓存（进程内全局）让相近、相同的源码编得快：gsdv 先只编译（要页尺寸），
//! 再按需要的像素比渲染，第二次编译几乎全部命中缓存。

use crate::world::{BlockWorld, TypstEnv};
use std::panic::{AssertUnwindSafe, catch_unwind};
use typst::WorldExt;
use typst::diag::{SourceDiagnostic, Warned};
use typst_layout::PagedDocument;
use typst_protocol::Diagnostic;

/// 编好的块。
pub(crate) struct Compiled {
    /// Typst 的分页文档（每页一个 frame）。
    pub(crate) document: PagedDocument,
    /// 编译警告。
    pub(crate) warnings: Vec<Diagnostic>,
}

/// 编一块；Typst 内部 panic 报成一条没有位置的错误。
/// 示例：`$x^2$` -> `Ok(一页)`；`#foo` -> `Err([unknown variable: foo, line 1, col 2])`。
pub(crate) fn compile(env: &TypstEnv, source: &str) -> Result<Compiled, Vec<Diagnostic>> {
    let world = BlockWorld::new(env, source);
    let outcome = catch_unwind(AssertUnwindSafe(|| typst::compile::<PagedDocument>(&world)));
    let Warned { output, warnings } = match outcome {
        Ok(warned) => warned,
        Err(panic) => {
            return Err(vec![plain(format!(
                "internal error in Typst: {}",
                panic_text(&panic)
            ))]);
        }
    };
    match output {
        Ok(document) => Ok(Compiled {
            document,
            warnings: warnings
                .iter()
                .map(|warning| diagnostic(&world, warning))
                .collect(),
        }),
        Err(errors) => Err(errors
            .iter()
            .map(|error| diagnostic(&world, error))
            .collect()),
    }
}

/// 没有位置的一条诊断（内部错误）。示例：`plain("x")` -> `{ message: "x", line: 0, col: 0 }`。
pub(crate) fn plain(message: String) -> Diagnostic {
    Diagnostic {
        message,
        hints: Vec::new(),
        line: 0,
        col: 0,
    }
}

/// panic 载荷里的文字。示例：`panic!("boom")` -> `"boom"`；别的类型 -> `""`。
pub(crate) fn panic_text(panic: &Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// Typst 的诊断 -> 消息、提示与块内 1 起的行列（不指向块体时 0）。
/// 示例：块 `"a\n#foo"` 的 `unknown variable: foo` -> `line: 2, col: 2`。
fn diagnostic(world: &BlockWorld<'_>, diagnostic: &SourceDiagnostic) -> Diagnostic {
    let (line, col) = world
        .range(diagnostic.span)
        .and_then(|range| world.main_source().lines().byte_to_line_column(range.start))
        .map_or((0, 0), |(line, column)| {
            (line as u32 + 1, column as u32 + 1)
        });
    Diagnostic {
        message: diagnostic.message.to_string(),
        hints: diagnostic
            .hints
            .iter()
            .map(|hint| hint.v.to_string())
            .collect(),
        line,
        col,
    }
}
