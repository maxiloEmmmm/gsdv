use super::*;

#[test]
fn field_line_detection() {
    assert!(is_field_line("Phase: 3 of 5"));
    assert!(is_field_line("**Last activity:** today"));
    assert!(is_field_line("状态：进行中"));
    assert!(is_field_line("Status:"));
    assert!(!is_field_line("see https://example.com for details"));
    assert!(!is_field_line("Tail latency dropped in every region: big"));
    assert!(!is_field_line("10:30 meeting"));
    assert!(!is_field_line("plain sentence"));
}

/// 任务标记是单格宽字形加一个空格（共 2 列）。
#[test]
fn task_marker_is_two_cells() {
    assert_eq!(task_marker(true), "☑ ");
    assert_eq!(task_marker(false), "☐ ");
    assert!(
        [task_marker(true), task_marker(false)]
            .iter()
            .all(|marker| marker.chars().count() == 2)
    );
}
