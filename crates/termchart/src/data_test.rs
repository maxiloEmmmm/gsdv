use super::*;

fn rows() -> Table {
    Table::from_rows(vec![
        vec![("genre", Value::from("Sports")), ("sold", Value::from(275))],
        vec![
            ("genre", Value::from("Strategy")),
            ("sold", Value::from(115)),
        ],
        vec![
            ("genre", Value::from("Action")),
            ("extra", Value::from(true)),
        ],
    ])
}

#[test]
fn from_rows_builds_typed_columns_and_fills_missing() {
    let table = rows();
    assert_eq!(table.len(), 3);
    assert_eq!(table.names().len(), 3);
    assert!(matches!(table.column("sold"), Some(Column::Num(_))));
    assert!(matches!(table.column("genre"), Some(Column::Str(_))));
    assert!(table.get(2, "sold").is_null());
    assert_eq!(table.get(0, "extra"), Value::Null);
    assert_eq!(table.get(2, "extra"), Value::Bool(true));
}

#[test]
fn iso_strings_become_time_columns() {
    let table = Table::from_rows(vec![
        vec![
            ("t", Value::from("2026-11-21T00:00:00Z")),
            ("v", Value::from(1)),
        ],
        vec![
            ("t", Value::from("2026-11-21T00:00:01Z")),
            ("v", Value::from(2)),
        ],
    ]);
    assert!(matches!(table.column("t"), Some(Column::Time(_))));
    assert_eq!(
        table.column("t").unwrap().num(1) - table.column("t").unwrap().num(0),
        1000.0
    );
}

#[test]
fn push_row_appends_and_upgrades_mixed_columns() {
    let mut table = rows();
    table.push_row(vec![
        ("genre", Value::from("Puzzle")),
        ("sold", Value::from(80)),
    ]);
    assert_eq!(table.len(), 4);
    assert_eq!(table.get(3, "sold"), Value::Num(80.0));
    table.push_row(vec![("sold", Value::from("n/a"))]);
    assert!(matches!(table.column("sold"), Some(Column::Mixed(_))));
    table.drain_front(2);
    assert_eq!(table.len(), 3);
    assert_eq!(table.get(0, "genre"), Value::from("Action"));
}
