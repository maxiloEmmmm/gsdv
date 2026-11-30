use super::*;
use crate::data::Table;
use crate::opt;

#[test]
fn bin_edges_follow_d3_bin_nice_and_tick_increment() {
    // d3.bin().thresholds(10)([0.5, 1.2, 3.7, 9.9]) → x0 0, x1 10, step 1.
    let edges = d3_bin_edges(0.5, 9.9, 10);
    assert_eq!(edges, (0..=10).map(f64::from).collect::<Vec<_>>());
    // Max exactly on a tick: the last bin extends one step so it holds the max.
    let edges = d3_bin_edges(0.0, 10.0, 5);
    assert_eq!(edges, vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0]);
    // d3 steps are 1 / 2 / 5 × 10ⁿ (no Wilkinson 2.5 / 3 / 4 steps).
    let edges = d3_bin_edges(3.0, 47.0, 4);
    assert_eq!(edges, vec![0.0, 10.0, 20.0, 30.0, 40.0, 50.0]);
    // Degenerate range: one bin.
    assert_eq!(d3_bin_edges(5.0, 5.0, 10), vec![5.0, 5.0]);
    // Huge counts are clamped.
    assert!(d3_bin_edges(0.0, 1.0, usize::MAX).len() <= 10_002);
}

fn state(rows: Vec<Vec<(&str, Value)>>, encode: &[(&str, &str)]) -> MarkState {
    let table = Arc::new(Table::from_rows(rows));
    let channels = encode
        .iter()
        .map(|(ch, field)| Channel {
            name: Arc::from(*ch),
            column: Arc::new(table.column(field).cloned().expect("字段存在")),
            field: Some(Arc::from(*field)),
            constant: false,
            visual: false,
        })
        .collect();
    MarkState {
        index: (0..table.len() as u32).collect(),
        data: table,
        channels,
        opts: Opt::obj(),
        domain_index: None,
    }
}

fn sales() -> MarkState {
    state(
        vec![
            vec![("m", "Jan".into()), ("c", "A".into()), ("v", 3.into())],
            vec![("m", "Jan".into()), ("c", "B".into()), ("v", 5.into())],
            vec![("m", "Feb".into()), ("c", "A".into()), ("v", (-2).into())],
            vec![("m", "Feb".into()), ("c", "B".into()), ("v", 4.into())],
        ],
        &[("x", "m"), ("y", "v"), ("color", "c")],
    )
}

#[test]
fn stack_y_stacks_positive_and_negative_separately() {
    let mut s = sales();
    apply(&opt! {"type" => "stackY"}, &mut s).unwrap();
    let ys: Vec<(f64, f64)> = (0..4).map(|r| (s.num("y1", r), s.num("y", r))).collect();
    assert_eq!(ys, vec![(0.0, 3.0), (3.0, 8.0), (0.0, -2.0), (0.0, 4.0)]);
}

#[test]
fn normalize_y_divides_by_group_max() {
    let mut s = sales();
    apply(&opt! {"type" => "stackY"}, &mut s).unwrap();
    apply(&opt! {"type" => "normalizeY"}, &mut s).unwrap();
    assert_eq!(s.num("y", 1), 1.0);
    assert_eq!(s.num("y", 0), 3.0 / 8.0);
}

#[test]
fn group_x_counts_and_sums_per_group() {
    let mut s = sales();
    s.remove_channel("color");
    apply(&opt! {"type" => "groupX", "y" => "sum"}, &mut s).unwrap();
    assert_eq!(s.index, vec![0, 2]);
    assert_eq!((s.num("y", 0), s.num("y", 2)), (8.0, 2.0));
}

#[test]
fn bin_x_counts_values_into_thresholds() {
    let rows = (0..10).map(|i| vec![("v", Value::from(i))]).collect();
    let mut s = state(rows, &[("x", "v")]);
    apply(
        &opt! {"type" => "binX", "y" => "count", "thresholds" => vec![0.0, 5.0, 10.0]},
        &mut s,
    )
    .unwrap();
    assert_eq!(s.index.len(), 2);
    let counts: Vec<f64> = s.index.iter().map(|&r| s.num("y", r)).collect();
    assert_eq!(counts, vec![5.0, 5.0]);
    assert_eq!(
        (s.num("x", s.index[1]), s.num("x1", s.index[1])),
        (5.0, 10.0)
    );
}

#[test]
fn sort_x_orders_domain_and_slices_top_n() {
    let rows = vec![("a", 3), ("b", 9), ("c", 1), ("d", 7)]
        .into_iter()
        .map(|(k, v)| vec![("k", Value::from(k)), ("v", Value::from(v))])
        .collect();
    let mut s = state(rows, &[("x", "k"), ("y", "v")]);
    apply(
        &opt! {"type" => "sortX", "by" => "y", "reverse" => true, "slice" => 2},
        &mut s,
    )
    .unwrap();
    let domain: Vec<String> = s
        .opts
        .at("scale.x.domain")
        .arr()
        .iter()
        .map(|d| d.str().unwrap().to_string())
        .collect();
    assert_eq!(domain, vec!["b", "d"]);
    assert_eq!(s.index, vec![1, 3]);
}

#[test]
fn filter_by_expression_and_channel() {
    let mut s = sales();
    apply(&opt! {"type" => "filter", "expr" => "d.v > 0"}, &mut s).unwrap();
    assert_eq!(s.index, vec![0, 1, 3]);
    apply(
        &opt! {"type" => "filter", "color" => "value == 'B'"},
        &mut s,
    )
    .unwrap();
    assert_eq!(s.index, vec![1, 3]);
    assert!(apply(&opt! {"type" => "filter", "expr" => "d.v >"}, &mut s).is_err());
    assert!(apply(&opt! {"type" => "nope"}, &mut s).is_err());
}

#[test]
fn maybe_default_x_reads_a_flat_array_as_one_range_of_dates() {
    let mut s = state(
        vec![
            vec![("value", "2010-01-01T00:00:00.000Z".into())],
            vec![("value", "2011-01-01T00:00:00.000Z".into())],
        ],
        &[],
    );
    apply(&Opt::from("maybeDefaultX"), &mut s).unwrap();
    assert_eq!(s.index, vec![0]);
    assert!(matches!(
        s.channel("x").unwrap().column.get(0),
        Value::Time(_)
    ));
    assert!(matches!(
        s.channel("x1").unwrap().column.get(0),
        Value::Time(_)
    ));
}

#[test]
fn maybe_tuple_overrides_inherited_encode_for_a_scalar_pair() {
    let mut s = state(
        vec![vec![("value", "1992/01".into())], vec![("value", 8.into())]],
        &[("y", "value")],
    );
    apply(&Opt::from("maybeTuple"), &mut s).unwrap();
    assert_eq!(s.index, vec![0]);
    assert_eq!(
        s.channel("x").unwrap().column.get(0),
        Value::from("1992/01")
    );
    assert_eq!(s.channel("y").unwrap().column.get(0), Value::Num(8.0));
}

#[test]
fn maybe_default_y_reads_nested_arrays_as_ranges() {
    let mut s = state(
        vec![
            vec![("0", 350.into()), ("1", 400.into())],
            vec![("0", 500.into()), ("1", 600.into())],
        ],
        &[],
    );
    apply(&Opt::from("maybeDefaultY"), &mut s).unwrap();
    assert_eq!(s.channel("y").unwrap().column.get(1), Value::Num(500.0));
    assert_eq!(s.channel("y1").unwrap().column.get(1), Value::Num(600.0));
    assert!(s.channel("x").is_none());
}

#[test]
fn dodge_x_uses_color_as_band_series() {
    let mut s = sales();
    apply(&opt! {"type" => "dodgeX"}, &mut s).unwrap();
    assert!(s.channel("series").is_some());
    assert_eq!(s.opts.at("scale.series.type").str(), Some("band"));
}

#[test]
fn pack_modifier_places_one_unit_per_cell_from_the_bottom() {
    let mut s = sales();
    apply(&opt! {"type" => "pack"}, &mut s).unwrap();
    assert!(s.opts.get("axis").is_false());
    let coord = crate::coord::Coordinate::cartesian(0.0, 0.0, 20.0, 10.0);
    let mut geoms: Vec<crate::model::Geom> = (0..7)
        .map(|i| crate::model::Geom {
            index: i,
            points: vec![(0.5, 0.5)],
            series: Vec::new(),
            z: Vec::new(),
        })
        .collect();
    apply_modifier(s.opts.get("_modifier"), &coord, &mut geoms, None, false);
    let cells: Vec<(i32, i32)> = geoms
        .iter()
        .map(|g| {
            let (x, y) = coord.map(g.points[0]);
            (x.floor() as i32, y.floor() as i32)
        })
        .collect();
    let mut unique = cells.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 7, "每个单位一格，不重叠：{cells:?}");
    let bottom = cells.iter().map(|c| c.1).max().unwrap();
    assert_eq!(cells[0].1, bottom, "从底行开始：{cells:?}");
    assert!(bottom >= 8);
}

#[test]
fn normalize_y_uses_pre_transform_values_for_y1() {
    // 两层堆叠：y1 必须用原始 max 归一化，否则顶层的下界会被二次缩放。
    let mut s = sales();
    apply(&opt! {"type" => "stackY"}, &mut s).unwrap();
    apply(&opt! {"type" => "normalizeY"}, &mut s).unwrap();
    assert_eq!((s.num("y1", 1), s.num("y", 1)), (3.0 / 8.0, 1.0));
}

#[test]
fn symmetry_y_centers_each_group_on_the_widest() {
    let mut s = sales();
    apply(&opt! {"type" => "stackY"}, &mut s).unwrap();
    apply(&opt! {"type" => "symmetryY"}, &mut s).unwrap();
    // Jan 跨度 8（最宽，不动）；Feb 跨度 6（-2..4），平移到 1..7 居中。
    assert_eq!((s.num("y1", 0), s.num("y", 1)), (0.0, 8.0));
    assert_eq!((s.num("y", 2), s.num("y", 3)), (1.0, 7.0));
}

#[test]
fn bin_default_count_follows_g2_scott_rule_capped_at_200() {
    let uniform: Vec<f64> = (0..200).map(f64::from).collect();
    // Sturges 会给 9 箱；G2 的 thresholdScott 给 6。
    assert_eq!(threshold_auto(&uniform, 0.0, 199.0), 6);
    let mut spiky = vec![0.0; 9999];
    spiky.push(1e6);
    assert_eq!(threshold_auto(&spiky, 0.0, 1e6), 200);
    assert_eq!(threshold_auto(&[3.0, 3.0], 3.0, 3.0), 1);
}

#[test]
fn bin_x_outputs_bins_in_ascending_order_for_unsorted_input() {
    let rows = [7, 1, 9, 3, 5]
        .iter()
        .map(|&v| vec![("v", Value::from(v))])
        .collect();
    let mut s = state(rows, &[("x", "v")]);
    apply(
        &opt! {"type" => "binX", "y" => "count", "thresholds" => vec![0.0, 4.0, 8.0, 12.0]},
        &mut s,
    )
    .unwrap();
    let starts: Vec<f64> = s.index.iter().map(|&r| s.num("x", r)).collect();
    assert_eq!(starts, vec![0.0, 4.0, 8.0]);
}

#[test]
fn maybe_zero_y1_is_added_before_y_exists() {
    let rows = (0..4).map(|i| vec![("v", Value::from(i))]).collect();
    let mut s = state(rows, &[("x", "v")]);
    apply(&opt! {"type" => "maybeZeroY1"}, &mut s).unwrap();
    apply(&opt! {"type" => "binX", "y" => "count"}, &mut s).unwrap();
    assert!(s.channel("y").is_some() && s.channel("y1").is_some());
}

#[test]
fn sort_x_channel_option_sorts_by_that_channel() {
    let rows = vec![("b", 3), ("a", 9), ("c", 1)]
        .into_iter()
        .map(|(k, v)| vec![("k", Value::from(k)), ("v", Value::from(v))])
        .collect();
    let mut s = state(rows, &[("x", "k"), ("y", "v")]);
    apply(&opt! {"type" => "sortX", "channel" => "x"}, &mut s).unwrap();
    let domain: Vec<String> = s
        .opts
        .at("scale.x.domain")
        .arr()
        .iter()
        .map(|d| d.str().unwrap().to_string())
        .collect();
    assert_eq!(domain, vec!["a", "b", "c"]);
}

#[test]
fn sort_y_without_by_sorts_numeric_categories_by_themselves() {
    // point-aggregated：y 是星期几（数值），x 是小时；按 x 的最大值排会因为并列得到 4,5,6,0…
    let mut rows = Vec::new();
    for day in [4, 5, 6, 0, 1, 2, 3] {
        for hour in [0, 23] {
            rows.push(vec![("h", Value::from(hour)), ("d", Value::from(day))]);
        }
    }
    let mut s = state(rows, &[("x", "h"), ("y", "d")]);
    apply(&opt! {"type" => "sortY"}, &mut s).unwrap();
    let domain: Vec<f64> = s
        .opts
        .at("scale.y.domain")
        .arr()
        .iter()
        .filter_map(Opt::num)
        .collect();
    assert_eq!(domain, vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
}

#[test]
fn group_merges_colors_at_the_same_xy_but_group_x_keeps_them() {
    let rows = vec![
        vec![
            ("x", Value::from(1)),
            ("y", Value::from(1)),
            ("c", "a".into()),
            ("v", 2.into()),
        ],
        vec![
            ("x", Value::from(1)),
            ("y", Value::from(1)),
            ("c", "b".into()),
            ("v", 3.into()),
        ],
    ];
    let enc = [("x", "x"), ("y", "y"), ("color", "c"), ("size", "v")];
    let mut s = state(rows.clone(), &enc);
    apply(&opt! {"type" => "group", "size" => "sum"}, &mut s).unwrap();
    assert_eq!(s.index.len(), 1);
    assert_eq!(s.num("size", s.index[0]), 5.0);
    // G2 groupN：内置 reducer 把字段名写成 `sum of v`（图例 / 轴标题，且与未聚合的同字段通道分开）。
    assert_eq!(
        s.channel("size").and_then(|c| c.field.as_deref()),
        Some("sum of v")
    );
    assert_eq!(
        s.channel("color").and_then(|c| c.field.as_deref()),
        Some("c")
    );
    let mut s = state(rows, &enc);
    apply(&opt! {"type" => "groupX", "size" => "sum"}, &mut s).unwrap();
    assert_eq!(s.index.len(), 2);
}

#[test]
fn sample_picks_one_point_per_frame_like_g2() {
    // 10 行、thresholds 5 → 帧大小 2：[0,1] [2,3] …，median 取每帧 y 较小的那个（floor((n-1)/2)）。
    let rows: Vec<Vec<(&str, Value)>> = (0..10)
        .map(|i| {
            vec![
                ("x", Value::from(i)),
                ("y", Value::from(if i % 2 == 0 { 10 - i } else { i })),
            ]
        })
        .collect();
    let enc = [("x", "x"), ("y", "y")];
    let mut s = state(rows.clone(), &enc);
    apply(&opt! {"type" => "sample", "thresholds" => 5}, &mut s).unwrap();
    assert_eq!(s.index, vec![1, 3, 5, 6, 8]);
    let mut s = state(rows.clone(), &enc);
    apply(
        &opt! {"type" => "sample", "thresholds" => 5, "strategy" => "max"},
        &mut s,
    )
    .unwrap();
    assert_eq!(s.index, vec![0, 2, 4, 7, 9]);
    // 行数不超过 thresholds 时每帧一个点：全部保留。
    let mut s = state(rows, &enc);
    apply(&opt! {"type" => "sample", "thresholds" => 50}, &mut s).unwrap();
    assert_eq!(s.index.len(), 10);
}
