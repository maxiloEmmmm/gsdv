use super::*;
use eframe::egui;

/// Measure a panel table once for `width`. Example: (["a"], [["1"]], 400.0) -> one column.
fn measured_at(columns: &[&str], rows: &[&[&str]], width: f32) -> Measured {
    let owned = |row: &[&str]| {
        row.iter()
            .map(|cell| (*cell).to_owned())
            .collect::<Vec<_>>()
    };
    let rows: Vec<Vec<String>> = rows.iter().map(|row| owned(row)).collect();
    let table = MarkdownTable::plain(&owned(columns), rows.iter());
    let mut out = None;
    let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
        out = Some(measure(ui, &table, width, theme::ThemeMode::Light, None));
    });
    output.textures_delta.clear();
    out.expect("the table is measured in the pass")
}

#[test]
fn a_short_column_keeps_its_width_and_the_long_one_wraps() {
    let long = "a sentence that is much longer than the place it gets in a narrow panel ".repeat(4);
    let table = measured_at(&["id", "text"], &[&["12", &long], &["7", "short"]], 400.0);
    assert!(table.listed.is_none());
    assert!(table.widths[0] < 60.0, "{:?}", table.widths);
    let total = table.widths.iter().sum::<f32>();
    assert!(total <= 400.0 && total > 380.0, "{:?}", table.widths);
    let (first, second) = (table.tops[1], table.tops[2] - table.tops[1]);
    assert!(first > second * 3.0, "{:?}", table.tops);
}

#[test]
fn too_many_columns_are_listed_one_row_after_the_other() {
    let names: Vec<String> = (0..12)
        .map(|index| format!("a_long_column_name_{index}"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let table = measured_at(&names, &[&names, &names], 400.0);
    let listed = table.listed.expect("listed");
    assert_eq!((listed.len(), table.widths.as_slice()), (2, &[400.0][..]));
    let text: String = listed[0].iter().map(|span| span.text.as_str()).collect();
    assert!(
        text.starts_with("a_long_column_name_0: a_long_column_name_0\n"),
        "{text}"
    );
}

#[test]
fn only_rows_that_reach_into_the_view_are_drawn() {
    let tops = [0.0, 30.0, 60.0, 90.0];
    assert_eq!(in_sight(&tops, 35.0..70.0), 1..3);
    assert_eq!(in_sight(&tops, -50.0..-1.0), 0..0);
    assert_eq!(in_sight(&tops, 0.0..500.0), 0..3);
}
