//! 键盘模式徽标：可交互控件（图表、图示）右上角的小徽标，按下它进入 / 退出控件的键盘模式（取得 / 让出 egui
//! 焦点）。点 / 拖控件本身不改焦点，键盘留给宿主原来的输入目标（终端、编辑区）。
//!
//! 一帧两步：分配控件后调 [`update`]（徽标的点击、Esc 退出、焦点锁），画完内容后调 [`paint`]（徽标在内容之上）。
//! 分配控件之前用 [`focus_before`] 记下焦点：按下徽标那一帧 egui 已因"点在别处"让出控件的焦点。
//!
//! ```ignore
//! let before = keys_badge::focus_before(ui);
//! let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
//! let mode = keys_badge::update(ui, &response, before == Some(response.id), &LABELS, filter);
//! // ……画内容、按 `response.has_focus()` 读按键、`mode.escaped` 时清掉键盘状态……
//! if let Some(r) = mode.badge { keys_badge::paint(ui.painter(), r, response.has_focus(), &LABELS); }
//! ```

use egui::{Color32, EventFilter, FontId, Id, Key, Modifiers, Painter, Rect, Response, Sense, Ui};

/// 徽标的强调色（设计主色 `#2563EB`）。
const ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
/// 没进入键盘模式时徽标的浅底（`#DBEAFE`）。
const ACCENT_SOFT: Color32 = Color32::from_rgb(0xDB, 0xEA, 0xFE);
/// 徽标字号（逻辑点）。
const FONT_SIZE: f32 = 11.0;
/// 徽标高度（逻辑点）。
const HEIGHT: f32 = 18.0;
/// 文字左右内边距之和（逻辑点）。
const PAD_X: f32 = 12.0;
/// 徽标离控件右上角的距离（逻辑点）。
const INSET: f32 = 6.0;
/// 控件至少比徽标宽这么多才显示徽标（逻辑点）。
const MIN_FREE_WIDTH: f32 = 24.0;
/// 控件至少这么高才显示徽标（逻辑点）。
const MIN_HEIGHT: f32 = 28.0;

/// 一帧的键盘模式结果（[`update`] 返回）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyMode {
    /// 徽标框（不显示时 `None`）：画完内容后交给 [`paint`]。
    pub badge: Option<Rect>,
    /// 这一帧 Esc 退出了键盘模式（按键已被吃掉，后面画的控件看不到）：宿主据此清掉控件的键盘状态。
    pub escaped: bool,
}

/// 分配控件之前的 egui 焦点（传给 [`update`] 的 `was_focused` 用）。
///
/// 适用场景：每帧分配控件前调用一次。示例：没有控件有焦点 -> `None`。
pub fn focus_before(ui: &Ui) -> Option<Id> {
    ui.memory(|m| m.focused())
}

/// 键盘模式的一帧：单击徽标（指针在控件上或控件有焦点时显示）取得 / 让出焦点；有焦点时 Esc 被吃掉并让出焦点；
/// 有焦点时按 `lock` 锁住方向键 / Esc / Tab，egui 不再拿它们切换焦点。`was_focused` 是分配控件之前控件是否有
/// 焦点，`labels` 是 `[没进入, 进入后]` 的徽标文字。
///
/// 为什么 Esc 在这里处理：egui 默认在帧开始就因 Esc 清掉焦点，宿主在这一帧已看不出 Esc 是给控件的，会把它当作
/// 自己的 Esc（终端发给 Agent、modal 关闭）；焦点锁含 Esc 时 Esc 那一帧焦点还在控件上，这里吃掉它再让出。
///
/// 示例：指针在控件上、单击徽标 -> 控件取得焦点；有焦点时按 Esc -> `KeyMode { escaped: true, .. }` 且让出焦点。
pub fn update(
    ui: &Ui,
    response: &Response,
    was_focused: bool,
    labels: &[&str; 2],
    lock: EventFilter,
) -> KeyMode {
    let badge = badge(ui, response, was_focused, labels);
    let escaped =
        response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if escaped {
        response.surrender_focus();
    }
    if response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, lock));
    }
    KeyMode { badge, escaped }
}

/// 徽标框与点击：徽标是控件之上的独立区域（只感知点击、不可聚焦），按在它上面不算按在控件上；单击它进入 / 退出
/// 键盘模式（按下前不在键盘模式就进入，否则退出）。
///
/// 示例：控件 300×200、指针在上面、没进入 -> 右上角 `keys` 框，单击它 -> 控件取得焦点；控件宽 40 -> `None`。
fn badge(ui: &Ui, response: &Response, was_focused: bool, labels: &[&str; 2]) -> Option<Rect> {
    let focused = response.has_focus() || was_focused;
    if !(focused || response.contains_pointer()) {
        return None;
    }
    let text = labels[usize::from(focused)];
    let w = ui
        .painter()
        .layout_no_wrap(
            text.to_string(),
            FontId::proportional(FONT_SIZE),
            Color32::BLACK,
        )
        .size()
        .x
        + PAD_X;
    let rect = response.rect;
    if rect.width() < w + MIN_FREE_WIDTH || rect.height() < MIN_HEIGHT {
        return None;
    }
    let r = Rect::from_min_size(
        egui::pos2(rect.max.x - INSET - w, rect.min.y + INSET),
        egui::vec2(w, HEIGHT),
    );
    let b = ui.interact(r, response.id.with("keys-badge"), Sense::CLICK);
    // 按下时按"按下前是否在键盘模式"定下要进还是要出，单击成立（松开）时执行。
    // 为什么不在按下时执行：egui 默认在单击那帧让"点在别处"的控件让出焦点，指针在徽标上时图不算被悬停，按下时
    // 取得的焦点会在松开那帧被清掉；记下意图而不是在松开时再看焦点，宿主改成"按下即让出"时也不会把退出做成进入。
    if b.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
        ui.data_mut(|d| d.insert_temp(b.id, !was_focused));
    }
    // 意图留在记忆里（下一次按下覆盖）：egui 多 pass 时同一单击会被处理两次，两次都按同一意图执行。
    if b.clicked() {
        let enter = ui
            .data(|d| d.get_temp::<bool>(b.id))
            .unwrap_or(!was_focused);
        if enter {
            response.request_focus();
        } else {
            response.surrender_focus();
        }
    }
    Some(r)
}

/// 画徽标：没进入时浅底强调色字，进入后强调色底白字。
///
/// 适用场景：控件内容画完之后（徽标在最上层）。示例：`paint(p, r, true, &LABELS)` -> 蓝底 "keys · Esc"。
pub fn paint(painter: &Painter, rect: Rect, focused: bool, labels: &[&str; 2]) {
    let (fg, bg) = if focused {
        (Color32::WHITE, ACCENT)
    } else {
        (ACCENT, ACCENT_SOFT)
    };
    painter.rect_filled(rect, 4.0, bg);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        labels[usize::from(focused)],
        FontId::proportional(FONT_SIZE),
        fg,
    );
}
