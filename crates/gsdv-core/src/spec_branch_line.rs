//! 文档里的 `目标分支：` 声明行：目标分支归 gsdv 设置（台账 `NmkState::branches`，`gsdv nmk branch`）。
//! 还没有设置时，仓库 root.md 里的这一行照常当声明读（[`crate::workflow_load::root_decl`]），不导入台账、
//! 也不从文档删除；gsdv 的规格写入拒绝新加这一行。这里只认行，不决定分支。

use crate::spec_refs::fence_mask;

/// 旧声明行的键。
pub const KEY: &str = "目标分支";

/// 一行是不是旧声明，是则给出分支。
///
/// 例：`目标分支： release/1.0` -> `Some("release/1.0")`；`目标分支：` -> None；`见目标分支：x` -> None。
fn value(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(KEY)?.strip_prefix([':', '：'])?.trim();
    (!rest.is_empty() && !rest.contains(char::is_whitespace)).then_some(rest)
}

/// 文本里（代码块外）第一条旧声明的分支；没有时 None。
///
/// 适用场景：gsdv 还没设置时从 root.md 读仓库的规格分支。例：`"# a\n\n目标分支：main\n"` -> `Some("main")`。
pub fn first(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let fenced = fence_mask(&lines);
    lines
        .iter()
        .zip(fenced)
        .find_map(|(line, fenced)| (!fenced).then(|| value(line)).flatten())
        .map(str::to_owned)
}

/// 文本里（代码块外）旧声明行的条数。例：`"目标分支：a\n正文\n"` -> 1。
pub fn count(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    let fenced = fence_mask(&lines);
    lines
        .iter()
        .zip(fenced)
        .filter(|(line, fenced)| !fenced && value(line).is_some())
        .count()
}
