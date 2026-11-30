//! 层级 mark：treemap、pack（circle packing）、partition（icicle / 极坐标下为 sunburst）、tree。
//! 移植 G2 `src/mark/{treemap,pack,partition,tree}.ts` 与 `src/utils/treeDataTransform.ts`（MIT 许可）。
//!
//! 都是复合 mark：`expand` 里用 [`crate::graph::hierarchy`] 算好布局，把节点展平成行，
//! 再交给已有的 rect / point / link 等基础 mark 绘制，tooltip、标签、图例都沿用基础 mark 的实现。
//! 唯一新增的基础 mark 是 `packCircle`：圆在终端里必须等比（格子宽高比约 1:2），只有布局阶段
//! 知道绘图区尺寸，所以由它在 `geometry` 里把虚拟像素坐标等比放进绘图区。
//!
//! 与 G2 的差别（终端取舍）：
//! - 布局在虚拟像素空间计算（treemap 默认 800×400，pack 默认 640×480，可用 `layout.size` 指定），
//!   只有宽高比影响结果；
//! - 区域类标签默认放在图元内部并按图元宽度截断（G2 的 `textOverflow: clip` + `wordWrap`）；
//! - 相邻色块之间留一个子像素的缝（rect 的内部样式 `_gap`，代替 G2 的白色描边与 px 级 inset）。

use super::*;
use crate::canvas::Resolution;
use crate::data::{Table, Value};
use crate::graph::hierarchy::{Node, Padding, Tile, Tree};
use crate::opt;

// ---------------------------------------------------------------------------
// 复合 mark 共用的小工具（关系类 mark 也用）
// ---------------------------------------------------------------------------

/// 复合 mark 的原始数据：解开 `{type: 'inline', value}` / `{value}`，表转回对象数组。
pub(crate) fn raw_data(mark: &Opt) -> Opt {
    fn unwrap(d: &Opt) -> Opt {
        match d {
            Opt::Table(t) => Opt::Arr(
                (0..t.len())
                    .map(|r| {
                        let mut o = Opt::obj();
                        for (k, v) in t.row(r) {
                            o.obj_mut().set(k, value_opt(&v));
                        }
                        o
                    })
                    .collect(),
            ),
            Opt::Obj(o) => match o.get("value") {
                Some(v)
                    if o.get("type").is_some() || o.0.len() == 1 || o.get("source").is_some() =>
                {
                    unwrap(v)
                }
                _ => d.clone(),
            },
            other => other.clone(),
        }
    }
    unwrap(mark.get("data"))
}

fn value_opt(v: &Value) -> Opt {
    match v {
        Value::Null => Opt::Null,
        Value::Bool(b) => Opt::Bool(*b),
        Value::Num(n) => Opt::Num(*n),
        Value::Str(s) => Opt::Str(s.clone()),
        Value::Time(t) => Opt::Num(*t as f64),
    }
}

/// 把 G2 回调的 JSON 形式规范成本库可用的形式：`{expr: "…"}` → `"…"`，`d.data.x` → `d.x`
/// （展平后的节点行里，原始数据字段与布局字段在同一层），无法转换的函数变成 `Null`。
pub(crate) fn fix_expr(o: &Opt) -> Opt {
    fix_expr_in(o, false)
}

/// `keep`：保留 `{expr}` 外壳（`{__object: …}` 里的字段只认 `{expr}`，裸字符串是常量）。
fn fix_expr_in(o: &Opt, keep: bool) -> Opt {
    match o {
        Opt::Obj(ob) => {
            if let Some(e) = ob.get("expr").and_then(Opt::str) {
                let e = e.replace("d.data.", "d.").replace("datum.data.", "datum.");
                return if keep {
                    opt! {"expr" => e}
                } else {
                    Opt::from(e)
                };
            }
            if ob.get("__unsupported_fn").is_some() {
                return Opt::Null;
            }
            let mut out = Opt::obj();
            for (k, v) in ob.iter() {
                out.obj_mut()
                    .set(k, fix_expr_in(v, keep || k == "__object"));
            }
            out
        }
        Opt::Arr(a) => Opt::Arr(a.iter().map(|v| fix_expr_in(v, keep)).collect()),
        Opt::Str(s) if s.contains("d.data.") => Opt::from(s.replace("d.data.", "d.")),
        other => other.clone(),
    }
}

/// G2 `subObject`：取出 `prefix` 开头的键并去掉前缀（余下部分首字母小写）。
pub(crate) fn sub_object(o: &Opt, prefix: &str) -> Opt {
    let mut out = Opt::obj();
    if let Some(ob) = o.as_obj() {
        for (k, v) in ob.iter() {
            if let Some(rest) = k.strip_prefix(prefix)
                && let Some(first) = rest.chars().next()
                && first.is_ascii_uppercase()
            {
                let key = format!("{}{}", first.to_ascii_lowercase(), &rest[1..]);
                let v = fix_expr(v);
                if !v.is_null() {
                    out.obj_mut().set(&key, v);
                }
            }
        }
    }
    out
}

/// G2 `omitPrefixObject`：去掉以这些前缀开头的键。
pub(crate) fn omit_prefix(o: &Opt, prefixes: &[&str]) -> Opt {
    let mut out = Opt::obj();
    if let Some(ob) = o.as_obj() {
        for (k, v) in ob.iter() {
            let prefixed = prefixes.iter().any(|p| {
                k.strip_prefix(p)
                    .and_then(|r| r.chars().next())
                    .is_some_and(|c| c.is_ascii_uppercase())
            });
            if !prefixed {
                let v = fix_expr(v);
                if !v.is_null() {
                    out.obj_mut().set(k, v);
                }
            }
        }
    }
    out
}

/// 一行（字段名 → 值）。
pub(crate) type RowVec = Vec<(String, Value)>;

/// 把数据对象里的标量字段加入行（嵌套对象、数组跳过）。
pub(crate) fn push_scalars(data: &Opt, row: &mut RowVec) {
    if let Some(o) = data.as_obj() {
        for (k, v) in o.iter() {
            if matches!(v, Opt::Bool(_) | Opt::Num(_) | Opt::Str(_)) {
                row.push((k.to_string(), v.to_value()));
            }
        }
    }
}

/// 设置字段（已有则覆盖）。
pub(crate) fn set_field(row: &mut RowVec, key: &str, value: impl Into<Value>) {
    let value = value.into();
    match row.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => row.push((key.to_string(), value)),
    }
}

/// 行转成表数据。
pub(crate) fn rows_opt(rows: Vec<RowVec>) -> Opt {
    Opt::Table(Arc::new(Table::from_rows(rows)))
}

/// 解析 G2 的排序回调（JSON 里只能是表达式）：`b.value - a.value` 为降序，`a.value - b.value` 为升序。
/// 返回 `None` 表示不排序。
pub(crate) fn sort_desc(o: &Opt) -> Option<bool> {
    let src = match o {
        Opt::Str(s) => s.to_string(),
        Opt::Obj(_) => o.get("expr").str()?.to_string(),
        Opt::Bool(false) | Opt::Null => return None,
        _ => return Some(true),
    };
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    // 第一个操作数是第二个参数时为降序。转换工具把 `(a, b) =>` 写成 `d`（第一个）、`i`（第二个）。
    let body = compact.rsplit("=>").next().unwrap_or(&compact);
    Some(body.starts_with("b.") || body.starts_with("i."))
}

/// tooltip：用户给了完整配置（title / items）时与默认合并，`false` 关闭（G2 `maybeTooltip`）。
pub(crate) fn merge_tooltip(user: &Opt, defaults: Opt) -> Opt {
    match user {
        Opt::Bool(false) => Opt::Bool(false),
        Opt::Null => defaults,
        Opt::Obj(o) if o.0.is_empty() || o.get("title").is_some() || o.get("items").is_some() => {
            defaults.merged(&fix_expr(user))
        }
        other => fix_expr(other),
    }
}

/// 标签文字是否可用（字段名或本库能解析的表达式；JS 回调、正则等不可用，调用方退回默认文字）。
pub(crate) fn usable_text(o: &Opt) -> bool {
    match fix_expr(o) {
        Opt::Str(s) => crate::expr::Expr::parse(&s).is_ok(),
        Opt::Num(_) => true,
        _ => false,
    }
}

/// 用户标签：规范表达式，并按区域图元的方式放置（G2：left / top 等位置在图元内部）。
pub(crate) fn area_labels(defaults: Option<Opt>, user: &Opt) -> Opt {
    let mut out = Vec::new();
    for l in defaults.into_iter().chain(user.arr().iter().map(fix_expr)) {
        let mut l = l;
        if l.get("inside").is_null() {
            l.obj_mut().set("inside", Opt::Bool(true));
        }
        if l.get("textOverflow").is_null() {
            l.obj_mut().set("textOverflow", Opt::from("ellipsis"));
        }
        out.push(l);
    }
    Opt::Arr(out)
}

/// 布局尺寸：`layout.size` 或默认值。
fn layout_size(layout: &Opt, default: (f64, f64)) -> (f64, f64) {
    let s = layout.get("size").arr();
    match (s.first().and_then(Opt::num), s.get(1).and_then(Opt::num)) {
        (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (w, h),
        _ => default,
    }
}

/// 由数据构造层级：嵌套对象用 `hierarchy`；对象数组用 `stratify`（有 path 回调时按路径，否则按 id/parentId，
/// 都没有时把 `name` 里的 `.` 当路径分隔符，与 G2 treemap 对扁平数据的处理一致）。
fn build_tree(data: &Opt, path: &Opt) -> Result<Tree, String> {
    match data {
        Opt::Arr(rows) if rows.len() == 1 && !rows[0].get("children").arr().is_empty() => {
            Ok(Tree::from_nested(&rows[0]))
        }
        Opt::Arr(rows) => {
            let path_expr = match fix_expr(path) {
                Opt::Str(s) => crate::expr::Expr::parse(&s).ok(),
                _ => None,
            };
            let has_ids = rows.iter().any(|r| !r.get("parentId").is_null());
            if path_expr.is_none() && has_ids {
                return Tree::stratify_ids(rows, "id", "parentId");
            }
            let table = crate::opts::table_of(data).unwrap_or_default();
            let paths: Vec<String> = rows
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let evaluated = path_expr.as_ref().map(|e| {
                        e.eval(&crate::expr::RowScope {
                            row: crate::data::Row {
                                table: &table,
                                index: i,
                            },
                            value: None,
                        })
                    });
                    match evaluated {
                        Some(Value::Str(s)) => s.to_string(),
                        _ => r
                            .get("name")
                            .str()
                            .or_else(|| r.get("id").str())
                            .unwrap_or("")
                            .replace('.', "/"),
                    }
                })
                .collect();
            Tree::stratify_paths(rows, &paths)
        }
        Opt::Obj(_) => Ok(Tree::from_nested(data)),
        _ => Err("层级数据应为带 children 的对象或对象数组".into()),
    }
}

/// 按 `encode.value` 汇总（没有时按叶子计数），再按 `sort`（默认降序）排序子节点。
fn sum_and_sort(
    tree: &mut Tree,
    value_field: Option<&str>,
    ignore_parent: bool,
    sort: Option<bool>,
) {
    match value_field {
        Some(f) => tree.sum(|n: &Node| {
            if ignore_parent && !n.children.is_empty() {
                0.0
            } else {
                n.data.get(f).num().unwrap_or(0.0)
            }
        }),
        None => tree.count(),
    }
    if let Some(desc) = sort {
        tree.sort_by(|a, b| {
            if desc {
                b.value.total_cmp(&a.value)
            } else {
                a.value.total_cmp(&b.value)
            }
        });
    }
}

/// 节点的公共字段。
fn node_row(tree: &Tree, i: usize) -> RowVec {
    let n = &tree.nodes[i];
    let mut row = RowVec::new();
    push_scalars(&n.data, &mut row);
    let label = n.path.last().cloned().unwrap_or_default();
    if n.data.get("name").is_null() {
        set_field(&mut row, "name", label.clone());
    }
    set_field(&mut row, "label", label.clone());
    set_field(&mut row, "id", n.path.join("/"));
    set_field(&mut row, "path", n.path.join("."));
    set_field(
        &mut row,
        "ancestor",
        n.path.get(1).cloned().unwrap_or(label),
    );
    set_field(&mut row, "depth", n.depth as f64);
    set_field(&mut row, "height", n.height as f64);
    set_field(&mut row, "value", n.value);
    row
}

/// 用户编码去掉布局专用的通道。
fn user_encode(encode: &Opt, drop: &[&str]) -> Opt {
    let mut out = Opt::obj();
    if let Some(o) = encode.as_obj() {
        for (k, v) in o.iter() {
            if !drop.contains(&k) {
                out.obj_mut().set(k, fix_expr(v));
            }
        }
    }
    out
}

/// 复合 mark 的公共选项：除了 data / encode / style / layout / labels / tooltip 之外原样透传。
fn passthrough(mark: &Opt, skip: &[&str]) -> Opt {
    let mut out = Opt::obj();
    if let Some(o) = mark.as_obj() {
        for (k, v) in o.iter() {
            if !skip.contains(&k)
                && ![
                    "type",
                    "data",
                    "encode",
                    "style",
                    "layout",
                    "labels",
                    "tooltip",
                    "scale",
                    "nodeLabels",
                    "linkLabels",
                ]
                .contains(&k)
            {
                out.obj_mut().set(k, v.clone());
            }
        }
    }
    out
}

/// 复合 mark 的空实现（真正的绘制由展开后的子 mark 完成）。
macro_rules! composite_mark {
    ($name:ident) => {
        impl $name {
            fn empty_props() -> MarkProps {
                MarkProps {
                    channels: Vec::new(),
                    pre: Vec::new(),
                    post: Vec::new(),
                    default_shape: "rect",
                    tooltip: TooltipMode::None,
                    label_position: "inside",
                }
            }
        }
    };
}
pub(crate) use composite_mark;

// ---------------------------------------------------------------------------
// treemap
// ---------------------------------------------------------------------------

/// 矩形树图（G2 treemap）：d3 treemap 布局，默认只画叶子，颜色按第一层祖先。
pub struct Treemap;
composite_mark!(Treemap);

impl Mark for Treemap {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let layout = mark.get("layout");
        let encode = mark.get("encode");
        let style = mark.get("style");
        let drill = {
            let d = mark.at("interaction.treemapDrillDown");
            !d.is_null() && !d.is_false()
        };
        let size = layout_size(layout, (800.0, 400.0));
        let Ok(mut tree) = build_tree(&raw_data(mark), layout.get("path")) else {
            return Vec::new();
        };
        sum_and_sort(
            &mut tree,
            encode.get("value").str(),
            layout.get("ignoreParentValue").bool().unwrap_or(true),
            match layout.get("sort") {
                Opt::Null => Some(true),
                o => sort_desc(o),
            },
        );
        let tile = Tile::parse(
            layout.get("tile").str().unwrap_or("treemapSquarify"),
            layout
                .get("ratio")
                .num()
                .unwrap_or(crate::graph::hierarchy::PHI),
        );
        let num = |k: &str| layout.get(k).num();
        let outer = num("paddingOuter").or(num("padding")).unwrap_or(0.0);
        let padding = Padding {
            inner: num("paddingInner").or(num("padding")).unwrap_or(0.0),
            top: num("paddingTop").unwrap_or(outer),
            right: num("paddingRight").unwrap_or(outer),
            bottom: num("paddingBottom").unwrap_or(outer),
            left: num("paddingLeft").unwrap_or(outer),
        };
        tree.treemap(
            tile,
            size,
            padding,
            layout.get("round").bool().unwrap_or(false),
        );
        // 显示的层：下钻交互时只画第一层，否则画 `height == layer`（默认叶子）。
        let layer = layout.get("layer").num().unwrap_or(0.0) as usize;
        let rows: Vec<RowVec> = tree
            .breadth_first()
            .into_iter()
            .filter(|&i| {
                let n = &tree.nodes[i];
                if drill {
                    n.depth == 1
                } else {
                    n.height == layer
                }
            })
            .map(|i| {
                let n = &tree.nodes[i];
                let mut row = node_row(&tree, i);
                set_field(&mut row, "x0", n.x0 / size.0);
                set_field(&mut row, "x1", n.x1 / size.0);
                set_field(&mut row, "y0", n.y0 / size.1);
                set_field(&mut row, "y1", n.y1 / size.1);
                row
            })
            .collect();
        let mut enc = user_encode(encode, &["value", "x", "y"]);
        let o = enc.obj_mut();
        for (k, f) in [("x", "x0"), ("x1", "x1"), ("y", "y0"), ("y1", "y1")] {
            o.set(k, Opt::from(f));
        }
        if o.get("key").is_none() {
            o.set("key", Opt::from("id"));
        }
        if o.get("color").is_none() {
            o.set("color", Opt::from(if drill { "label" } else { "ancestor" }));
        }
        let label_style = sub_object(style, "label");
        let mut label = opt! {"text" => "label", "position" => "inside"};
        for (k, v) in label_style
            .as_obj()
            .map(|o| o.0.clone())
            .unwrap_or_default()
        {
            if &*k != "text" || usable_text(&v) {
                label.obj_mut().set(&k, v);
            }
        }
        let mut mark_style = omit_prefix(style, &["label"]);
        if mark_style.get("_gap").is_null() {
            mark_style.obj_mut().set("_gap", Opt::Bool(true));
        }
        let mut child = passthrough(mark, &["interaction"]);
        let c = child.obj_mut();
        c.set("type", Opt::from("rect"));
        c.set("data", rows_opt(rows));
        c.set("encode", enc);
        c.set(
            "scale",
            opt! {"x" => opt!{"type" => "identity"}, "y" => opt!{"type" => "identity"}}
                .merged(&fix_expr(mark.get("scale"))),
        );
        c.set("style", mark_style);
        c.set("labels", area_labels(Some(label), mark.get("labels")));
        c.set(
            "tooltip",
            merge_tooltip(
                mark.get("tooltip"),
                opt! {"title" => if drill { "label" } else { "path" }, "items" => vec![opt!{"field" => "value"}]},
            ),
        );
        c.set("axis", Opt::Bool(false));
        if c.get("terminal").is_none() {
            c.set("terminal", opt! {"resolution" => "quadrant"});
        }
        vec![child]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

// ---------------------------------------------------------------------------
// partition
// ---------------------------------------------------------------------------

/// 分区图（G2 partition）：x 为值区间（子节点从父节点起点开始按值占满父宽），y 为深度。
/// 直角坐标下是冰柱图 / 火焰图，极坐标下是旭日图。
pub struct Partition;
composite_mark!(Partition);

/// G2 `partitionLayout`：返回 (节点, x0, x1)。值直接取数据里的值字段，不做汇总（与 G2 一致），
/// 缺失时用子节点之和。
fn partition_layout(
    tree: &Tree,
    value_field: &str,
    fill_parent: bool,
    sort: Option<bool>,
    start: f64,
) -> Vec<(usize, f64, f64)> {
    let value = |i: usize| -> f64 {
        let n = &tree.nodes[i];
        n.data.get(value_field).num().unwrap_or_else(|| {
            n.children
                .iter()
                .map(|&c| tree.nodes[c].data.get(value_field).num().unwrap_or(0.0))
                .sum()
        })
    };
    let mut out = Vec::new();
    // (节点, 起点, 父宽度)
    let root_v = value(tree.root);
    let mut stack = vec![(tree.root, start, start + root_v)];
    while let Some((i, x0, x1)) = stack.pop() {
        out.push((i, x0, x1));
        let mut children = tree.nodes[i].children.clone();
        if let Some(desc) = sort {
            children.sort_by(|&a, &b| {
                let (va, vb) = (value(a), value(b));
                if desc {
                    vb.total_cmp(&va)
                } else {
                    va.total_cmp(&vb)
                }
            });
        }
        let total: f64 = children.iter().map(|&c| value(c)).sum();
        let width = x1 - x0;
        let mut cx = x0;
        let mut placed = Vec::new();
        for &c in &children {
            let w = if fill_parent {
                if total > 0.0 {
                    width * value(c) / total
                } else {
                    width / children.len() as f64
                }
            } else {
                value(c)
            };
            placed.push((c, cx, cx + w));
            cx += w;
        }
        // 前序输出：子节点逆序入栈。
        stack.extend(placed.into_iter().rev());
    }
    out
}

impl Mark for Partition {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let layout = mark.get("layout");
        let encode = mark.get("encode");
        let value_field = encode.get("value").str().unwrap_or("value").to_string();
        let roots: Vec<Opt> = match raw_data(mark) {
            Opt::Arr(a) => a,
            o @ Opt::Obj(_) => vec![o],
            _ => Vec::new(),
        };
        let fill_parent = layout.get("fillParent").bool().unwrap_or(true);
        let sort = sort_desc(layout.get("sort"));
        let mut rows = Vec::new();
        let mut start = 0.0;
        for root in &roots {
            let tree = Tree::from_nested(root);
            let placed = partition_layout(&tree, &value_field, fill_parent, sort, start);
            if let Some(&(_, r0, r1)) = placed.first() {
                start += r1 - r0;
            }
            for (i, x0, x1) in placed {
                let n = &tree.nodes[i];
                let mut row = RowVec::new();
                push_scalars(&n.data, &mut row);
                let name = n.name();
                set_field(&mut row, "name", name.clone());
                set_field(&mut row, "path", n.path.join(" / "));
                set_field(&mut row, "ancestor-node", name);
                set_field(&mut row, "depth", n.depth as f64);
                set_field(&mut row, &value_field, x1 - x0);
                set_field(&mut row, "x0", x0);
                set_field(&mut row, "x1", x1);
                set_field(&mut row, "y0", n.depth as f64);
                set_field(&mut row, "y1", n.depth as f64 + 1.0);
                set_field(&mut row, "childNodeCount", n.children.len() as f64);
                rows.push(row);
            }
        }
        let levels = rows
            .iter()
            .filter_map(|r| r.iter().find(|(k, _)| k == "depth")?.1.as_f64())
            .fold(0.0, f64::max)
            + 1.0;
        let mut enc = user_encode(encode, &["value", "name", "x", "y"]);
        let o = enc.obj_mut();
        for (k, f) in [("x", "x0"), ("x1", "x1"), ("y", "y0"), ("y1", "y1")] {
            o.set(k, Opt::from(f));
        }
        if o.get("key").is_none() {
            o.set("key", Opt::from("path"));
        }
        if o.get("color").is_none() {
            o.set("color", Opt::from("ancestor-node"));
        }
        let labels = if mark.get("labels").arr().is_empty() {
            area_labels(
                Some(opt! {"text" => &*value_field, "position" => "inside"}),
                &Opt::Null,
            )
        } else {
            area_labels(None, mark.get("labels"))
        };
        let mut style = omit_prefix(mark.get("style"), &["label"]);
        if style.get("_gap").is_null() {
            style.obj_mut().set("_gap", Opt::Bool(true));
        }
        let mut child = passthrough(mark, &["interaction", "axis"]);
        let c = child.obj_mut();
        c.set("type", Opt::from("rect"));
        c.set("data", rows_opt(rows));
        c.set("encode", enc);
        c.set(
            "scale",
            opt! {"x" => opt!{"nice" => false}, "y" => opt!{"nice" => false}}
                .merged(&fix_expr(mark.get("scale"))),
        );
        c.set("style", style);
        c.set("labels", labels);
        c.set(
            "tooltip",
            merge_tooltip(
                mark.get("tooltip"),
                opt! {"title" => "path", "items" => vec![opt!{"field" => &*value_field}]},
            ),
        );
        let axis = mark.get("axis");
        c.set(
            "axis",
            if axis.is_false() {
                Opt::Bool(false)
            } else {
                opt! {"x" => opt!{"title" => "Time/Order"}, "y" => false}.merged(axis)
            },
        );
        if c.get("legend").is_none() {
            c.set("legend", Opt::Bool(false));
        }
        if c.get("terminal").is_none() {
            c.set("terminal", opt! {"resolution" => "quadrant"});
        }
        // 层对齐整行（布局阶段的修饰器，见 `transform::apply_modifier`）：每层占同样多的整行，
        // 标签所在的行只属于一层，不会跨进相邻那层的条里。
        c.set(
            "_modifier",
            opt! {"type" => "partitionRows", "levels" => levels},
        );
        vec![child]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

// ---------------------------------------------------------------------------
// sunburst
// ---------------------------------------------------------------------------

/// 旭日图（G2 `@antv/g2-extension-plot` 的 sunburst）：d3 partition（只累加叶子的值、按值降序），
/// 去掉根，每个节点一个 rect，画在 polar 坐标里；颜色按第一层祖先，透明度 0.85^depth。
pub struct Sunburst;
composite_mark!(Sunburst);

impl Mark for Sunburst {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let encode = mark.get("encode");
        let value_field = encode.get("value").str().unwrap_or("value").to_string();
        let data = raw_data(mark);
        let root = match &data {
            Opt::Arr(a) if a.len() == 1 => a[0].clone(),
            Opt::Arr(a) => opt! {"name" => "root", "children" => Opt::Arr(a.clone())},
            o => o.clone(),
        };
        let mut tree = Tree::from_nested(&root);
        sum_and_sort(&mut tree, Some(&value_field), true, Some(true));
        let total = tree.nodes[tree.root].value;
        if total <= 0.0 {
            return Vec::new();
        }
        let max_depth = tree.nodes.iter().map(|n| n.depth).max().unwrap_or(0);
        // 颜色字段：节点自己没有时从父节点继承（G2 同）。
        let color_field = encode
            .get("color")
            .str()
            .filter(|f| *f != "ancestor-node")
            .map(str::to_string);
        let mut rows = Vec::new();
        let mut stack = vec![(tree.root, 0.0, total)];
        while let Some((i, x0, x1)) = stack.pop() {
            let n = &tree.nodes[i];
            if n.depth > 0 {
                let mut row = RowVec::new();
                push_scalars(&n.data, &mut row);
                // 节点名：`name`，没有时用 `label`（G2 同）；路径从第一层开始。
                let label = |k: usize| -> String {
                    let d = &tree.nodes[k].data;
                    match (d.get("name"), d.get("label")) {
                        (Opt::Null, Opt::Str(l)) => l.to_string(),
                        (Opt::Null, Opt::Num(v)) => crate::format::shortest(*v),
                        _ => tree.nodes[k].name(),
                    }
                };
                let mut path: Vec<String> = Vec::new();
                let mut at = Some(i);
                while let Some(k) = at.filter(|&k| tree.nodes[k].depth > 0) {
                    path.push(label(k));
                    at = tree.nodes[k].parent;
                }
                path.reverse();
                let name = label(i);
                set_field(&mut row, "name", name);
                set_field(&mut row, "path", path.join(" / "));
                set_field(
                    &mut row,
                    "ancestor-node",
                    path.first().cloned().unwrap_or_default(),
                );
                set_field(&mut row, "depth", n.depth as f64);
                set_field(&mut row, &value_field, n.value);
                set_field(&mut row, "childNodeCount", n.children.len() as f64);
                set_field(&mut row, "fillOpacity", 0.85f64.powi(n.depth as i32));
                if let Some(f) = &color_field
                    && n.data.get(f).is_null()
                {
                    let mut p = n.parent;
                    while let Some(pi) = p {
                        let v = tree.nodes[pi].data.get(f);
                        if !v.is_null() {
                            row.push((f.clone(), v.to_value()));
                            break;
                        }
                        p = tree.nodes[pi].parent;
                    }
                }
                set_field(&mut row, "x0", x0 / total);
                set_field(&mut row, "x1", x1 / total);
                set_field(&mut row, "y0", n.depth as f64);
                set_field(&mut row, "y1", n.depth as f64 + 1.0);
                rows.push(row);
            }
            let mut start = x0;
            let mut next = Vec::new();
            for &c in &n.children {
                let w = tree.nodes[c].value;
                next.push((c, start, start + w));
                start += w;
            }
            stack.extend(next.into_iter().rev());
        }
        let mut enc = user_encode(encode, &["value", "x", "y"]);
        let o = enc.obj_mut();
        for (k, f) in [("x", "x0"), ("x1", "x1"), ("y", "y0"), ("y1", "y1")] {
            o.set(k, Opt::from(f));
        }
        if o.get("key").is_none() {
            o.set("key", Opt::from("path"));
        }
        if o.get("color").is_none() {
            o.set("color", Opt::from("ancestor-node"));
        }
        // fillOpacity 写的是字段名（G2 默认 `'fillOpacity'`）时按字段编码成透明度通道。
        let style = mark.get("style");
        // 回调（`(d) => d.fillOpacity`）同样逐行编码成透明度通道（sunburst-style）。
        let opacity_field = match style.get("fillOpacity") {
            Opt::Null => Some(Opt::from("fillOpacity")),
            Opt::Str(s) => Some(Opt::from(&**s)),
            v @ Opt::Obj(_) if v.expr_src().is_some() => Some(fix_expr_in(v, true)),
            _ => None,
        };
        let mut scale = opt! {
            "x" => opt!{"domain" => vec![0.0, 1.0], "nice" => false},
            "y" => opt!{"domain" => vec![0.0, max_depth as f64 + 1.0], "nice" => false}
        };
        if let Some(f) = &opacity_field
            && o.get("opacity").is_none()
        {
            o.set("opacity", f.clone());
            scale.obj_mut().set("opacity", opt! {"type" => "identity"});
        }
        let mut style = omit_prefix(style, &["label"]);
        if opacity_field.is_some() {
            style.obj_mut().remove("fillOpacity");
        }
        let mut st = opt! {"stroke" => "#fff", "lineWidth" => 0.5};
        st.merge(&style);
        let mut child = passthrough(mark, &["axis"]);
        let c = child.obj_mut();
        c.set("type", Opt::from("rect"));
        c.set("data", rows_opt(rows));
        c.set("encode", enc);
        c.set("scale", scale.merged(&fix_expr(mark.get("scale"))));
        if !mark.get("labels").arr().is_empty() {
            c.set("labels", mark.get("labels").clone());
        }
        c.set("style", st);
        let mut coordinate = opt! {"type" => "polar", "innerRadius" => 0.2};
        coordinate.merge(mark.get("coordinate"));
        if coordinate
            .get("innerRadius")
            .num()
            .is_some_and(|r| r < 1e-5)
        {
            coordinate.obj_mut().set("innerRadius", Opt::Num(1e-5));
        }
        c.set("coordinate", coordinate);
        c.set(
            "tooltip",
            merge_tooltip(
                mark.get("tooltip"),
                opt! {"title" => "path", "items" => vec![opt!{"field" => &*value_field}]},
            ),
        );
        c.set("axis", Opt::Bool(false));
        if c.get("legend").is_none() {
            c.set("legend", Opt::Bool(false));
        }
        vec![child]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

// ---------------------------------------------------------------------------
// pack
// ---------------------------------------------------------------------------

/// 圆形打包图（G2 pack）：d3 pack 布局，所有层级的圆都画出来（父圆在下、子圆在上）。
pub struct Pack;
composite_mark!(Pack);

impl Mark for Pack {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let layout = mark.get("layout");
        let encode = mark.get("encode");
        let style = mark.get("style");
        // G2：`layout.size` 默认是视图的粗略绘图区尺寸（prepare 记在 `_roughSize`）。
        let rough = mark.get("_roughSize").arr();
        let default_size = match (
            rough.first().and_then(Opt::num),
            rough.get(1).and_then(Opt::num),
        ) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (w, h),
            _ => (640.0, 480.0),
        };
        let size = layout_size(layout, default_size);
        let Ok(mut tree) = build_tree(&raw_data(mark), layout.get("path")) else {
            return Vec::new();
        };
        // G2：有 `value` 编码时按值求和并排序（默认降序），没有时 `root.count()`、不排序。
        let value = encode.get("value").str();
        sum_and_sort(
            &mut tree,
            value,
            false,
            match (value, layout.get("sort")) {
                (None, _) => None,
                (Some(_), Opt::Null) => Some(true),
                (Some(_), o) => sort_desc(o),
            },
        );
        tree.pack(size, layout.get("padding").num().unwrap_or(0.0));
        let rows: Vec<RowVec> = tree
            .breadth_first()
            .into_iter()
            .map(|i| {
                let n = &tree.nodes[i];
                let mut row = node_row(&tree, i);
                set_field(&mut row, "x", n.x);
                set_field(&mut row, "y", n.y);
                set_field(&mut row, "r", n.r);
                row
            })
            .collect();
        let mut enc = user_encode(encode, &["value"]);
        let o = enc.obj_mut();
        for (k, f) in [("x", "x"), ("y", "y"), ("size", "r")] {
            o.set(k, Opt::from(f));
        }
        // 没有颜色编码时 G2 用浅灰填充、黑色描边；终端里改为按深度着色，层次更清楚。
        let default_color = o.get("color").is_none();
        if default_color {
            o.set("color", Opt::from("depth"));
        }
        let label_style = sub_object(style, "label");
        // G2：按圆的直径截断成一行（`textOverflow: clip`）；折行宽度是每行的表达式，只给像素后端。
        let mut label = opt! {
            "text" => "",
            "position" => "inside",
            "textOverflow" => "clip",
            "_pixel" => opt!{
                "wordWrap" => true,
                "maxLines" => 1,
                "wordWrapWidth" => opt!{"expr" => "d.r * 2"},
            },
        };
        for (k, v) in label_style
            .as_obj()
            .map(|o| o.0.clone())
            .unwrap_or_default()
        {
            if &*k != "text" || usable_text(&v) {
                label.obj_mut().set(&k, v);
            }
        }
        let mut child = passthrough(mark, &[]);
        let c = child.obj_mut();
        c.set("type", Opt::from("packCircle"));
        c.set("data", rows_opt(rows));
        c.set("encode", enc);
        c.set(
            "scale",
            opt! {
                "x" => opt!{"type" => "identity"},
                "y" => opt!{"type" => "identity"},
                "size" => opt!{"type" => "identity"},
            }
            .merged(&fix_expr(mark.get("scale"))),
        );
        c.set("style", omit_prefix(style, &["label"]));
        c.set("_size", Opt::from(vec![size.0, size.1]));
        // 像素后端按 G2 的默认样式画（叶子 #ddd 填充，其余白底黑边），终端不用这个标记。
        if default_color {
            c.set("_g2DefaultColor", Opt::Bool(true));
        }
        c.set("labels", area_labels(Some(label), mark.get("labels")));
        c.set(
            "tooltip",
            merge_tooltip(
                mark.get("tooltip"),
                opt! {"title" => "name", "items" => vec![opt!{"field" => "value"}]},
            ),
        );
        c.set("axis", Opt::Bool(false));
        if c.get("legend").is_none() {
            c.set("legend", Opt::Bool(false));
        }
        vec![child]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

/// 等比圆（pack 的基础 mark）：x、y、size 是 `_size` 虚拟画布上的圆心与半径（像素），
/// 布局时整体等比缩放并居中放进绘图区，保证终端里画出来是圆而不是椭圆。
pub struct PackCircle;

impl Mark for PackCircle {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x").scale(Kind::Identity).required(),
                ChannelDesc::new("y").scale(Kind::Identity).required(),
                ChannelDesc::new("size").scale(Kind::Identity),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "circle",
            tooltip: TooltipMode::TwoD,
            label_position: "inside",
        }
    }

    fn geometry(&self, ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
        let (Some(xs), Some(ys)) = (ctx.v("x"), ctx.v("y")) else {
            return;
        };
        let rs = ctx.v("size");
        let s = ctx.state.opts.get("_size").arr();
        let (w, h) = (
            s.first().and_then(Opt::num).unwrap_or(640.0).max(1e-9),
            s.get(1).and_then(Opt::num).unwrap_or(480.0).max(1e-9),
        );
        let c = ctx.coord;
        let (vw, vh) = (c.width.max(1e-9), (c.height / c.aspect).max(1e-9));
        // 终端：整体等比缩放放进绘图区。像素后端按 G2：布局尺寸就是绘图区时 x / y 的定义域
        // [0, w] / [0, h] 直接映射、半径是 px；绘图区与布局尺寸不同时 G2 会按新尺寸重新布局，
        // 等价于绕中心按两者短边之比缩放。
        let k = if ctx.pixel {
            vw.min(vh) / w.min(h)
        } else {
            (vw / w).min(vh / h)
        };
        let (ox, oy) = ((vw - w * k) / 2.0, (vh - h * k) / 2.0);
        for &i in &ctx.state.index {
            let r = i as usize;
            let (x, y) = (xs[r], ys[r]);
            let rr = rs.map_or(3.0, |v| v[r]);
            if x.is_nan() || y.is_nan() || rr.is_nan() {
                continue;
            }
            // G2 的 y 比例尺值域是 [1, 0]：布局里 y 小的在下方。
            let (u, v) = ((ox + x * k) / vw, 1.0 - (oy + y * k) / vh);
            let (ru, rv) = (rr * k / vw, rr * k / vh);
            out.push(Geom {
                index: i,
                points: vec![(u - ru, v), (u + ru, v), (u, v - rv), (u, v + rv)],
                series: Vec::new(),
                z: Vec::new(),
            });
        }
    }

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Quadrant
    }

    fn draw(&self, el: &Element, ctx: &mut DrawCtx<'_>) {
        if el.norm.len() < 4 {
            return;
        }
        ctx.paint(el);
        let m: Vec<(f64, f64)> = el.norm.iter().map(|&p| ctx.coord.map(p)).collect();
        let (cx, cy) = ((m[0].0 + m[1].0) / 2.0, (m[2].1 + m[3].1) / 2.0);
        let (rx, ry) = ((m[1].0 - m[0].0) / 2.0, (m[3].1 - m[2].1) / 2.0);
        let (sx, sy) = ctx.canvas.sub();
        let (sx, sy) = (f64::from(sx), f64::from(sy));
        let (pcx, pcy, prx, pry) = (cx * sx, cy * sy, rx * sx, ry * sy);
        if prx < 0.5 || pry < 0.5 {
            ctx.canvas.plot(pcx.floor() as i64, pcy.floor() as i64);
            return;
        }
        let hollow = el.shape.starts_with("hollow");
        let (x0, x1) = ((pcx - prx).floor() as i64, (pcx + prx).ceil() as i64);
        let (y0, y1) = ((pcy - pry).floor() as i64, (pcy + pry).ceil() as i64);
        for py in y0..=y1 {
            for px in x0..=x1 {
                let d = ((px as f64 + 0.5 - pcx) / prx).powi(2)
                    + ((py as f64 + 0.5 - pcy) / pry).powi(2);
                let edge = d <= 1.0 && d >= (1.0 - 2.0 / prx.min(pry).max(1.0)).powi(2);
                if (hollow && edge) || (!hollow && d <= 1.0) {
                    ctx.canvas.plot(px, py);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// tree
// ---------------------------------------------------------------------------

/// 树图（G2 tree）：d3 tree（整齐树）布局，节点为 point，父子连线为平滑 link。
/// `layout.type: 'cluster'` 时用 d3 cluster（叶子对齐）。
pub struct TreeMark;
composite_mark!(TreeMark);

impl Mark for TreeMark {
    fn props(&self) -> MarkProps {
        Self::empty_props()
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        let layout = mark.get("layout");
        let encode = mark.get("encode");
        let style = mark.get("style");
        let scale = fix_expr(mark.get("scale"));
        // 深度方向两端留白：根和叶子的标签放在节点外侧，贴边会被裁掉。没有节点标签时（G2 默认
        // `text: ''`）不留白，与 G2 的 [0, 1] 相同：留白只会把树压窄。
        let label_style = sub_object(style, "label");
        let label_text = label_style.get("text");
        let has_labels = !(label_text.is_null() || label_text.str() == Some(""))
            || !mark.get("nodeLabels").arr().is_empty();
        // 视图已在深度方向写了留白（`_depthSpacing`，prepare 填）时也不留：标签用作者的留白。
        let depth_domain = if has_labels && mark.get("_depthSpacing").bool() != Some(true) {
            vec![-0.12, 1.25]
        } else {
            vec![0.0, 1.0]
        };
        let depth_scale = opt! {"y" => opt!{"domain" => depth_domain, "nice" => false}};
        let value_field = encode
            .get("value")
            .str()
            .or_else(|| layout.get("field").str())
            .unwrap_or("value");
        let Ok(mut tree) = build_tree(&raw_data(mark), layout.get("path")) else {
            return Vec::new();
        };
        sum_and_sort(
            &mut tree,
            Some(value_field),
            false,
            match layout.get("sortBy") {
                Opt::Null => Some(true),
                o => sort_desc(o),
            },
        );
        if layout.get("type").str() == Some("cluster") {
            tree.cluster();
        } else {
            tree.tidy();
        }
        let nodes: Vec<RowVec> = tree
            .breadth_first()
            .into_iter()
            .map(|i| {
                let n = &tree.nodes[i];
                let mut row = node_row(&tree, i);
                set_field(&mut row, "x", n.x);
                set_field(&mut row, "y", n.y);
                row
            })
            .collect();
        let edges: Vec<RowVec> = tree
            .links()
            .into_iter()
            .map(|(s, t)| {
                let (a, b) = (&tree.nodes[s], &tree.nodes[t]);
                vec![
                    ("source".to_string(), Value::from(a.name())),
                    ("target".to_string(), Value::from(b.name())),
                    ("x".to_string(), Value::Num(a.x)),
                    ("x1".to_string(), Value::Num(b.x)),
                    ("y".to_string(), Value::Num(a.y)),
                    ("y1".to_string(), Value::Num(b.y)),
                ]
            })
            .collect();
        let mut link_encode =
            opt! {"x" => "x", "x1" => "x1", "y" => "y", "y1" => "y1", "shape" => "smooth"};
        link_encode.merge(&sub_object(encode, "link"));
        let mut link_style = opt! {"stroke" => "#999"};
        link_style.merge(&sub_object(style, "link"));
        let link = opt! {
            "type" => "link",
            "data" => rows_opt(edges),
            "encode" => link_encode,
            "scale" => depth_scale.merged(&sub_object(&scale, "link")),
            "style" => link_style,
            "labels" => fix_expr(mark.get("linkLabels")),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "link"),
                opt!{"title" => "", "items" => vec![opt!{"field" => "source"}, opt!{"field" => "target"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        let mut node_encode = opt! {"x" => "x", "y" => "y", "size" => 2.0, "shape" => "point"};
        node_encode.merge(&sub_object(encode, "node"));
        let mut label = opt! {"text" => ""};
        label.merge(&sub_object(style, "label"));
        let mut labels = vec![label];
        labels.extend(mark.get("nodeLabels").arr().iter().map(fix_expr));
        let node = opt! {
            "type" => "point",
            "data" => rows_opt(nodes),
            "encode" => node_encode,
            "scale" => depth_scale.merged(&sub_object(&scale, "node")),
            "style" => sub_object(style, "node"),
            "labels" => Opt::Arr(labels),
            "tooltip" => merge_tooltip(
                &sub_object(mark.get("tooltip"), "node"),
                opt!{"title" => "name", "items" => vec![opt!{"field" => "value"}]},
            ),
            "axis" => false,
            "legend" => false,
        };
        let mut out = vec![link, node];
        // 视图级选项（coordinate 等）放在第一个子 mark 上，prepare 会把它们合并到视图。
        let rest = passthrough(mark, &["axis", "legend"]);
        if let Some(o) = rest.as_obj() {
            for (k, v) in o.iter() {
                out[1].obj_mut().set(k, v.clone());
            }
        }
        out
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, _el: &Element, _ctx: &mut DrawCtx<'_>) {}
}

#[cfg(test)]
#[path = "hierarchy_test.rs"]
mod tests;
