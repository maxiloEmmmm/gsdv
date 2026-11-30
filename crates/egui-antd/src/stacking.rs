//! Ant portal ordering shared by painting, pointer hit tests and modal focus.
use egui::{Context, Id, LayerId, Order, Ui, ViewportId};
use std::collections::HashMap;

/// The component that owns a floating surface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PopupType {
    /// Sticky content.
    Affix,
    /// Fullscreen progress indicator.
    Spin,
    /// Mask and centered dialog.
    Modal,
    /// Mask and docked panel.
    Drawer,
    /// Floating action or action group.
    FloatButton,
    /// Anchored informational card.
    Popover,
    /// Anchored confirmation card.
    Popconfirm,
    /// Text hint.
    Tooltip,
    /// Guided tour and its pointer blockers.
    Tour,
    /// Select and other option lists.
    SelectLike,
    /// Dropdown menu.
    Dropdown,
    /// Date and time panels.
    DatePicker,
    /// Overflow menu for hidden tab headings.
    Tabs,
    /// Menu branch.
    Menu,
    /// Image preview and its toolbar.
    ImagePreview,
    /// Transient status message.
    Message,
    /// Notification card stack.
    Notification,
}

/// Resolved values for one physical layer in a viewport.
#[derive(Clone, Copy)]
struct Entry {
    /// Logical parent, independent of egui's one-level sublayer relation.
    parent: Option<LayerId>,
    /// Effective stacking value.
    z: i32,
    /// Value inherited by nested portals.
    context_z: i32,
    /// First appearance of the logical portal among peers with the same z-index.
    mounted: u64,
    /// Draw order within one logical portal, refreshed as its parts register.
    part_order: u64,
    /// Pass that last rendered this layer.
    pass: u64,
    /// Whether this layer owns keyboard dismissal for a dialog.
    dialog: bool,
}

/// Layers retained across one input pass for ancestry queries.
#[derive(Default)]
struct ViewportStack {
    /// Registered surfaces, bounded by the current and preceding frames.
    entries: HashMap<LayerId, Entry>,
    /// Registration sequence used for portal mounts and the order of their parts.
    sequence: u64,
    /// Active parent while a component executes user-provided content.
    parent: Option<LayerId>,
    /// Instance override in the scope where the host supplied it.
    custom: Option<(PopupType, i32, Option<LayerId>)>,
}

/// Per-context stacking manager, isolated across viewports.
#[derive(Default)]
struct PopupStack {
    /// Each viewport has its own egui Areas list.
    viewports: HashMap<ViewportId, ViewportStack>,
}

impl egui::Plugin for PopupStack {
    /// Identify profiling samples. Example: the end-pass profiler shows Ant popup stacking.
    fn debug_name(&self) -> &'static str {
        "Ant popup stacking"
    }

    /// Attach each visible physical layer to its own ordered slot. Example: 1030 precedes 1050.
    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        let viewport = ctx.viewport_id();
        let Some(stack) = self.viewports.get_mut(&viewport) else {
            return;
        };
        let pass = ctx.cumulative_pass_nr();
        stack.entries.retain(|_, entry| entry.pass == pass);
        if stack.entries.is_empty() {
            self.viewports.remove(&viewport);
            return;
        }
        let mut sorted: Vec<_> = stack.entries.iter().collect();
        sorted.sort_unstable_by_key(|(_, entry)| (entry.z, entry.mounted, entry.part_order));
        ctx.memory_mut(|memory| {
            let areas = memory.areas_mut();
            for (rank, (layer, _)) in sorted.into_iter().enumerate() {
                // Slots are first inserted in ascending rank and are never raised.
                // Each has exactly one child. egui applies the same final order to
                // paint, focus and hit testing even if Areas requested to move to top.
                let slot = LayerId::new(
                    Order::Foreground,
                    Id::unique(("egui-antd portal slot", rank)),
                );
                areas.set_sublayer(slot, *layer);
            }
        });
    }
}

/// Give a host-specified zIndex to this kind of overlay within a closure.
/// Example: `with_popup_z_index(ctx, PopupType::Modal, 2100, || show_dialog())`.
pub fn with_popup_z_index<R>(
    ctx: &Context,
    kind: PopupType,
    z: i32,
    show: impl FnOnce() -> R,
) -> R {
    let viewport = ctx.viewport_id();
    let plugin = ctx.plugin_or_default::<PopupStack>();
    let previous = {
        let mut plugin = plugin.lock();
        let stack = plugin.viewports.entry(viewport).or_default();
        stack.custom.replace((kind, z, stack.parent))
    };
    let result = show();
    plugin.lock().viewports.entry(viewport).or_default().custom = previous;
    result
}

/// Run a portal's children with its logical ancestry. Example: a drawer can open a modal using only Context.
pub(crate) fn scoped_parent<R>(ctx: &Context, layer: LayerId, show: impl FnOnce() -> R) -> R {
    let viewport = ctx.viewport_id();
    let plugin = ctx.plugin_or_default::<PopupStack>();
    let previous = plugin
        .lock()
        .viewports
        .entry(viewport)
        .or_default()
        .parent
        .replace(layer);
    let result = show();
    plugin.lock().viewports.entry(viewport).or_default().parent = previous;
    result
}

/// Register a component before painting its content. Example: a DatePicker inside a dialog uses its parent context.
pub(crate) fn register(ctx: &Context, layer: LayerId, parent: Option<LayerId>, kind: PopupType) {
    let tokens = crate::ComponentTokens::current_context(ctx);
    let base = tokens.z_index_popup_base.unwrap_or(1000);
    let pass = ctx.cumulative_pass_nr();
    let viewport = ctx.viewport_id();
    let plugin = ctx.plugin_or_default::<PopupStack>();
    let mut plugin = plugin.lock();
    let stack = plugin.viewports.entry(viewport).or_default();
    let parent = parent
        .filter(|id| stack.entries.contains_key(id))
        .or(stack.parent);
    let inherited = parent.and_then(|id| stack.entries.get(&id));
    let custom = stack
        .custom
        .filter(|(k, _, scope)| *k == kind && *scope == stack.parent)
        .map(|(_, z, _)| z);
    let container = matches!(
        kind,
        PopupType::Modal
            | PopupType::Drawer
            | PopupType::Popover
            | PopupType::Popconfirm
            | PopupType::Tour
            | PopupType::Tooltip
            | PopupType::FloatButton
    );
    let offset = match kind {
        PopupType::Affix => 10,
        PopupType::Modal | PopupType::Drawer | PopupType::Spin | PopupType::FloatButton => 0,
        PopupType::Popover => 30,
        PopupType::Popconfirm => 60,
        PopupType::Tour | PopupType::Tooltip => 70,
        PopupType::ImagePreview => 80,
        PopupType::Notification => 1050,
        PopupType::Message => 1010,
        _ => 50,
    };
    let token_z = match kind {
        PopupType::Notification => tokens.notification.and_then(|t| t.z_index_popup),
        PopupType::Message => tokens.message.and_then(|t| t.z_index_popup),
        PopupType::Tabs => tokens.tabs.and_then(|t| t.z_index_popup),
        PopupType::Affix => Some(10),
        _ => None,
    }
    .unwrap_or_else(|| base.saturating_add(offset));
    let nested_offset = if container {
        100
    } else if kind == PopupType::ImagePreview {
        1
    } else {
        50
    };
    let inherited_z = inherited.map(|entry| entry.context_z.saturating_add(nested_offset));
    let fixed = matches!(
        kind,
        PopupType::Message
            | PopupType::Notification
            | PopupType::Affix
            | PopupType::Spin
            | PopupType::Tabs
    );
    let z = custom.unwrap_or_else(|| {
        if fixed {
            token_z
        } else {
            inherited_z.unwrap_or(token_z)
        }
    });
    let context_z = if container && custom.is_none() && inherited.is_none() {
        base.saturating_add(100)
    } else {
        z
    };
    let mounted = stack.entries.get(&layer).map(|entry| entry.mounted);
    let dialog = matches!(kind, PopupType::Modal | PopupType::Drawer);
    stack.record(layer, parent, z, context_z, pass, mounted, dialog);
}

/// Register another physical layer of the same portal. Example: a modal panel shares the backdrop zIndex.
pub(crate) fn register_part(ctx: &Context, layer: LayerId, owner: LayerId) {
    let viewport = ctx.viewport_id();
    let pass = ctx.cumulative_pass_nr();
    let plugin = ctx.plugin_or_default::<PopupStack>();
    let mut plugin = plugin.lock();
    let stack = plugin.viewports.entry(viewport).or_default();
    if let Some(entry) = stack.entries.get(&owner).copied() {
        // A Tour can replace its full mask with four cutout blockers while open.
        // Keep new blockers with their mask, below the panel registered after them.
        stack.record(
            layer,
            Some(owner),
            entry.z,
            entry.context_z,
            pass,
            Some(entry.mounted),
            false,
        );
    }
}

/// Route Escape to the highest mounted dialog. Example: an inline Drawer above its parent owns Escape.
pub(crate) fn is_top_dialog(ctx: &Context, layer: LayerId) -> bool {
    let Some(plugin) = ctx.plugin_opt::<PopupStack>() else {
        return false;
    };
    let viewport = ctx.viewport_id();
    let plugin = plugin.lock();
    plugin.viewports.get(&viewport).is_some_and(|stack| {
        stack
            .entries
            .iter()
            .filter(|(_, entry)| entry.dialog)
            .max_by_key(|(_, entry)| (entry.z, entry.mounted))
            .is_some_and(|(top, _)| *top == layer)
    })
}

impl ViewportStack {
    /// Keep the mount order while a surface stays open. Example: changing its zIndex preserves its tie breaker.
    fn record(
        &mut self,
        layer: LayerId,
        parent: Option<LayerId>,
        z: i32,
        context_z: i32,
        pass: u64,
        mounted: Option<u64>,
        dialog: bool,
    ) {
        debug_assert_eq!(layer.order, Order::Foreground);
        self.sequence += 1;
        self.entries.insert(
            layer,
            Entry {
                parent,
                z,
                context_z,
                mounted: mounted.unwrap_or(self.sequence),
                part_order: self.sequence,
                pass,
                dialog,
            },
        );
    }
}

/// Check a portal's hit ancestry. Example: a click in a nested picker counts as inside its parent Select.
pub(crate) fn is_descendant(ctx: &Context, mut layer: LayerId, ancestor: LayerId) -> bool {
    let viewport = ctx.viewport_id();
    let Some(plugin) = ctx.plugin_opt::<PopupStack>() else {
        return layer == ancestor;
    };
    let plugin = plugin.lock();
    let Some(stack) = plugin.viewports.get(&viewport) else {
        return layer == ancestor;
    };
    for _ in 0..=stack.entries.len() {
        if layer == ancestor {
            return true;
        }
        let Some(parent) = stack.entries.get(&layer).and_then(|entry| entry.parent) else {
            break;
        };
        layer = parent;
    }
    false
}
