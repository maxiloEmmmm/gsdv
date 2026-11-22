use super::*;

#[test]
fn chart_fence_matches_first_info_word() {
    assert!(is_chart_fence("chart"));
    assert!(is_chart_fence("chart json"));
    assert!(is_chart_fence(" Chart "));
    assert!(!is_chart_fence("json"));
    assert!(!is_chart_fence("charts"));
    assert!(!is_chart_fence(""));
}

#[test]
fn size_hint_reads_only_top_level_dimensions() {
    let hint = spec_size_hint(
        r#"{"type":"view","children":[{"height": 999, "width": 1}],"data":[{"width":5}],
           "title":"height: 7", "height" : 320, "width":400}"#,
    );
    assert_eq!(hint.height, Some(320.0));
    assert_eq!(hint.width, Some(400.0));
    assert_eq!(
        spec_size_hint(r#"{"a":"\"height\":","b":1}"#),
        SpecSizeHint::default()
    );
    assert_eq!(spec_size_hint("not json"), SpecSizeHint::default());
}

#[test]
fn chart_rows_convert_px_and_clamp_to_viewport() {
    let rows = |height: Option<f64>, max| {
        chart_rows(
            SpecSizeHint {
                width: None,
                height,
            },
            max,
        )
    };
    assert_eq!(rows(None, 40), DEFAULT_CHART_ROWS);
    assert_eq!(rows(Some(320.0), 40), 20);
    assert_eq!(rows(Some(480.0), 12), 12, "clamped to the viewport");
    assert_eq!(rows(Some(16.0), 40), MIN_CHART_ROWS);
    assert_eq!(
        rows(None, 2),
        MIN_CHART_ROWS,
        "tiny viewports keep a usable minimum"
    );
}

#[test]
fn chart_columns_use_preview_width_unless_spec_is_narrower() {
    let columns = |width: Option<f64>, available| {
        chart_columns(
            SpecSizeHint {
                width,
                height: None,
            },
            available,
        )
    };
    assert_eq!(columns(None, 100), 100);
    assert_eq!(columns(Some(400.0), 100), 50);
    assert_eq!(columns(Some(4000.0), 100), 100);
}

#[test]
fn parse_injects_background_only_when_theme_has_none() {
    let theme = |source: &str| {
        let spec = parse_chart_spec(source, Some("#0b1016")).unwrap();
        spec.get("theme").clone()
    };
    let absent = theme(r#"{"type":"interval"}"#);
    assert_eq!(absent.get("type").str(), Some("gsdv"));
    assert_eq!(absent.get("background").str(), Some("#0b1016"));
    assert_eq!(theme(r#"{"theme":"light"}"#).str(), Some("light"));
    assert_eq!(
        theme(r#"{"theme":"terminal"}"#).get("background").str(),
        Some("#0b1016")
    );
    assert_eq!(
        theme(r##"{"theme":{"background":"#ffffff"}}"##)
            .get("background")
            .str(),
        Some("#ffffff")
    );
}

#[test]
fn parse_errors_are_readable() {
    let error = parse_chart_spec("{\"type\": ", None).unwrap_err();
    assert!(error.starts_with("invalid JSON"), "{error}");
    assert!(error.contains("line 1"), "{error}");
    assert_eq!(
        parse_chart_spec("[1,2]", None).unwrap_err(),
        "chart spec must be a JSON object"
    );
}

#[test]
fn build_chart_reports_spec_errors_and_renders_valid_specs() {
    let chart = build_chart(
        r#"{"type":"interval","data":[{"a":"x","b":1},{"a":"y","b":2}],"encode":{"x":"a","y":"b"}}"#,
        Some("#0b1016"),
    );
    let mut chart = chart.expect("valid spec");
    let raster = chart.render(
        40,
        10,
        &termchart::ChartState::default(),
        std::time::Instant::now(),
    );
    assert!(raster.to_plain().contains('x'));
    assert!(build_chart(r#"{"type":"nope"}"#, None).is_err());
}
