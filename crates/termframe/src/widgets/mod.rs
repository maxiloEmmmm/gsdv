//! 交互组件：pane 网格、点击区域、原生文本选择、分隔条拖拽、菜单、表单、文本编辑等。
//!
//! 组件只负责状态、绘制与输入路由；动作类型由应用以泛型提供，组件不理解业务含义。

pub mod dialog;
pub mod grid;
pub mod menu;
pub mod textarea;

use crate::geom::Rect;
use crossterm::event::{
    Event, KeyCode, KeyEventKind, KeyModifiers, ModifierKeyCode, MouseEventKind,
};

pub use dialog::{Confirm, DialogEvent, Form, FormField, LayerStack};
pub use grid::{GridLayout, GridMetrics};
pub use menu::{Menu, MenuEntry, MenuKey, MenuTheme};
pub use textarea::{TextArea, TextEvent, TextInput};

/// 一个可点击区域，左右键分别绑定动作。
#[derive(Debug, Clone, PartialEq)]
pub struct HitRegion<A> {
    /// 区域。
    pub rect: Rect,
    /// 左键动作。
    pub left: Option<A>,
    /// 右键动作。
    pub right: Option<A>,
}

impl<A> HitRegion<A> {
    /// 只有左键动作的区域。
    pub fn left(rect: Rect, action: A) -> Self {
        Self {
            rect,
            left: Some(action),
            right: None,
        }
    }
}

/// 在点击区域列表里命中查找；后加入的区域在上层，优先命中。
pub trait HitRegions<A> {
    /// 返回命中位置最上层、且 `pick` 返回 `Some` 的结果。
    fn find_at<T>(&self, x: u16, y: u16, pick: impl FnMut(&HitRegion<A>) -> Option<T>)
    -> Option<T>;

    /// 命中位置最上层区域的左键动作。
    fn left_at(&self, x: u16, y: u16) -> Option<&A>;

    /// 命中位置最上层区域的右键动作。
    fn right_at(&self, x: u16, y: u16) -> Option<&A>;
}

impl<A> HitRegions<A> for [HitRegion<A>] {
    fn find_at<T>(
        &self,
        x: u16,
        y: u16,
        pick: impl FnMut(&HitRegion<A>) -> Option<T>,
    ) -> Option<T> {
        self.iter()
            .rev()
            .filter(|region| region.rect.contains(x, y))
            .find_map(pick)
    }

    fn left_at(&self, x: u16, y: u16) -> Option<&A> {
        self.iter()
            .rev()
            .filter(|region| region.rect.contains(x, y))
            .find_map(|region| region.left.as_ref())
    }

    fn right_at(&self, x: u16, y: u16) -> Option<&A> {
        self.iter()
            .rev()
            .filter(|region| region.rect.contains(x, y))
            .find_map(|region| region.right.as_ref())
    }
}

/// 宿主终端原生文本选择期间暂停画面提交的状态机。
///
/// 开启鼠标捕获后，用户按住 Shift 拖动才能使用终端自己的选择；
/// 此时继续输出会让终端撤销选区，所以按住 Shift 期间（以及松开后直到下一次其他输入）冻结输出。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NativeSelection {
    /// 正常提交画面。
    #[default]
    Inactive,
    /// Shift 仍按住；值表示期间是否输入过其他按键（组合键而非选择）。
    Holding {
        /// 期间是否按过其他键。
        key_used: bool,
    },
    /// A wheel event reached the application while Shift is held, e.g. scrolling picker columns.
    Scrolling,
    /// Shift 已松开，保留原生选区直到下一次应用输入。
    Latched,
}

impl NativeSelection {
    /// 是否应暂停画面提交。
    pub fn freezes_output(self) -> bool {
        matches!(self, Self::Holding { .. } | Self::Latched)
    }

    /// 观察一个输入事件并更新状态；返回是否需要补绘一帧（冻结结束）。
    pub fn observe(&mut self, event: &Event) -> bool {
        let shift = matches!(
            event,
            Event::Key(key) if is_shift_key(key.code)
        );
        let mut redraw = false;
        // 松开 Shift 的事件会丢：按着 Shift 切走窗口，松开就报给了别的窗口。焦点变化，或者来了一个
        // 不带 Shift 的键鼠事件，都说明它早松开了；不结束的话画面一直冻结到下次按 Shift。
        let released = match event {
            Event::Key(key) => !shift && !key.modifiers.contains(KeyModifiers::SHIFT),
            Event::Mouse(mouse) => !mouse.modifiers.contains(KeyModifiers::SHIFT),
            Event::FocusLost | Event::FocusGained => true,
            Event::Paste(_) | Event::Resize(..) => false,
        };
        if matches!(self, Self::Holding { .. } | Self::Scrolling) && released {
            redraw = self.freezes_output();
            *self = Self::Inactive;
        }
        if *self == Self::Latched && !shift {
            // 普通输入会让宿主终端撤销选区，此时一次性提交最新画面。
            *self = Self::Inactive;
            redraw = true;
        }
        match event {
            Event::Key(key) if shift => match key.kind {
                KeyEventKind::Press => *self = Self::Holding { key_used: false },
                KeyEventKind::Repeat => {}
                KeyEventKind::Release => {
                    // 只有按着期间没别的输入才可能有原生选区；用于组合键时松开即可补绘。
                    let selecting = matches!(self, Self::Holding { key_used: false });
                    redraw |= matches!(self, Self::Holding { key_used: true } | Self::Scrolling);
                    *self = if selecting {
                        Self::Latched
                    } else {
                        Self::Inactive
                    };
                }
            },
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if let Self::Holding { key_used } = self {
                    *key_used = true;
                }
            }
            Event::Mouse(mouse)
                if matches!(self, Self::Holding { .. })
                    && matches!(
                        mouse.kind,
                        MouseEventKind::ScrollUp
                            | MouseEventKind::ScrollDown
                            | MouseEventKind::ScrollLeft
                            | MouseEventKind::ScrollRight
                    ) =>
            {
                *self = Self::Scrolling;
                redraw = true;
            }
            _ => {}
        }
        redraw
    }
}

/// 是否是 Shift 修饰键本身（需要键盘增强协议才会上报）。
pub fn is_shift_key(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::Modifier(ModifierKeyCode::LeftShift | ModifierKeyCode::RightShift)
    )
}

/// 分隔条拖拽：记录目标与上次位置，把鼠标移动换算成格子增量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitterDrag<T> {
    /// 拖拽对象（由应用定义）。
    pub target: T,
    /// 是否水平拖动（列分隔条按 x，行分隔条按 y）。
    pub horizontal: bool,
    last: u16,
}

impl<T> SplitterDrag<T> {
    /// 在鼠标按下位置开始拖拽。
    pub fn start(target: T, horizontal: bool, column: u16, row: u16) -> Self {
        Self {
            target,
            horizontal,
            last: if horizontal { column } else { row },
        }
    }

    /// 鼠标移动到新位置，返回相对上次的格子增量。
    pub fn delta(&mut self, column: u16, row: u16) -> i16 {
        let position = if self.horizontal { column } else { row };
        let delta = i32::from(position) - i32::from(self.last);
        self.last = position;
        delta.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }
}

#[cfg(test)]
#[path = "widgets_test.rs"]
mod tests;
