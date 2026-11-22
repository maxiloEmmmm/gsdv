use super::*;
use crate::Chart;

/// prepare 一个 spec，返回唯一的警告（spec 合法、照常渲染，但多半写错了）。
fn warning_of(json: &str) -> SpecError {
    let chart = Chart::from_json(json).unwrap_or_else(|e| panic!("spec 应该合法：{e}"));
    let mut warnings = chart.warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    warnings.remove(0)
}

/// prepare 一个 spec，返回错误（期望失败）。
fn error_of(json: &str) -> SpecError {
    match Chart::from_json(json) {
        Ok(_) => panic!("spec 应该报错：{json}"),
        Err(e) => e,
    }
}

const SALES: &str = r#"[{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}]"#;

fn bar(extra: &str) -> String {
    format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": "sold"}}{extra}}}"#
    )
}

#[test]
fn edit_distance_counts_insertions_deletions_and_substitutions() {
    assert_eq!(edit_distance("interval", "interval"), 0);
    assert_eq!(edit_distance("intervl", "interval"), 1);
    assert_eq!(edit_distance("kitten", "sitting"), 3);
    assert_eq!(edit_distance("", "abc"), 3);
    assert_eq!(
        edit_distance("lien", "line"),
        1,
        "adjacent swap counts once"
    );
}

#[test]
fn suggest_prefers_case_insensitive_match_then_closest_name() {
    assert_eq!(suggest("Sold", ["genre", "sold"]), Some("sold"));
    assert_eq!(
        suggest("stackX", MARK_TRANSFORMS.iter().copied()),
        Some("stackY")
    );
    assert_eq!(
        suggest("stack", MARK_TRANSFORMS.iter().copied()),
        Some("stackY")
    );
    assert_eq!(suggest("zzz", ["genre", "sold"]), None);
}

#[test]
fn unknown_mark_bars_suggests_interval() {
    let e = error_of(&format!(r#"{{"type": "bars", "data": {SALES}}}"#));
    assert_eq!(e.path, "$.type");
    assert!(e.message.contains("\"bars\""), "{e}");
    assert!(e.message.contains("是不是 \"interval\""), "{e}");
    assert!(e.message.contains("可用 mark："), "{e}");
}

#[test]
fn unknown_mark_typo_suggests_closest_mark() {
    let e = error_of(&format!(r#"{{"type": "intervall", "data": {SALES}}}"#));
    assert!(e.message.contains("是不是 \"interval\""), "{e}");
}

#[test]
fn pie_alias_explains_theta_coordinate() {
    let e = error_of(&format!(r#"{{"type": "pie", "data": {SALES}}}"#));
    assert!(e.message.contains("theta"), "{e}");
}

#[test]
fn unknown_child_mark_reports_child_path() {
    let e = error_of(&format!(
        r#"{{"type": "view", "data": {SALES}, "children": [
            {{"type": "interval", "encode": {{"x": "genre", "y": "sold"}}}},
            {{"type": "lien", "encode": {{"x": "genre", "y": "sold"}}}}]}}"#
    ));
    assert_eq!(e.path, "$.children[1].type");
    assert!(e.message.contains("是不是 \"line\""), "{e}");
}

#[test]
fn child_without_type_says_type_is_missing() {
    let e = error_of(r#"{"type": "view", "children": [{"encode": {"x": "a"}}]}"#);
    assert_eq!(e.path, "$.children[0].type");
    assert!(e.message.contains("缺少 type"), "{e}");
}

#[test]
fn unknown_transform_suggests_closest_and_lists_transforms() {
    let e = error_of(&bar(r#", "transform": [{"type": "stack"}]"#));
    assert_eq!(e.path, "$.transform[0].type");
    assert!(e.message.contains("是不是 \"stackY\""), "{e}");
    assert!(e.message.contains("dodgeX"), "{e}");
}

#[test]
fn data_transform_used_as_mark_transform_points_to_data_transform() {
    let e = error_of(&bar(
        r#", "transform": [{"type": "fold", "fields": ["sold"]}]"#,
    ));
    assert!(e.message.contains("数据变换"), "{e}");
    assert!(e.message.contains("data"), "{e}");
}

#[test]
fn mark_transform_used_as_data_transform_points_to_mark_transform() {
    let e = error_of(&format!(
        r#"{{"type": "interval", "data": {{"value": {SALES}, "transform": [{{"type": "stackY"}}]}},
            "encode": {{"x": "genre", "y": "sold"}}}}"#
    ));
    assert_eq!(e.path, "$.data.transform[0].type");
    assert!(e.message.contains("mark 变换"), "{e}");
}

#[test]
fn transform_object_instead_of_array_says_wrap_in_array() {
    let e = error_of(&bar(r#", "transform": {"type": "stackY"}"#));
    assert_eq!(e.path, "$.transform");
    assert!(e.message.contains("期望数组"), "{e}");
    assert!(e.message.contains("[{\"type\": \"stackY\"}]"), "{e}");
}

#[test]
fn unknown_reducer_lists_reducers() {
    let e = error_of(&bar(r#", "transform": [{"type": "groupX", "y": "total"}]"#));
    assert_eq!(e.path, "$.transform[0].y");
    assert!(e.message.contains("聚合 \"total\""), "{e}");
    assert!(e.message.contains("sum"), "{e}");
}

#[test]
fn encode_field_with_wrong_case_warns_and_suggests_the_field() {
    let e = warning_of(&format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": "Sold"}}}}"#
    ));
    assert_eq!(e.path, "$.encode.y");
    assert!(e.message.contains("字段 \"Sold\" 不在数据里"), "{e}");
    assert!(e.message.contains("是不是 \"sold\""), "{e}");
    assert!(e.message.contains("数据字段：genre, sold"), "{e}");
}

#[test]
fn position_channel_with_unknown_field_warns_with_available_fields() {
    // G2 把不是字段名的字符串当常量：spec 合法（G2 官方示例里也有），只给警告。
    let e = warning_of(&format!(
        r#"{{"type": "line", "data": {SALES}, "encode": {{"x": "genre", "y": "revenue"}}}}"#
    ));
    assert_eq!(e.path, "$.encode.y");
    assert!(e.message.contains("数据字段：genre, sold"), "{e}");
}

#[test]
fn color_constant_string_is_still_accepted() {
    let spec = format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": "sold", "color": "Total"}}}}"#
    );
    assert!(Chart::from_json(&spec).is_ok());
    let spec = format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": "sold", "color": "steelblue"}}}}"#
    );
    assert!(Chart::from_json(&spec).is_ok());
}

#[test]
fn channel_rewritten_by_bin_transform_may_hold_a_constant() {
    let spec = r#"{"type": "interval", "data": [{"v": 1}, {"v": 2}, {"v": 2}],
        "encode": {"x": "v", "y": "count"}, "transform": [{"type": "binX", "y": "count"}]}"#;
    assert!(Chart::from_json(spec).is_ok());
}

#[test]
fn vega_lite_field_encoding_explains_g2_form() {
    let e = error_of(&format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": {{"field": "sold", "type": "quantitative"}}}}}}"#
    ));
    assert_eq!(e.path, "$.encode.y");
    assert!(e.message.contains("Vega-Lite"), "{e}");
    assert!(e.message.contains("\"sold\""), "{e}");
}

#[test]
fn misnamed_top_level_key_names_the_g2_key() {
    let e = error_of(&format!(
        r#"{{"type": "interval", "data": {SALES}, "encoding": {{"x": "genre"}}}}"#
    ));
    assert_eq!(e.path, "$.encoding");
    assert!(e.message.contains("\"encode\""), "{e}");
}

#[test]
fn coordinate_string_says_use_object() {
    let e = error_of(&bar(r#", "coordinate": "theta""#));
    assert_eq!(e.path, "$.coordinate");
    assert!(e.message.contains("{\"type\": \"theta\"}"), "{e}");
}

#[test]
fn unknown_coordinate_type_suggests_closest() {
    let e = error_of(&bar(r#", "coordinate": {"type": "polr"}"#));
    assert_eq!(e.path, "$.coordinate.type");
    assert!(e.message.contains("是不是 \"polar\""), "{e}");
}

#[test]
fn scale_string_says_use_options_object() {
    let e = error_of(&bar(r#", "scale": {"y": "log"}"#));
    assert_eq!(e.path, "$.scale.y");
    assert!(e.message.contains("{\"type\": \"log\"}"), "{e}");
}

#[test]
fn unknown_scale_type_suggests_closest() {
    let e = error_of(&bar(r#", "scale": {"y": {"type": "logarithmic"}}"#));
    assert_eq!(e.path, "$.scale.y.type");
    assert!(e.message.contains("可用：linear"), "{e}");
}

#[test]
fn labels_object_says_wrap_in_array() {
    let e = error_of(&bar(r#", "labels": {"text": "sold"}"#));
    assert_eq!(e.path, "$.labels");
    assert!(e.message.contains("方括号"), "{e}");
}

#[test]
fn terminal_option_typo_suggests_key() {
    let e = error_of(&bar(r#", "terminal": {"resolutoin": "braille"}"#));
    assert_eq!(e.path, "$.terminal.resolutoin");
    assert!(e.message.contains("是不是 \"resolution\""), "{e}");
}

#[test]
fn terminal_resolution_must_be_known() {
    let e = error_of(&bar(r#", "terminal": {"resolution": "brail"}"#));
    assert_eq!(e.path, "$.terminal.resolution");
    assert!(e.message.contains("是不是 \"braille\""), "{e}");
}

#[test]
fn string_data_says_inline_the_rows() {
    let e = error_of(r#"{"type": "line", "data": "sales.csv", "encode": {"x": "a", "y": "b"}}"#);
    assert_eq!(e.path, "$.data");
    assert!(e.message.contains("内联"), "{e}");
}

#[test]
fn data_values_key_points_to_value() {
    let e = error_of(
        r#"{"type": "line", "data": {"values": [{"a": 1, "b": 2}]}, "encode": {"x": "a", "y": "b"}}"#,
    );
    assert_eq!(e.path, "$.data.values");
    assert!(e.message.contains("\"value\""), "{e}");
}

#[test]
fn expression_error_includes_expression_source() {
    let e = error_of(&format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre", "y": {{"expr": "d.sold *"}}}}}}"#
    ));
    assert_eq!(e.path, "$.encode.y.expr");
    assert!(e.message.contains("表达式：d.sold *"), "{e}");
}

#[test]
fn missing_required_channel_says_which_encode_key_to_add() {
    let e = error_of(&format!(
        r#"{{"type": "interval", "data": {SALES}, "encode": {{"x": "genre"}}}}"#
    ));
    assert_eq!(e.path, "$.encode.y");
    assert!(e.message.contains("\"y\": \"<字段名>\""), "{e}");
    assert!(e.message.contains("genre, sold"), "{e}");
}

#[test]
fn unknown_theme_suggests_closest() {
    let e = error_of(&bar(r#", "theme": "drak""#));
    assert_eq!(e.path, "$.theme");
    assert!(e.message.contains("是不是 \"dark\""), "{e}");
}

#[test]
fn height_as_string_reports_expected_number() {
    let e = error_of(&bar(r#", "height": "200px""#));
    assert_eq!(e.path, "$.height");
    assert!(e.message.contains("期望数字"), "{e}");
}

#[test]
fn unknown_color_interpolator_suggests_closest_name() {
    let e = error_of(&bar(
        r#", "encode": {"x": "genre", "y": "sold", "color": "sold"}, "scale": {"color": {"interpolate": "hlc"}}"#,
    ));
    let text = e.to_string();
    assert!(
        text.contains("interpolate") && text.contains("hcl"),
        "{text}"
    );
}

#[test]
fn unknown_group_transform_is_rejected_but_builtin_and_registered_pass() {
    let e = error_of(&bar(r#", "scale": {"y": {"groupTransform": "syncTick"}}"#));
    assert!(e.to_string().contains("syncTicks"), "{e}");
    assert!(Chart::from_json(&bar(r#", "scale": {"y": {"groupTransform": "syncTicks"}}"#)).is_ok());
    crate::scale::register_group_transform("test.keep", |_| {});
    assert!(Chart::from_json(&bar(r#", "scale": {"y": {"groupTransform": "test.keep"}}"#)).is_ok());
}

#[test]
fn padding_accepts_css_arrays_and_auto_sides() {
    assert!(Chart::from_json(&bar(r#", "padding": [50, 40, 30, 20]"#)).is_ok());
    assert!(Chart::from_json(&bar(r#", "padding": 10, "paddingLeft": "auto""#)).is_ok());
    let e = error_of(&bar(r#", "padding": [1, 2, 3, 4, 5]"#));
    assert!(e.to_string().contains("padding"), "{e}");
    let o = crate::opt! {"padding" => vec![50.0, 40.0, 30.0], "paddingTop" => "auto"};
    let side = |i| crate::layout::side_padding(&o, i);
    assert_eq!(
        (side(0), side(1), side(2), side(3)),
        (None, Some(40.0), Some(30.0), Some(40.0))
    );
}
