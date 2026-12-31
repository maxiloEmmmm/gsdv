use super::*;
use crate::style::Style;
use crossterm::event::{KeyEvent, KeyEventState, KeyModifiers};

/// 验证命中查找上层优先、左右键分别查找。
#[test]
fn hit_regions_prefer_topmost() {
    let regions = [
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

/// 松开 Shift 的事件丢了（按着它切走窗口）：焦点变化或不带 Shift 的键鼠事件结束冻结。
#[test]
fn native_selection_ends_when_the_shift_release_is_lost() {
    let mut selection = NativeSelection::default();
    let key = |modifiers| Event::Key(KeyEvent::new(KeyCode::Char('a'), modifiers));
    for ending in [Event::FocusLost, key(KeyModifiers::NONE)] {
        selection.observe(&shift(KeyEventKind::Press));
        assert!(selection.freezes_output());
        assert!(selection.observe(&ending), "redraws the frozen screen");
        assert_eq!(selection, NativeSelection::Inactive);
        // 迟到的松开不会再冻结一次。
        assert!(!selection.observe(&shift(KeyEventKind::Release)));
        assert!(!selection.freezes_output());
    }
    selection.observe(&shift(KeyEventKind::Press));
    assert!(!selection.observe(&key(KeyModifiers::SHIFT)));
    assert!(selection.freezes_output(), "a combo keeps Shift held");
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

/// 测试菜单项：分隔线、叶子、二级菜单。
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Leaf(&'static str),
    Separator,
    Sub(&'static str, Vec<Item>),
}

impl MenuEntry for Item {
    fn label(&self) -> &str {
        match self {
            Item::Leaf(label) | Item::Sub(label, _) => label,
            Item::Separator => "",
        }
    }
    fn is_separator(&self) -> bool {
        matches!(self, Item::Separator)
    }
    fn submenu(&self) -> Option<Vec<Item>> {
        match self {
            Item::Sub(_, items) => Some(items.clone()),
            _ => None,
        }
    }
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// 验证菜单导航跳过分隔线、二级菜单左右展开、逐级关闭与点击激活。
#[test]
fn menu_navigation_submenu_and_close() {
    let items = vec![
        Item::Separator,
        Item::Leaf("Open"),
        Item::Separator,
        Item::Sub("More", vec![Item::Leaf("Deep")]),
    ];
    let menu = Menu::new(70, 2, items);
    assert_eq!(menu.selected, 1);
    let MenuKey::Open(menu) = menu.handle_key(&press(KeyCode::Down), (80, 24)) else {
        panic!()
    };
    assert_eq!(menu.selected, 3, "skips separator");
    // 右侧放不下（70 + 宽度 > 80），子菜单开在左侧。
    let MenuKey::Open(child) = menu.handle_key(&press(KeyCode::Right), (80, 24)) else {
        panic!()
    };
    assert!(child.x < 70, "{}", child.x);
    assert_eq!(child.y, 2 + 1 + 3);
    let MenuKey::Closed(Some(parent)) = child.clone().handle_key(&press(KeyCode::Left), (80, 24))
    else {
        panic!()
    };
    assert_eq!(parent.selected, 3);
    let MenuKey::Activated(item) = child.handle_key(&press(KeyCode::Enter), (80, 24)) else {
        panic!()
    };
    assert_eq!(item, Item::Leaf("Deep"));
    // 点击第二项（Open）激活；点到外面关闭。
    let menu = Menu::new(0, 0, vec![Item::Separator, Item::Leaf("Open")]);
    assert!(matches!(
        menu.clone().handle_click(1, 2, (80, 24)),
        MenuKey::Activated(Item::Leaf("Open"))
    ));
    assert!(matches!(
        menu.handle_click(50, 20, (80, 24)),
        MenuKey::Closed(None)
    ));
}

/// 验证菜单滚动保持选中项可见。
#[test]
fn menu_scrolls_to_keep_selection_visible() {
    let items = (0..30).map(|_| Item::Leaf("x")).collect::<Vec<_>>();
    let mut menu = Menu::new(0, 0, items);
    for _ in 0..10 {
        menu.move_selection(true, 10);
    }
    assert_eq!(menu.selected, 10);
    assert!(menu.visible_range(10).contains(&10));
    menu.move_selection(false, 10);
    menu.move_selection(true, 10);
    assert_eq!(menu.visible_range(10), 5..11);
}

/// 验证表单键盘编辑、字段切换、单选循环、提交/取消与点击按钮。
#[test]
fn form_editing_and_buttons() {
    let mut form = Form {
        title: "New".into(),
        fields: vec![
            FormField::Text {
                label: "Path".into(),
                value: "a".into(),
            },
            FormField::Choice {
                label: "Kind".into(),
                options: vec!["x".into(), "y".into()],
                selected: 0,
            },
        ],
        active: 0,
        submit: 7_u8,
        second_submit: None,
        error: None,
    };
    assert_eq!(
        form.handle_key(&press(KeyCode::Char('b'))),
        DialogEvent::None
    );
    form.handle_key(&press(KeyCode::Backspace));
    form.handle_key(&press(KeyCode::Char('c')));
    assert_eq!(form.text("Path"), Some("ac"));
    form.handle_key(&press(KeyCode::Tab));
    form.handle_key(&press(KeyCode::Right));
    assert_eq!(form.choice("Kind"), Some("y"));
    form.handle_key(&press(KeyCode::Right));
    assert_eq!(form.choice("Kind"), Some("x"), "wraps");
    assert_eq!(form.handle_key(&press(KeyCode::Enter)), DialogEvent::Submit);
    assert_eq!(form.handle_key(&press(KeyCode::Esc)), DialogEvent::Cancel);
    let rect = form.rect((100, 30));
    assert_eq!(
        form.handle_click(rect.x + 3, rect.bottom() - 2, (100, 30)),
        DialogEvent::Submit
    );
    assert_eq!(
        form.handle_click(rect.x + 15, rect.bottom() - 2, (100, 30)),
        DialogEvent::Cancel
    );
    let mut lines = vec![crate::frame::Line::default(); 30];
    form.draw(&mut lines, (100, 30), dialog::DIALOG_STYLE);
    assert!(
        lines[usize::from(rect.y)].overlays[0]
            .text
            .contains("┌ New")
    );
    // A second submit button sits between the two and moves Cancel to the right.
    form.second_submit = Some("[批量提交]".into());
    for (x, event) in [
        (3, DialogEvent::Submit),
        (15, DialogEvent::SecondSubmit),
        (27, DialogEvent::Cancel),
    ] {
        let clicked = form.handle_click(rect.x + x, rect.bottom() - 2, (100, 30));
        assert_eq!(clicked, event, "{x}");
    }
}

/// 验证确认框按键与点击。
#[test]
fn confirm_keys_and_clicks() {
    let confirm = Confirm::new("Delete it?", "delete");
    assert_eq!(
        confirm.handle_key(&press(KeyCode::Char('y'))),
        DialogEvent::Submit
    );
    assert_eq!(
        confirm.handle_key(&press(KeyCode::Esc)),
        DialogEvent::Cancel
    );
    let rect = confirm.rect((80, 24));
    assert_eq!(
        confirm.handle_click(rect.x + 3, rect.y + 3, (80, 24)),
        DialogEvent::Submit
    );
    assert_eq!(
        confirm.handle_click(rect.x + 20, rect.y + 3, (80, 24)),
        DialogEvent::Cancel
    );
    let mut stack = LayerStack::default();
    stack.push(confirm);
    assert!(stack.top().is_some());
    stack.pop();
    assert!(stack.is_empty());
}

/// 验证多行编辑：宽字符左右移动、上下保持首选列、Home/End、删除与插入。
#[test]
fn textarea_editing_with_wide_chars() {
    let mut area = TextArea::new("中文abc\nxy\n0123456");
    area.handle_key(&press(KeyCode::Right));
    assert_eq!(area.cursor, "中".len());
    area.handle_key(&press(KeyCode::End));
    assert_eq!(area.cursor_line_column(), (0, 7));
    area.handle_key(&press(KeyCode::Down));
    assert_eq!(area.cursor_line_column(), (1, 2), "clamped to short line");
    area.handle_key(&press(KeyCode::Down));
    assert_eq!(
        area.cursor_line_column(),
        (2, 7),
        "preferred column restored"
    );
    area.handle_key(&press(KeyCode::Home));
    area.handle_key(&press(KeyCode::Char('>')));
    area.handle_key(&press(KeyCode::Backspace));
    area.handle_key(&press(KeyCode::Delete));
    assert_eq!(area.text, "中文abc\nxy\n123456");
    area.insert_str("p\nq");
    assert_eq!(area.text, "中文abc\nxy\np\nq123456");
    assert_eq!(area.handle_key(&press(KeyCode::Esc)), TextEvent::Escape);
    let mut lines = vec![crate::frame::Line::default(); 3];
    let cursor = area.draw(
        &mut lines,
        Rect::new(0, 0, 10, 3),
        Style::new(),
        Style::new().reverse(),
    );
    assert_eq!(
        cursor,
        Some((1, 2)),
        "viewport follows cursor to the last rows"
    );
}

/// 验证单行输入忽略换行与上下键。
#[test]
fn text_input_is_single_line() {
    let mut input = TextInput::new("ab");
    input.paste("c\nd");
    assert_eq!(input.value(), "abc d");
    assert_eq!(input.handle_key(&press(KeyCode::Enter)), TextEvent::Ignored);
    input.handle_key(&press(KeyCode::Backspace));
    assert_eq!(input.value(), "abc ");
}
