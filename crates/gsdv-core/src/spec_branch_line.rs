//! 文档里旧的 `目标分支：` 声明行（只为迁移）：目标分支现在归 gsdv 设置（台账 `NmkState::branches`，
//! `gsdv nmk branch`），这一行不再是文档内容。加载时 gsdv 把还留在文档里的行导入台账（台账已有值时不导入），
//! 再以每个仓库一个规格提交删掉它们。这里只认行、删行，不决定分支。

use crate::spec_refs::fence_mask;

/// 旧声明行的键。
pub const KEY: &str = "目标分支";

/// 删行提交在文档变更流里的说明（`--why`）。
pub const STRIP_WHY: &str = "目标分支改由 gsdv 设置，不再写在文档里";

/// 一行是不是旧声明，是则给出分支。
///
/// 例：`目标分支： release/1.0` -> `Some("release/1.0")`；`目标分支：` -> None；`见目标分支：x` -> None。
fn value(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(KEY)?.strip_prefix([':', '：'])?.trim();
    (!rest.is_empty() && !rest.contains(char::is_whitespace)).then_some(rest)
}

/// 文本里（代码块外）第一条旧声明的分支；没有时 None。
///
/// 适用场景：加载时找要导入的仓库级 / step 级值。例：`"# a\n\n目标分支：main\n"` -> `Some("main")`。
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

/// 删掉文本里（代码块外）所有旧声明行，每行连同它留下的一个多余空行；没有这种行时 None。
///
/// 适用场景：gsdv 的迁移提交。例：`"# a\n\n目标分支：main\n"` -> `Some("# a\n")`；
/// `"# a\n\n目标分支：main\n\n正文\n"` -> `Some("# a\n\n正文\n")`；`"# a\n"` -> None。
pub fn strip(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let bare: Vec<&str> = lines
        .iter()
        .map(|line| line.trim_end_matches(['\n', '\r']))
        .collect();
    let fenced = fence_mask(&bare);
    let blank = |at: usize| bare.get(at).is_some_and(|line| line.trim().is_empty());
    let mut dropped = vec![false; lines.len()];
    for at in 0..lines.len() {
        if fenced[at] || value(bare[at]).is_none() {
            continue;
        }
        dropped[at] = true;
        // The blank line the removal would double: the one after it, or before it at the end.
        if blank(at + 1) {
            dropped[at + 1] = true;
        } else if at + 1 == lines.len() && at > 0 && blank(at - 1) {
            dropped[at - 1] = true;
        }
    }
    dropped.contains(&true).then(|| {
        lines
            .iter()
            .zip(&dropped)
            .filter(|(_, dropped)| !**dropped)
            .map(|(line, _)| *line)
            .collect()
    })
}
