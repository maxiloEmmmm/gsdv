//! 弧线图 / 和弦图布局：移植 G2 `src/data/utils/arc`（MIT 许可）。节点沿 x ∈ [0,1] 排成一行，
//! 带权重时节点宽度与流量成正比，边在节点上占据对应的区间。

/// 节点。
#[derive(Debug, Clone, Default)]
pub struct ArcNode {
    /// id。
    pub id: String,
    /// 总流量（出边源权重 + 入边目标权重）。
    pub value: f64,
    /// 相连边数。
    pub frequency: usize,
    /// 四个角的 x（0-1-2-3：左下、右下、右上、左上）。
    pub x: [f64; 4],
    /// 四个角的 y。
    pub y: [f64; 4],
}

/// 边。
#[derive(Debug, Clone, Default)]
pub struct ArcEdge {
    /// 源节点 id。
    pub source: String,
    /// 目标节点 id。
    pub target: String,
    /// 流量。
    pub value: f64,
    /// 四个点的 x：0、1 在源节点上，2、3 在目标节点上。
    pub x: [f64; 4],
    /// 四个点的 y。
    pub y: [f64; 4],
}

/// 布局参数。
#[derive(Debug, Clone)]
pub struct ArcOptions {
    /// 节点所在 y。
    pub y: f64,
    /// 节点厚度。
    pub thickness: f64,
    /// 节点之间的留白占比 [0,1)。
    pub margin_ratio: f64,
    /// 排序：`id` / `name` / `weight` / `frequency`，空为保持原顺序。
    pub sort_by: Option<String>,
}

impl Default for ArcOptions {
    fn default() -> Self {
        ArcOptions {
            y: 0.0,
            thickness: 0.05,
            margin_ratio: 0.1,
            sort_by: None,
        }
    }
}

/// 带权重的布局（和弦图用，G2 `Arc({weight: true})`）。
pub fn layout(nodes: &mut Vec<ArcNode>, edges: &mut [ArcEdge], o: &ArcOptions) {
    for node in nodes.iter_mut() {
        let sources: Vec<&ArcEdge> = edges.iter().filter(|e| e.source == node.id).collect();
        let targets: Vec<&ArcEdge> = edges.iter().filter(|e| e.target == node.id).collect();
        node.frequency = sources.len() + targets.len();
        node.value = sources.iter().map(|e| weight(e.value)).sum::<f64>()
            + targets.iter().map(|e| weight(e.value)).sum::<f64>();
    }
    match o.sort_by.as_deref() {
        Some("weight") => nodes.sort_by(|a, b| b.value.total_cmp(&a.value)),
        Some("frequency") => nodes.sort_by(|a, b| b.frequency.cmp(&a.frequency)),
        Some("id" | "name") => nodes.sort_by(|a, b| a.id.cmp(&b.id)),
        _ => {}
    }
    let size = nodes.len().max(1) as f64;
    let margin = o.margin_ratio / (2.0 * size);
    let total: f64 = nodes.iter().map(|n| n.value).sum();
    let mut delta = 0.0;
    for node in nodes.iter_mut() {
        let w = if total > 0.0 { node.value / total } else { 0.0 };
        let width = w * (1.0 - o.margin_ratio);
        let min_x = margin + delta;
        let max_x = min_x + width;
        let min_y = o.y - o.thickness / 2.0;
        let max_y = min_y + o.thickness;
        node.x = [min_x, max_x, max_x, min_x];
        node.y = [min_y, min_y, max_y, max_y];
        delta += width + 2.0 * margin;
    }
    for e in edges.iter_mut() {
        e.x = [0.0; 4];
        e.y = [o.y; 4];
    }
    for node in nodes.iter() {
        let width = node.x[1] - node.x[0];
        let mut offset = 0.0;
        for e in edges.iter_mut().filter(|e| e.source == node.id) {
            let w = if node.value > 0.0 {
                weight(e.value) / node.value * width
            } else {
                0.0
            };
            e.x[0] = node.x[0] + offset;
            e.x[1] = node.x[0] + offset + w;
            offset += w;
        }
        for e in edges.iter_mut().filter(|e| e.target == node.id) {
            let w = if node.value > 0.0 {
                weight(e.value) / node.value * width
            } else {
                0.0
            };
            e.x[3] = node.x[0] + offset;
            e.x[2] = node.x[0] + offset + w;
            offset += w;
        }
    }
}

/// G2 默认权重：`edge.value || 1`。
fn weight(v: f64) -> f64 {
    if v.is_nan() || v == 0.0 { 1.0 } else { v }
}
