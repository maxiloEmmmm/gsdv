use super::*;
use crate::data::{Table, Value};
use crate::{Chart, ChartState};
use std::time::{Duration, Instant};

const SPEC: &str = r#"{"type": "interval", "encode": {"x": "name", "y": "v", "color": "name"},
 "transform": [{"type": "sortX", "by": "y", "reverse": true}],
 "coordinate": {"transform": [{"type": "transpose"}]},
 "labels": [{"text": "v", "formatter": ".0f"}],
 "axis": {"y": false, "x": {"title": false}}, "legend": false,
 "terminal": {"bandStep": 1}, "animate": {"update": {"duration": 400}}}"#;

fn table(rows: &[(&str, f64)]) -> Table {
    Table::from_rows(
        rows.iter()
            .map(|(n, v)| vec![("name", Value::from(*n)), ("v", Value::Num(*v))]),
    )
}

const BEFORE: &[(&str, f64)] = &[
    ("a", 50.0),
    ("b", 40.0),
    ("c", 30.0),
    ("d", 20.0),
    ("e", 10.0),
];
const AFTER: &[(&str, f64)] = &[
    ("a", 15.0),
    ("b", 40.0),
    ("c", 30.0),
    ("d", 20.0),
    ("e", 55.0),
];

/// 在 `t1` 换成 AFTER 的图表（时钟全部用模拟时间，远离真实的 `Instant::now()`）。
fn swapped() -> (Chart, Instant) {
    let mut c = Chart::from_json(SPEC).unwrap();
    c.set_animate_updates(true);
    let t0 = Instant::now();
    c.set_data(table(BEFORE));
    c.render(40, 6, &ChartState::default(), t0);
    let t1 = t0 + Duration::from_secs(60);
    c.set_data(table(AFTER));
    c.render(40, 6, &ChartState::default(), t1);
    (c, t1)
}

fn at(c: &mut Chart, t: Instant) -> String {
    c.render(40, 6, &ChartState::default(), t).to_plain()
}

#[test]
fn huge_or_infinite_animation_durations_and_delays_do_not_panic() {
    let cases = [
        r#""animate": {"enter": {"duration": 1e20}}"#,
        r#""animate": {"enter": {"duration": 1e300, "delay": 1e300}}"#,
        r#""animate": {"update": {"duration": 1e20}, "enter": {"delay": 1e308}}"#,
        r#""encode": {"x": "name", "y": "v", "enterDelay": "v", "enterDuration": "v"}"#,
    ];
    for extra in cases {
        let spec = format!(
            r#"{{"type": "interval", "encode": {{"x": "name", "y": "v"}}, {extra},
                "data": [{{"name": "a", "v": 1e300}}, {{"name": "b", "v": 1e20}}]}}"#
        );
        let mut c = Chart::from_json(&spec).unwrap();
        c.set_animate_updates(true);
        let t0 = Instant::now();
        c.animate_enter(t0);
        at(&mut c, t0);
        let _ = c.next_frame(t0);
        c.set_data(table(AFTER));
        let t1 = t0 + Duration::from_secs(1);
        at(&mut c, t1);
        let _ = c.next_frame(t1);
    }
}

#[test]
fn update_animation_runs_on_the_render_clock() {
    let (mut c, t1) = swapped();
    let mid = t1 + Duration::from_millis(200);
    at(&mut c, mid);
    assert!(
        c.next_frame(mid).is_some(),
        "动画应按 render 收到的时间推进"
    );
    let end = t1 + Duration::from_millis(500);
    at(&mut c, end);
    assert!(c.next_frame(end).is_none());
}

#[test]
fn bars_changing_rank_slide_by_half_rows() {
    let (mut c, t1) = swapped();
    let frames: Vec<String> = (1..10)
        .map(|k| at(&mut c, t1 + Duration::from_millis(k * 40)))
        .collect();
    assert!(
        frames.iter().any(|f| f.contains('▀') || f.contains('▄')),
        "跨行移动时应以半格画出中间位置：\n{}",
        frames.join("\n---\n")
    );
    let end = at(&mut c, t1 + Duration::from_secs(1));
    let first = end.lines().next().unwrap();
    assert!(first.starts_with('e'), "终点 e 排第一：\n{end}");
    assert!(
        !end.contains('▀') && !end.contains('▄'),
        "静止后回到整格：\n{end}"
    );
}

#[test]
fn category_labels_move_with_bars_and_never_share_a_row() {
    let (mut c, t1) = swapped();
    for k in 0..10 {
        let text = at(&mut c, t1 + Duration::from_millis(k * 40));
        let names: Vec<char> = text
            .lines()
            .filter_map(|l| l.chars().next().filter(|ch| ch.is_ascii_lowercase()))
            .collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "同一个类别名出现两次：\n{text}");
    }
    // 第一帧：名字还在原位（a 在第一行），没有先跳到终点。
    let start = at(&mut c, t1);
    assert!(start.starts_with('a'), "{start}");
}

#[test]
fn numeric_labels_count_from_old_to_new_value() {
    let (mut c, t1) = swapped();
    let mid = at(&mut c, t1 + Duration::from_millis(200));
    let numbers: Vec<f64> = mid
        .split(|ch: char| !ch.is_ascii_digit())
        .filter_map(|w| w.parse().ok())
        .collect();
    // a: 50 → 15，e: 10 → 55；中途应出现两者之间的值，而不是直接显示终值。
    assert!(
        numbers
            .iter()
            .any(|&n| n > 15.0 && n < 50.0 && n != 20.0 && n != 30.0 && n != 40.0),
        "{mid}"
    );
}

#[test]
fn update_arriving_mid_animation_continues_from_what_is_on_screen() {
    let (mut c, t1) = swapped();
    let mid = t1 + Duration::from_millis(120);
    let before = at(&mut c, mid);
    // 同样的数据再来一次（版本号变化，触发新动画）：此刻画面不应跳动。
    c.set_data(table(AFTER));
    let after = at(&mut c, mid);
    let bars = |s: &str| -> Vec<String> {
        s.lines()
            .map(|l| l.chars().filter(|ch| "█▀▄▉▊▋▌▍▎▏".contains(*ch)).collect())
            .collect()
    };
    assert_eq!(bars(&before), bars(&after), "\n{before}\n---\n{after}");
}

#[test]
fn removed_bars_shrink_out_instead_of_vanishing() {
    let mut c = Chart::from_json(SPEC).unwrap();
    c.set_animate_updates(true);
    let t0 = Instant::now();
    c.set_data(table(BEFORE));
    c.render(40, 6, &ChartState::default(), t0);
    let t1 = t0 + Duration::from_secs(60);
    c.set_data(table(&BEFORE[..4]));
    let rendered = at(&mut c, t1 + Duration::from_millis(100));
    let ends = at(&mut c, t1 + Duration::from_secs(1));
    let blocks = |s: &str| s.matches(|ch: char| "█▉▊▋▌▍▎▏".contains(ch)).count();
    assert!(
        blocks(&rendered) > blocks(&ends),
        "退场的条应逐渐缩短：\n{rendered}\n---\n{ends}"
    );
}

#[test]
fn tween_text_interpolates_only_the_number() {
    assert_eq!(tween_text("10.0%", "20.0%", 0.5).as_deref(), Some("15.0%"));
    assert_eq!(tween_text("5", "15.5", 0.5).as_deref(), Some("10.2"));
    assert_eq!(tween_text("12 MB", "30 MB", 0.5).as_deref(), Some("21 MB"));
    // 前后缀不同、多个数字、相同：不过渡。
    assert_eq!(tween_text("1.2k", "980", 0.5), None);
    assert_eq!(tween_text("2020-01", "2021-01", 0.5), None);
    assert_eq!(tween_text("7", "7", 0.5), None);
}

#[test]
fn background_prepared_update_plays_morph() {
    // 后台 prepare 的结果经 set_prepared 交回：与 set_data 一样播放 update 动画。
    let mut c = Chart::from_json(SPEC).unwrap();
    c.set_animate_updates(true);
    let t0 = Instant::now();
    c.set_data(table(BEFORE));
    c.render(30, 8, &ChartState::default(), t0);
    let mut spec = c.spec().clone();
    spec.obj_mut()
        .set("data", crate::Opt::Table(std::sync::Arc::new(table(AFTER))));
    let prepared = Chart::prepare_spec(&spec, c.registry()).unwrap();
    let t1 = t0 + Duration::from_secs(10);
    c.set_prepared(std::sync::Arc::new(prepared));
    c.render(30, 8, &ChartState::default(), t1);
    assert!(c.next_frame(t1).is_some());
}

fn enter_frames(spec: &str, w: u16, h: u16, times: &[u64]) -> Vec<crate::raster::Raster> {
    let mut c = Chart::from_json(spec).unwrap();
    let t0 = Instant::now();
    c.render(w, h, &ChartState::default(), t0);
    c.animate_enter(t0);
    times
        .iter()
        .map(|&ms| {
            c.render(w, h, &ChartState::default(), t0 + Duration::from_millis(ms))
                .clone()
        })
        .collect()
}

fn ink(r: &crate::raster::Raster) -> usize {
    (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| r.hit(x, y).is_some())
        .count()
}

const BARS: &str = r#"{"type": "interval",
  "data": [{"k": "a", "v": 3}, {"k": "b", "v": 5}, {"k": "c", "v": 4}],
  "encode": {"x": "k", "y": "v"}, "axis": false, "legend": false"#;

#[test]
fn stack_enter_shows_groups_one_after_another() {
    let spec = format!(
        r#"{BARS}, "transform": [{{"type": "stackEnter", "groupBy": "x", "duration": 900}}]}}"#
    );
    let frames = enter_frames(&spec, 30, 10, &[150, 450, 750, 2000]);
    let hit_cols = |r: &crate::raster::Raster| -> std::collections::BTreeSet<u32> {
        (0..r.height())
            .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
            .filter_map(|(x, y)| r.hit(x, y))
            .collect()
    };
    let counts: Vec<usize> = frames.iter().map(|r| hit_cols(r).len()).collect();
    assert_eq!(counts, vec![1, 2, 3, 3], "每 300ms 多一组");
}

#[test]
fn enter_delay_channel_delays_each_element() {
    let spec = format!(
        r#"{BARS}, "encode": {{"x": "k", "y": "v", "enterDelay": {{"expr": "i * 500"}}, "enterDuration": 100}},
           "scale": {{"enterDelay": {{"type": "identity"}}, "enterDuration": {{"type": "identity"}}}}}}"#
    );
    let frames = enter_frames(&spec, 30, 10, &[200, 700, 1300]);
    let ids = |r: &crate::raster::Raster| -> std::collections::BTreeSet<u32> {
        (0..r.height())
            .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
            .filter_map(|(x, y)| r.hit(x, y))
            .collect()
    };
    assert_eq!(ids(&frames[0]).len(), 1);
    assert_eq!(ids(&frames[1]).len(), 2);
    assert_eq!(ids(&frames[2]).len(), 3);
}

#[test]
fn scale_in_x_grows_columns_from_their_left_edge() {
    let spec = format!(
        r#"{BARS}, "animate": {{"enter": {{"type": "scaleInX", "duration": 1000, "easing": "linear"}}}}}}"#
    );
    let frames = enter_frames(&spec, 30, 10, &[300, 2000]);
    let width = |r: &crate::raster::Raster| -> usize {
        let y = r.height() - 1;
        (0..r.width()).filter(|&x| r.hit(x, y).is_some()).count()
    };
    assert!(width(&frames[0]) < width(&frames[1]), "列从左边向右展开");
    assert!(width(&frames[0]) > 0);
}

#[test]
fn zoom_in_grows_points_from_nothing() {
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 1, "s": 40}],
        "encode": {"x": "x", "y": "y", "size": "s"}, "scale": {"size": {"type": "identity"}},
        "axis": false, "animate": {"enter": {"type": "zoomIn", "duration": 1000, "easing": "linear"}}}"#;
    let frames = enter_frames(spec, 40, 20, &[100, 600, 2000]);
    let inks: Vec<usize> = frames.iter().map(ink).collect();
    assert!(inks[0] < inks[1] && inks[1] < inks[2], "{inks:?}");
}

#[test]
fn explicit_exit_types_run_in_reverse() {
    let spec = r#"{"type": "interval", "encode": {"x": "name", "y": "v"}, "axis": false, "legend": false,
        "animate": {"update": {"duration": 1000, "easing": "linear"}, "exit": {"type": "scaleOutY"}}}"#;
    let mut c = Chart::from_json(spec).unwrap();
    c.set_animate_updates(true);
    let t0 = Instant::now();
    c.set_data(table(BEFORE));
    c.render(40, 12, &ChartState::default(), t0);
    let t1 = t0 + Duration::from_secs(60);
    c.set_data(table(&BEFORE[..4]));
    let early = c
        .render(
            40,
            12,
            &ChartState::default(),
            t1 + Duration::from_millis(100),
        )
        .to_plain();
    let late = c
        .render(
            40,
            12,
            &ChartState::default(),
            t1 + Duration::from_millis(800),
        )
        .to_plain();
    let column = |s: &str| -> usize {
        s.lines()
            .filter(|l| l.chars().last().is_some_and(|c| "█▇▆▅▄▃▂▁".contains(c)))
            .count()
    };
    assert!(
        column(&early) > column(&late),
        "退场的柱向下压扁：\n{early}\n---\n{late}"
    );
}

#[test]
fn morphing_resamples_shapes_with_different_point_counts() {
    let square = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let out = resample(&square, 8);
    assert_eq!(out.len(), 8);
    // 均匀分布在周长上：每段 0.5。
    assert_eq!(out[1], (0.5, 0.0));
    assert_eq!(out[3], (1.0, 0.5));
    assert_eq!(resample(&[(2.0, 3.0)], 4), vec![(2.0, 3.0); 4]);
}

#[test]
fn easing_names_follow_g() {
    assert!((ease("linear", 0.3) - 0.3).abs() < 1e-6);
    for name in [
        "easeOutBounce",
        "ease-in-out",
        "ease",
        "steps(4)",
        "cubic-bezier(0.4, 0, 0.2, 1)",
        "easeInElastic",
        "out-in-sine",
        "spring-out",
    ] {
        assert!((ease(name, 1.0) - 1.0).abs() < 1e-6, "{name}");
        assert!(ease(name, 0.0).abs() < 1e-6, "{name}");
    }
    assert_eq!(ease("steps(4)", 0.3), 0.25);
    // G 的 ease-in 是 cubic-bezier(0.42, 0, 1, 1)（不是 t³）；ease-out 是它的翻转。
    assert!((ease("ease-in", 0.5) - 0.3153).abs() < 1e-3);
    assert!((ease("ease-out", 0.5) - 0.6847).abs() < 1e-3);
    assert!((ease("in-out-cubic", 0.25) - 0.0625).abs() < 1e-6);
    // G 表里没有的名字（d3 名、拼错的前缀）按 linear。
    for name in ["cubicInOut", "easing-out-bounce", "sinOut", "wobble"] {
        assert!((ease(name, 0.3) - 0.3).abs() < 1e-6, "{name}");
    }
    assert!(ease(DEFAULT_EASING, 0.25) < 0.1);
}

#[test]
fn wave_in_sweeps_every_sector_from_its_own_start() {
    let spec = r#"{"type": "interval", "coordinate": {"type": "theta"},
        "data": [{"k": "a", "v": 1}, {"k": "b", "v": 1}],
        "transform": [{"type": "stackY"}], "encode": {"y": "v", "color": "k"}, "legend": false,
        "animate": {"enter": {"type": "waveIn", "duration": 1000, "easing": "linear"}}}"#;
    let mut c = Chart::from_json(spec).unwrap();
    let t0 = Instant::now();
    c.render(40, 20, &ChartState::default(), t0);
    c.animate_enter(t0);
    let r = c
        .render(
            40,
            20,
            &ChartState::default(),
            t0 + Duration::from_millis(300),
        )
        .clone();
    let ids: std::collections::BTreeSet<u32> = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter_map(|(x, y)| r.hit(x, y))
        .collect();
    assert_eq!(ids.len(), 2, "两个扇形同时展开");
}

#[test]
fn grow_in_x_reveals_a_line_from_the_left() {
    let spec = r#"{"type": "line", "data": [{"x": 0, "y": 1}, {"x": 1, "y": 3}, {"x": 2, "y": 2}, {"x": 3, "y": 4}],
        "encode": {"x": "x", "y": "y"}, "axis": false,
        "animate": {"enter": {"type": "growInX", "duration": 1000, "easing": "linear"}}}"#;
    let frames = enter_frames(spec, 40, 10, &[400, 2000]);
    let rightmost = |r: &crate::raster::Raster| -> u16 {
        (0..r.width())
            .filter(|&x| (0..r.height()).any(|y| r.hit(x, y).is_some()))
            .max()
            .unwrap_or(0)
    };
    assert!(rightmost(&frames[0]) < rightmost(&frames[1]) * 2 / 3);
}
