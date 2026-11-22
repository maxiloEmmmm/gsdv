use super::*;
use crate::data::{Row, Table};

fn table() -> Table {
    Table::from_rows(vec![vec![
        ("sold", Value::from(275)),
        ("genre", Value::from("Sports")),
        ("unit price", Value::from(2.5)),
    ]])
}

fn eval_on(src: &str, table: &Table) -> Value {
    let expr = Expr::parse(src).unwrap_or_else(|e| panic!("{src}: {e}"));
    expr.eval(&RowScope {
        row: Row { table, index: 0 },
        value: Some(Value::from(0.256)),
    })
}

#[test]
fn arithmetic_precedence_and_power() {
    let t = table();
    assert_eq!(eval_on("1 + 2 * 3", &t), Value::Num(7.0));
    assert_eq!(eval_on("(1 + 2) * 3", &t), Value::Num(9.0));
    assert_eq!(eval_on("2 ** 3 ** 2", &t), Value::Num(512.0));
    assert_eq!(eval_on("-d.sold / 5 % 7", &t), Value::Num(-55.0 % 7.0));
}

#[test]
fn fields_strings_and_conditions() {
    let t = table();
    assert_eq!(
        eval_on("d.sold > 100 && d.genre == 'Sports'", &t),
        Value::Bool(true)
    );
    assert_eq!(eval_on("d['unit price'] * 2", &t), Value::Num(5.0));
    assert_eq!(
        eval_on("d.sold >= 300 ? 'hot' : 'cold'", &t),
        Value::from("cold")
    );
    assert_eq!(eval_on("d.genre + '!'", &t), Value::from("Sports!"));
    assert_eq!(eval_on("d.missing || 'n/a'", &t), Value::from("n/a"));
    assert_eq!(eval_on("!d.missing", &t), Value::Bool(true));
}

#[test]
fn builtin_functions() {
    let t = table();
    assert_eq!(
        eval_on("format(d.sold * 1000, '~s')", &t),
        Value::from("275k")
    );
    assert_eq!(eval_on("format(value, '.1%')", &t), Value::from("25.6%"));
    assert_eq!(eval_on("round(1.23456, 2)", &t), Value::Num(1.23));
    assert_eq!(eval_on("max(1, d.sold, 3)", &t), Value::Num(275.0));
    assert_eq!(eval_on("upper(d.genre)", &t), Value::from("SPORTS"));
    assert_eq!(eval_on("contains(d.genre, 'port')", &t), Value::Bool(true));
    assert_eq!(eval_on("time(0, '%Y')", &t), Value::from("1970"));
}

#[test]
fn errors_point_at_position() {
    let err = Expr::parse("d.sold > ").unwrap_err();
    assert_eq!(err.at, 9);
    assert!(Expr::parse("d.").is_err());
    assert!(Expr::parse("'open").is_err());
    assert!(Expr::parse("1 2").is_err());
    assert_eq!(Expr::parse("d.a + d.b * d.a").unwrap().fields().len(), 2);
}

#[test]
fn nested_fields_methods_and_arrays() {
    let t = Table::from_rows(vec![vec![
        ("date", Value::from("2026-03-15T08:00:00Z")),
        ("properties.name", Value::from("China")),
        ("range.1", Value::from(9)),
        ("id", Value::from("sass")),
        ("v", Value::from(1.23456)),
        ("minutes", Value::from("7")),
    ]]);
    assert_eq!(eval_on("d.date.getUTCMonth()", &t), Value::Num(2.0));
    assert_eq!(eval_on("d.date.getFullYear() + 1", &t), Value::Num(2027.0));
    assert_eq!(eval_on("d.properties.name", &t), Value::from("China"));
    assert_eq!(eval_on("d.range[1] * 2", &t), Value::Num(18.0));
    assert_eq!(
        eval_on("['c', 'sass'].includes(d.id) ? 'end' : 'start'", &t),
        Value::from("end")
    );
    assert_eq!(eval_on("['优', '良', '差'][i]", &t), Value::from("优"));
    assert_eq!(eval_on("d.v.toFixed(2)", &t), Value::from("1.23"));
    assert_eq!(eval_on("d.minutes.padStart(2, '0')", &t), Value::from("07"));
    assert_eq!(
        eval_on("Math.sign(-4) * Math.PI > -4", &t),
        Value::Bool(true)
    );
    assert_eq!(eval_on("Math.hypot(3, 4)", &t), Value::Num(5.0));
    assert_eq!(eval_on("'a.b.c'.split('.')[2]", &t), Value::from("c"));
    assert_eq!(
        eval_on("d.id.slice(1, 3).toUpperCase()", &t),
        Value::from("AS")
    );
    assert_eq!(
        eval_on("(1234567).toLocaleString()", &t),
        Value::from("1,234,567")
    );
    assert!(eval_on("void 0", &t).is_null());
    assert!(eval_on("NaN", &t).is_null());
}

#[test]
fn method_calls_on_values_format_like_js() {
    let eval = |src: &str, column: crate::data::Column| {
        let mut table = crate::data::Table::new();
        table.set_column("v", column);
        Expr::parse(src)
            .expect("parse")
            .eval(&RowScope {
                row: crate::data::Row {
                    table: &table,
                    index: 0,
                },
                value: None,
            })
            .to_string()
    };
    assert_eq!(
        eval(
            "d.v.toLocaleDateString()",
            crate::data::Column::Time(vec![Some(86_400_000)])
        ),
        "1970-01-02"
    );
    assert_eq!(
        eval("d.v.toFixed(1)", crate::data::Column::Num(vec![2.345])),
        "2.3"
    );
}

#[test]
fn unicode_escapes_in_strings() {
    let t = table();
    assert_eq!(eval_on(r#"'第' + 1 + '名'"#, &t), Value::from("第1名"));
    assert_eq!(eval_on(r#""\u{1F4CD}""#, &t), Value::from("📍"));
}

#[test]
fn hex_escapes_in_strings() {
    let t = table();
    assert_eq!(eval_on(r"'\xA5' + 5", &t), Value::from("¥5"));
    assert_eq!(eval_on(r"'a\x41b'", &t), Value::from("aAb"));
    assert!(Expr::parse(r"'\xZ1'").is_err());
}

#[test]
fn new_date_parses_strings_numbers_and_parts() {
    let t = table();
    let jan1 = crate::time::parse_iso("2000-01-01").unwrap();
    assert_eq!(eval_on("new Date('Jan 1 2000')", &t), Value::Time(jan1));
    assert_eq!(
        eval_on("new Date('Feb 1 2000').getFullYear()", &t),
        Value::Num(2000.0)
    );
    assert_eq!(eval_on("Date(0)", &t), Value::Time(0));
    assert_eq!(eval_on("new Date(2000, 0, 1)", &t), Value::Time(jan1));
    assert_eq!(eval_on("Date.UTC(2000, 0, 1)", &t), Value::Num(jan1 as f64));
    assert_eq!(eval_on("'Jan 1 2000'.getMonth()", &t), Value::Num(0.0));
}

#[test]
fn list_variables_support_length_and_index() {
    struct S;
    impl Scope for S {
        fn field(&self, _: &str) -> Value {
            Value::Null
        }
        fn list(&self, n: &str) -> Option<Vec<Value>> {
            (n == "ticks").then(|| vec![Value::Num(1.0), Value::Num(5.0)])
        }
    }
    let e = Expr::parse("ticks.length * 10 + ticks[1]").unwrap();
    assert_eq!(e.eval(&S), Value::Num(25.0));
    assert_eq!(
        Expr::parse("['a', 'b', 'c'].length").unwrap().eval(&S),
        Value::Num(3.0)
    );
}
