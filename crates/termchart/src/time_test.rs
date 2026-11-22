use super::*;

#[test]
fn civil_round_trips_across_eras() {
    for days in [-1_000_000, -719_468, -1, 0, 1, 18_000, 20_000, 2_000_000] {
        let (y, m, d) = civil_from_days(days);
        assert_eq!(days_from_civil(y, m, d), days, "{y}-{m}-{d}");
    }
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(days_from_civil(2000, 3, 1), 11_017);
}

#[test]
fn parse_iso_accepts_dates_times_and_offsets() {
    assert_eq!(parse_iso("1970-01-02"), Some(DAY_MS));
    assert_eq!(parse_iso("1970-01-01T01:02"), Some(HOUR_MS + 2 * MINUTE_MS));
    assert_eq!(parse_iso("1970-01-01 00:00:01.5Z"), Some(1_500));
    assert_eq!(parse_iso("1970-01-01T08:00:00+08:00"), Some(0));
    assert_eq!(parse_iso("1970-01-01T00:00:00-0130"), Some(90 * MINUTE_MS));
    for bad in [
        "",
        "2026",
        "2026-13-01",
        "2026-11-21T25:00",
        "Sports",
        "2026-11-21x",
    ] {
        assert_eq!(parse_iso(bad), None, "{bad}");
    }
}

#[test]
fn floor_and_add_follow_the_calendar() {
    let t = parse_iso("2026-11-21T13:47:05.123Z").unwrap();
    assert_eq!(
        floor(t, Unit::Hour, 1, 0),
        parse_iso("2026-11-21T13:00Z").unwrap()
    );
    assert_eq!(
        floor(t, Unit::Minute, 15, 0),
        parse_iso("2026-11-21T13:45Z").unwrap()
    );
    assert_eq!(
        floor(t, Unit::Month, 3, 0),
        parse_iso("2026-10-01").unwrap()
    );
    assert_eq!(
        floor(t, Unit::Year, 10, 0),
        parse_iso("2020-01-01").unwrap()
    );
    // 2026-11-21 是周六，周一是 11-16。
    assert_eq!(floor(t, Unit::Week, 1, 0), parse_iso("2026-11-16").unwrap());
    let jan31 = parse_iso("2026-01-31").unwrap();
    assert_eq!(
        add(jan31, Unit::Month, 1, 0),
        parse_iso("2026-02-28").unwrap()
    );
    assert_eq!(
        add(jan31, Unit::Year, -1, 0),
        parse_iso("2025-01-31").unwrap()
    );
}

#[test]
fn local_offset_shifts_day_boundaries() {
    let offset = 8 * HOUR_MS;
    let t = parse_iso("2026-11-21T20:00Z").unwrap(); // 本地 11-22 04:00
    assert_eq!(
        floor(t, Unit::Day, 1, offset),
        parse_iso("2026-11-22T00:00+08:00").unwrap()
    );
    assert_eq!(DateTime::from_millis(t, offset).day, 22);
}

#[test]
fn parse_date_accepts_js_style_month_names() {
    let jan1 = parse_iso("2000-01-01").unwrap();
    assert_eq!(parse_date("Jan 1 2000"), Some(jan1));
    assert_eq!(parse_date("January 1, 2000"), Some(jan1));
    assert_eq!(parse_date("1 Jan 2000"), Some(jan1));
    assert_eq!(parse_date("Sat, 01 Jan 2000 00:00:00 GMT"), Some(jan1));
    assert_eq!(parse_date("2000/01/01"), Some(jan1));
    assert_eq!(parse_date("01/01/2000"), Some(jan1));
    assert_eq!(
        parse_date("Mar 5 2001 2:30 pm"),
        parse_iso("2001-03-05T14:30")
    );
    assert_eq!(parse_date("2001-03-05"), parse_iso("2001-03-05"));
    assert_eq!(parse_date("1875"), parse_iso("1875-01-01"));
    assert_eq!(parse_date("2000-03"), parse_iso("2000-03-01"));
    // V8：没有年份的 月-日 取 2001 年。
    assert_eq!(parse_date("01-02"), parse_iso("2001-01-02"));
}

#[test]
fn parse_date_rejects_plain_words_and_numbers() {
    assert_eq!(parse_date("hello"), None);
    assert_eq!(parse_date("42"), None);
    assert_eq!(parse_date("MSFT"), None);
    assert_eq!(parse_date(""), None);
}
