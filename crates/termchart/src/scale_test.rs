use super::*;
use crate::opt;

fn desc(name: &str, kind: Kind, domain: Domain, opts: Opt) -> ScaleDesc {
    ScaleDesc {
        name: name.into(),
        key: name.into(),
        kind,
        domain,
        opts,
        fields: vec![],
        temporal: false,
        pinned: vec![],
        guide: Opt::Null,
    }
}

fn infer(name: &str, column: Column, opts: Opt) -> Kind {
    let rows: Vec<u32> = (0..column.len() as u32).collect();
    let mut b = DomainBuilder::new(false);
    b.add(&column, &rows);
    infer_kind(name, &b, &opts, None)
}

#[test]
fn infers_types_like_g2() {
    let strs = Column::Str(vec![Some("a".into()), Some("b".into())]);
    assert_eq!(infer("x", strs.clone(), Opt::Null), Kind::Point);
    assert_eq!(infer("color", strs, Opt::Null), Kind::Ordinal);
    assert_eq!(
        infer("y", Column::Num(vec![1.0, 2.0]), Opt::Null),
        Kind::Linear
    );
    assert_eq!(
        infer("color", Column::Num(vec![1.0, 2.0]), Opt::Null),
        Kind::Sequential
    );
    assert_eq!(
        infer("x", Column::Time(vec![Some(0), Some(1)]), Opt::Null),
        Kind::Time
    );
    assert_eq!(
        infer("y", Column::Num(vec![1.0]), opt! {"type" => "log"}),
        Kind::Log
    );
    assert_eq!(
        infer(
            "x",
            Column::Num(vec![1.0]),
            opt! {"domain" => vec!["a", "b"]}
        ),
        Kind::Point
    );
}

#[test]
fn band_scale_positions_and_bandwidth() {
    let cats = Domain::Cat(vec!["a".into(), "b".into(), "c".into(), "d".into()]);
    let s = desc("x", Kind::Band, cats, opt! {"padding" => 0.0}).instantiate(&[], None);
    assert_eq!(s.map(&"a".into()), 0.0);
    assert_eq!(s.map(&"c".into()), 0.5);
    assert_eq!(s.bandwidth(), 0.25);
    assert!(s.map(&"zzz".into()).is_nan());
    assert_eq!(s.invert(0.6), Value::from("c"));
    let padded = desc(
        "x",
        Kind::Band,
        Domain::Cat(vec!["a".into(), "b".into()]),
        Opt::Null,
    )
    .instantiate(&[], None);
    assert!(padded.bandwidth() < 0.5 && padded.map(&"a".into()) > 0.0);
}

#[test]
fn linear_y_is_reversed_and_nice() {
    let s = desc("y", Kind::Linear, Domain::Num(0.0, 275.0), Opt::Null).instantiate(&[], Some(5));
    assert_eq!((s.d0, s.d1), (0.0, 300.0));
    assert_eq!(s.map(&Value::Num(0.0)), 1.0);
    assert_eq!(s.map(&Value::Num(300.0)), 0.0);
    assert_eq!(s.invert(0.5), Value::Num(150.0));
    let ticks: Vec<String> = s.ticks().iter().map(|t| s.format(t)).collect();
    assert_eq!(ticks.first().map(String::as_str), Some("0"));
    assert_eq!(ticks.last().map(String::as_str), Some("300"));
    let fixed = desc(
        "y",
        Kind::Linear,
        Domain::Num(3.0, 7.0),
        opt! {"nice" => false, "zero" => true},
    )
    .instantiate(&[], Some(5));
    assert_eq!((fixed.d0, fixed.d1), (0.0, 7.0));
}

#[test]
fn color_offset_reshapes_the_palette_like_g2() {
    let blues = palette::ramp("blues").unwrap();
    let reversed = desc(
        "color",
        Kind::Sequential,
        Domain::Num(0.0, 10.0),
        opt! {"palette" => "blues", "offset" => opt! {"expr" => "1 - d"}},
    )
    .instantiate(&[], None);
    assert_eq!(reversed.map_color(&Value::Num(0.0)), Some(blues.at(1.0)));
    assert_eq!(reversed.map_color(&Value::Num(10.0)), Some(blues.at(0.0)));
    let cats: Vec<Value> = (0..4).map(|i| Value::from(i.to_string())).collect();
    let inset = desc(
        "color",
        Kind::Ordinal,
        Domain::Cat(cats),
        opt! {"palette" => "spectral", "offset" => opt! {"expr" => "d * 0.8 + 0.1"}},
    )
    .instantiate(&[], None);
    let spectral = palette::ramp("spectral").unwrap();
    // interpolator(offset(i / n))
    assert_eq!(inset.map_color(&"0".into()), Some(spectral.at(0.1)));
    assert_eq!(inset.map_color(&"2".into()), Some(spectral.at(0.5)));
}

#[test]
fn color_scales_use_palettes_and_ramps() {
    let palette = palette::categorical("category10").unwrap();
    let s = desc(
        "color",
        Kind::Ordinal,
        Domain::Cat(vec!["a".into(), "b".into()]),
        Opt::Null,
    )
    .instantiate(&palette, None);
    assert_eq!(s.map_color(&"b".into()), Some(palette[1]));
    let seq = desc(
        "color",
        Kind::Sequential,
        Domain::Num(0.0, 10.0),
        opt! {"palette" => "blues"},
    )
    .instantiate(&palette, None);
    assert_eq!(seq.map_color(&Value::Num(0.0)), Rgb::parse("#f7fbff"));
    let custom = desc(
        "color",
        Kind::Ordinal,
        Domain::Cat(vec!["x".into()]),
        opt! {"range" => vec!["#ff0000"]},
    )
    .instantiate(&palette, None);
    assert_eq!(custom.map_color(&"x".into()), Some(Rgb(255, 0, 0)));
    let q = desc(
        "color",
        Kind::Quantize,
        Domain::Num(0.0, 100.0),
        opt! {"range" => vec!["#000000", "#ffffff"]},
    )
    .instantiate(&palette, None);
    assert_eq!(q.map_color(&Value::Num(10.0)), Some(Rgb(0, 0, 0)));
    assert_eq!(q.map_color(&Value::Num(90.0)), Some(Rgb(255, 255, 255)));
}

#[test]
fn log_and_time_ticks_and_formatters() {
    // 对数轴默认不取整（数据 1..950 占满高度）；显式 nice 时取整到 10 的幂。
    let s = desc("y", Kind::Log, Domain::Num(1.0, 950.0), Opt::Null).instantiate(&[], Some(5));
    assert_eq!(s.d1, 950.0);
    let s = desc(
        "y",
        Kind::Log,
        Domain::Num(1.0, 950.0),
        opt! {"nice" => true},
    )
    .instantiate(&[], Some(5));
    assert_eq!(s.d1, 1000.0);
    assert_eq!(s.ticks().len(), 4);
    let t0 = crate::time::parse_iso("2026-01-01").unwrap() as f64;
    let t1 = crate::time::parse_iso("2026-12-31").unwrap() as f64;
    let t = desc("x", Kind::Time, Domain::Num(t0, t1), Opt::Null).instantiate(&[], Some(4));
    let labels: Vec<String> = t.ticks().iter().map(|v| t.format(v)).collect();
    assert_eq!(labels, vec!["2026-01", "2026-04", "2026-07", "2026-10"]);
    let f = desc(
        "y",
        Kind::Linear,
        Domain::Num(0.0, 1.0),
        opt! {"labelFormatter" => ".0%"},
    )
    .instantiate(&[], Some(3));
    assert_eq!(f.format(&Value::Num(0.5)), "50%");
    let e = desc(
        "y",
        Kind::Linear,
        Domain::Num(0.0, 1.0),
        opt! {"labelFormatter" => opt! {"expr" => "value * 10 + 'k'"}},
    )
    .instantiate(&[], Some(3));
    assert_eq!(e.format(&Value::Num(0.5)), "5k");
    let tf = desc(
        "x",
        Kind::Time,
        Domain::Num(t0, t1),
        opt! {"labelFormatter" => "%b"},
    )
    .instantiate(&[], Some(4));
    assert_eq!(tf.format(&Value::Time(t0 as i64)), "Jan");
}

#[test]
fn hourly_ticks_across_days_label_midnight_with_the_date() {
    // A week of daily points in a wide chart gets 12-hour ticks: `00:00 12:00 00:00…` alone
    // would not say which day, so midnight ticks show the date.
    let t0 = crate::time::parse_iso("2026-11-16").unwrap() as f64;
    let t1 = crate::time::parse_iso("2026-11-22").unwrap() as f64;
    let t = desc("x", Kind::Time, Domain::Num(t0, t1), Opt::Null).instantiate(&[], Some(12));
    let labels: Vec<String> = t.ticks().iter().map(|v| t.format(v)).collect();
    assert!(labels.contains(&"11-17".to_string()), "{labels:?}");
    assert!(labels.contains(&"12:00".to_string()), "{labels:?}");
    assert!(!labels.contains(&"00:00".to_string()), "{labels:?}");
    // Within one day, hours stay hours.
    let t1 = t0 + 6.0 * 3_600_000.0;
    let t = desc("x", Kind::Time, Domain::Num(t0, t1), Opt::Null).instantiate(&[], Some(6));
    let labels: Vec<String> = t.ticks().iter().map(|v| t.format(v)).collect();
    assert_eq!(
        labels.first().map(String::as_str),
        Some("00:00"),
        "{labels:?}"
    );
}

#[test]
fn band_scale_of_dates_formats_by_category_spacing() {
    let day = 86_400_000i64;
    let cats: Vec<Value> = (0..5)
        .map(|i| Value::Time(1_700_006_400_000 + i * day))
        .collect();
    let s = desc("x", Kind::Band, Domain::Cat(cats.clone()), Opt::Null).instantiate(&[], None);
    // 按天的类别：月-日，而不是 00:00。
    assert_eq!(s.format(&cats[0]), "11-15");
    let hours: Vec<Value> = (0..5).map(|i| Value::Time(i * 3_600_000)).collect();
    let s = desc("x", Kind::Band, Domain::Cat(hours.clone()), Opt::Null).instantiate(&[], None);
    assert_eq!(s.format(&hours[2]), "02:00");
}

#[test]
fn log_scale_labels_use_shortest_form_and_constant_domain_centres() {
    let s = desc("y", Kind::Log, Domain::Num(0.1, 1000.0), Opt::Null).instantiate(&[], None);
    assert_eq!(s.format(&Value::Num(0.1)), "0.1");
    assert_eq!(s.format(&Value::Num(100.0)), "100");
    let s = desc("y", Kind::Linear, Domain::Num(5.0, 5.0), Opt::Null).instantiate(&[], None);
    assert!((s.normalize(5.0) - 0.5).abs() < 1e-9);
}

#[test]
fn nice_applies_to_y_only_and_respects_domain_min_max() {
    let x = desc("x", Kind::Linear, Domain::Num(0.0, 21.0), Opt::Null).instantiate(&[], None);
    assert_eq!(x.d1, 21.0, "x 连续轴不取整");
    let y = desc("y", Kind::Linear, Domain::Num(3.0, 21.0), Opt::Null).instantiate(&[], None);
    assert!(y.d1 > 21.0 && y.d0 <= 3.0);
    let y = desc(
        "y",
        Kind::Linear,
        Domain::Num(3.0, 21.0),
        opt! {"domainMax" => 22.0},
    )
    .instantiate(&[], None);
    assert_eq!(y.d1, 22.0, "domainMax 保持原值");
}

#[test]
fn band_scale_snapped_to_cells_has_equal_whole_cell_bands_with_gaps() {
    // 26 个类别铺在 95 格上：步长 3.65 格不是整数，但每根柱同宽、起点在整格、相邻至少隔一格，并铺满全长。
    let cats: Vec<Value> = (b'A'..=b'Z')
        .map(|c| Value::from((c as char).to_string()))
        .collect();
    let mut s = desc("x", Kind::Band, Domain::Cat(cats.clone()), Opt::Null).instantiate(&[], None);
    s.snap_to_cells(95.0);
    let w = s.bandwidth() * 95.0;
    assert!((w - w.round()).abs() < 1e-9 && w >= 1.0, "{w}");
    let starts: Vec<f64> = cats.iter().map(|c| s.map(c) * 95.0).collect();
    for p in &starts {
        assert!((p - p.round()).abs() < 1e-6, "{p}");
    }
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] - w >= 1.0 - 1e-9, "{starts:?} w={w}");
    }
    assert!(starts[0] < 2.0 && starts[25] + w > 92.0, "{starts:?}");
    // 标签中心总在柱子里面；偶数宽度时也不落在格边界上（避免浮点误差让标签在两行之间跳）。
    for c in &cats {
        let center = s.band_center(c) * 95.0;
        let start = s.map(c) * 95.0;
        assert!(center > start && center < start + w, "{center} {start}");
        assert!((center - center.round()).abs() > 0.1, "{center}");
    }
}

#[test]
fn gapless_band_with_fractional_step_is_left_for_edge_rounding() {
    let cats: Vec<Value> = (0..10).map(|i| Value::Num(f64::from(i))).collect();
    let mut s =
        desc("y", Kind::Band, Domain::Cat(cats), opt! {"padding" => 0.0}).instantiate(&[], None);
    s.snap_to_cells(25.0);
    // 步长 2.5 行、无间距：不改成统一宽度（否则相邻带之间零星出现空行），交给绘制时按边取整。
    assert!((s.bandwidth() * 25.0 - 2.5).abs() < 1e-9);
}

#[test]
fn dodge_series_packs_equal_sub_bars_centred_in_group() {
    let cats: Vec<Value> = (0..9).map(|i| Value::Num(f64::from(i))).collect();
    let mut s = desc(
        "series",
        Kind::Band,
        Domain::Cat(cats.clone()),
        opt! {"padding" => 0.0},
    )
    .instantiate(&[], None);
    s.pack_to_cells(14.0);
    // 9 个子柱放进 14 格：每个 1 格，整组居中。
    assert!((s.bandwidth() * 14.0 - 1.0).abs() < 1e-9);
    let starts: Vec<f64> = cats.iter().map(|c| (s.map(c) * 14.0).round()).collect();
    assert_eq!(starts, vec![2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
}

#[test]
fn flex_band_widths_follow_weights_and_share_edges() {
    let cats = Domain::Cat(vec!["a".into(), "b".into(), "c".into()]);
    let mut s = desc(
        "x",
        Kind::Band,
        cats,
        opt! {"padding" => 0.0, "flex" => vec![1.0, 2.0, 1.0]},
    )
    .instantiate(&[], None);
    assert!((s.bandwidth_of(&"b".into()) - 0.5).abs() < 1e-9);
    assert!((s.map(&"c".into()) - 0.75).abs() < 1e-9);
    assert_eq!(s.invert(0.5), Value::from("b"));
    // 对齐整格：相邻带共用的边落在同一格，不留缝也不重叠。
    s.snap_to_cells(10.0);
    let a_end = s.map(&"a".into()) + s.bandwidth_of(&"a".into());
    assert!((a_end - s.map(&"b".into())).abs() < 1e-9);
    assert!(((s.bandwidth_of(&"b".into())) * 10.0).fract().abs() < 1e-9);
}

#[test]
fn flex_bands_with_inner_padding_keep_a_one_cell_gap() {
    let cats = Domain::Cat(vec!["a".into(), "b".into(), "c".into()]);
    let mut s = desc(
        "x",
        Kind::Band,
        cats.clone(),
        opt! {"paddingInner" => 0.01, "paddingOuter" => 0.0, "flex" => vec![3.0, 1.0, 2.0]},
    )
    .instantiate(&[], None);
    s.snap_to_cells(40.0);
    let gaps: Vec<f64> = [("a", "b"), ("b", "c")]
        .iter()
        .map(|(l, r)| {
            (s.map(&(*r).into()) - s.map(&(*l).into()) - s.bandwidth_of(&(*l).into())) * 40.0
        })
        .collect();
    assert!(gaps.iter().all(|g| (g - 1.0).abs() < 1e-9), "{gaps:?}");
}

#[test]
fn axis_breaks_compress_the_broken_range_into_a_gap() {
    let o = opt! {"nice" => false, "breaks" => vec![opt!{"start" => 10.0, "end" => 90.0, "gap" => "4%"}]};
    let s = desc("y", Kind::Linear, Domain::Num(0.0, 100.0), o).instantiate(&[], Some(5));
    let (a, b) = (s.normalize(10.0), s.normalize(90.0));
    // 断开区间只占 4%，并且被放进值域的 [0.2, 0.8] 里。
    assert!(((b - a) - 0.04).abs() < 1e-9, "{a} {b}");
    assert!(a >= 0.2 - 1e-9 && b <= 0.8 + 1e-9);
    // 两侧各自单调，0 和 100 在两端。
    assert!(s.normalize(0.0).abs() < 1e-9 && (s.normalize(100.0) - 1.0).abs() < 1e-9);
    assert!(s.normalize(5.0) < a && s.normalize(95.0) > b);
    // 刻度不落在断开区间里，断点本身是刻度。
    let ticks: Vec<f64> = s.ticks().iter().filter_map(Value::as_f64).collect();
    assert!(ticks.contains(&10.0) && ticks.contains(&90.0), "{ticks:?}");
    assert!(!ticks.iter().any(|&t| t > 10.0 && t < 90.0), "{ticks:?}");
    // 反算回来。
    let v = s.invert(s.map(&Value::Num(95.0))).as_f64().unwrap();
    assert!((v - 95.0).abs() < 1e-6, "{v}");
}

#[test]
fn tick_method_expression_and_registered_function_replace_ticks() {
    let o = opt! {"nice" => false, "tickMethod" => opt!{"expr" => "start + (end - start) * i / 2"}};
    let s = desc("y", Kind::Linear, Domain::Num(0.0, 10.0), o).instantiate(&[], Some(3));
    let t: Vec<f64> = s.ticks().iter().filter_map(Value::as_f64).collect();
    assert_eq!(t, vec![0.0, 5.0, 10.0]);
    let o = opt! {"nice" => false, "tickMethod" => opt!{"expr" => "[1, 4, 9]"}};
    let s = desc("y", Kind::Linear, Domain::Num(0.0, 10.0), o).instantiate(&[], Some(3));
    let t: Vec<f64> = s.ticks().iter().filter_map(Value::as_f64).collect();
    assert_eq!(t, vec![1.0, 4.0, 9.0]);
    register_tick_method("test.ends", |a, b, _| vec![a, b]);
    let o = opt! {"nice" => false, "tickMethod" => "test.ends"};
    let s = desc("y", Kind::Linear, Domain::Num(2.0, 8.0), o).instantiate(&[], Some(5));
    let t: Vec<f64> = s.ticks().iter().filter_map(Value::as_f64).collect();
    assert_eq!(t, vec![2.0, 8.0]);
}

#[test]
fn color_interpolate_hcl_differs_from_rgb_in_the_middle() {
    let range = vec!["#ff0000", "#0000ff"];
    let rgb = desc(
        "color",
        Kind::Linear,
        Domain::Num(0.0, 1.0),
        opt! {"range" => range.clone()},
    )
    .instantiate(&[], None);
    let hcl = desc(
        "color",
        Kind::Linear,
        Domain::Num(0.0, 1.0),
        opt! {"range" => range, "interpolate" => "hcl"},
    )
    .instantiate(&[], None);
    let (a, b) = (
        rgb.map_color(&Value::Num(0.5)).unwrap(),
        hcl.map_color(&Value::Num(0.5)).unwrap(),
    );
    assert_ne!(a, b);
    // 端点不变。
    assert_eq!(hcl.map_color(&Value::Num(0.0)), Some(Rgb(255, 0, 0)));
}

#[test]
fn color_relations_map_values_before_the_scale() {
    let s = desc(
        "color",
        Kind::Sequential,
        Domain::Num(0.0, 10.0),
        opt! {"palette" => "blues", "relations" => vec![
            Opt::Arr(vec![opt! {"expr" => "d === null"}, Opt::from("#eeeeee")]),
            Opt::Arr(vec![Opt::from(0.0), Opt::from("#ffffff")]),
        ]},
    )
    .instantiate(&[], None);
    assert_eq!(s.map_color(&Value::Null), Rgb::parse("#eeeeee"));
    assert_eq!(s.map_color(&Value::Num(0.0)), Rgb::parse("#ffffff"));
    let blues = palette::ramp("blues").unwrap();
    assert_eq!(s.map_color(&Value::Num(10.0)), Some(blues.at(1.0)));
}
