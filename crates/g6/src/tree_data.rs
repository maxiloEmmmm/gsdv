//! 树数据 → 图数据（G6 `treeToGraphData`）：`data` 写成一棵树（`{id, children: [{id, …}, …]}`）
//! 时展开成 `{nodes, edges}`。
//!
//! 与 G6 一样：先序遍历，每个节点保留自己的字段，`children` 换成子节点 id 的数组、加上 `depth`；
//! 每个父子关系一条边 `{source, target}`。遍历是迭代的（深树不栈溢出），节点数有上限。

use serde_json::{Map, Value};

/// `data` 是树（对象，没有 `nodes` / `edges`，有 `id` 或 `children` 数组）时展开；否则 `None`。
/// 超过 `max_nodes` 个节点时只展开前 `max_nodes + 1` 个（随后按节点上限报错）。
///
/// 示例：`{"id": "a", "children": [{"id": "b"}]}` -> `{"nodes": [{"id": "a", "depth": 0,
/// "children": ["b"]}, {"id": "b", "depth": 1}], "edges": [{"source": "a", "target": "b"}]}`。
pub fn tree_to_graph(data: &Value, max_nodes: usize) -> Option<Value> {
    let Value::Object(root) = data else {
        return None;
    };
    if root.contains_key("nodes") || root.contains_key("edges") {
        return None;
    }
    if !root.contains_key("id") && !root.get("children").is_some_and(Value::is_array) {
        return None;
    }
    let mut nodes: Vec<Value> = Vec::new();
    let mut edges: Vec<Value> = Vec::new();
    // 栈：(节点, 深度)。子节点逆序入栈，出栈顺序就是先序；边在访问父节点时按子节点顺序加（同 G6）。
    let mut stack: Vec<(&Map<String, Value>, usize)> = vec![(root, 0)];
    while let Some((n, depth)) = stack.pop() {
        if nodes.len() > max_nodes {
            break;
        }
        let id = n.get("id").cloned().unwrap_or(Value::Null);
        // 不整体克隆：`children` 里是整棵子树，逐层克隆是 O(n²)。
        let mut out: Map<String, Value> = n
            .iter()
            .filter(|(k, _)| k.as_str() != "children")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        out.insert("depth".into(), Value::from(depth));
        let kids: Vec<&Map<String, Value>> = match n.get("children") {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => Vec::new(),
        };
        if n.contains_key("children") {
            out.insert(
                "children".into(),
                Value::Array(
                    kids.iter()
                        .map(|k| k.get("id").cloned().unwrap_or(Value::Null))
                        .collect(),
                ),
            );
        }
        for k in &kids {
            let mut e = Map::new();
            e.insert("source".into(), id.clone());
            e.insert("target".into(), k.get("id").cloned().unwrap_or(Value::Null));
            edges.push(Value::Object(e));
        }
        nodes.push(Value::Object(out));
        for k in kids.into_iter().rev() {
            stack.push((k, depth + 1));
        }
    }
    let mut g = Map::new();
    g.insert("nodes".into(), Value::Array(nodes));
    g.insert("edges".into(), Value::Array(edges));
    Some(Value::Object(g))
}
