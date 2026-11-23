use super::*;

fn f(spec: &str, v: f64) -> String {
    NumberFormat::parse(spec)
        .unwrap_or_else(|| panic!("bad spec {spec}"))
        .format(v)
}

#[test]
fn huge_width_and_precision_are_clamped_like_d3() {
    let started = std::time::Instant::now();
    // Overflowing digit runs must not panic.
    let _ = NumberFormat::parse(&format!("{}f", "9".repeat(40)));
    let _ = NumberFormat::parse(&format!(".{}f", "9".repeat(40)));
    // d3: precision 0..20 for f/e/%, 1..21 for g/r/s/p.
    assert_eq!(
        f(".1000000000f", 1.5),
        format!("1.{}", "5".to_string() + &"0".repeat(19))
    );
    assert_eq!(f(".0g", 1234.0), "1e+3");
    assert_eq!(
        f(".1000000000e", 1.0).len(),
        "1.00000000000000000000e+0".len()
    );
    // Width padding is bounded.
    assert!(f("999999999999f", 1.0).len() <= 10_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn shortest_drops_float_noise_and_trailing_zeros() {
    assert_eq!(shortest(0.1 + 0.2), "0.3");
    assert_eq!(shortest(42.0), "42");
    assert_eq!(shortest(-2.5), "-2.5");
    assert_eq!(shortest(1e-9), "1e-9");
}

#[test]
fn d3_format_common_specs() {
    assert_eq!(f(",.2f", 1234567.891), "1,234,567.89");
    assert_eq!(f(".1%", 0.256), "25.6%");
    assert_eq!(f("~s", 1_500_000.0), "1.5M");
    assert_eq!(f(".3s", 42_420.0), "42.4k");
    assert_eq!(f("~s", 0.0015), "1.5m");
    assert_eq!(f("d", 41.6), "42");
    assert_eq!(f("+.1f", 3.0), "+3.0");
    assert_eq!(f("(.1f", -3.0), "(3.0)");
    assert_eq!(f("08.2f", -1.23456), "-0001.23");
    assert_eq!(f(">8", 12.0), "      12");
    assert_eq!(f("^7d", 5.0), "   5   ");
    assert_eq!(f(".2e", 12345.0), "1.23e+4");
    assert_eq!(f("#x", 255.0), "0xff");
    assert_eq!(f("$,.0f", 1000.0), "$1,000");
    assert_eq!(f(".2~f", 1.5), "1.5");
    assert!(NumberFormat::parse(".f").is_none());
    assert!(NumberFormat::parse("q").is_none());
}

#[test]
fn tick_formatter_uses_step_precision() {
    assert_eq!(tick_formatter(0.2, 1.0).format(0.4), "0.4");
    assert_eq!(tick_formatter(0.25, 1.0).format(0.5), "0.50");
    assert_eq!(tick_formatter(50.0, 1000.0).format(1000.0), "1000");
    assert_eq!(tick_formatter(2e7, 1e8).format(4e7), "40M");
}

#[test]
fn time_format_patterns() {
    let t = crate::time::parse_iso("2026-11-21T08:05:09.007Z").unwrap();
    assert_eq!(
        time_format(t, "%Y-%m-%d %H:%M:%S.%L", 0),
        "2026-11-21 08:05:09.007"
    );
    assert_eq!(time_format(t, "%b %e %a %I%p %j", 0), "Nov 21 Sat 08AM 325");
    assert_eq!(iso(t), "2026-11-21T08:05:09.007Z");
}

#[test]
fn tick_formatter_keeps_decimals_for_fractional_steps_and_to_fixed_rounds_half_up() {
    // 步长 2.5：刻度 2.5、7.5 需要一位小数，不能显示成 2、8。
    assert_eq!(tick_formatter(2.5, 10.0).format(7.5), "7.5");
    assert_eq!(tick_formatter(5.0, 10.0).format(10.0), "10");
    // d3-format 用 JS toFixed：正好一半时进位。
    assert_eq!(f(".0%", 0.025), "3%");
    assert_eq!(f(".0f", 2.5), "3");
    assert_eq!(f(".1f", 0.25), "0.3");
}

#[test]
fn js_number_matches_g2_pretty_number() {
    assert_eq!(js_number(0.1 + 0.2), "0.3");
    assert_eq!(js_number(250.0), "250");
    assert_eq!(js_number(-0.5), "-0.5");
    assert_eq!(js_number(1e21), "1e+21");
    assert_eq!(js_number(1.5e-7), "1.5e-7");
    assert_eq!(js_number(1234567.0), "1234567");
}

#[test]
fn d3_multi_time_picks_coarsest_boundary() {
    let t = |s: &str| crate::time::parse_iso(s).unwrap();
    assert_eq!(d3_multi_time(t("2010-01-01"), 0), "2010");
    assert_eq!(d3_multi_time(t("2010-04-01"), 0), "April");
    assert_eq!(d3_multi_time(t("2010-04-04"), 0), "Apr 04");
    assert_eq!(d3_multi_time(t("2010-04-05"), 0), "Mon 05");
    assert_eq!(d3_multi_time(t("2010-04-05T13:00:00Z"), 0), "01 PM");
}

#[test]
fn fixed_for_step_uses_step_precision_without_float_tail() {
    assert_eq!(fixed_for_step(48539.82176108565, 1000.0), "48540");
    assert_eq!(fixed_for_step(0.123456, 0.01), "0.12");
    assert_eq!(fixed_for_step(-30.0, 0.05), "-30");
    assert_eq!(fixed_for_step(1.25, 0.05), "1.25");
    assert_eq!(fixed_for_step(-0.0001, 0.1), "0");
}
