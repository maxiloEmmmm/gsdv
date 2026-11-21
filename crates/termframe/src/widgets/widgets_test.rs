use super::*;
use crossterm::event::{KeyEvent, KeyEventState, KeyModifiers};

/// 验证命中查找上层优先、左右键分别查找。
#[test]
fn hit_regions_prefer_topmost() {
    let regions = vec![
        HitRegion::left(Rect::new(0, 0, 10, 2), "base"),
        HitRegion {
            rect: Rect::new(2, 0, 3, 1),
            left: Some("button"),
            right: Some("menu"),
        },
    ];
    assert_eq!(regions.left_at(3, 0), Some(&"button"));
    assert_eq!(regions.right_at(3, 0), Some(&"menu"));
    assert_eq!(regions.left_at(3, 1), Some(&"base"));
    assert_eq!(regions.right_at(8, 1), None);
    assert_eq!(
        regions.find_at(3, 0, |region| region.left.filter(|a| *a == "base")),
        Some("base")
    );
}

fn shift(kind: KeyEventKind) -> Event {
    Event::Key(KeyEvent {
        code: KeyCode::Modifier(ModifierKeyCode::LeftShift),
        modifiers: KeyModifiers::SHIFT,
        kind,
        state: KeyEventState::NONE,
    })
}

/// 验证原生选择状态机：纯 Shift 选择保持冻结到下一次输入；组合键松开即恢复。
#[test]
fn native_selection_freezes_until_next_input() {
    let mut selection = NativeSelection::default();
    assert!(!selection.observe(&shift(KeyEventKind::Press)));
    assert!(selection.freezes_output());
    assert!(!selection.observe(&shift(KeyEventKind::Release)));
    assert_eq!(selection, NativeSelection::Latched);
    // 任意非 Shift 输入结束冻结并要求补绘。
    assert!(selection.observe(&Event::FocusGained));
    assert!(!selection.freezes_output());

    selection.observe(&shift(KeyEventKind::Press));
    selection.observe(&Event::Key(KeyEvent::new(
        KeyCode::Char('A'),
        KeyModifiers::SHIFT,
    )));
    assert!(
        selection.observe(&shift(KeyEventKind::Release)),
        "combo release redraws"
    );
    assert_eq!(selection, NativeSelection::Inactive);
}

/// 验证分隔条拖拽增量按轴计算。
#[test]
fn splitter_drag_reports_axis_delta() {
    let mut drag = SplitterDrag::start("cols", true, 10, 5);
    assert_eq!(drag.delta(13, 9), 3);
    assert_eq!(drag.delta(11, 0), -2);
    let mut rows = SplitterDrag::start("rows", false, 10, 5);
    assert_eq!(rows.delta(0, 8), 3);
}
