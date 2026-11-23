use super::*;

#[test]
fn extreme_log_bases_finish_with_few_ticks() {
    let started = std::time::Instant::now();
    for base in [1e20, 1e6, 1.0000001, 1.0 + 1e-12] {
        for (lo, hi) in [(1.0, 1e300), (1e-300, 1.0), (1.0, 2.0)] {
            assert!(log(lo, hi, 5, base).len() <= 20, "log {base} {lo} {hi}");
            assert!(d3_log_ticks(lo, hi, 5, base).len() <= 1000, "d3 {base}");
        }
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn log_scale_with_hostile_base_renders() {
    use crate::{Chart, ChartState};
    for base in ["1e20", "1.0000001", "0", "-3", "1"] {
        let spec = format!(
            r#"{{"type": "point", "data": [{{"x": 1, "y": 1}}, {{"x": 1e300, "y": 2}}],
                "encode": {{"x": "x", "y": "y"}}, "scale": {{"x": {{"type": "log", "base": {base}}}}}}}"#
        );
        let mut c = Chart::from_json(&spec).unwrap();
        c.render(40, 10, &ChartState::default(), std::time::Instant::now());
    }
}

#[test]
fn wilkinson_picks_round_steps() {
    let t = linear(0.0, 100.0, 5, false);
    assert_eq!(t.values, vec![0.0, 25.0, 50.0, 75.0, 100.0]);
    let t = linear(0.0, 275.0, 5, false);
    assert_eq!(t.values, vec![0.0, 50.0, 100.0, 150.0, 200.0, 250.0]);
    let t = linear(-3.7, 8.2, 6, false);
    assert!(t.values.contains(&0.0), "{t:?}");
    assert!(t.values.iter().all(|v| (-3.7..=8.2).contains(v)));
}

#[test]
fn loose_ticks_cover_the_domain() {
    let t = linear(3.0, 97.0, 5, true);
    assert!(t.min <= 3.0 && t.max >= 97.0, "{t:?}");
    assert_eq!(*t.values.first().unwrap(), t.min);
    assert_eq!(*t.values.last().unwrap(), t.max);
}

#[test]
fn decimal_steps_have_no_float_noise() {
    let t = linear(0.0, 0.3, 4, false);
    for v in &t.values {
        assert!(format!("{v}").len() <= 4, "{v}");
    }
    assert_eq!(decimals_of(0.25), 2);
    assert_eq!(decimals_of(50.0), 0);
}

#[test]
fn degenerate_range_expands_around_value() {
    let t = linear(5.0, 5.0, 5, true);
    assert!(t.min < 5.0 && t.max > 5.0, "{t:?}");
    assert!(linear(f64::NAN, 1.0, 5, false).values.is_empty());
}

#[test]
fn log_ticks_use_powers_then_multiples() {
    assert_eq!(
        log(1.0, 10_000.0, 5, 10.0),
        vec![1.0, 10.0, 100.0, 1_000.0, 10_000.0]
    );
    assert_eq!(log(1.0, 20.0, 5, 10.0), vec![1.0, 2.0, 5.0, 10.0, 20.0]);
    assert!(log(0.0, 10.0, 5, 10.0).is_empty());
}

#[test]
fn time_ticks_follow_calendar_units() {
    let start = crate::time::parse_iso("2026-11-21T00:00:07Z").unwrap();
    let ticks = time(start, start + 60_000, 4, 0);
    assert_eq!(ticks.unit, Unit::Second);
    assert_eq!(ticks.step, 15);
    assert_eq!(
        ticks.values[0],
        crate::time::parse_iso("2026-11-21T00:00:15Z").unwrap()
    );
    let year = time(
        crate::time::parse_iso("2026-01-01").unwrap(),
        crate::time::parse_iso("2026-12-31").unwrap(),
        4,
        0,
    );
    assert_eq!(year.unit, Unit::Month);
    assert_eq!(year.step, 3);
    assert_eq!(year.values.len(), 4);
}

#[test]
fn d3_ticks_match_d3_array() {
    assert_eq!(
        d3_ticks(0.0, 275.0, 5),
        vec![0.0, 50.0, 100.0, 150.0, 200.0, 250.0]
    );
    assert_eq!(d3_ticks(0.0, 1.0, 5), vec![0.0, 0.2, 0.4, 0.6, 0.8, 1.0]);
    assert_eq!(d3_ticks(1.0, 0.0, 2), vec![1.0, 0.5, 0.0]);
    assert_eq!(d3_ticks(3.0, 3.0, 5), vec![3.0]);
}

#[test]
fn d3_nice_extends_to_step_multiples() {
    assert_eq!(d3_nice(0.0, 275.0, 5), (0.0, 300.0));
    assert_eq!(d3_nice(0.13, 0.97, 5), (0.0, 1.0));
    assert_eq!(d3_nice(-12.0, 87.0, 10), (-20.0, 90.0));
}

#[test]
fn d3_log_ticks_take_multiples_within_few_decades() {
    assert_eq!(
        d3_log_ticks(1.0, 100.0, 5, 10.0),
        vec![
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0,
            80.0, 90.0, 100.0
        ]
    );
    assert_eq!(
        d3_log_ticks(1.0, 1e9, 5, 10.0),
        vec![1.0, 100.0, 10_000.0, 1_000_000.0, 100_000_000.0]
    );
}

#[test]
fn millisecond_time_ticks_do_not_repeat_on_tiny_spans() {
    let start = 1_687_923_033_900;
    let ticks = time(start, start + 3, 5, 0);
    assert_eq!(ticks.values, vec![start, start + 1, start + 2, start + 3]);
    assert_eq!(ticks.step, 1);
}

#[test]
fn d3_time_ticks_pick_quarters_for_two_years() {
    // 两年 / 5 ≈ 146 天：落在 3 个月与 1 年之间，比值更近的是 3 个月（d3 没有 6 个月）。
    let lo = crate::time::parse_iso("2010-10-01T00:00:00Z").unwrap();
    let hi = crate::time::parse_iso("2012-09-30T00:00:00Z").unwrap();
    let ticks = d3_time(lo, hi, 5, 0);
    assert_eq!((ticks.unit, ticks.step), (Unit::Month, 3));
    assert_eq!(ticks.values.len(), 8);
    assert_eq!(ticks.values[0], lo);
    // 跨度超过 5 年：整年步长（tickStep）。
    let far = crate::time::parse_iso("2030-01-01T00:00:00Z").unwrap();
    let ticks = d3_time(lo, far, 5, 0);
    assert_eq!((ticks.unit, ticks.step), (Unit::Year, 5));
}
