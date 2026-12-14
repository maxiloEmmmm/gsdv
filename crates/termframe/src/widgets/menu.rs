//! 层级右键菜单：跳过分隔线的键盘导航、滚动、二级菜单、鼠标点击与绘制。
//!
//! 菜单项类型由应用提供（实现 [`MenuEntry`]），菜单只负责交互，不理解动作含义。

use crate::frame::{Line, styled_text};
use crate::style::{Rgb, Style};
use crate::text::{clip_text_to, display_width};
use crossterm::event::{KeyCode, KeyEvent};
use std::ops::Range;

/// 菜单项。
pub trait MenuEntry: Clone {
    /// 显示文字。
    fn label(&self) -> &str;
    /// 是否为不可选的分隔线。
    fn is_separator(&self) -> bool;
    /// Whether the entry is shown dimmed and cannot be selected or activated.
    ///
    /// Example: "Copy session ID (after chat)" before the Agent reported a session -> true.
    fn is_disabled(&self) -> bool {
        false
    }
    /// 二级菜单（若有）。
    fn submenu(&self) -> Option<Vec<Self>>;
}

/// 菜单配色。
#[derive(Debug, Clone, Copy)]
pub struct MenuTheme {
    /// 边框。
    pub border: Style,
    /// 分隔线。
    pub separator: Style,
    /// 普通项。
    pub item: Style,
    /// Disabled entry (dimmed, never selected).
    pub disabled: Style,
    /// 当前层选中项。
    pub selected_active: Style,
    /// 父层选中项。
    pub selected_inactive: Style,
}

impl Default for MenuTheme {
    fn default() -> Self {
        let bg = Rgb(15, 23, 42);
        Self {
            border: Style::new().fg(Rgb(100, 116, 139)).bg(bg),
            separator: Style::new().fg(Rgb(71, 85, 105)).bg(bg),
            item: Style::new().fg(Rgb(203, 213, 225)).bg(bg),
            disabled: Style::new().fg(Rgb(100, 116, 139)).bg(bg),
            selected_active: Style::new()
                .fg(Rgb(255, 255, 255))
                .bg(Rgb(37, 99, 235))
                .bold(),
            selected_inactive: Style::new()
                .fg(Rgb(226, 232, 240))
                .bg(Rgb(51, 65, 85))
                .bold(),
        }
    }
}

/// 一层菜单（带父链）。
#[derive(Debug, Clone)]
pub struct Menu<I> {
    /// 左上角列。
    pub x: u16,
    /// 左上角行。
    pub y: u16,
    /// 菜单项。
    pub items: Vec<I>,
    /// 选中项下标。
    pub selected: usize,
    /// 第一个可见项下标。
    pub scroll: usize,
    /// 父菜单。
    pub parent: Option<Box<Menu<I>>>,
}

/// 激活菜单项的结果。
#[derive(Debug, Clone)]
pub enum MenuActivation<I> {
    /// 选中了叶子项，菜单关闭。
    Item(I),
    /// 打开了二级菜单（新的当前层）。
    Submenu(Menu<I>),
    /// 没有可激活的项，菜单保持不变。
    Unchanged(Menu<I>),
}

/// 按键处理结果。
#[derive(Debug, Clone)]
pub enum MenuKey<I> {
    /// 菜单仍打开（可能已移动选择或打开子菜单）。
    Open(Menu<I>),
    /// 关闭一层后剩下的菜单；`None` 表示全部关闭。
    Closed(Option<Menu<I>>),
    /// 激活了叶子项，菜单关闭。
    Activated(I),
}

impl<I: MenuEntry> Menu<I> {
    /// 在 `(x, y)` 打开菜单并选中第一个可选项。
    pub fn new(x: u16, y: u16, items: Vec<I>) -> Self {
        let selected = items.iter().position(selectable).unwrap_or(0);
        Self {
            x,
            y,
            items,
            selected,
            scroll: 0,
            parent: None,
        }
    }

    /// 菜单宽度：最长标签 + 5，最多 42。
    pub fn width(&self) -> u16 {
        width_for(&self.items)
    }

    /// 当前可见的项区间（屏幕高度决定最多显示多少项）。
    pub fn visible_range(&self, screen_height: u16) -> Range<usize> {
        let count = usize::from(screen_height.saturating_sub(4).max(1));
        self.scroll..(self.scroll + count).min(self.items.len())
    }

    /// 循环移动选择，跳过分隔线，并保持选中项可见。
    pub fn move_selection(&mut self, forward: bool, screen_height: u16) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        for _ in 0..len {
            self.selected = if forward {
                (self.selected + 1) % len
            } else {
                (self.selected + len - 1) % len
            };
            if selectable(&self.items[self.selected]) {
                break;
            }
        }
        let visible = usize::from(screen_height.saturating_sub(4).max(1));
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
    }

    /// 关闭当前层，返回父菜单。
    pub fn close_level(mut self) -> Option<Self> {
        self.parent.take().map(|parent| *parent)
    }

    /// 激活选中项：叶子项返回给应用；二级菜单在右侧（放不下则左侧）展开。
    pub fn activate(self, screen_width: u16) -> MenuActivation<I> {
        let Some(item) = self.items.get(self.selected).cloned() else {
            return MenuActivation::Unchanged(self);
        };
        if !selectable(&item) {
            return MenuActivation::Unchanged(self);
        }
        let Some(children) = item.submenu() else {
            return MenuActivation::Item(item);
        };
        let child_width = width_for(&children);
        let row = self.y.saturating_add(1).saturating_add(
            u16::try_from(self.selected.saturating_sub(self.scroll)).unwrap_or(u16::MAX),
        );
        let right = self.x.saturating_add(self.width().saturating_sub(1));
        let x = if right.saturating_add(child_width) <= screen_width {
            right
        } else {
            self.x.saturating_sub(child_width.saturating_sub(1))
        };
        let mut child = Menu::new(x, row, children);
        child.parent = Some(Box::new(self));
        MenuActivation::Submenu(child)
    }

    /// 键盘：Esc/Left 关闭一层，Up/Down 移动，Right/Enter 激活。
    pub fn handle_key(mut self, key: &KeyEvent, (width, height): (u16, u16)) -> MenuKey<I> {
        match key.code {
            KeyCode::Esc | KeyCode::Left => MenuKey::Closed(self.close_level()),
            KeyCode::Up => {
                self.move_selection(false, height);
                MenuKey::Open(self)
            }
            KeyCode::Down => {
                self.move_selection(true, height);
                MenuKey::Open(self)
            }
            KeyCode::Right | KeyCode::Enter => match self.activate(width) {
                MenuActivation::Item(item) => MenuKey::Activated(item),
                MenuActivation::Submenu(menu) | MenuActivation::Unchanged(menu) => {
                    MenuKey::Open(menu)
                }
            },
            _ => MenuKey::Open(self),
        }
    }

    /// 左键点击：点中可见项则激活，点到菜单外（含右侧同一行）则全部关闭。
    pub fn handle_click(
        mut self,
        column: u16,
        row: u16,
        (width, height): (u16, u16),
    ) -> MenuKey<I> {
        let visible = self.visible_range(height);
        let inside = column >= self.x && column < self.x.saturating_add(self.width());
        if inside && row > self.y && usize::from(row - self.y - 1) < visible.len() {
            self.selected = visible.start + usize::from(row - self.y - 1);
            return match self.activate(width) {
                MenuActivation::Item(item) => MenuKey::Activated(item),
                MenuActivation::Submenu(menu) | MenuActivation::Unchanged(menu) => {
                    MenuKey::Open(menu)
                }
            };
        }
        MenuKey::Closed(None)
    }

    /// 绘制整条父链，当前层高亮；位置会被夹在屏幕内。
    pub fn draw(&mut self, lines: &mut [Line], size: (u16, u16), theme: &MenuTheme) {
        self.draw_chain(lines, size, true, theme);
    }

    fn draw_chain(
        &mut self,
        lines: &mut [Line],
        size: (u16, u16),
        active: bool,
        theme: &MenuTheme,
    ) {
        if let Some(parent) = self.parent.as_mut() {
            parent.draw_chain(lines, size, false, theme);
        }
        self.draw_level(lines, size, active, theme);
    }

    fn draw_level(
        &mut self,
        lines: &mut [Line],
        size: (u16, u16),
        active: bool,
        theme: &MenuTheme,
    ) {
        let range = self.visible_range(size.1);
        let width = self.width();
        self.x = self.x.min(size.0.saturating_sub(width));
        self.y = self.y.min(size.1.saturating_sub(range.len() as u16 + 2));
        let inner = usize::from(width.saturating_sub(2));
        styled_text(
            lines,
            self.y,
            self.x,
            &format!("┌{}┐", "─".repeat(inner)),
            theme.border,
        );
        let visible_count = range.len();
        for (visible, index) in range.enumerate() {
            let item = &self.items[index];
            let y = self.y + 1 + visible as u16;
            if item.is_separator() {
                styled_text(
                    lines,
                    y,
                    self.x,
                    &format!("│ {} │", "─".repeat(usize::from(width.saturating_sub(4)))),
                    theme.separator,
                );
                continue;
            }
            let selected = index == self.selected && !item.is_disabled();
            let marker = if selected { "›" } else { " " };
            let suffix = if item.submenu().is_some() { "›" } else { " " };
            let content = clip_text_to(item.label(), usize::from(width.saturating_sub(5)));
            let padding =
                usize::from(width.saturating_sub(5)).saturating_sub(display_width(content));
            let style = match (selected, active) {
                _ if item.is_disabled() => theme.disabled,
                (true, true) => theme.selected_active,
                (true, false) => theme.selected_inactive,
                _ => theme.item,
            };
            styled_text(
                lines,
                y,
                self.x,
                &format!("│{marker} {content}{}{suffix}│", " ".repeat(padding)),
                style,
            );
        }
        styled_text(
            lines,
            self.y + 1 + visible_count as u16,
            self.x,
            &format!("└{}┘", "─".repeat(inner)),
            theme.border,
        );
    }
}

/// 一组菜单项的宽度。
pub fn width_for<I: MenuEntry>(items: &[I]) -> u16 {
    u16::try_from(
        items
            .iter()
            .map(|item| display_width(item.label()))
            .max()
            .unwrap_or(8)
            .saturating_add(5)
            .min(42),
    )
    .unwrap_or(42)
}

/// Whether keyboard and mouse may land on an entry: not a separator, not disabled.
///
/// Example: a separator -> false; a disabled "(after chat)" entry -> false; "Copy" -> true.
fn selectable<I: MenuEntry>(item: &I) -> bool {
    !item.is_separator() && !item.is_disabled()
}
