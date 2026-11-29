use crate::{ComponentTokens, Feedback, InputVariant, Size, Theme, ThemeMetrics};
use egui::{Context, Id, InnerResponse, Stroke, TextStyle, Ui};

/// Apply an Ant Design palette for the current UI scope.
#[derive(Clone, Copy, Debug)]
pub struct ConfigProvider {
    /// Tokens consumed by Ant Design widgets and egui selection styling.
    pub theme: Theme,
}

/// Inherited control defaults used by a configuration scope.
#[derive(Clone, Copy, Debug, Default)]
pub struct ComponentDefaults {
    /// Block interaction inside this provider. An ancestor can also disable a child scope.
    pub disabled: Option<bool>,
    /// Default control size when the widget has no explicit size.
    pub size: Option<Size>,
    /// Default surface treatment for unconfigured inputs.
    pub input_variant: Option<InputVariant>,
}

impl ComponentDefaults {
    /// Read the local inherited values. Example: outside a provider all defaults are unset.
    pub fn current(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp::<Self>(palette_id().with("control defaults")))
            .unwrap_or_default()
    }
}

impl ConfigProvider {
    /// Build a provider. Example: `ConfigProvider::new(Theme::LIGHT)`.
    pub fn new(theme: Theme) -> Self {
        Self { theme }
    }

    /// Install the window's component tokens, e.g. switching a desktop app to dark mode.
    /// Scoped providers can still override these defaults. Existing host layout and fonts are preserved.
    pub fn install(self, ctx: &Context, metrics: ThemeMetrics, components: ComponentTokens) {
        ctx.data_mut(|data| data.insert_temp(palette_id(), (self.theme, metrics, components)));
    }

    /// Render locally themed content. Example: `provider.show(ui, |ui| typography(ui, TextKind::Body, "Title"))`.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.show_with_metrics(ui, ThemeMetrics::current(ui), content)
    }

    /// Render a palette and layout tokens together. Example: `provider.show_with_metrics(ui, ThemeMetrics::COMPACT, draw)`.
    pub fn show_with_metrics<R>(
        self,
        ui: &mut Ui,
        metrics: ThemeMetrics,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.show_with_tokens(ui, metrics, ComponentTokens::current(ui), content)
    }

    /// Render independent component tokens and restore the previous scope afterwards.
    pub fn show_with_tokens<R>(
        self,
        ui: &mut Ui,
        metrics: ThemeMetrics,
        components: ComponentTokens,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.show_configured(
            ui,
            metrics,
            components,
            ComponentDefaults::default(),
            content,
        )
    }

    /// Show a nested scope with control defaults. Example: a small provider sizes unconfigured buttons.
    pub fn show_configured<R>(
        self,
        ui: &mut Ui,
        metrics: ThemeMetrics,
        components: ComponentTokens,
        defaults: ComponentDefaults,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let id = palette_id();
        let defaults_id = id.with("control defaults");
        let (previous, previous_defaults, defaults) = ui.data_mut(|data| {
            let previous = data.get_temp::<(Theme, ThemeMetrics, ComponentTokens)>(id);
            let previous_defaults = data.get_temp::<ComponentDefaults>(defaults_id);
            let inherited_defaults = previous_defaults.unwrap_or_default();
            let defaults = ComponentDefaults {
                disabled: defaults.disabled.or(inherited_defaults.disabled),
                size: defaults.size.or(inherited_defaults.size),
                input_variant: defaults.input_variant.or(inherited_defaults.input_variant),
            };
            let inherited = previous.map_or_else(ComponentTokens::default, |(_, _, value)| value);
            let components = ComponentTokens {
                space_addon_text: components.space_addon_text.or(inherited.space_addon_text),
                z_index_popup_base: components
                    .z_index_popup_base
                    .or(inherited.z_index_popup_base),
                button: components
                    .button
                    .map(|local| local.with_inherited(inherited.button.unwrap_or_default()))
                    .or(inherited.button),
                input: components
                    .input
                    .map(|local| local.with_inherited(inherited.input.unwrap_or_default()))
                    .or(inherited.input),
                skeleton: components
                    .skeleton
                    .map(|local| local.with_inherited(inherited.skeleton.unwrap_or_default()))
                    .or(inherited.skeleton),
                spin: components
                    .spin
                    .map(|local| local.merged(inherited.spin.unwrap_or_default()))
                    .or(inherited.spin),
                progress: components
                    .progress
                    .map(|local| local.merged(inherited.progress.unwrap_or_default()))
                    .or(inherited.progress),
                alert: components
                    .alert
                    .map(|local| local.merged(inherited.alert.unwrap_or_default()))
                    .or(inherited.alert),
                result: components
                    .result
                    .map(|local| local.merged(inherited.result.unwrap_or_default()))
                    .or(inherited.result),
                calendar: components
                    .calendar
                    .map(|local| local.merged(inherited.calendar.unwrap_or_default()))
                    .or(inherited.calendar),
                carousel: components
                    .carousel
                    .map(|local| local.with_inherited(inherited.carousel.unwrap_or_default()))
                    .or(inherited.carousel),
                tabs: components
                    .tabs
                    .map(|local| local.with_inherited(inherited.tabs.unwrap_or_default()))
                    .or(inherited.tabs),
                message: components
                    .message
                    .map(|local| local.with_inherited(inherited.message.unwrap_or_default()))
                    .or(inherited.message),
                notification: components
                    .notification
                    .map(|local| local.with_inherited(inherited.notification.unwrap_or_default()))
                    .or(inherited.notification),
            };
            data.insert_temp(id, (self.theme, metrics, components));
            data.insert_temp(defaults_id, defaults);
            (previous, previous_defaults, defaults)
        });
        let result = ui.scope(|ui| {
            apply_style(ui, self.theme, metrics);
            if defaults.disabled == Some(true) && ui.is_enabled() {
                // Ant widgets paint their disabled colors themselves.
                ui.visuals_mut().disabled_alpha = 1.0;
                ui.disable();
            }
            content(ui)
        });
        ui.data_mut(|data| {
            if let Some(previous) = previous {
                data.insert_temp(id, previous);
            } else {
                data.remove::<(Theme, ThemeMetrics, ComponentTokens)>(id);
            }
            if let Some(previous) = previous_defaults {
                data.insert_temp(defaults_id, previous);
            } else {
                data.remove::<ComponentDefaults>(defaults_id);
            }
        });
        result
    }
}

/// Translate Ant tokens into the egui controls used inside a provider.
fn apply_style(ui: &mut Ui, theme: Theme, metrics: ThemeMetrics) {
    let style = ui.style_mut();
    for text_style in [TextStyle::Body, TextStyle::Button] {
        style
            .text_styles
            .insert(text_style, metrics.font(Size::Middle));
    }
    style.spacing.interact_size.y = metrics.height(Size::Middle);
    if metrics.spacing.is_finite() && metrics.spacing >= 0.0 {
        style.spacing.item_spacing = egui::Vec2::splat(metrics.spacing);
    }
    let radius = metrics.radius(Size::Middle);
    let visuals = &mut style.visuals;
    visuals.dark_mode = theme.is_dark();
    visuals.override_text_color = Some(theme.text);
    visuals.weak_text_color = Some(theme.text.gamma_multiply(0.65));
    visuals.selection.bg_fill = theme.primary.normal;
    visuals.selection.stroke.color = theme.on_accent;
    visuals.hyperlink_color = theme.primary.hover;
    visuals.window_fill = theme.surface;
    visuals.panel_fill = theme.surface;
    visuals.extreme_bg_color = theme.surface;
    visuals.text_edit_bg_color = Some(theme.surface);
    visuals.code_bg_color = theme.disabled_fill;
    visuals.faint_bg_color = theme.disabled_fill;
    visuals.warn_fg_color = theme.warning.normal;
    visuals.error_fg_color = theme.error.normal;
    visuals.window_stroke = Stroke::new(1.0, theme.border);
    visuals.window_corner_radius = radius;
    visuals.menu_corner_radius = radius;
    for (widget, fill, border) in [
        (
            &mut visuals.widgets.noninteractive,
            theme.surface,
            theme.border,
        ),
        (&mut visuals.widgets.inactive, theme.surface, theme.border),
        (
            &mut visuals.widgets.hovered,
            theme.hover_fill,
            theme.primary.hover,
        ),
        (
            &mut visuals.widgets.active,
            theme.primary.background,
            theme.primary.normal,
        ),
        (
            &mut visuals.widgets.open,
            theme.surface,
            theme.primary.normal,
        ),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0, border);
        widget.fg_stroke.color = theme.text;
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
}

/// Own the application theme and feedback lifetime. Example: `AntApp::default().show(ui, id, draw)`.
#[derive(Default)]
pub struct AntApp {
    /// Theme applied to the application surface.
    pub theme: Option<Theme>,
    /// Feedback displayed on top of the application.
    pub feedback: Feedback,
}

impl AntApp {
    /// Render content and any messages or notifications queued during the frame.
    pub fn show<R>(
        &mut self,
        ui: &mut Ui,
        id: Id,
        content: impl FnOnce(&mut Ui, &mut Feedback) -> R,
    ) -> R {
        let config = ConfigProvider::new(self.theme.unwrap_or_else(|| Theme::current(ui)));
        config
            .show(ui, |ui| {
                let result = content(ui, &mut self.feedback);
                self.feedback.show(ui.ctx(), id);
                result
            })
            .inner
    }
}

/// Locate the palette for this UI context. Example: it is the same during nested provider calls.
fn palette_id() -> Id {
    Id::unique("egui-antd-theme-scope")
}

impl Theme {
    /// Resolve the theme active in a UI scope. Example: outside a provider this is `Theme::LIGHT`.
    pub fn current(ui: &Ui) -> Self {
        Self::current_context(ui.ctx())
    }

    /// Resolve tokens when creating a viewport overlay. Example: a Modal uses its caller's scope.
    pub(crate) fn current_context(ctx: &Context) -> Self {
        ctx.data(|data| data.get_temp::<(Theme, ThemeMetrics, ComponentTokens)>(palette_id()))
            .map_or(Self::LIGHT, |(theme, _, _)| theme)
    }
}

impl ThemeMetrics {
    /// Resolve the metrics active in the current UI. Example: outside a provider returns `NORMAL`.
    pub fn current(ui: &Ui) -> Self {
        Self::current_context(ui.ctx())
    }

    /// Resolve metrics for a context-owned surface. Example: a Modal inherits the caller's motion setting.
    pub(crate) fn current_context(ctx: &Context) -> Self {
        ctx.data(|data| data.get_temp::<(Theme, Self, ComponentTokens)>(palette_id()))
            .map_or(Self::NORMAL, |(_, metrics, _)| metrics)
    }
}

impl ComponentTokens {
    /// Read component overrides from the current scope. Example: outside a provider all overrides are absent.
    pub fn current(ui: &Ui) -> Self {
        Self::current_context(ui.ctx())
    }

    /// Resolve overrides for a viewport overlay. Example: fullscreen Spin reads the active provider.
    pub(crate) fn current_context(ctx: &Context) -> Self {
        ctx.data(|data| data.get_temp::<(Theme, ThemeMetrics, Self)>(palette_id()))
            .map_or_else(Self::default, |(_, _, components)| components)
    }
}

/// Components which consult ConfigProvider when their filtered data is empty.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmptyComponent {
    /// Single or multiple choice selector.
    Select,
    /// Hierarchical choice selector.
    TreeSelect,
    /// Cascading selector and its inline panel.
    Cascader,
    /// Source or target transfer list.
    Transfer,
    /// Regular or virtual table body.
    Table,
}

/// The nearest provider's custom renderer, shared by selectors, transfers and tables.
#[derive(Clone)]
struct EmptyRenderer(std::sync::Arc<dyn Fn(&mut Ui, EmptyComponent) + Send + Sync>);

impl ConfigProvider {
    /// Replace empty views in a subtree. Example: show a search hint when a Table has no rows.
    pub fn show_with_empty<R>(
        self,
        ui: &mut Ui,
        renderer: std::sync::Arc<dyn Fn(&mut Ui, EmptyComponent) + Send + Sync>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let key = palette_id().with("empty renderer");
        let previous = ui.data_mut(|data| {
            let parent = data.get_temp::<EmptyRenderer>(key);
            data.insert_temp(key, EmptyRenderer(renderer));
            parent
        });
        let result = self.show(ui, content);
        ui.data_mut(|data| match previous {
            Some(parent) => {
                data.insert_temp(key, parent);
            }
            None => data.remove::<EmptyRenderer>(key),
        });
        result
    }
}

/// Render a provider empty view if configured. Example: false lets the caller use its normal placeholder.
pub(crate) fn provider_empty(ui: &mut Ui, component: EmptyComponent) -> bool {
    let renderer =
        ui.data(|data| data.get_temp::<EmptyRenderer>(palette_id().with("empty renderer")));
    if let Some(renderer) = renderer {
        (renderer.0)(ui, component);
        true
    } else {
        false
    }
}
