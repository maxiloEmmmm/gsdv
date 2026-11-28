use egui::{Color32, Rect, Ui, Vec2};
use std::time::Duration;

use crate::{MenuEntry, OfficialIcon, PopupOptions};

/// The surface palette of a standalone Menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTheme {
    /// White menu with light-blue selection.
    Light,
    /// Navy menu with solid primary selection.
    Dark,
}

/// Show a default, custom or hidden collapsed-row hint.
#[derive(Clone, Copy)]
pub enum MenuTooltip<'a> {
    /// Do not create a tooltip.
    Hidden,
    /// Show a text hint with the given popup configuration.
    Text {
        /// Default text when this row has no override.
        text: Option<&'a str>,
        /// Tooltip placement and interaction.
        popup: PopupOptions,
    },
}

/// Paint a menu affordance inside its assigned rectangle.
pub type MenuAdornmentPainter<'a> = &'a dyn Fn(&Ui, Rect, Color32);

/// Layout and interaction state passed to a custom submenu or overflow icon.
#[derive(Clone, Copy)]
pub struct MenuExpandContext<'a> {
    /// Stable key for the branch, or [`crate::MENU_OVERFLOW_KEY`] for More.
    pub key: &'a str,
    /// Visible title of the branch.
    pub label: &'a str,
    /// Whether the branch is currently expanded.
    pub expanded: bool,
    /// Whether the branch can be activated.
    pub enabled: bool,
    /// Area assigned for the icon, in screen points.
    pub rect: Rect,
    /// Color inherited from the row.
    pub color: Color32,
}

/// Paint a disclosure or overflow icon using the current branch state.
pub type MenuExpandPainter<'a> = &'a dyn Fn(&Ui, MenuExpandContext<'_>);

/// Caller-painted trailing content within an option's existing hit target.
#[derive(Clone, Copy)]
pub struct MenuAdornment<'a> {
    /// Horizontal space reserved before painting.
    pub width: f32,
    /// Draw the decoration using the row's assigned color.
    pub paint: MenuAdornmentPainter<'a>,
}

/// Details of the floating branch being rendered.
#[derive(Clone, Copy)]
pub struct MenuPopupContext<'a> {
    /// The key of the branch currently opening.
    pub key: &'a str,
    /// Visible title of the branch.
    pub label: &'a str,
    /// Entries belonging to the popup.
    pub entries: &'a [MenuEntry<'a>],
    /// Ancestor keys followed by the key of this popup.
    pub keys: &'a [&'a str],
}

/// Render a popup wrapper and optionally insert the standard interactive rows.
pub type MenuPopupRenderer<'a> = &'a dyn Fn(&mut Ui, MenuPopupContext<'_>, &mut dyn FnMut(&mut Ui));

/// Look up presentation for a leaf or submenu using its stable key.
pub type MenuItemPresentationLookup<'a> = &'a dyn Fn(&str) -> MenuItemPresentation<'a>;

/// Visual and behavioral overrides for one menu entry.
#[derive(Clone, Copy, Default)]
pub struct MenuItemPresentation<'a> {
    /// Palette of a submenu's content, inherited by its nested panels.
    pub theme: Option<MenuTheme>,
    /// Trailing decoration displayed beside a leaf label.
    pub extra: Option<MenuAdornment<'a>>,
    /// Tooltip text for this collapsed leaf.
    pub tooltip_title: Option<&'a str>,
    /// Hide the default tooltip title on this leaf.
    pub hide_tooltip_title: bool,
    /// Override the menu-wide disclosure icon on this branch.
    pub expand_icon_render: Option<MenuExpandPainter<'a>>,
    /// Additional panel offset after choosing placement.
    pub popup_offset: Vec2,
    /// Override the menu-wide popup renderer for this branch.
    pub popup_render: Option<MenuPopupRenderer<'a>>,
}

/// Additional visual and interaction configuration shared by floating and inline Menu.
#[derive(Clone, Copy)]
pub struct MenuPresentation<'a> {
    /// Component palette, leaving the enclosing palette in effect when omitted.
    pub theme: Option<MenuTheme>,
    /// Time the pointer stays over a closed branch before it opens.
    pub open_delay: Duration,
    /// Time the pointer may be outside a branch and its panels before it closes.
    pub close_delay: Duration,
    /// Override the arrow drawn on submenu titles.
    pub expand_icon: Option<OfficialIcon>,
    /// Paint or suppress the arrow based on the current branch state.
    pub expand_icon_render: Option<MenuExpandPainter<'a>>,
    /// Override the horizontal overflow trigger icon.
    pub overflow_icon: Option<OfficialIcon>,
    /// Paint or suppress the horizontal More icon based on its state.
    pub overflow_icon_render: Option<MenuExpandPainter<'a>>,
    /// Change the tooltip behavior for collapsed leaves.
    pub tooltip: Option<MenuTooltip<'a>>,
    /// Render menu dividers as dashed lines.
    pub dashed_dividers: bool,
    /// Wrap or replace each branch's floating rows.
    pub popup_render: Option<MenuPopupRenderer<'a>>,
    /// Provide per-entry overrides using a stable key.
    pub item: Option<MenuItemPresentationLookup<'a>>,
}

impl Default for MenuPresentation<'_> {
    /// Use Ant's immediate opening and 100 ms closing delay.
    fn default() -> Self {
        Self {
            theme: None,
            open_delay: Duration::ZERO,
            close_delay: Duration::from_millis(100),
            expand_icon: None,
            expand_icon_render: None,
            overflow_icon: None,
            overflow_icon_render: None,
            tooltip: None,
            dashed_dividers: false,
            popup_render: None,
            item: None,
        }
    }
}

impl<'a> MenuPresentation<'a> {
    /// Resolve one entry. Example: `item("settings")` can supply a shortcut decoration.
    pub(super) fn item(self, key: &str) -> MenuItemPresentation<'a> {
        self.item
            .map_or_else(MenuItemPresentation::default, |lookup| lookup(key))
    }

    /// Resolve the submenu scope. Example: a dark branch passes its palette to its descendants.
    pub(super) fn branch(self, item: MenuItemPresentation<'_>) -> Self {
        Self {
            theme: item.theme.or(self.theme),
            ..self
        }
    }
}
