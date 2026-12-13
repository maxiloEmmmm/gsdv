use std::borrow::Cow;

use crate::{
    IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics, text_metrics::layout_label,
};
use egui::{Color32, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use super::{
    DropdownChanges, DropdownItem, DropdownMenuChanges, DropdownMenuOptions, DropdownOptions,
    DropdownSelection, MenuEntry, dropdown_menu, show_dropdown,
};

/// The behavior and content of one entry in a breadcrumb trail.
#[derive(Clone, Copy)]
pub enum BreadcrumbItem<'a> {
    /// A visible page or action.
    Page {
        /// Visible title and accessible name.
        label: &'a str,
        /// Optional icon before the title.
        icon: Option<OfficialIcon>,
        /// Optional link destination, returned to the caller when clicked.
        href: Option<&'a str>,
        /// Whether to emit a page click without a link destination.
        clickable: bool,
        /// Actions shown on this page's dropdown.
        menu: &'a [DropdownItem<'a>],
    },
    /// A relative route segment joined to the preceding route segments.
    Route {
        /// Title with optional parameters such as `:id`.
        label: &'a str,
        /// Path segment with optional parameters such as `users/:id`.
        path: &'a str,
        /// Optional icon before the title.
        icon: Option<OfficialIcon>,
        /// Actions shown on this route's dropdown.
        menu: &'a [DropdownItem<'a>],
    },
    /// A page or route with a menu that can navigate to relative destinations.
    Menu {
        /// Visible title and accessible name.
        label: &'a str,
        /// Optional icon before the title.
        icon: Option<OfficialIcon>,
        /// Location used by the title and as the prefix for relative actions.
        destination: Option<BreadcrumbDestination<'a>>,
        /// Actions shown in the dropdown.
        items: &'a [BreadcrumbMenuItem<'a>],
    },
    /// A page with its own Dropdown trigger, positioning and controlled state.
    Dropdown {
        /// Visible title and accessible name.
        label: &'a str,
        /// Optional icon before the title.
        icon: Option<OfficialIcon>,
        /// Location used by the title and as the prefix for relative actions.
        destination: Option<BreadcrumbDestination<'a>>,
        /// Actions and optional relative destinations.
        items: &'a [BreadcrumbMenuItem<'a>],
        /// Dropdown configuration specific to this breadcrumb.
        dropdown: BreadcrumbDropdownProps<'a>,
    },
    /// A page or route with grouped actions, submenus and optional relative links.
    MenuTree {
        /// Visible title and accessible name.
        label: &'a str,
        /// Optional icon before the title.
        icon: Option<OfficialIcon>,
        /// Location used by the title and as the prefix for relative actions.
        destination: Option<BreadcrumbDestination<'a>>,
        /// Hierarchical actions, group headings and dividers.
        entries: &'a [MenuEntry<'a>],
        /// Ordered pairs of leaf key and literal path suffix. Example: `("audit", "/audit")`.
        paths: &'a [(&'a str, &'a str)],
        /// Trigger, submenu, visibility and selection settings.
        dropdown: DropdownMenuOptions<'a>,
    },
    /// Insert a standalone separator. Set the global separator to an empty string for individual separators.
    Separator(&'a str),
    /// Insert a caller-painted separator at this point in the trail.
    PaintedSeparator(BreadcrumbSeparator<'a>),
}

/// A separator drawn with the trail's color and eight-point inline margins.
#[derive(Clone, Copy)]
pub struct BreadcrumbSeparator<'a> {
    /// Width of the drawing area in points, excluding the inline margins.
    pub width: f32,
    /// Draw once for each separator appearance. Example: paint a chevron inside `rect`.
    pub paint: &'a dyn Fn(&Ui, BreadcrumbSeparatorPaint),
}

/// Drawing area and foreground color for a custom separator.
#[derive(Clone, Copy)]
pub struct BreadcrumbSeparatorPaint {
    /// Content area excluding the inline margins.
    pub rect: Rect,
    /// Separator color inherited from the breadcrumb theme.
    pub color: Color32,
}

/// Dropdown properties attached to one breadcrumb.
#[derive(Clone, Copy)]
pub struct BreadcrumbDropdownProps<'a> {
    /// Opening gesture, placement, arrow, overflow adjustment and disabled state.
    pub popup: DropdownOptions,
    /// Caller-owned popup visibility when supplied.
    pub open: Option<bool>,
    /// Caller-owned selection, including multiple selection.
    pub selection: DropdownSelection<'a>,
}

impl Default for BreadcrumbDropdownProps<'_> {
    /// Use the breadcrumb's centered, hover-triggered menu. Example: hovering Components opens it below.
    fn default() -> Self {
        Self {
            popup: DropdownOptions {
                placement: egui::RectAlign::BOTTOM,
                ..Default::default()
            },
            open: None,
            selection: DropdownSelection::None,
        }
    }
}

/// Destination of a breadcrumb that also opens a menu.
#[derive(Clone, Copy)]
pub enum BreadcrumbDestination<'a> {
    /// A literal destination that does not add a segment to the trail.
    Href(&'a str),
    /// A segment assembled with preceding path segments and parameters.
    Path(&'a str),
}

/// A menu action with an optional path suffix.
#[derive(Clone, Copy)]
pub struct BreadcrumbMenuItem<'a> {
    /// Dropdown label, icon, and availability.
    pub item: DropdownItem<'a>,
    /// Literal suffix appended to the breadcrumb href. Example: `"/general"`.
    pub path: Option<&'a str>,
}

impl<'a> BreadcrumbMenuItem<'a> {
    /// Create a relative menu link. Example: `relative("General", "/general")`.
    pub const fn relative(label: &'a str, path: &'a str) -> Self {
        Self {
            item: DropdownItem::new(label),
            path: Some(path),
        }
    }
}

impl<'a> BreadcrumbItem<'a> {
    /// Create a text-only page. Example: `BreadcrumbItem::page("Projects")`.
    pub const fn page(label: &'a str) -> Self {
        Self::Page {
            label,
            icon: None,
            href: None,
            clickable: false,
            menu: &[],
        }
    }

    /// Create a link. Example: `BreadcrumbItem::link("Projects", "/projects")`.
    pub const fn link(label: &'a str, href: &'a str) -> Self {
        Self::Page {
            label,
            icon: None,
            href: Some(href),
            clickable: true,
            menu: &[],
        }
    }

    /// Create a route segment. Example: `route(":id", "/:id")` extends the preceding route.
    pub const fn route(label: &'a str, path: &'a str) -> Self {
        Self::Route {
            label,
            path,
            icon: None,
            menu: &[],
        }
    }
}

/// Separator and dropdown configuration used throughout a breadcrumb trail.
#[derive(Clone, Copy)]
pub struct BreadcrumbOptions<'a> {
    /// Text separator between entries without an explicit override.
    pub separator: &'a str,
    /// Painter for separators between entries, taking precedence over the text separator.
    pub separator_paint: Option<BreadcrumbSeparator<'a>>,
    /// Optional replacement for the default down chevron.
    pub dropdown_icon: Option<OfficialIcon>,
    /// Trigger and placement shared by dropdown entries.
    pub dropdown: DropdownOptions,
    /// Ordered parameter names and values. Example: `[("id", "7")]` replaces `:id`.
    pub params: &'a [(&'a str, &'a str)],
}

impl Default for BreadcrumbOptions<'_> {
    /// Use a slash and a hover dropdown between ancestor and current page.
    fn default() -> Self {
        Self {
            separator: "/",
            separator_paint: None,
            dropdown_icon: None,
            dropdown: DropdownOptions {
                placement: egui::RectAlign::BOTTOM,
                ..Default::default()
            },
            params: &[],
        }
    }
}

/// Navigation requested by a breadcrumb item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BreadcrumbEvent<'a> {
    /// Activate a page, with its index and optional link destination.
    Page {
        /// Item index in the supplied trail, including separators.
        index: usize,
        /// Requested link target.
        href: Option<&'a str>,
    },
    /// Activate an assembled route or custom link.
    Route {
        /// Item index in the supplied trail, including separators.
        index: usize,
        /// Assembled hash target for the host. Example: `#/users/7`.
        href: String,
    },
    /// Activate an action in a page's dropdown.
    Menu {
        /// Index of the item containing the dropdown.
        index: usize,
        /// Index of the selected action inside the dropdown.
        action: usize,
    },
    /// Navigate to a menu item's relative destination.
    MenuLink {
        /// Index of the breadcrumb containing the menu.
        index: usize,
        /// Index of the activated menu item.
        action: usize,
        /// Parent href with the menu item's literal path appended.
        href: String,
    },
    /// Report state changes for an item with its own Dropdown properties.
    Dropdown {
        /// Index of the item containing the dropdown.
        index: usize,
        /// Proposed visibility and selection, plus the activated action index.
        changes: DropdownChanges,
        /// Relative destination of the activated menu item, if configured.
        action_href: Option<String>,
        /// Whether the breadcrumb title itself was activated.
        title_clicked: bool,
        /// Link destination when the breadcrumb title itself was activated.
        title_href: Option<Cow<'a, str>>,
    },
    /// Report changes to a hierarchical breadcrumb dropdown.
    MenuTree {
        /// Index of the item containing the dropdown.
        index: usize,
        /// Activated leaf and key path, plus proposed selection and visibility.
        changes: DropdownMenuChanges<'a>,
        /// Relative destination of the activated leaf, if configured.
        action_href: Option<String>,
        /// Whether the breadcrumb title itself was activated.
        title_clicked: bool,
        /// Link destination when the breadcrumb title itself was activated.
        title_href: Option<Cow<'a, str>>,
    },
}

/// Borrowed menu data used while laying out one breadcrumb item.
enum ItemMenu<'a> {
    /// Flat actions with optional relative paths and item-specific configuration.
    Flat {
        /// Rows supplied directly by a page or a route.
        items: &'a [DropdownItem<'a>],
        /// Rows supplied with relative path information.
        relative: &'a [BreadcrumbMenuItem<'a>],
        /// Override of the trail's popup configuration.
        dropdown: Option<BreadcrumbDropdownProps<'a>>,
    },
    /// Hierarchical dropdown actions with leaf paths keyed by identity.
    Tree {
        /// Rows and nested submenu contents.
        entries: &'a [MenuEntry<'a>],
        /// Leaf key and relative path pairs.
        paths: &'a [(&'a str, &'a str)],
        /// Item-specific dropdown configuration.
        dropdown: DropdownMenuOptions<'a>,
    },
}

/// Inputs provided to a breadcrumb item renderer.
pub struct BreadcrumbItemContext<'a, 'frame> {
    /// Current entry before substitution.
    pub item: BreadcrumbItem<'a>,
    /// Source index, including separators.
    pub index: usize,
    /// Parameter names and values.
    pub params: &'frame [(&'frame str, &'frame str)],
    /// Full list of input entries.
    pub trail: &'frame [BreadcrumbItem<'a>],
    /// Resolved path segments through the current item.
    pub paths: &'frame [Cow<'a, str>],
    /// Whether the item represents the current page.
    pub current: bool,
}

/// A custom title and its navigation behavior.
pub struct BreadcrumbRender<'a> {
    /// Visible title, or the accessible name when painting custom content.
    pub label: Cow<'a, str>,
    /// Navigation behavior of the custom title.
    pub target: BreadcrumbRenderTarget<'a>,
    /// Optional replacement artwork within the title area.
    pub content: Option<BreadcrumbContent<'a>>,
}

/// How a custom breadcrumb title responds to activation.
pub enum BreadcrumbRenderTarget<'a> {
    /// Keep the original breadcrumb destination.
    Original,
    /// Render text with no page navigation.
    Text,
    /// Report a custom link destination to the host.
    Link(Cow<'a, str>),
}

/// Custom artwork drawn inside a breadcrumb while preserving its hit target.
pub struct BreadcrumbContent<'a> {
    /// Width reserved for the artwork in points.
    pub width: f32,
    /// Callback that paints the contents without adding input widgets.
    pub paint: Box<dyn FnOnce(&Ui, BreadcrumbPaint<'_>) + 'a>,
}

/// Drawing information for one custom breadcrumb.
pub struct BreadcrumbPaint<'a> {
    /// Content area, excluding the dropdown icon.
    pub rect: Rect,
    /// Resolved foreground color for this item.
    pub color: Color32,
    /// Visible and accessible name supplied by the renderer.
    pub label: &'a str,
    /// Whether the item is hovered or focused.
    pub active: bool,
}

/// Paint a breadcrumb and return a requested navigation. Example: a link yields its href.
pub fn breadcrumb_with<'a>(
    ui: &mut Ui,
    trail: &[BreadcrumbItem<'a>],
    options: BreadcrumbOptions<'_>,
) -> Option<BreadcrumbEvent<'a>> {
    breadcrumb_with_render(ui, trail, options, |_| None)
}

/// Paint a breadcrumb with custom titles. Example: return a router link using the joined path segments.
pub fn breadcrumb_with_render<'a>(
    ui: &mut Ui,
    trail: &[BreadcrumbItem<'a>],
    options: BreadcrumbOptions<'_>,
    mut render: impl FnMut(BreadcrumbItemContext<'a, '_>) -> Option<BreadcrumbRender<'a>>,
) -> Option<BreadcrumbEvent<'a>> {
    let last = trail.len().checked_sub(1)?;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.ctx()
            .accesskit_node_builder(ui.unique_id(), |node| node.set_role(Role::Navigation));
        let mut event = None;
        let mut paths = Vec::new();
        for (index, item) in trail.iter().enumerate() {
            let (label, icon, destination, clickable, menu) = match *item {
                BreadcrumbItem::Page {
                    label,
                    icon,
                    href,
                    clickable,
                    menu,
                } => (
                    label,
                    icon,
                    href.map(BreadcrumbDestination::Href),
                    clickable || href.is_some(),
                    ItemMenu::Flat {
                        items: menu,
                        relative: &[],
                        dropdown: None,
                    },
                ),
                BreadcrumbItem::Route {
                    label,
                    path,
                    icon,
                    menu,
                } => (
                    label,
                    icon,
                    Some(BreadcrumbDestination::Path(path)),
                    true,
                    ItemMenu::Flat {
                        items: menu,
                        relative: &[],
                        dropdown: None,
                    },
                ),
                BreadcrumbItem::Menu {
                    label,
                    icon,
                    destination,
                    items,
                } => (
                    label,
                    icon,
                    destination,
                    destination.is_some(),
                    ItemMenu::Flat {
                        items: &[],
                        relative: items,
                        dropdown: None,
                    },
                ),
                BreadcrumbItem::Dropdown {
                    label,
                    icon,
                    destination,
                    items,
                    dropdown,
                } => (
                    label,
                    icon,
                    destination,
                    destination.is_some(),
                    ItemMenu::Flat {
                        items: &[],
                        relative: items,
                        dropdown: Some(dropdown),
                    },
                ),
                BreadcrumbItem::MenuTree {
                    label,
                    icon,
                    destination,
                    entries,
                    paths,
                    dropdown,
                } => (
                    label,
                    icon,
                    destination,
                    destination.is_some(),
                    ItemMenu::Tree {
                        entries,
                        paths,
                        dropdown,
                    },
                ),
                BreadcrumbItem::Separator(label) => {
                    draw_separator(ui, label);
                    continue;
                }
                BreadcrumbItem::PaintedSeparator(separator) => {
                    draw_painted_separator(ui, separator);
                    continue;
                }
            };
            let (href, routed) = match destination {
                Some(BreadcrumbDestination::Href(href)) => (Some(href), false),
                Some(BreadcrumbDestination::Path(path)) => {
                    paths.push(resolve_path(path, options.params));
                    (None, true)
                }
                None => (None, false),
            };
            let rendered = render(BreadcrumbItemContext {
                item: *item,
                index,
                params: options.params,
                trail,
                paths: &paths,
                current: index == last,
            })
            .unwrap_or_else(|| BreadcrumbRender {
                label: resolve_title(label, options.params),
                target: BreadcrumbRenderTarget::Original,
                content: None,
            });
            let clickable = match &rendered.target {
                BreadcrumbRenderTarget::Original => clickable,
                BreadcrumbRenderTarget::Text => false,
                BreadcrumbRenderTarget::Link(_) => true,
            };
            let (has_menu, popup) = match menu {
                ItemMenu::Flat {
                    items,
                    relative,
                    dropdown,
                } => (
                    !items.is_empty() || !relative.is_empty(),
                    dropdown.map_or(options.dropdown, |props| props.popup),
                ),
                ItemMenu::Tree {
                    entries, dropdown, ..
                } => (!entries.is_empty(), dropdown.popup),
            };
            let chevron = has_menu
                .then(|| {
                    options
                        .dropdown_icon
                        .or_else(|| OfficialIcon::find("down", IconStyle::Outlined))
                })
                .flatten();
            let response = draw_page(
                ui,
                &rendered.label,
                icon,
                chevron,
                index == last,
                clickable,
                !popup.disabled,
                rendered.content,
            );
            let custom_link = matches!(&rendered.target, BreadcrumbRenderTarget::Link(_));
            let title_clicked = clickable && response.clicked();
            let title_href = title_clicked
                .then(|| match rendered.target {
                    BreadcrumbRenderTarget::Link(link) => Some(link),
                    _ if routed => Some(format!("#/{}", paths.join("/")).into()),
                    _ => href.map(Cow::Borrowed),
                })
                .flatten();
            let next = match menu {
                ItemMenu::Tree {
                    entries,
                    paths: action_paths,
                    dropdown,
                } => {
                    let changes = dropdown_menu(ui, &response, entries, dropdown);
                    let suffix = changes.click.as_ref().and_then(|click| {
                        action_paths
                            .iter()
                            .find_map(|&(key, path)| (key == click.key).then_some(path))
                    });
                    let action_href = relative_href(suffix, href, routed, &paths);
                    (changes != DropdownMenuChanges::default() || title_clicked).then_some(
                        BreadcrumbEvent::MenuTree {
                            index,
                            changes,
                            action_href,
                            title_clicked,
                            title_href,
                        },
                    )
                }
                ItemMenu::Flat {
                    items,
                    relative,
                    dropdown,
                } => {
                    let items = if relative.is_empty() {
                        Cow::Borrowed(items)
                    } else {
                        Cow::Owned(relative.iter().map(|entry| entry.item).collect())
                    };
                    let changes = if has_menu {
                        show_dropdown(
                            ui,
                            &response,
                            &items,
                            popup,
                            dropdown.and_then(|props| props.open),
                            dropdown.map_or(DropdownSelection::None, |props| props.selection),
                            None,
                            None,
                        )
                    } else {
                        DropdownChanges::default()
                    };
                    let suffix = changes
                        .item
                        .and_then(|action| relative.get(action))
                        .and_then(|entry| entry.path);
                    let action_href = relative_href(suffix, href, routed, &paths);
                    if dropdown.is_some()
                        && (changes != DropdownChanges::default() || title_clicked)
                    {
                        Some(BreadcrumbEvent::Dropdown {
                            index,
                            changes,
                            action_href,
                            title_clicked,
                            title_href,
                        })
                    } else if let Some(action) = changes.item {
                        Some(if let Some(href) = action_href {
                            BreadcrumbEvent::MenuLink {
                                index,
                                action,
                                href,
                            }
                        } else {
                            BreadcrumbEvent::Menu { index, action }
                        })
                    } else if title_clicked {
                        Some(
                            if let Some(href) = title_href.filter(|_| routed || custom_link) {
                                BreadcrumbEvent::Route {
                                    index,
                                    href: href.into_owned(),
                                }
                            } else {
                                BreadcrumbEvent::Page { index, href }
                            },
                        )
                    } else {
                        None
                    }
                }
            };
            if next.is_some() {
                event = next;
            }
            if index + 1 < trail.len() {
                if let Some(separator) = options.separator_paint {
                    draw_painted_separator(ui, separator);
                } else {
                    draw_separator(ui, options.separator);
                }
            }
        }
        event
    })
    .inner
}

/// Append a menu path literally to its crumb's href. Example: `#/users/7 + /audit -> #/users/7/audit`.
fn relative_href(
    suffix: Option<&str>,
    href: Option<&str>,
    routed: bool,
    paths: &[Cow<'_, str>],
) -> Option<String> {
    let suffix = suffix.filter(|path| !path.is_empty())?;
    Some(if routed {
        format!("#/{}{suffix}", paths.join("/"))
    } else {
        format!("{}{suffix}", href.unwrap_or_default())
    })
}

/// Strip one leading separator and substitute each parameter once. Example: `"/:id" -> "7"`.
fn resolve_path<'a>(path: &'a str, params: &[(&str, &str)]) -> Cow<'a, str> {
    let path = path.strip_prefix('/').unwrap_or(path);
    let mut segment = std::borrow::Cow::Borrowed(path);
    for &(name, value) in params {
        let token = format!(":{name}");
        if segment.contains(&token) {
            segment = std::borrow::Cow::Owned(segment.replacen(&token, value, 1));
        }
    }
    segment
}

/// Substitute all known title parameters and keep missing or empty tokens. Example: `:id :id -> 7 7`.
fn resolve_title<'a>(label: &'a str, params: &[(&str, &str)]) -> std::borrow::Cow<'a, str> {
    if params.is_empty() || !label.contains(':') {
        return std::borrow::Cow::Borrowed(label);
    }
    let mut text = String::with_capacity(label.len());
    let mut remaining = label;
    while let Some((prefix, tail)) = remaining.split_once(':') {
        text.push_str(prefix);
        if let Some(&(name, value)) = params
            .iter()
            .find(|(name, _)| !name.is_empty() && tail.starts_with(name))
        {
            if value.is_empty() {
                text.push(':');
                text.push_str(name);
            } else {
                text.push_str(value);
            }
            remaining = &tail[name.len()..];
        } else {
            text.push(':');
            remaining = tail;
        }
    }
    text.push_str(remaining);
    std::borrow::Cow::Owned(text)
}

/// Measure and draw a separator including its inline margins. Example: colon uses eight points on each side.
fn draw_separator(ui: &mut Ui, label: &str) {
    if label.is_empty() {
        return;
    }
    let theme = Theme::current(ui);
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let height = font.size * (22.0 / 14.0);
    let text = layout_label(ui, label, font);
    let (_, rect) = ui.allocate_space(vec2(text.width + 16.0, height));
    ui.painter().galley(
        pos2(
            rect.left() + 8.0,
            rect.center().y - text.galley.size().y * 0.5,
        ),
        text.galley,
        theme.tertiary_text(),
    );
}

/// Reserve the same margins as a text separator. Example: a 12-point icon occupies 28 points.
fn draw_painted_separator(ui: &mut Ui, separator: BreadcrumbSeparator<'_>) {
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let (_, rect) = ui.allocate_space(vec2(
        separator.width.max(0.0) + 16.0,
        font.size * (22.0 / 14.0),
    ));
    (separator.paint)(
        ui,
        BreadcrumbSeparatorPaint {
            rect: rect.shrink2(vec2(8.0, 0.0)),
            color: Theme::current(ui).tertiary_text(),
        },
    );
}

/// Lay out an item and draw the background and optional icons. Example: an ancestor link gets a hover surface.
fn draw_page(
    ui: &mut Ui,
    label: &str,
    icon: Option<OfficialIcon>,
    chevron: Option<OfficialIcon>,
    current: bool,
    clickable: bool,
    dropdown_enabled: bool,
    custom: Option<BreadcrumbContent<'_>>,
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let font = metrics.font(Size::Middle);
    let icon_size = font.size;
    let height = icon_size * (22.0 / 14.0);
    let text = custom.is_none().then(|| layout_label(ui, label, font));
    let icon_width = icon.map_or(0.0, |_| {
        icon_size + if label.is_empty() { 0.0 } else { 4.0 }
    });
    let chevron_width = chevron.map_or(0.0, |_| 16.0);
    let width = custom.as_ref().map_or_else(
        || text.as_ref().map_or(0.0, |text| text.width) + icon_width,
        |content| content.width.max(0.0),
    );
    let (id, rect) = ui.allocate_space(vec2(width + chevron_width, height));
    let interactive = clickable || dropdown_enabled && chevron.is_some();
    let hit = if interactive {
        rect.expand2(vec2(4.0, 0.0))
    } else {
        rect
    };
    let response = ui.interact(
        hit,
        id,
        if interactive {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = interactive && (response.hovered() || response.has_focus());
    let color = if current || hovered {
        theme.text
    } else {
        theme.tertiary_text()
    };
    if hovered {
        ui.painter()
            .rect_filled(hit, metrics.radius(Size::Small), theme.hover_fill);
    }
    if response.has_focus() {
        crate::theme::focus_ring(ui, hit.shrink(2.0), metrics.radius(Size::Small));
    }
    if let Some(custom) = custom {
        let content_rect = Rect::from_min_max(rect.min, pos2(rect.left() + width, rect.bottom()));
        (custom.paint)(
            ui,
            BreadcrumbPaint {
                rect: content_rect,
                color,
                label,
                active: hovered,
            },
        );
    } else {
        if let Some(icon) = icon {
            let center = pos2(rect.left() + icon_size * 0.5, rect.center().y);
            paint_icon(ui, icon, center, icon_size, color);
        }
        if !label.is_empty()
            && let Some(text) = text
        {
            ui.painter().galley(
                pos2(
                    rect.left() + icon_width,
                    rect.center().y - text.galley.size().y * 0.5,
                ),
                text.galley,
                color,
            );
        }
    }
    if let Some(chevron) = chevron {
        paint_icon(
            ui,
            chevron,
            rect.right_center() - vec2(6.0, 0.0),
            12.0,
            color,
        );
    }
    let role = if clickable {
        Role::Link
    } else if interactive {
        Role::Button
    } else {
        Role::Label
    };
    response.widget_info(|| WidgetInfo::labeled(role, ui.is_enabled(), label));
    if interactive {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Paint an official glyph centered in its em box. Example: a 14-point home icon.
fn paint_icon(ui: &Ui, icon: OfficialIcon, center: egui::Pos2, size: f32, color: Color32) {
    icon.paint(
        ui,
        egui::Rect::from_center_size(center, vec2(size, size)),
        IconColors {
            primary: color,
            secondary: Color32::TRANSPARENT,
        },
    );
}
