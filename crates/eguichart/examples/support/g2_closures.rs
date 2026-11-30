//! G2 集成测试里只能用 JS 函数表达的部分的 Rust 版（`examples/compare.rs` 用）：
//! 高阶 mark（`type` 是返回 spec 的函数）用 `Registry::register_composite` 注册同名闭包。
//! 转换工具把这些函数留成 `{"__unsupported_fn": "function Name(…"}`，[`rewrite`] 把它们换成名字。

use termchart::mark::Registry;
use termchart::{Opt, opt};

/// 去掉一个键（JS 的 `const { key, ...rest } = options`）。
fn without(o: &Opt, key: &str) -> Opt {
    let mut o = o.clone();
    if o.as_obj().is_some() {
        o.obj_mut().remove(key);
    }
    o
}

/// `__tests__/plots/static/population2015-interval-hom-view-level.ts` 的 `Pie`。
fn pie(o: &Opt) -> Vec<Opt> {
    let encode = o.get("encode");
    let mut enc = without(encode, "value");
    enc.obj_mut().set("y", encode.get("value").clone());
    let mut out = without(o, "encode");
    out.merge(&opt! {
        "type" => "interval",
        "transform" => vec![opt!{"type" => "stackY"}],
        "coordinate" => opt!{"type" => "theta"},
        "encode" => enc,
    });
    vec![out]
}

/// `population2015-interval-hom-nested.ts` 的 `SpectralPie`。
fn spectral_pie(o: &Opt) -> Vec<Opt> {
    vec![o.merged(&opt! {
        "scale" => opt!{"color" => opt!{
            "palette" => "spectral",
            "offset" => opt!{"expr" => "d * 0.8 + 0.1"},
        }},
        "type" => "Pie",
    })]
}

/// `population2015-interval-hom-multiple.ts` 的 `CenterText`。
fn center_text(o: &Opt) -> Vec<Opt> {
    let mut style = opt! {
        "x" => "50%",
        "y" => "50%",
        "fontSize" => 40,
        "textAlign" => "center",
        "textBaseline" => "middle",
        "fontWeight" => "bold",
    };
    style.merge(o.get("style"));
    vec![opt! {
        "type" => "text",
        "coordinate" => opt!{"innerRadius" => 0.8},
        "style" => style,
    }]
}

/// `sold-hom-multiple.ts` 的 `HOCMark`：同一份选项画成柱（按类别着色）、折线和点。
fn hoc_mark(o: &Opt) -> Vec<Opt> {
    let mut enc = o.get("encode").clone();
    enc.obj_mut().set("color", Opt::from("genre"));
    let mut interval = opt! {"type" => "interval"};
    interval.merge(&without(o, "encode"));
    interval.obj_mut().set("encode", enc);
    let mut line = opt! {"type" => "line"};
    line.merge(o);
    let mut point = opt! {"type" => "point"};
    point.merge(o);
    vec![interval, line, point]
}

/// JS 的 `a[i]`：数组越界、对数字取下标都是 `undefined`（`Opt::Null`）。
fn at(o: &Opt, i: usize) -> Opt {
    match o {
        Opt::Arr(a) => a.get(i).cloned().unwrap_or(Opt::Null),
        _ => Opt::Null,
    }
}

/// 视图的行数据（数组或 `{value}`）。
fn rows_of(spec: &Opt) -> Vec<Opt> {
    match spec.get("data") {
        Opt::Arr(a) => a.clone(),
        d => d.get("value").arr().to_vec(),
    }
}

/// 瀑布图的连接线：相邻两项之间一条水平线（`linkData`）。
fn waterfall_links(rows: &[Opt]) -> Vec<Opt> {
    rows.windows(2)
        .map(|w| {
            let d = &w[1];
            let total = matches!(d.get("isTotal"), Opt::Bool(true));
            opt! {
                "x1" => w[0].get("x").clone(),
                "x2" => d.get("x").clone(),
                "value" => d.get(if total { "end" } else { "start" }).clone(),
            }
        })
        .collect()
}

/// 按 x 分组，每组最后一项的 `end` 是 y，标签值是与上一组的差（`groupData`）。
fn waterfall_groups(rows: &[Opt]) -> Vec<Opt> {
    let mut groups: Vec<(String, Vec<&Opt>)> = Vec::new();
    for r in rows {
        let k = r.get("x").str().unwrap_or("").to_string();
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(r),
            None => groups.push((k, vec![r])),
        }
    }
    let mut out: Vec<Opt> = Vec::new();
    for (k, v) in groups {
        let y = v.last().and_then(|d| d.get("end").num()).unwrap_or(0.0);
        let prev = out.last().and_then(|p| p.get("y").num()).unwrap_or(0.0);
        let value = if v.len() <= 1 { y } else { y - prev };
        out.push(opt! {"x" => k.as_str(), "y" => y, "value" => value});
    }
    out
}

/// 子 mark `i` 的数据换成内联数组。
fn set_child_data(spec: &mut Opt, i: usize, rows: Vec<Opt>) {
    if let Opt::Obj(_) = spec {
        let mut children = spec.get("children").clone();
        if let Opt::Arr(c) = &mut children
            && let Some(child) = c.get_mut(i)
        {
            child.obj_mut().set("data", Opt::Arr(rows));
        }
        spec.obj_mut().set("children", children);
    }
}

/// 数据回调（`data.transform` 里的 `{type: 'custom', callback}`）的 Rust 版，按快照名改写 spec 的数据。
pub fn rewrite_data(name: &str, spec: &mut Opt) {
    match name {
        "acmeCropIncomeIntervalConnector" => {
            let links = waterfall_links(&rows_of(spec));
            set_child_data(spec, 0, links);
        }
        "alphabetIntervalAxisTickLengthCallback" => {
            // `tickLength: (datum) => label.charCodeAt(0) - 'A' === 9 ? 20 : 10`（J 的刻度更长）。
            let f: termchart::opts::Func = std::sync::Arc::new(|row, _| {
                let label = row.get("label").to_string();
                let pos = label.chars().next().map_or(-1, |c| c as i64 - 'A' as i64);
                termchart::Value::Num(if pos == 9 { 20.0 } else { 10.0 })
            });
            let mut axis = spec.get("axis").clone();
            let mut x = axis.get("x").clone();
            x.obj_mut().set("tickLength", Opt::Func(f));
            axis.obj_mut().set("x", x);
            spec.obj_mut().set("axis", axis);
        }
        "incomeStatementByRegionIntervalCustom" => {
            let rows = rows_of(spec);
            set_child_data(spec, 0, waterfall_links(&rows));
            set_child_data(spec, 2, waterfall_groups(&rows));
        }
        "miserableForceCustom" => {
            // `mockData`：边的字段改名成 s / t / v。
            let Some(value) = spec
                .get("children")
                .arr()
                .first()
                .map(|c| c.at("data.value").clone())
            else {
                return;
            };
            let links: Vec<Opt> = value
                .get("links")
                .arr()
                .iter()
                .map(|l| {
                    opt! {
                        "t" => l.get("target").clone(),
                        "s" => l.get("source").clone(),
                        "v" => l.get("value").clone(),
                    }
                })
                .collect();
            let data = opt! {
                "type" => "inline",
                "value" => opt!{"links" => Opt::Arr(links), "nodes" => value.get("nodes").clone()},
            };
            let mut children = spec.get("children").clone();
            if let Opt::Arr(c) = &mut children
                && let Some(child) = c.get_mut(0)
            {
                child.obj_mut().set("data", data);
            }
            spec.obj_mut().set("children", children);
        }
        _ => {}
    }
    if name == "countries50mWorldMapPoint" {
        // `feature(data, data.objects.states).features.map((f, i) => ({...f,
        //   x: f.geometry.coordinates[0][0][0][0], y: …[0][0][0][1], size: i}))`
        let Some(features) = termchart::geo::topojson_features(spec.at("data.value"), "states")
        else {
            return;
        };
        let rows: Vec<Opt> = features
            .into_iter()
            .enumerate()
            .map(|(i, mut f)| {
                let p = at(&at(&at(f.at("geometry.coordinates"), 0), 0), 0);
                let (x, y) = (at(&p, 0), at(&p, 1));
                let o = f.obj_mut();
                o.set("x", x);
                o.set("y", y);
                o.set("size", Opt::from(i));
                f
            })
            .collect();
        spec.obj_mut().set("data", Opt::Arr(rows));
    }
}

/// `sold-interval-custom-shape.ts` 的 `triangleShape`：柱子画成顶点在上边中点的三角形。
fn triangle_shape(a: &termchart::shape::ShapeArgs) -> Opt {
    let p = &a.points;
    if p.len() < 4 {
        return Opt::Null;
    }
    let pm = ((p[0].0 + p[1].0) / 2.0, p[0].1);
    let d = format!(
        "M {} {} L {} {} L {} {} Z",
        pm.0, pm.1, p[2].0, p[2].1, p[3].0, p[3].1
    );
    opt! {"type" => "path", "style" => opt!{"d" => d, "fill" => a.color.to_string(), "stroke" => "#000"}}
}

/// 注册了上面这些高阶 mark 的注册表（图元形状闭包注册在全局）。
pub fn registry() -> Registry {
    termchart::shape::register("interval.triangleShape", triangle_shape);
    let mut r = Registry::default();
    r.register_composite("Pie", pie);
    r.register_composite("SpectralPie", spectral_pie);
    r.register_composite("CenterText", center_text);
    r.register_composite("HOCMark", hoc_mark);
    r
}

/// 把 `type: {"__unsupported_fn": "function Name(…"}` 换成注册表里同名的高阶 mark。
pub fn rewrite(o: &mut Opt, registry: &Registry) {
    match o {
        Opt::Obj(_) => {
            let name = o
                .get("type")
                .get("__unsupported_fn")
                .str()
                .and_then(|src| src.strip_prefix("function "))
                .and_then(|rest| rest.split('(').next())
                .map(str::trim)
                .filter(|n| registry.has(n))
                .map(str::to_string);
            if let Some(n) = name {
                o.obj_mut().set("type", Opt::from(n.as_str()));
            }
            // `style.shape` 是 JS 图形函数：换成同名的注册图元形状（`<mark>.<名字>`）。
            let mark = o.get("type").str().unwrap_or("").to_string();
            let shape = o
                .at("style.shape")
                .get("__unsupported_fn")
                .str()
                .and_then(|src| src.strip_prefix("function "))
                .and_then(|rest| rest.split('(').next())
                .map(str::trim)
                .filter(|n| termchart::shape::registered(&mark, n).is_some())
                .map(str::to_string);
            if let Some(n) = shape {
                let mut style = o.get("style").clone();
                style.obj_mut().remove("shape");
                let mut encode = o.get("encode").clone();
                encode.obj_mut().set("shape", Opt::from(n.as_str()));
                o.obj_mut().set("style", style);
                o.obj_mut().set("encode", encode);
            }
            let keys: Vec<String> = o
                .as_obj()
                .map(|m| m.iter().map(|(k, _)| k.to_string()).collect())
                .unwrap_or_default();
            for k in keys {
                if k == "data" {
                    continue;
                }
                let mut v = o.get(&k).clone();
                rewrite(&mut v, registry);
                o.obj_mut().set(&k, v);
            }
        }
        Opt::Arr(items) => {
            for v in items {
                rewrite(v, registry);
            }
        }
        _ => {}
    }
}
