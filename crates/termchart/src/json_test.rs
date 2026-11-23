use super::*;
use crate::opts::table_of;
use crate::{Chart, ChartState, Raster};
use std::time::Instant;

#[test]
fn rows_with_distinct_keys_hit_the_cell_budget_instead_of_allocating_billions() {
    let started = Instant::now();
    let n = 50_000;
    let rows: Vec<String> = (0..n).map(|i| format!(r#"{{"k{i}": 1}}"#)).collect();
    let text = format!(
        r#"{{"type": "point", "data": [{}], "encode": {{"x": "k0", "y": "k1"}}}}"#,
        rows.join(",")
    );
    assert!(parse(&text).is_err());
    // A long tuple followed by scalars expands to one column per tuple index.
    let tuple: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    let scalars = vec!["1"; n].join(",");
    let text = format!(
        r#"{{"type": "point", "data": [[{}], {scalars}], "encode": {{"x": "0", "y": "1"}}}}"#,
        tuple.join(",")
    );
    if let Ok(mut chart) = Chart::from_json(&text) {
        chart.render(20, 6, &ChartState::default(), Instant::now());
    }
    let wide = table_of(&old(&format!("[[{}], {scalars}]", tuple.join(",")))).unwrap();
    assert!(wide.len() * wide.names().len() <= crate::data::MAX_TABLE_CELLS + n + 1);
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

/// 旧路径：serde_json::Value → Opt。
fn old(text: &str) -> Opt {
    Opt::from_json(&serde_json::from_str(text).expect("合法 JSON"))
}

/// 结构相同；新路径里的表必须等于旧路径同一位置的数据经 `table_of` 得到的表。
fn same(old: &Opt, new: &Opt) -> bool {
    match (old, new) {
        (_, Opt::Table(t)) => table_of(old).is_some_and(|o| table_eq(&o, t)),
        (Opt::Null, Opt::Null) => true,
        (Opt::Bool(a), Opt::Bool(b)) => a == b,
        (Opt::Num(a), Opt::Num(b)) => a.to_bits() == b.to_bits(),
        (Opt::Str(a), Opt::Str(b)) => a == b,
        (Opt::Arr(a), Opt::Arr(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
        }
        (Opt::Obj(a), Opt::Obj(b)) => {
            a.0.len() == b.0.len()
                && a.0
                    .iter()
                    .zip(&b.0)
                    .all(|((ka, va), (kb, vb))| ka == kb && same(va, vb))
        }
        _ => false,
    }
}

/// 表相同（NaN 也算相等：数值列的缺失值）。
fn table_eq(a: &Table, b: &Table) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// 第一处不同（表按列比较），失败信息不打印整棵树。
fn diff(old: &Opt, new: &Opt) -> String {
    match (old, new) {
        (_, Opt::Table(t)) => match table_of(old) {
            None => "旧路径不能建表".into(),
            Some(o) if o.names() != t.names() => format!("列名 {:?} vs {:?}", o.names(), t.names()),
            Some(o) if o.len() != t.len() => format!("行数 {} vs {}", o.len(), t.len()),
            Some(o) => o
                .names()
                .iter()
                .find_map(|n| {
                    let (a, b) = (o.column(n).unwrap(), t.column(n).unwrap());
                    (format!("{a:?}") != format!("{b:?}")).then(|| {
                        let r = (0..o.len())
                            .find(|&r| format!("{:?}", a.get(r)) != format!("{:?}", b.get(r)));
                        format!(
                            "列 {n}: 第 {r:?} 行 {:?} vs {:?}\n{a:.300?}\n{b:.300?}",
                            r.map(|r| a.get(r)),
                            r.map(|r| b.get(r))
                        )
                    })
                })
                .unwrap_or_default(),
        },
        (Opt::Arr(a), Opt::Arr(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .map(|(x, y)| diff(x, y))
            .find(|d| !d.is_empty())
            .unwrap_or_default(),
        (Opt::Obj(a), Opt::Obj(b)) if a.0.len() == b.0.len() => {
            a.0.iter()
                .zip(&b.0)
                .map(|((ka, x), (kb, y))| {
                    if ka != kb {
                        format!("键 {ka} vs {kb}")
                    } else {
                        let d = diff(x, y);
                        if d.is_empty() {
                            d
                        } else {
                            format!("{ka}: {d}")
                        }
                    }
                })
                .find(|d| !d.is_empty())
                .unwrap_or_default()
        }
        _ if same(old, new) => String::new(),
        _ => format!("{:.200} vs {:.200}", format!("{old:?}"), format!("{new:?}")),
    }
}

fn tables(o: &Opt) -> usize {
    match o {
        Opt::Table(_) => 1,
        Opt::Arr(a) => a.iter().map(tables).sum(),
        Opt::Obj(o) => o.0.iter().map(|(_, v)| tables(v)).sum(),
        _ => 0,
    }
}

fn render(spec: Opt, now: Instant) -> (Option<String>, Raster) {
    let mut chart = Chart::new(spec);
    let raster = chart.render(72, 22, &ChartState::default(), now).clone();
    (chart.error().map(|e| e.to_string()), raster)
}

/// 新旧路径的 spec 等价、渲染结果相同；返回新路径里建成的表的个数。
fn check_with(text: &str, min_rows: usize) -> usize {
    let o = old(text);
    let n = parse_with(text, min_rows).expect("新路径解析");
    assert!(same(&o, &n), "spec 不同：{}", diff(&o, &n));
    let now = Instant::now();
    let (old_err, old_raster) = render(o, now);
    let (new_err, new_raster) = render(n.clone(), now);
    assert_eq!(old_err, new_err, "错误不同：{text:.200}");
    assert!(old_raster == new_raster, "渲染不同：{text:.200}");
    tables(&n)
}

/// 小数组（全部建表）与默认阈值都检查；返回默认阈值下表的个数。
fn check(text: &str) -> usize {
    check_with(text, 0);
    check_with(text, TABLE_MIN_ROWS)
}

fn rows(n: usize, row: impl Fn(usize) -> String) -> String {
    let items: Vec<String> = (0..n).map(row).collect();
    format!("[{}]", items.join(","))
}

fn point(data: &str) -> String {
    format!(r#"{{"type":"point","encode":{{"x":"x","y":"y","color":"c"}},"data":{data}}}"#)
}

const BIG: usize = 300;

#[test]
fn spec_trees_match_serde_value() {
    for text in [
        r#"{"b":1,"a":2,"c":{"z":null,"y":[1,2.5,-3,1e3,18446744073709551615,-9223372036854775808]}}"#,
        r#"{"a":1,"a":2,"b":{"x":1,"x":{"k":true}}}"#,
        r#"{"s":"中\n\"q\"","e":"","n":-0,"f":0.1,"big":1e308,"tiny":5e-324}"#,
        r#"[1,"a",null,{"b":[],"a":{}}]"#,
        r#""just a string""#,
        r#"{"style":{"data":[{"x":1}]},"labels":[{"data":{"value":[{"a":1}]}}]}"#,
        "{\"esc\\u0061ped\":\"\\u4e2d\\ud83d\\ude00\",\"data\":[{\"k\\u0065y\":\"v\\/\"}]}",
        // serde_json `raw_value` 下 Value 把这个首键当作内嵌 JSON 文本（无论特性是否开启，结果都与 Value 一致）。
        r#"{"$serde_json::private::RawValue":"{\"b\":1,\"a\":[1]}"}"#,
        r#"{"data":[{"$serde_json::private::RawValue":"[1,2]"},{"x":1}],"type":"point"}"#,
        r#"{"data":[{"x":1},{"$serde_json::private::RawValue":"3"}],"type":"point"}"#,
    ] {
        assert!(same(&old(text), &parse_with(text, 0).unwrap()), "{text}");
        assert!(same(&old(text), &parse(text).unwrap()), "{text}");
    }
}

#[test]
fn errors_match_serde_value() {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    for text in [
        "",
        "{",
        r#"{"a":1,}"#,
        r#"{"a":1} x"#,
        r#"{"a":[1,2,]}"#,
        r#"{"data":[{"x":1},{"x":]}"#,
        r#"{"data":[{"x":1},{"x":1e999}]}"#,
        "[1, 2",
        r#"{"$serde_json::private::RawValue":"{"}"#,
        r#"{"$serde_json::private::RawValue":5}"#,
        r#"{"$serde_json::private::RawValue":"1","b":2}"#,
        deep.as_str(),
    ] {
        let a = serde_json::from_str::<serde_json::Value>(text).map(|_| ());
        let b = parse_with(text, 0).map(|_| ());
        assert_eq!(
            a.map_err(|e| e.to_string()),
            b.map_err(|e| e.to_string()),
            "{text:.60}"
        );
    }
}

#[test]
fn flat_rows_become_a_table_identical_to_table_of() {
    let data = rows(BIG, |i| {
        format!(
            r#"{{"x":{},"y":{},"c":"{}"}}"#,
            i as f64 * 0.37,
            (i * 7 % 13) as f64 - 6.5,
            ["a", "b", "c"][i % 3]
        )
    });
    assert_eq!(check(&point(&data)), 1);
    // 少于阈值时保持数组。
    let small = rows(10, |i| format!(r#"{{"x":{i},"y":{i},"c":"a"}}"#));
    assert_eq!(check(&point(&small)), 0);
    assert_eq!(check_with(&point(&small), 0), 1);
}

#[test]
fn irregular_rows_match() {
    // 缺键、键序不同、重复键、null、空对象、新键在中途出现。
    let data = rows(BIG, |i| match i % 7 {
        0 => format!(r#"{{"y":{i},"x":{i},"c":"a"}}"#),
        1 => format!(r#"{{"x":{i},"c":"b"}}"#),
        2 => format!(r#"{{"x":{i},"y":null,"c":null}}"#),
        3 => format!(r#"{{"x":{i},"y":1,"y":{i},"c":"a","c":"z"}}"#),
        4 => "{}".to_string(),
        5 if i > 100 => format!(r#"{{"x":{i},"y":2,"late":"n{i}","c":"d"}}"#),
        _ => format!(r#"{{"c":"e","y":{i},"x":{i}}}"#),
    });
    assert_eq!(check(&point(&data)), 1);
}

#[test]
fn column_types_match() {
    // 混合类型、布尔、数字字符串、日期、毫秒以下精度、日期与普通字符串混合、带 null 的日期列。
    let data = rows(BIG, |i| {
        let mixed = if i % 5 == 0 {
            format!(r#""s{i}""#)
        } else {
            format!("{i}")
        };
        let date = format!(r#""2024-01-{:02}""#, i % 28 + 1);
        let time = if i % 9 == 0 {
            "null".to_string()
        } else {
            format!(r#""2024-03-04T05:06:{:02}Z""#, i % 60)
        };
        let sub = format!(r#""2024-03-04T05:06:07.{:06}""#, i);
        let half = if i % 2 == 0 {
            date.clone()
        } else {
            r#""n/a""#.to_string()
        };
        let mixed_date = if i % 3 == 0 {
            format!("{i}")
        } else {
            date.clone()
        };
        format!(
            r#"{{"x":{i},"y":{mixed},"c":{date},"b":{},"ns":"{}","t":{time},"sub":{sub},"half":{half},"md":{mixed_date},"slash":"2024/01/02","sp":" 2024-01-02","e":""}}"#,
            i % 2 == 0,
            i * 3,
        )
    });
    assert_eq!(check(&point(&data)), 1);
    for (x, y) in [
        ("t", "x"),
        ("c", "x"),
        ("x", "ns"),
        ("half", "x"),
        ("b", "x"),
    ] {
        let spec = format!(r#"{{"type":"point","encode":{{"x":"{x}","y":"{y}"}},"data":{data}}}"#);
        assert_eq!(check(&spec), 1);
    }
}

#[test]
fn nested_rows_fall_back_to_arrays() {
    // 第一行就嵌套、第 200 行才嵌套、数组值：都退回普通数组，结果与旧路径一致。
    let first = rows(BIG, |i| {
        format!(r#"{{"x":{i},"y":{{"v":{i},"w":[1,2]}},"c":"a"}}"#)
    });
    assert_eq!(check(&point(&first)), 0);
    let late = rows(BIG, |i| {
        if i == 200 {
            format!(r#"{{"x":{i},"y":{i},"c":"a","p":{{"q":1}}}}"#)
        } else {
            format!(r#"{{"x":{i},"y":{i},"c":"a"}}"#)
        }
    });
    assert_eq!(check(&point(&late)), 0);
    let spec = format!(
        r#"{{"type":"point","encode":{{"x":"p.q","y":"y","color":"r"}},"data":{}}}"#,
        rows(BIG, |i| format!(
            r#"{{"y":{i},"p":{{"q":{i}}},"r":[{i},2,3]}}"#
        ))
    );
    assert_eq!(check(&spec), 0);
}

#[test]
fn other_data_shapes_match() {
    let tuples = rows(BIG, |i| format!("[{i},{}]", i % 17));
    let spec = format!(r#"{{"type":"point","encode":{{"x":"0","y":"1"}},"data":{tuples}}}"#);
    assert_eq!(check(&spec), 0);
    let scalars = rows(BIG, |i| format!("{}", i % 31));
    let spec =
        format!(r#"{{"type":"interval","encode":{{"x":"value","y":"value"}},"data":{scalars}}}"#);
    assert_eq!(check(&spec), 0);
    let mixed = rows(BIG, |i| {
        if i == 150 {
            "7".to_string()
        } else {
            format!(r#"{{"x":{i},"y":{i},"c":"a"}}"#)
        }
    });
    assert_eq!(check(&point(&mixed)), 0);
    let xs = rows(BIG, |i| format!("{i}"));
    let column_major = format!(r#"{{"x":{xs},"y":{xs},"c":{xs}}}"#);
    assert_eq!(check(&point(&column_major)), 0);
    assert_eq!(check(&point("5")), 0);
    assert_eq!(check(&point("[]")), 0);
}

#[test]
fn inline_data_objects_and_transforms_match() {
    let data = rows(BIG, |i| {
        format!(r#"{{"x":{i},"y":{},"c":"{}"}}"#, i % 50, ["a", "b"][i % 2])
    });
    let spec = format!(
        r#"{{"type":"line","encode":{{"x":"x","y":"y","color":"c"}},
            "data":{{"type":"inline","value":{data},"transform":[{{"type":"filter","callback":"d.y > 10"}},{{"type":"sortBy","fields":["y"]}}]}}}}"#
    );
    assert_eq!(check(&spec), 1);
    let spec =
        format!(r#"{{"type":"point","encode":{{"x":"x","y":"y"}},"data":{{"value":{data}}}}}"#);
    assert_eq!(check(&spec), 1);
    // data.value.value 不是 table_of 直接读的位置之外的形状：保持原样。
    let spec = format!(
        r#"{{"type":"point","encode":{{"x":"x","y":"y"}},"data":{{"value":{{"value":{data}}}}}}}"#
    );
    assert_eq!(check(&spec), 0);
}

#[test]
fn view_children_and_compositions_match() {
    let data = rows(BIG, |i| {
        format!(
            r#"{{"x":{i},"y":{},"c":"{}"}}"#,
            (i * 13) % 101,
            ["a", "b", "c"][i % 3]
        )
    });
    let view = format!(
        r#"{{"type":"view","data":{data},"children":[
            {{"type":"line","encode":{{"x":"x","y":"y","color":"c"}}}},
            {{"type":"point","encode":{{"x":"x","y":"y"}},"data":{{"transform":[{{"type":"filter","callback":"d.x < 100"}}]}}}},
            {{"type":"interval","encode":{{"x":"c","y":"y"}},"data":{data},"transform":[{{"type":"groupX","y":"sum"}}]}}]}}"#
    );
    assert_eq!(check(&view), 2);
    let untyped = format!(
        r#"{{"data":{data},"children":[{{"type":"point","encode":{{"x":"x","y":"y"}}}}]}}"#
    );
    assert_eq!(check(&untyped), 1);
    let layer = format!(
        r#"{{"type":"spaceLayer","children":[{{"type":"point","data":{data},"encode":{{"x":"x","y":"y"}}}},
            {{"type":"spaceFlex","children":[{{"type":"area","data":{data},"encode":{{"x":"x","y":"y"}}}}]}}]}}"#
    );
    assert_eq!(check(&layer), 2);
    let facet = format!(
        r#"{{"type":"facetRect","data":{data},"encode":{{"x":"c"}},"children":[{{"type":"point","encode":{{"x":"x","y":"y"}}}}]}}"#
    );
    assert_eq!(check(&facet), 1);
    let keyframe = format!(
        r#"{{"type":"timingKeyframe","data":{data},"children":[{{"type":"interval","encode":{{"x":"c","y":"y"}}}},{{"type":"point","encode":{{"x":"x","y":"y"}}}}]}}"#
    );
    assert_eq!(check(&keyframe), 1);
    let repeat = format!(
        r#"{{"type":"repeatMatrix","data":{data},"encode":{{"position":["x","y"]}},"children":[{{"type":"point"}}]}}"#
    );
    assert_eq!(check(&repeat), 1);
}

#[test]
fn raw_row_marks_keep_arrays() {
    let links = rows(BIG, |i| {
        format!(
            r#"{{"source":"n{}","target":"m{}","value":{}}}"#,
            i % 20,
            i % 7,
            i % 5 + 1
        )
    });
    for spec in [
        format!(
            r#"{{"type":"sankey","data":{{"value":{{"links":{links}}}}},"layout":{{"nodeAlign":"center"}}}}"#
        ),
        format!(r#"{{"type":"sankey","data":{links}}}"#),
        format!(r#"{{"type":"chord","data":{{"value":{{"links":{links}}}}}}}"#),
        format!(r#"{{"type":"gauge","data":{links}}}"#),
        format!(
            r#"{{"type":"wordCloud","data":{links},"encode":{{"text":"source","value":"value"}}}}"#
        ),
        format!(r#"{{"type":"treemap","data":{{"value":{links}}}}}"#),
        format!(
            r#"{{"type":"view","data":{links},"children":[{{"type":"point","encode":{{"x":"source","y":"value"}}}},{{"type":"sankey"}}]}}"#
        ),
        format!(r#"{{"type":"nope","data":{links}}}"#),
        format!(r#"{{"data":{links}}}"#),
    ] {
        assert_eq!(check(&spec), 0, "{spec:.80}");
    }
}

#[test]
fn table_safe_marks_do_not_expand_raw_data() {
    let registry = crate::mark::Registry::default();
    let compositions = [
        "view",
        "spaceLayer",
        "spaceFlex",
        "facetRect",
        "repeatMatrix",
        "facetCircle",
        "timingKeyframe",
    ];
    let data = old(&rows(3, |i| format!(r#"{{"x":{i},"y":{i}}}"#)));
    for ty in TABLE_SAFE_TYPES {
        if compositions.contains(&ty) {
            assert!(!registry.has(ty), "{ty}");
            continue;
        }
        let mark = registry.get(ty).unwrap_or_else(|| panic!("{ty} 未注册"));
        // boxplot 的展开通过 table_of 读数据。
        if ty != "boxplot" {
            let spec = crate::opt! {"type" => ty, "data" => data.clone()};
            assert!(mark.expand(&spec).is_empty(), "{ty} 是复合 mark");
        }
    }
}

#[test]
fn map_insert_follows_serde_json_map_order() {
    let mut o = old(r#"{"b":1,"d":2}"#);
    let obj = o.obj_mut();
    map_insert(obj, "c", Opt::Num(3.0));
    map_insert(obj, "a", Opt::Num(0.0));
    map_insert(obj, "e", Opt::Num(4.0));
    map_insert(obj, "b", Opt::Num(9.0));
    let mut v: serde_json::Value = serde_json::from_str(r#"{"b":1,"d":2}"#).unwrap();
    let m = v.as_object_mut().unwrap();
    m.insert("c".into(), 3.into());
    m.insert("a".into(), 0.into());
    m.insert("e".into(), 4.into());
    m.insert("b".into(), 9.into());
    assert!(same(&Opt::from_json(&v), &o));
}

#[test]
fn chart_from_json_uses_tables_for_big_rows() {
    let data = rows(BIG, |i| format!(r#"{{"x":{i},"y":{i},"c":"a"}}"#));
    let chart = Chart::from_json(&point(&data)).unwrap();
    assert!(matches!(chart.spec().get("data"), Opt::Table(t) if t.len() == BIG));
}
