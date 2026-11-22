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
