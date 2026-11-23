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

/// 数据回调（`data.transform` 里的 `{type: 'custom', callback}`）的 Rust 版，按快照名改写 spec 的数据。
pub fn rewrite_data(name: &str, spec: &mut Opt) {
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

/// 注册了上面这些高阶 mark 的注册表。
pub fn registry() -> Registry {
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
