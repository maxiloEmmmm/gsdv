use super::*;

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
        assert_eq!(format!("{v}").len() <= 4, true, "{v}");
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
