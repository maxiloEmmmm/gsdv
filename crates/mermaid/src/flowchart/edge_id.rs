//! 边 id（mermaid `flowDb.addSingleLink` 的规则）：显式的 `e1@-->` 在没被前面的边用过时就是它；否则是
//! 默认 id `L_{起点}_{终点}_{n}`，`n` 在这对端点第一次出现时是 0，之后是"前面同端点的边数 + 1"（mermaid 的
//! 写法，跳过 1）。gsdv 另外保证唯一：默认 id 与前面的 id 撞了时加 `_2`、`_3`……（mermaid 会撞）。
//!
//! 示例：`A-->B; A-->B; A e1@-->C; A e1@-->D` -> `["L_A_B_0", "L_A_B_2", "e1", "L_A_D_0"]`。

use std::collections::{HashMap, HashSet};

/// 按出现顺序给每条边分配 id。`ends` 是每条边的 (起点 id, 终点 id, 显式 id)。
///
/// 示例：`[("A", "B", None), ("A", "B", Some("e1")), ("A", "B", Some("e1"))]` -> `["L_A_B_0", "e1", "L_A_B_3"]`。
pub(super) fn assign<'a>(
    ends: impl IntoIterator<Item = (&'a str, &'a str, Option<&'a str>)>,
) -> Vec<String> {
    let mut used: HashSet<String> = HashSet::new();
    let mut pairs: HashMap<(&str, &str), usize> = HashMap::new();
    let mut out = Vec::new();
    for (from, to, explicit) in ends {
        let seen = pairs.entry((from, to)).or_insert(0);
        let id = match explicit {
            Some(id) if !used.contains(id) => id.to_string(),
            _ => {
                let n = if *seen == 0 { 0 } else { *seen + 1 };
                let base = format!("L_{from}_{to}_{n}");
                // 与前面的 id 撞了（例如前面有边显式叫 `L_A_B_0`）：加后缀直到唯一。
                let mut id = base.clone();
                let mut k = 2;
                while used.contains(&id) {
                    id = format!("{base}_{k}");
                    k += 1;
                }
                id
            }
        };
        *seen += 1;
        used.insert(id.clone());
        out.push(id);
    }
    out
}
