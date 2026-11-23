use super::*;
use crate::data::{Row, Table};

#[test]
fn deeply_nested_or_chained_expressions_are_rejected_without_overflow() {
    let long_chain = vec!["1"; 100_000].join("+");
    assert!(Expr::parse(&long_chain).is_err());
    let parens = format!("{}1{}", "(".repeat(100_000), ")".repeat(100_000));
    assert!(Expr::parse(&parens).is_err());
    let unary = format!("{}1", "-".repeat(100_000));
    assert!(Expr::parse(&unary).is_err());
    let pow = vec!["2"; 100_000].join("**");
    assert!(Expr::parse(&pow).is_err());
    let members = format!("x{}", ".a".repeat(100_000));
    assert!(Expr::parse(&members).is_err());
    let arrays = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    assert!(Expr::parse(&arrays).is_err());
    let index = format!("x{}", "[0]".repeat(100_000));
    assert!(Expr::parse(&index).is_err());
    let cond = vec!["a ? 1 : "; 100_000].join("") + "2";
    assert!(Expr::parse(&cond).is_err());
    let voids = format!("{}1", "void ".repeat(100_000));
    assert!(Expr::parse(&voids).is_err());
    // Within the limit: still parses and evaluates.
    let ok = vec!["1"; 200].join("+");
    assert_eq!(eval_on(&ok, &table()), Value::from(200.0));
    let nested = format!("{}1{}", "(".repeat(60), ")".repeat(60));
    assert_eq!(eval_on(&nested, &table()), Value::from(1.0));
}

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
fn object_literals_support_lookup_by_key() {
    let t = table();
    assert_eq!(
        eval_on("{Sports: '运动', 'Role play': 'RPG'}[d.genre]", &t),
        Value::from("运动")
    );
    assert_eq!(
        eval_on("{a: 'x'}[d.genre] || d.genre", &t),
        Value::from("Sports")
    );
    assert_eq!(
        eval_on("{a: {x: 1}, b: {x: 2}}['b'].x", &t),
        Value::Num(2.0)
    );
    assert_eq!(eval_on("{1: 'one', 2: 'two'}[1]", &t), Value::from("one"));
    assert_eq!(eval_on("[{v: 7}, {v: 9}][1].v", &t), Value::Num(9.0));
    assert_eq!(eval_on("{k: d.sold * 2}.k", &t), Value::Num(550.0));
    assert_eq!(eval_on("{a: 1, a: 2,}.a", &t), Value::Num(2.0));
    assert!(eval_on("{a: 1}.b", &t).is_null());
    assert!(eval_on("{}", &t).is_null());
    assert!(Expr::parse("{a 1}").is_err());
    assert!(Expr::parse("{[k]: 1}").is_err());
    assert_eq!(
        Expr::parse("{a: d.x, b: d.y}[d.z]").unwrap().fields().len(),
        3
    );
}

#[test]
fn data_array_reads_other_rows() {
    let t = Table::from_rows(vec![
        vec![("pv", Value::from(200)), ("x", Value::from("a"))],
        vec![("pv", Value::from(50)), ("x", Value::from("b"))],
        vec![("pv", Value::from(25)), ("x", Value::from("c"))],
    ]);
    let at = |src: &str, index: usize| {
        Expr::parse(src).unwrap().eval(&RowScope {
            row: Row { table: &t, index },
            value: None,
        })
    };
    assert_eq!(at("d.pv / __data[0].pv", 1), Value::Num(0.25));
    assert_eq!(at("__data[i - 1].x", 2), Value::from("b"));
    assert_eq!(at("__data[__data.length - 1]['x']", 0), Value::from("c"));
    assert_eq!(at("__data.length", 0), Value::Num(3.0));
    assert!(at("__data[i - 1].x", 0).is_null());
    assert!(at("__data[9].x", 0).is_null());
}

#[test]
fn data_parameter_name_is_an_alias_of_the_data_array() {
    let t = Table::from_rows(vec![
        vec![("v", Value::from(1)), ("name", Value::from("Ann Lee"))],
        vec![("v", Value::from(2)), ("name", Value::from("Bo"))],
        vec![("v", Value::from(3)), ("name", Value::from("Cy"))],
    ]);
    let at = |src: &str, index: usize| {
        Expr::parse(src).unwrap().eval(&RowScope {
            row: Row { table: &t, index },
            value: None,
        })
    };
    assert_eq!(at("i < data.length - 1 ? d.v : ''", 0), Value::Num(1.0));
    assert_eq!(at("i < data.length - 1 ? d.v : ''", 2), Value::from(""));
    assert_eq!(at("data[0].name", 2), Value::from("Ann Lee"));
}

#[test]
fn field_length_reads_the_string_length() {
    let t = Table::from_rows(vec![vec![("name", Value::from("Ann Lee"))]]);
    assert_eq!(eval_on("d.name.length", &t), Value::Num(7.0));
    assert_eq!(eval_on("d['name'].length > 5", &t), Value::Bool(true));
}

#[test]
fn common_string_methods_follow_javascript() {
    let t = Table::from_rows(vec![vec![("s", Value::from("a/b/c "))]]);
    assert_eq!(eval_on("d.s.lastIndexOf('/')", &t), Value::Num(3.0));
    assert_eq!(eval_on("d.s.lastIndexOf('x')", &t), Value::Num(-1.0));
    assert_eq!(
        eval_on("d.s.slice(d.s.lastIndexOf('/') + 1)", &t),
        Value::from("c ")
    );
    assert_eq!(eval_on("d.s.trimEnd()", &t), Value::from("a/b/c"));
    assert_eq!(eval_on("'ab'.repeat(2)", &t), Value::from("abab"));
    assert_eq!(eval_on("'ab'.at(-1)", &t), Value::from("b"));
    assert_eq!(eval_on("'ab'.concat('c', 1)", &t), Value::from("abc1"));
    assert_eq!(eval_on("'A'.charCodeAt(0)", &t), Value::Num(65.0));
    assert_eq!(eval_on("'a'.localeCompare('b')", &t), Value::Num(-1.0));
}

#[test]
fn string_methods_bound_huge_arguments() {
    let t = table();
    let started = std::time::Instant::now();
    let padded = eval_on("'a'.padStart(1e18, 'x')", &t).to_string();
    assert!(padded.chars().count() <= 10_001);
    assert_eq!(eval_on("'abc'.substr(1, 1e300)", &t), Value::from("bc"));
    assert_eq!(eval_on("'abc'.substr(-2, Infinity)", &t), Value::from("bc"));
    let fixed = eval_on("(1.5).toFixed(1e9)", &t).to_string();
    assert!(fixed.len() <= 110, "{}", fixed.len());
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn to_fixed_matches_js_rounding() {
    let t = table();
    let fx = |src: &str| eval_on(src, &t).to_string();
    assert_eq!(fx("(2.5).toFixed(0)"), "3");
    assert_eq!(fx("(-2.5).toFixed(0)"), "-3");
    assert_eq!(fx("(0.125).toFixed(2)"), "0.13");
    assert_eq!(fx("(-0.125).toFixed(2)"), "-0.13");
    // Not an exact tie in binary: JS gives "1.00".
    assert_eq!(fx("(1.005).toFixed(2)"), "1.00");
    assert_eq!(fx("(2.345).toFixed(1)"), "2.3");
    assert_eq!(fx("(9.5).toFixed(0)"), "10");
    assert_eq!(fx("(99.95).toFixed(1)"), "100.0");
    assert_eq!(fx("(0).toFixed(2)"), "0.00");
    assert_eq!(fx("(1e21).toFixed(2)"), "1e+21");
}

#[test]
fn negative_indices_follow_js() {
    let t = table();
    assert_eq!(eval_on("[1, 2, 3][-1]", &t), Value::Null);
    assert_eq!(eval_on("'abc'[-1]", &t), Value::Null);
    assert_eq!(eval_on("[1, 2, 3][1]", &t), Value::Num(2.0));
    assert_eq!(eval_on("'abcdef'.slice(-2)", &t), Value::from("ef"));
    assert_eq!(eval_on("'abcdef'.substring(-2, 3)", &t), Value::from("abc"));
    assert_eq!(eval_on("'abcdef'.substring(4, 1)", &t), Value::from("bcd"));
}

#[test]
fn hostile_regexes_finish_quickly_without_overflow() {
    let started = std::time::Instant::now();
    let t = Table::from_rows(vec![vec![
        ("long", Value::from("a".repeat(100_000))),
        ("evil", Value::from(format!("{}c", "a".repeat(40)))),
    ]]);
    // Greedy star over a long input: iterative, matches everything.
    assert_eq!(
        eval_on(r"d.long.replaceRegex('a*', '', 'x')", &t),
        Value::from("x")
    );
    // Exponential backtracking: step budget gives up (no match).
    assert_eq!(
        eval_on(r"d.evil.testRegex('^(a+)+b$', '')", &t),
        Value::Bool(false)
    );
    // Huge counted repeat of an empty group: rejected at compile time (invalid regex → null).
    assert_eq!(
        eval_on(r"'abc'.replaceRegex('(?:){1000000000}', 'g', '-')", &t),
        Value::Null
    );
    assert_eq!(
        eval_on(r"'abc'.replaceRegex('a{0,1000000000}', 'g', '-')", &t),
        Value::Null
    );
    // Deeply nested groups: invalid regex instead of a stack overflow.
    let deep = format!("{}a{}", "(".repeat(50_000), ")".repeat(50_000));
    assert!(regex::Regex::parse(&deep, "").is_none());
    // Lazy and bounded repeats still behave.
    assert_eq!(
        eval_on(r"'aaa'.replaceRegex('a{1,2}?', '', 'x')", &t),
        Value::from("xaa")
    );
    assert_eq!(
        eval_on(r"'aaaa'.replaceRegex('a{1,3}', 'g', 'x')", &t),
        Value::from("xx")
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn regex_methods_replace_split_and_test() {
    let t = Table::from_rows(vec![vec![
        (
            "name",
            Value::from("flare.analytics.cluster.AgglomerativeCluster"),
        ),
        ("station", Value::from("King's Cross St. Pancras")),
        ("n", Value::from("1234567")),
    ]]);
    assert_eq!(
        eval_on(r"d.name.replaceRegex('\\.', 'g', '/')", &t),
        Value::from("flare/analytics/cluster/AgglomerativeCluster")
    );
    assert_eq!(
        eval_on(r"d.name.replaceRegex('\\.', '', '/')", &t),
        Value::from("flare/analytics.cluster.AgglomerativeCluster")
    );
    assert_eq!(
        eval_on(
            r"d.name.split('.')[3].splitRegex('(?=[A-Z][a-z])', 'g')[0]",
            &t
        ),
        Value::from("Agglomerative")
    );
    assert_eq!(
        eval_on(
            r"'AgglomerativeCluster'.splitRegex('(?=[A-Z][a-z])')[1]",
            &t
        ),
        Value::from("Cluster")
    );
    assert_eq!(
        eval_on(
            r"'AgglomerativeCluster'.splitRegex('(?=[A-Z][a-z])').length",
            &t
        ),
        Value::Num(2.0)
    );
    assert_eq!(
        eval_on(r"d.station.splitRegex('\\W')[0]", &t),
        Value::from("King")
    );
    assert_eq!(
        eval_on(r"d.station.splitRegex('\\s+').length", &t),
        Value::Num(4.0)
    );
    assert_eq!(
        eval_on(r"d.n.replaceRegex('\\B(?=(\\d{3})+(?!\\d))', 'g', ',')", &t),
        Value::from("1,234,567")
    );
    assert_eq!(
        eval_on(r"'<b>x</b> y'.replaceRegex('<[^>]+>', 'g', '')", &t),
        Value::from("x y")
    );
    assert_eq!(
        eval_on(r"'aaa'.replaceRegex('a*?', 'g', '-')", &t),
        Value::from("-a-a-a-")
    );
    assert_eq!(
        eval_on(r"'abc'.replaceRegex('b|c', 'g', '[$&]')", &t),
        Value::from("a[b][c]")
    );
    assert_eq!(
        eval_on(r"d.station.testRegex('^king', 'i')", &t),
        Value::Bool(true)
    );
    assert_eq!(
        eval_on(r"d.station.testRegex('^king')", &t),
        Value::Bool(false)
    );
    assert_eq!(
        eval_on(r"'a1b22c'.splitRegex('\\d+')[2]", &t),
        Value::from("c")
    );
    assert_eq!(
        eval_on(r"'x{2}'.replaceRegex('x{2}', '', 'y')", &t),
        Value::from("x{2}")
    );
    assert_eq!(
        eval_on(r"'xx'.replaceRegex('x{2}', '', 'y')", &t),
        Value::from("y")
    );
    // 不支持的语法：解析失败给空值，不报错。
    assert!(eval_on(r"'a'.replaceRegex('(a', '', 'b')", &t).is_null());
}

#[test]
fn list_variables_support_length_and_index() {
    struct S;
    impl Scope for S {
        fn field(&self, _: &str) -> Value {
            Value::Null
        }
        fn list(&self, n: &str) -> Option<Vec<Value>> {
            matches!(n, "ticks" | "__data").then(|| vec![Value::Num(1.0), Value::Num(5.0)])
        }
    }
    let e = Expr::parse("ticks.length * 10 + ticks[1]").unwrap();
    assert_eq!(e.eval(&S), Value::Num(25.0));
    assert_eq!(
        Expr::parse("['a', 'b', 'c'].length").unwrap().eval(&S),
        Value::Num(3.0)
    );
    // 刻度回调的第三个参数写作 `data`：作用域把它当列表给出。
    assert_eq!(
        Expr::parse("data.length + data[1]").unwrap().eval(&S),
        Value::Num(7.0)
    );
}

#[test]
fn field_length_works_inside_method_arguments() {
    let t = Table::from_rows(vec![vec![("s", Value::from("2023-06-28 03:30:33.900123"))]]);
    assert_eq!(eval_on("d.s.slice(d.s.length - 3)", &t), Value::from("123"));
    assert_eq!(
        eval_on("+('0.' + d.s.slice(d.s.length - 3))", &t),
        Value::Num(0.123)
    );
    let ms = crate::time::parse_date("2023-06-28T03:30:33.900Z").unwrap() as f64;
    assert_eq!(
        eval_on("+Date(d.s) + +('0.' + d.s.slice(d.s.length - 3))", &t),
        Value::Num(ms + 0.123)
    );
}

#[test]
fn channel_argument_reads_transformed_channel_values() {
    let t = Table::from_rows(vec![
        vec![("channel.y", Value::from(5)), ("v", Value::from(1))],
        vec![("channel.y", Value::from(12)), ("v", Value::from(2))],
    ]);
    let at = |src: &str, index: usize| {
        Expr::parse(src).unwrap().eval(&RowScope {
            row: Row { table: &t, index },
            value: None,
        })
    };
    assert_eq!(at("channel.y[i]", 1), Value::Num(12.0));
    assert_eq!(
        at("channel.y[i] < 10 ? 'low' : 'high'", 0),
        Value::from("low")
    );
}
