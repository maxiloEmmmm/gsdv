use super::hierarchy::{Padding, Tile, Tree};
use super::*;
use crate::opts::Opt;

fn nested() -> Opt {
    let leaf = |name: &str, v: f64| crate::opt! {"name" => name, "value" => v};
    crate::opt! {
        "name" => "root",
        "children" => vec![
            crate::opt!{"name" => "a", "children" => vec![leaf("a1", 6.0), leaf("a2", 2.0)]},
            leaf("b", 4.0),
            leaf("c", 4.0),
        ],
    }
}

fn summed() -> Tree {
    let mut t = Tree::from_nested(&nested());
    t.sum(|n| n.data.get("value").num().unwrap_or(0.0));
    t
}

#[test]
fn hierarchy_sums_values_and_builds_paths() {
    let t = summed();
    let root = &t.nodes[t.root];
    assert_eq!(root.value, 16.0);
    assert_eq!(root.height, 2);
    let a2 = t.nodes.iter().find(|n| n.name() == "a2").unwrap();
    assert_eq!(a2.path, vec!["root", "a", "a2"]);
    assert_eq!(a2.depth, 2);
}

#[test]
fn stratify_paths_imputes_missing_parents() {
    let rows: Vec<Opt> = ["x.y.p", "x.y.q", "x.z"]
        .iter()
        .map(|n| crate::opt! {"name" => *n, "size" => 1.0})
        .collect();
    let paths: Vec<String> = rows
        .iter()
        .map(|r| r.get("name").str().unwrap().replace('.', "/"))
        .collect();
    let t = Tree::stratify_paths(&rows, &paths).unwrap();
    assert_eq!(t.nodes.len(), 5, "x、x/y 两个中间节点被补出");
    assert_eq!(t.nodes[t.root].path, vec!["x"]);
    let q = t
        .nodes
        .iter()
        .find(|n| n.path.last().unwrap() == "q")
        .unwrap();
    assert_eq!(q.path, vec!["x", "y", "q"]);
}

#[test]
fn treemap_tiles_cover_the_area_in_proportion_to_value() {
    for tile in [
        Tile::Squarify(hierarchy::PHI),
        Tile::Binary,
        Tile::Dice,
        Tile::SliceDice,
    ] {
        let mut t = summed();
        t.treemap(tile, (2.0, 1.0), Padding::default(), false);
        let leaves: Vec<_> = t.nodes.iter().filter(|n| n.children.is_empty()).collect();
        let area: f64 = leaves.iter().map(|n| (n.x1 - n.x0) * (n.y1 - n.y0)).sum();
        assert!((area - 2.0).abs() < 1e-9, "{tile:?} 面积 {area}");
        for n in leaves {
            let a = (n.x1 - n.x0) * (n.y1 - n.y0);
            assert!(
                (a / 2.0 - n.value / 16.0).abs() < 1e-9,
                "{tile:?} 叶子面积比例"
            );
        }
    }
}

#[test]
fn pack_children_lie_inside_parents_without_overlap() {
    let mut t = summed();
    t.pack((100.0, 100.0), 0.0);
    let root = &t.nodes[t.root];
    assert!((root.r - 50.0).abs() < 1e-6 && (root.x - 50.0).abs() < 1e-6);
    for n in &t.nodes {
        if let Some(p) = n.parent {
            let p = &t.nodes[p];
            let d = ((n.x - p.x).powi(2) + (n.y - p.y).powi(2)).sqrt();
            assert!(d + n.r <= p.r + 1e-6, "子圆在父圆内");
        }
    }
    let kids = &t.nodes[t.root].children;
    for i in 0..kids.len() {
        for j in i + 1..kids.len() {
            let (a, b) = (&t.nodes[kids[i]], &t.nodes[kids[j]]);
            let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
            assert!(d >= a.r + b.r - 1e-6, "兄弟圆不重叠");
        }
    }
}

#[test]
fn tidy_tree_places_depths_in_rows_and_siblings_apart() {
    let mut t = summed();
    t.tidy();
    for n in &t.nodes {
        assert!((n.y - n.depth as f64 / 2.0).abs() < 1e-9);
        assert!((0.0..=1.0).contains(&n.x));
    }
    let root = &t.nodes[t.root];
    let xs: Vec<f64> = root.children.iter().map(|&c| t.nodes[c].x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "兄弟从左到右排列");
    // 父节点在子节点中间。
    let a = &t.nodes[root.children[0]];
    let mid = (t.nodes[a.children[0]].x + t.nodes[a.children[1]].x) / 2.0;
    assert!((a.x - mid).abs() < 1e-9);
}

#[test]
fn cluster_aligns_leaves_at_the_bottom() {
    let mut t = summed();
    t.cluster();
    for n in t.nodes.iter().filter(|n| n.children.is_empty()) {
        assert!((n.y - 1.0).abs() < 1e-9);
    }
    assert_eq!(t.nodes[t.root].y, 0.0);
}

fn link(source: usize, target: usize, value: f64) -> sankey::SLink {
    sankey::SLink {
        source,
        target,
        value,
        ..Default::default()
    }
}

#[test]
fn sankey_conserves_flow_and_orders_columns() {
    let mut links = vec![link(0, 2, 3.0), link(1, 2, 1.0), link(2, 3, 4.0)];
    let nodes = sankey::layout(4, &mut links, sankey::SankeyOptions::default()).unwrap();
    assert_eq!(nodes[2].value, 4.0);
    assert!(nodes[0].x0 < nodes[2].x0 && nodes[2].x0 < nodes[3].x0);
    assert!((nodes[3].x1 - 1.0).abs() < 1e-9);
    for n in &nodes {
        assert!(n.y0 >= -1e-9 && n.y1 <= 1.0 + 1e-9);
    }
    // 入边宽度之和等于节点高度。
    let h = nodes[2].y1 - nodes[2].y0;
    assert!((links[0].width + links[1].width - h).abs() < 1e-9);
}

#[test]
fn sankey_rejects_cycles() {
    let mut links = vec![link(0, 1, 1.0), link(1, 0, 1.0)];
    assert!(sankey::layout(2, &mut links, sankey::SankeyOptions::default()).is_err());
}

#[test]
fn force_simulation_is_deterministic_and_keeps_links_short() {
    let links = [(0, 1), (1, 2), (2, 0), (3, 4)];
    let a = force::simulate(6, &links, force::ForceOptions::default());
    let b = force::simulate(6, &links, force::ForceOptions::default());
    assert_eq!(a, b);
    let d = |i: usize, j: usize| ((a[i].0 - a[j].0).powi(2) + (a[i].1 - a[j].1).powi(2)).sqrt();
    assert!(d(0, 1) < d(0, 5), "相连的节点比孤立节点更近");
    let disjoint = force::simulate(
        6,
        &links,
        force::ForceOptions {
            joint: false,
            ..Default::default()
        },
    );
    assert!(disjoint.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
}

#[test]
fn arc_layout_gives_nodes_width_by_weight() {
    let mut nodes: Vec<arc::ArcNode> = ["a", "b", "c"]
        .iter()
        .map(|id| arc::ArcNode {
            id: id.to_string(),
            ..Default::default()
        })
        .collect();
    let edge = |s: &str, t: &str| arc::ArcEdge {
        source: s.into(),
        target: t.into(),
        value: 2.0,
        ..Default::default()
    };
    let mut edges = vec![edge("a", "b"), edge("a", "c")];
    arc::layout(&mut nodes, &mut edges, &arc::ArcOptions::default());
    let w = |n: &arc::ArcNode| n.x[1] - n.x[0];
    assert!((w(&nodes[0]) - 2.0 * w(&nodes[1])).abs() < 1e-9);
    // 边的源端落在源节点范围内，目标端落在目标节点范围内。
    assert!(edges[0].x[0] >= nodes[0].x[0] && edges[0].x[1] <= nodes[0].x[1] + 1e-9);
    assert!(edges[0].x[3] >= nodes[1].x[0] - 1e-9 && edges[0].x[2] <= nodes[1].x[1] + 1e-9);
}

#[test]
fn lcg_matches_d3_sequence() {
    let mut r = Lcg::default();
    // d3：s = (1664525 * 1 + 1013904223) % 2^32 = 1015568748。
    assert!((r.next_f64() - 1_015_568_748.0 / 4_294_967_296.0).abs() < 1e-15);
}
