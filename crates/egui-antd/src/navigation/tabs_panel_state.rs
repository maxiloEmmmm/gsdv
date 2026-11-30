use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

use egui::Ui;

use super::{TabBarExtras, TabEvent, TabItem, TabsOptions, tabs_motion, tabs_with_extras};
use crate::ThemeMetrics;

/// Holds the state of mounted panels for one keyed Tabs instance.
/// Example: `TabsPanelState::<String>::default()` gives each panel its own edit buffer.
pub struct TabsPanelState<T> {
    /// State by item key so moving a heading preserves its panel.
    panels: BTreeMap<String, MountedPanel<T>>,
    /// Last active key on a visible pass.
    active: Option<String>,
    /// Incremented at each mount to isolate egui widgets after remounting.
    next_mount: u64,
}

/// One panel's state and widget identity.
struct MountedPanel<T> {
    /// Caller-provided state used by the active panel closure.
    value: T,
    /// Distinguishes new widgets from widgets deleted with the previous mount.
    mount: u64,
    /// End of the exit transition after a switch.
    retire_at: Option<f64>,
}

impl<T> Default for TabsPanelState<T> {
    /// Start with no mounted panels. Example: the first draw initializes the active panel.
    fn default() -> Self {
        Self {
            panels: BTreeMap::new(),
            active: None,
            next_mount: 0,
        }
    }
}

impl<T> TabsPanelState<T> {
    /// Mount required panels and release expired state.
    /// Example: a hidden forced panel is available after the first visible pass.
    fn update(
        &mut self,
        ui: &Ui,
        items: &[TabItem<'_>],
        active: Option<&str>,
        options: TabsOptions<'_>,
        mut init: impl FnMut(&str) -> T,
    ) {
        let animated =
            options.animate_panel && ThemeMetrics::current(ui).motion && active.is_some();
        let now = ui.input(|input| input.time);
        if self.active.as_deref() != active {
            if let Some(previous) = self
                .active
                .as_ref()
                .and_then(|key| self.panels.get_mut(key))
            {
                previous.retire_at = animated.then_some(now + tabs_motion::PANEL_FADE_SECONDS);
            }
            self.active = active.map(str::to_owned);
        }

        // Index the incoming tabs once so reconciling every force-rendered panel
        // does not repeatedly scan the list.
        let by_key: HashMap<_, _> = items.iter().map(|item| (item.key, item)).collect();
        // Process only mounted entries here, and immediately release any removed key.
        // A quick switch back clears the deadline before the original state can be dropped.
        self.panels.retain(|key, panel| {
            let Some(item) = by_key.get(key.as_str()) else {
                return false;
            };
            if active == Some(item.key) {
                panel.retire_at = None;
                return true;
            }
            if item.force_render
                || !options
                    .destroy_on_hidden
                    .or(item.destroy_on_hidden)
                    .unwrap_or(false)
            {
                return true;
            }
            if animated && let Some(deadline) = panel.retire_at.filter(|deadline| *deadline > now) {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(deadline - now));
                return true;
            }
            false
        });
        for item in items
            .iter()
            .filter(|item| item.force_render || active == Some(item.key))
        {
            if !self.panels.contains_key(item.key) {
                self.panels.insert(
                    item.key.to_owned(),
                    MountedPanel {
                        value: init(item.key),
                        mount: self.next_mount,
                        retire_at: None,
                    },
                );
                self.next_mount = self.next_mount.wrapping_add(1);
            }
        }
    }
}

/// Draw controlled Tabs with state stored separately for each mounted panel.
/// Example: use `|_| String::new()` for independent edit buffers.
pub fn tabs_with_panel_state<'a, T, R>(
    ui: &mut Ui,
    items: &[TabItem<'a>],
    active_key: Option<&str>,
    options: TabsOptions<'_>,
    state: &mut TabsPanelState<T>,
    init: impl FnMut(&str) -> T,
    draw: impl FnOnce(&mut Ui, &'a str, &mut T) -> R,
) -> (Option<R>, Option<TabEvent<'a>>) {
    tabs_with_panel_state_and_extras(
        ui,
        items,
        active_key,
        options,
        TabBarExtras::default(),
        state,
        init,
        draw,
    )
}

/// Draw controlled Tabs with owned panel state and extra bar slots.
/// Example: supply a trailing slot for actions shared by all panels.
pub fn tabs_with_panel_state_and_extras<'a, T, R>(
    ui: &mut Ui,
    items: &[TabItem<'a>],
    active_key: Option<&str>,
    options: TabsOptions<'_>,
    extras: TabBarExtras<'_>,
    state: &mut TabsPanelState<T>,
    init: impl FnMut(&str) -> T,
    draw: impl FnOnce(&mut Ui, &'a str, &mut T) -> R,
) -> (Option<R>, Option<TabEvent<'a>>) {
    let active = active_key.filter(|key| items.iter().any(|item| item.key == *key));
    // A sizing pass must not mount or unmount panels as those actions can have side effects.
    if ui.is_visible() && !ui.is_sizing_pass() {
        state.update(ui, items, active, options, init);
    }
    let (result, event) = tabs_with_extras(ui, items, active, options, extras, |ui, key| {
        let panel = state.panels.get_mut(key)?;
        Some(
            ui.push_id(panel.mount, |ui| draw(ui, key, &mut panel.value))
                .inner,
        )
    });
    (result.flatten(), event)
}
