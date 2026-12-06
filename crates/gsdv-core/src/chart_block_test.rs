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

/// 旧实现：整个 spec 先解析成 `serde_json::Value`，在 JSON 上补主题，再转换成 `Opt`。
fn old_parse_chart_spec(source: &str, background: Option<&str>) -> Result<Opt, String> {
    use serde_json::{Value, json};
    let mut value: Value =
        serde_json::from_str(source).map_err(|error| format!("invalid JSON: {error}"))?;
    let Some(object) = value.as_object_mut() else {
        return Err("chart spec must be a JSON object".to_string());
    };
    if let Some(background) = background {
        let without_background = |name: &str| matches!(name, "terminal" | "default" | "gsdv");
        match object.get_mut("theme") {
            None | Some(Value::Null) => {
                object.insert(
                    "theme".to_string(),
                    json!({"type": "gsdv", "background": background}),
                );
            }
            Some(theme @ Value::String(_)) => {
                let name = theme.as_str().unwrap_or_default().to_string();
                if without_background(&name) {
                    *theme = json!({"type": name, "background": background});
                }
            }
            Some(Value::Object(theme)) => {
                let has_background = theme.contains_key("background")
                    || theme
                        .get("view")
                        .and_then(|view| view.get("viewFill"))
                        .is_some();
                let base = theme
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("default");
                if !has_background && without_background(base) {
                    theme.insert("background".to_string(), Value::from(background));
                }
            }
            Some(_) => {}
        }
    }
    Ok(Opt::from_json(&value))
}

/// 结构相同；新路径的表等于旧路径同一位置数据的 `table_of`（NaN 视为相等，按 Debug 比较）。
fn same_spec(old: &Opt, new: &Opt) -> bool {
    match (old, new) {
        (_, Opt::Table(t)) => {
            termchart::opts::table_of(old).is_some_and(|o| format!("{o:?}") == format!("{t:?}"))
        }
        (Opt::Arr(a), Opt::Arr(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_spec(x, y))
        }
        (Opt::Obj(a), Opt::Obj(b)) => {
            a.0.len() == b.0.len()
                && a.0
                    .iter()
                    .zip(&b.0)
                    .all(|((ka, va), (kb, vb))| ka == kb && same_spec(va, vb))
        }
        (Opt::Num(a), Opt::Num(b)) => a.to_bits() == b.to_bits(),
        _ => format!("{old:?}") == format!("{new:?}"),
    }
}

#[test]
fn parse_matches_value_based_parse_including_theme_and_big_data() {
    let rows: Vec<String> = (0..2000)
        .map(|i| {
            format!(
                r#"{{"x":{},"y":{},"c":"{}"}}"#,
                i as f64 * 0.5,
                i % 37,
                i % 3
            )
        })
        .collect();
    let data = format!("[{}]", rows.join(","));
    let mut sources = vec![
        r#"{"type":"interval"}"#.to_string(),
        r#"{"theme":null,"type":"interval"}"#.to_string(),
        r#"{"theme":"light"}"#.to_string(),
        r#"{"theme":"terminal","z":1,"a":2}"#.to_string(),
        r#"{"theme":"default"}"#.to_string(),
        r##"{"theme":{"background":"#ffffff"}}"##.to_string(),
        r##"{"theme":{"view":{"viewFill":"#fff"}}}"##.to_string(),
        r#"{"theme":{"view":1,"type":"gsdv","zz":1}}"#.to_string(),
        r#"{"theme":{"type":"dark"}}"#.to_string(),
        r#"{"theme":3}"#.to_string(),
        r#"{"theme":"a","theme":"gsdv"}"#.to_string(),
        "[1,2]".to_string(),
        "{\"type\": ".to_string(),
    ];
    sources.push(format!(
        r#"{{"type":"point","encode":{{"x":"x","y":"y","color":"c"}},"data":{data}}}"#
    ));
    sources.push(format!(
        r#"{{"type":"view","data":{{"type":"inline","value":{data}}},"children":[{{"type":"line","encode":{{"x":"x","y":"y"}}}}],"theme":"dark"}}"#
    ));
    for source in &sources {
        for background in [None, Some("#0b1016")] {
            let old = old_parse_chart_spec(source, background);
            let new = parse_chart_spec(source, background);
            match (&old, &new) {
                (Ok(a), Ok(b)) => assert!(same_spec(a, b), "{source:.80}"),
                _ => assert_eq!(old.clone().err(), new.clone().err(), "{source:.80}"),
            }
            if let (Ok(a), Ok(b)) = (old, new) {
                let now = std::time::Instant::now();
                let state = termchart::ChartState::default();
                let mut a = Chart::new(a);
                let mut b = Chart::new(b);
                assert!(a.render(60, 16, &state, now) == b.render(60, 16, &state, now));
            }
        }
    }
    let big = parse_chart_spec(sources.last().unwrap(), Some("#000")).unwrap();
    assert!(matches!(big.at("data.value"), Opt::Table(t) if t.len() == 2000));
}
