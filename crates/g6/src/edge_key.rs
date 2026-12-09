//! 边的稳定 id（过渡按它配对）：数据里的 `id`，没写时是 G6 `idOf` 的默认 id `${source}-${target}`。
//! G6 里重复的 id 是错误；这里加后缀 `#2`、`#3`……保证唯一。
//!
//! id 按数据数组整体分配（在过滤隐藏 / 无效的边、折叠之前），所以折叠、展开、拖动后同一条边的 id 不变；
//! 只要数据里边的相对顺序不变，重写块时也不变。
//!
//! 示例：`[{source: a, target: b}, {source: a, target: b}, {id: "e", source: b, target: c}]` ->
//! `["a-b", "a-b#2", "e"]`。

use crate::value::id;
use serde_json::Value;
use std::collections::HashSet;

/// 每条边（数据数组的下标）的 id。缺端点的边（解析时会跳过）给 `#下标`。
///
/// 示例：`[{source: 1, target: 2}, {id: "1-2", source: 3, target: 4}]` -> `["1-2", "1-2#2"]`。
pub fn edge_keys(edges: &[Value]) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::with_capacity(edges.len());
    edges
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let end = |k: &str| d.get(k).and_then(id);
            let base = match (d.get("id").and_then(id), end("source"), end("target")) {
                (Some(x), _, _) => x,
                (None, Some(s), Some(t)) => format!("{s}-{t}"),
                _ => format!("#{i}"),
            };
            let mut key = base.clone();
            let mut k = 2;
            while used.contains(&key) {
                key = format!("{base}#{k}");
                k += 1;
            }
            used.insert(key.clone());
            key
        })
        .collect()
}

#[cfg(test)]
#[path = "edge_key_test.rs"]
mod tests;
