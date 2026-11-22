//! 组件 mark（G2 的 static mark）：`axisX`、`axisY`、`legends`，以及平行坐标下折线的几何。
//!
//! 移植自 AntV G2（MIT）`src/component/{axisX,axisY,legends}.ts` 与 `src/mark/line.ts` 的
//! parallel 分支。G2 把坐标轴、图例当作 mark 放进视图，用视图（或自己的）比例尺绘制。
//! 终端版：组件 mark 自己不画图元，只把选项交给布局——
//!
//! - 展开（[`Mark::expand`]）时，若 `scale.x.domain` 之类给了定义域，就生成一份只有定义域值的数据，
//!   让 prepare 照常推断出比例尺（没有数据的 `axisX` 示例也能画轴）；
//! - 坐标轴选项（title、tickCount、labelFormatter、grid…）写进 `axis.<key>`，经视图选项合并后
//!   由布局的坐标轴流程使用；带 `independent` 的比例尺改用 `y@right` 这样的独立 key，
//!   由 `guide` 模块画在右侧或上方；
//! - `legends` 打上 `__component: "legends"` 标记，布局时额外给连续大小比例尺生成图例。

use super::*;
use crate::canvas::Resolution;

/// 组件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind2 {
    AxisX,
    AxisY,
    Legends,
}

/// 组件 mark。
pub struct Component {
    kind: Kind2,
}

/// 注册 `axisX`、`axisY`、`legends`。
pub fn register(r: &mut Registry) {
    r.register("axisX", Component { kind: Kind2::AxisX });
    r.register("axisY", Component { kind: Kind2::AxisY });
    r.register(
        "legends",
        Component {
            kind: Kind2::Legends,
        },
    );
}

/// 坐标轴组件上可以直接写、要转交给 `axis.<key>` 的选项。
const AXIS_KEYS: [&str; 8] = [
    "title",
    "tickCount",
    "labelFormatter",
    "position",
    "grid",
    "line",
    "tickFilter",
    "label",
];

const MARKER: &str = "__component";

/// 写在 axis 组件 mark 上、属于坐标轴样式的键（`labelFontSize`、`gridStroke`、`tickLength` ...）。
fn is_axis_style_key(k: &str) -> bool {
    ["label", "tick", "grid", "line", "title", "axis"]
        .iter()
        .any(|p| {
            k.len() > p.len() && k.starts_with(p) && k.as_bytes()[p.len()].is_ascii_uppercase()
        })
}

/// 是否是组件 mark（它的 `title` 是坐标轴或图例的标题，不是视图标题）。
pub fn is_component(name: &str) -> bool {
    matches!(name, "axisX" | "axisY" | "legends")
}

fn value_rows(name: &str, values: &[Opt]) -> crate::data::Table {
    let rows: Vec<Vec<(String, crate::data::Value)>> = values
        .iter()
        .map(|v| vec![(name.to_string(), v.to_value())])
        .collect();
    crate::data::Table::from_rows(rows)
}

impl Component {
    fn name(&self) -> &'static str {
        match self.kind {
            Kind2::AxisX => "axisX",
            Kind2::AxisY => "axisY",
            Kind2::Legends => "legends",
        }
    }

    fn expand_axis(&self, mark: &Opt, dim: &str) -> Opt {
        let mut leaf = mark.clone();
        leaf.obj_mut().set(MARKER, Opt::from(self.name()));
        let scale = mark.at("scale").get(dim).clone();
        let field = format!("__{dim}");
        let domain = scale.get("domain").arr();
        let synthetic = !domain.is_empty() && mark.at("encode").get(dim).is_null();
        if synthetic {
            leaf.obj_mut().set(
                "data",
                Opt::Table(std::sync::Arc::new(value_rows(&field, domain))),
            );
            let encode = mark
                .get("encode")
                .merged(&Opt::obj().with(dim, field.as_str()));
            leaf.obj_mut().set("encode", encode);
        }
        // 独立比例尺：换成 `y@right` 这样的 key，坐标轴画在另一侧。
        let mut key = dim.to_string();
        if scale.get("independent").bool() == Some(true) && scale.get("key").is_null() {
            let side =
                mark.get("position")
                    .str()
                    .unwrap_or(if dim == "x" { "top" } else { "right" });
            key = format!("{dim}@{side}");
            let mut s = mark.get("scale").clone();
            s.obj_mut()
                .set(dim, scale.clone().with("key", key.as_str()));
            leaf.obj_mut().set("scale", s);
        }
        let mut axis = Opt::obj();
        // G2 的 axis 组件把 `label*` / `tick*` / `grid*` / `line*` / `title*` / `axis*` 这些样式键
        // 直接写在 mark 上（`{type: 'axisY', labelFontSize: 14, gridStroke: 'red'}`）。
        let style_keys: Vec<String> = mark
            .as_obj()
            .map(|o| {
                o.iter()
                    .map(|(k, _)| k)
                    .filter(|k| is_axis_style_key(k))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        for k in AXIS_KEYS
            .iter()
            .copied()
            .chain(style_keys.iter().map(String::as_str))
        {
            let v = mark.get(k);
            if !v.is_null() {
                axis.obj_mut().set(k, v.clone());
            }
            // 这些选项属于坐标轴，不能再冒泡成视图标题等。
            leaf.obj_mut().remove(k);
        }
        if synthetic && axis.get("title").is_null() {
            axis.obj_mut().set("title", Opt::Bool(false));
        }
        if mark.at("style.grid").is_false() {
            axis.obj_mut().set("grid", Opt::Bool(false));
        }
        // 写在 `style` 里的样式键（`.style({gridStroke: 'red'})`）同样属于坐标轴；直接写的优先。
        if let Some(style) = mark.get("style").as_obj() {
            for (k, v) in style.iter() {
                if is_axis_style_key(k) && axis.get(k).is_null() {
                    axis.obj_mut().set(k, v.clone());
                }
            }
        }
        let merged = mark.at("axis").get(&key).merged(&axis);
        let mut axes = mark.get("axis").clone();
        if axes.is_false() || axes.is_null() {
            axes = Opt::obj();
        }
        axes.obj_mut().set(&key, merged);
        leaf.obj_mut().set("axis", axes);
        leaf
    }

    fn expand_legends(&self, mark: &Opt) -> Opt {
        let mut leaf = mark.clone();
        leaf.obj_mut().set(MARKER, Opt::from(self.name()));
        // 各视觉通道给了定义域就生成数据（没有数据的 legends 示例）。
        let mut columns: Vec<(String, Vec<Opt>)> = Vec::new();
        for ch in ["color", "size", "shape", "opacity"] {
            let d = mark.at("scale").get(ch).get("domain").arr();
            if !d.is_empty() && mark.at("encode").get(ch).is_null() {
                columns.push((ch.to_string(), d.to_vec()));
            }
        }
        if !columns.is_empty() && mark.get("data").is_null() {
            let n = columns.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
            let rows: Vec<Vec<(String, crate::data::Value)>> = (0..n)
                .map(|i| {
                    columns
                        .iter()
                        .map(|(ch, v)| (format!("__{ch}"), v[i.min(v.len() - 1)].to_value()))
                        .collect()
                })
                .collect();
            leaf.obj_mut().set(
                "data",
                Opt::Table(std::sync::Arc::new(crate::data::Table::from_rows(rows))),
            );
            let mut encode = mark.get("encode").clone();
            if encode.is_null() {
                encode = Opt::obj();
            }
            for (ch, _) in &columns {
                encode.obj_mut().set(ch, Opt::from(format!("__{ch}")));
            }
            leaf.obj_mut().set("encode", encode);
        }
        // 标题等选项给每个通道的图例。
        let mut legend = mark.get("legend").clone();
        if legend.is_null() {
            legend = Opt::obj();
        }
        if !legend.is_false() {
            for ch in ["color", "size", "shape", "opacity"] {
                let mut o = legend.get(ch).clone();
                if o.is_false() {
                    continue;
                }
                if o.is_null() {
                    o = Opt::obj();
                }
                for k in ["title", "position"] {
                    if !mark.get(k).is_null() && o.get(k).is_null() {
                        o.obj_mut().set(k, mark.get(k).clone());
                    }
                }
                legend.obj_mut().set(ch, o);
            }
            leaf.obj_mut().set("legend", legend);
        }
        for k in ["title", "position"] {
            leaf.obj_mut().remove(k);
        }
        leaf
    }
}

impl Mark for Component {
    fn props(&self) -> MarkProps {
        MarkProps {
            channels: vec![
                ChannelDesc::new("x"),
                ChannelDesc::new("y"),
                ChannelDesc::new("color"),
                ChannelDesc::new("size"),
                ChannelDesc::new("shape"),
            ],
            pre: vec![],
            post: vec![],
            default_shape: "none",
            tooltip: TooltipMode::None,
            label_position: "top",
        }
    }

    fn expand(&self, mark: &Opt) -> Vec<Opt> {
        if !mark.get(MARKER).is_null() {
            return Vec::new();
        }
        vec![match self.kind {
            Kind2::AxisX => self.expand_axis(mark, "x"),
            Kind2::AxisY => self.expand_axis(mark, "y"),
            Kind2::Legends => self.expand_legends(mark),
        }]
    }

    fn geometry(&self, _ctx: &GeomCtx<'_>, _out: &mut Vec<Geom>) {}

    fn resolution(&self, _kind: CoordKind, _shape: &str) -> Resolution {
        Resolution::Braille
    }

    fn draw(&self, _element: &Element, _ctx: &mut DrawCtx<'_>) {}
}

/// 平行坐标下的折线：每行数据一条线，依次经过 position、position1…（G2 `line.ts` parallel）。
/// 直角坐标里维度 i 在 `i / (n-1)`；极坐标（雷达）在 `i / n` 并闭合。
pub(super) fn parallel_geometry(ctx: &GeomCtx<'_>, out: &mut Vec<Geom>) {
    let mut dims: Vec<(usize, f64, &[f64])> = ctx
        .values
        .iter()
        .filter_map(|(name, v)| {
            let rest = name.strip_prefix("position")?;
            let k = if rest.is_empty() {
                0
            } else {
                rest.parse().ok()?
            };
            Some((k, ctx.bandwidth(name) / 2.0, v.as_slice()))
        })
        .collect();
    dims.sort_by_key(|(k, _, _)| *k);
    let n = dims.len();
    if n == 0 {
        return;
    }
    let span = if ctx.kind.polar {
        n as f64
    } else {
        (n.max(2) - 1) as f64
    };
    for &i in &ctx.state.index {
        let r = i as usize;
        let points: Vec<(f64, f64)> = dims
            .iter()
            .enumerate()
            .map(|(k, (_, half, v))| (k as f64 / span, v[r] + half))
            .collect();
        out.push(Geom {
            index: i,
            points,
            series: Vec::new(),
            z: Vec::new(),
        });
    }
}
