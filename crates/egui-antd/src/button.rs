use std::{borrow::Cow, time::Duration};

use egui::epaint::{RoundedRect, Shape, tessellator::path};
use egui::{
    Color32, CursorIcon, Response, Role, Sense, Stroke, StrokeKind, Ui, Widget, WidgetInfo, pos2,
    vec2,
};

use crate::{
    Accent, ComponentDefaults, ComponentTokens, IconColors, IconStyle, OfficialIcon, PresetColor,
    Size, Theme, ThemeMetrics, overlays::css_bezier, text_metrics::layout_label,
};

/// Input to a custom ConfigProvider click effect, sampled on every animation frame.
#[derive(Clone, Copy, Debug)]
pub struct ButtonWaveFrame {
    /// Current button rectangle in viewport points.
    pub bounds: egui::Rect,
    /// Rounded corners after compact grouping.
    pub radius: egui::CornerRadius,
    /// Pointer position at activation, or the button center for keyboard activation.
    pub origin: egui::Pos2,
    /// Time since activation in seconds.
    pub elapsed: f32,
    /// Active button color at activation.
    pub color: Color32,
}

/// Draw the default ring, suppress it, or paint an effect over the button.
#[derive(Clone, Copy, Debug)]
pub enum ButtonWaveEffect {
    /// Use the default expanding outline.
    Default,
    /// Disable the click effect independently of other component motion.
    Disabled,
    /// Return true while the effect needs another frame.
    Paint(fn(&Ui, ButtonWaveFrame) -> bool),
}

/// Semantic button color.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonColor {
    /// Neutral styling.
    #[default]
    Default,
    /// Primary accent.
    Primary,
    /// Destructive action accent.
    Danger,
    /// A named Ant Design palette. Example: `Preset(PresetColor::Cyan)`.
    Preset(PresetColor),
}

impl ButtonColor {
    /// Resolve the state colors. Example: `Preset(Cyan)` selects the active theme's cyan palette.
    fn accent(self, theme: &Theme) -> Accent {
        match self {
            Self::Default | Self::Primary => theme.primary,
            Self::Danger => theme.error,
            Self::Preset(preset) => crate::palette::preset_button(preset, theme.is_dark()),
        }
    }

    /// Resolve the two-point shadow. Example: light cyan uses 10% opacity over white.
    fn shadow(self, theme: &Theme, accent: Accent) -> Color32 {
        match self {
            Self::Default if theme.is_dark() => Color32::from_white_alpha(10),
            Self::Default => Color32::from_black_alpha(10),
            Self::Primary | Self::Danger => accent.outline,
            Self::Preset(_) => preset_shadow(accent.background, theme.surface),
        }
    }
}

/// Resolve default solid ink and fill from the active color mode. Example: dark hover uses black on white.
fn default_solid(dark: bool, hovered: bool, pressed: bool) -> (Color32, Color32) {
    if dark {
        let fill = match (pressed, hovered) {
            (true, _) => Color32::from_white_alpha(230),
            (_, true) => Color32::WHITE,
            _ => Color32::from_white_alpha(242),
        };
        (Color32::BLACK, fill)
    } else {
        let fill = match (pressed, hovered) {
            (true, _) => Color32::from_black_alpha(242),
            (_, true) => Color32::from_black_alpha(191),
            _ => Color32::BLACK,
        };
        (Color32::WHITE, fill)
    }
}

/// Extract the smallest alpha that preserves a palette shade over its theme surface.
/// Example: light cyan over white becomes rgba(5, 255, 215, 0.10).
fn preset_shadow(shade: Color32, surface: Color32) -> Color32 {
    let shade = shade.to_srgba_unmultiplied();
    let surface = surface.to_srgba_unmultiplied();
    // Match Ant Design's getAlphaColor. Reconstruct the transparent shadow because a solid shade
    // would cover a surrounding surface that differs from the theme's container color.
    for percent in 1..100 {
        let alpha = f64::from(percent) / 100.0;
        let channels = std::array::from_fn::<_, 3, _>(|index| {
            let opacity_adjusted =
                (f64::from(shade[index]) - f64::from(surface[index]) * (1.0 - alpha)) / alpha;
            (opacity_adjusted + 0.5).floor()
        });
        if channels.iter().all(|value| (0.0..=255.0).contains(value)) {
            return Color32::from_rgba_unmultiplied(
                channels[0] as u8,
                channels[1] as u8,
                channels[2] as u8,
                (255.0 * alpha).round() as u8,
            );
        }
    }
    Color32::from_rgb(shade[0], shade[1], shade[2])
}

/// Button surface and border treatment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Bordered surface.
    #[default]
    Outlined,
    /// Bordered surface with a dashed stroke.
    Dashed,
    /// Opaque fill.
    Solid,
    /// Soft fill.
    Filled,
    /// Transparent until hovered.
    Text,
    /// Link styling for an action.
    Link,
}

/// Button outline shape. Example: an icon-only action can use `Circle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonShape {
    /// Size-specific rounded corners.
    #[default]
    Default,
    /// Circular control with a square minimum size.
    Circle,
    /// Capsule with rounded ends.
    Round,
}

/// Placement of the icon relative to a button label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IconPlacement {
    /// Before the label.
    #[default]
    Start,
    /// After the label.
    End,
}

/// A single-line Ant Design button with native egui click and focus handling.
#[must_use = "Add the button to an egui Ui"]
pub struct Button<'a> {
    /// Visible and accessible label.
    label: Cow<'a, str>,
    /// Shared visual tokens.
    theme: Option<&'a Theme>,
    /// Explicit control size, or the provider default when unset.
    size: Option<Size>,
    /// Semantic color.
    color: ButtonColor,
    /// Surface and border treatment.
    variant: ButtonVariant,
    /// Whether interaction is available.
    enabled: bool,
    /// Whether an action is in flight.
    loading: bool,
    /// Time to wait before showing the loading icon and suppressing activation.
    loading_delay: Duration,
    /// Custom progress icon and whether it spins.
    loading_icon: Option<(OfficialIcon, bool)>,
    /// Whether to space a plain label consisting of exactly two Chinese characters; None takes the
    /// provider's choice.
    auto_insert_space: Option<bool>,
    /// Outline geometry.
    shape: ButtonShape,
    /// Whether to occupy all available parent width.
    block: bool,
    /// Whether the label stands at the left end and the icon at the right, as in a choice's field.
    field: bool,
    /// Whether to draw on a transparent background.
    ghost: bool,
    /// Official vector icon, if present.
    icon: Option<OfficialIcon>,
    /// Position of the icon in the label row.
    icon_placement: IconPlacement,
    /// Accessible label for an icon-only button.
    accessible_name: Option<Cow<'a, str>>,
    /// Whether the left edge meets an adjacent input.
    joined_left: bool,
    /// Draw the neutral fill of a joined Search button.
    filled_search: bool,
    /// Optional gradient above the primary solid fill.
    gradient: Option<ButtonGradient>,
    /// Local styling for the surface and content.
    style: ButtonStyle,
}

/// Local semantic appearance for a Button's surface, border and content.
#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonStyle {
    /// Uniform button corner radius.
    pub radius: Option<u8>,
    /// Border color, including for a solid button.
    pub border: Option<Color32>,
    /// Fill color used for every enabled state.
    pub fill: Option<Color32>,
    /// Icon and label color used for every enabled state.
    pub text: Option<Color32>,
    /// Vertical padding, including the border. Setting it enables content-driven height.
    pub padding_y: Option<f32>,
    /// Horizontal padding, including the border.
    pub padding_x: Option<f32>,
    /// Replace the standard shadow.
    pub shadow: Option<egui::epaint::Shadow>,
}

/// CSS-style linear gradient with a hover fade for a primary action.
#[derive(Clone, Copy, Debug)]
pub struct ButtonGradient {
    /// Color at the start of the gradient.
    pub start: Color32,
    /// Color at the end of the gradient.
    pub end: Color32,
    /// Clockwise angle in degrees from the vertical. Example: 135 points down and right.
    pub angle: f32,
}

impl ButtonGradient {
    /// Paint inside a rounded button. Example: angle 135 interpolates toward the lower-right corner.
    fn paint(self, ui: &Ui, rect: egui::Rect, radius: egui::CornerRadius, opacity: f32) {
        let radians = self.angle.to_radians();
        let direction = vec2(radians.sin(), -radians.cos());
        let span = direction.x.abs() * rect.width() + direction.y.abs() * rect.height();
        if !span.is_finite() || span <= 0.0 {
            return;
        }
        let mut outline = Vec::new();
        path::rounded_rectangle(&mut outline, RoundedRect::new(rect, radius));
        if outline.len() < 3 {
            return;
        }
        let center = rect.center();
        let mut mesh = egui::Mesh::default();
        for point in outline {
            let progress = 0.5 + (point - center).dot(direction) / span;
            mesh.colored_vertex(
                point,
                self.start
                    .lerp_to_gamma(self.end, progress.clamp(0.0, 1.0))
                    .gamma_multiply(opacity),
            );
        }
        for index in 1..mesh.vertices.len() as u32 - 1 {
            mesh.add_triangle(0, index, index + 1);
        }
        ui.painter().add(Shape::mesh(mesh));
    }
}

/// Deadline of a loading request observed in consecutive render frames.
#[derive(Clone, Copy)]
struct LoadingDelay {
    /// Configured delay, used to reset the deadline when it changes.
    delay: Duration,
    /// Input clock time at which loading takes effect.
    deadline: f64,
    /// Last frame displaying the button with this loading request.
    last_frame: u64,
}

/// Active click wave with the color captured when the pointer was released.
#[derive(Clone, Copy)]
struct ButtonWave {
    /// Origin of the pointer activation.
    origin: egui::Pos2,
    /// Input clock time of the click.
    start: f64,
    /// Border or surface color at click time.
    color: Color32,
}

/// Paint colors resolved for a button's current interaction state.
struct Paint {
    /// Label and progress indicator.
    text: Color32,
    /// Control surface.
    fill: Color32,
    /// Border color, or transparent for borderless variants.
    border: Color32,
}

impl<'a> Button<'a> {
    /// Create a default outlined button. Example: `Button::new("Cancel")`.
    pub fn new(label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            label: label.into(),
            theme: None,
            size: None,
            color: ButtonColor::Default,
            variant: ButtonVariant::Outlined,
            enabled: true,
            loading: false,
            loading_delay: Duration::ZERO,
            loading_icon: None,
            auto_insert_space: None,
            shape: ButtonShape::Default,
            block: false,
            field: false,
            ghost: false,
            icon: None,
            icon_placement: IconPlacement::Start,
            accessible_name: None,
            joined_left: false,
            filled_search: false,
            gradient: None,
            style: ButtonStyle::default(),
        }
    }

    /// Create a solid primary action. Example: `Button::primary("Save")`.
    pub fn primary(label: impl Into<Cow<'a, str>>) -> Self {
        Self::new(label)
            .color(ButtonColor::Primary)
            .variant(ButtonVariant::Solid)
    }

    /// Use an explicit palette. Example: `.theme(&theme)`.
    pub fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = Some(theme);
        self
    }

    /// Add a rounded gradient that fades on hover. Example: violet to cyan at 135 degrees.
    pub fn gradient(mut self, gradient: ButtonGradient) -> Self {
        self.gradient = Some(gradient);
        self
    }

    /// Set semantic appearance. Example: a solid action can use a charcoal surface and white ink.
    pub fn style(mut self, style: ButtonStyle) -> Self {
        self.style = style;
        self
    }

    /// Set the control size. Example: `.size(Size::Small)`.
    pub fn size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }

    /// Set the semantic or preset color. Example: `.color(ButtonColor::Preset(PresetColor::Red))`.
    pub fn color(mut self, color: ButtonColor) -> Self {
        self.color = color;
        self
    }

    /// Set the surface treatment. Example: `.variant(ButtonVariant::Dashed)`.
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Disable an unavailable action. Example: `.enabled(false)`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Show a progress indicator and suppress activation. Example: `.loading(saving)`.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Delay the transition into loading. Example: `.loading(saving).loading_delay(Duration::from_millis(200))`.
    pub fn loading_delay(mut self, delay: Duration) -> Self {
        self.loading_delay = delay;
        self
    }

    /// Set a loading icon with optional spin. Example: `.loading_icon(sync_icon, true)`.
    pub fn loading_icon(mut self, icon: OfficialIcon, spin: bool) -> Self {
        self.loading_icon = Some((icon, spin));
        self
    }

    /// Set the automatic space in a two-character Chinese label. Example: `.auto_insert_space(false)`.
    pub fn auto_insert_space(mut self, auto_insert_space: bool) -> Self {
        self.auto_insert_space = Some(auto_insert_space);
        self
    }

    /// Set the outline shape. Example: `.shape(ButtonShape::Round)`.
    pub fn shape(mut self, shape: ButtonShape) -> Self {
        self.shape = shape;
        self
    }

    /// Stand like the field of a choice: the label at the left end, its trailing icon at the right.
    /// Example: a font picker, "Menlo          ▾".
    pub fn field(mut self) -> Self {
        self.field = true;
        self.icon_placement = IconPlacement::End;
        self.block(true)
    }

    /// Occupy the available parent width. Example: `.block(true)`.
    pub fn block(mut self, block: bool) -> Self {
        self.block = block;
        self
    }

    /// Join the left edge to a neighboring input. Example: a Search action shares the field border.
    pub(crate) fn joined_left(mut self) -> Self {
        self.joined_left = true;
        self
    }

    /// Apply the corresponding Search surface. Example: the filled editor and its action share a gray base.
    pub(crate) fn filled_search(mut self, filled: bool) -> Self {
        self.filled_search = filled;
        self
    }

    /// Draw the foreground and outline over a transparent background. Example: `.ghost(true)`.
    pub fn ghost(mut self, ghost: bool) -> Self {
        self.ghost = ghost;
        self
    }

    /// Place an official icon next to the label. Example: `.icon(search_icon, IconPlacement::End)`.
    pub fn icon(mut self, icon: OfficialIcon, placement: IconPlacement) -> Self {
        self.icon = Some(icon);
        self.icon_placement = placement;
        self
    }

    /// Place the indicator on the requested side, including the loading icon. Example: End follows the label.
    pub fn icon_placement(mut self, placement: IconPlacement) -> Self {
        self.icon_placement = placement;
        self
    }

    /// Create a button that displays only an icon. Example: `Button::icon_only("Search", search_icon)`.
    pub fn icon_only(name: impl Into<Cow<'a, str>>, icon: OfficialIcon) -> Self {
        let mut button = Self::new("").icon(icon, IconPlacement::Start);
        button.accessible_name = Some(name.into());
        button
    }

    /// Apply the official spacing rule to display text; `spaced` is the provider's choice. Example:
    /// `"部署" -> "部 署"`.
    fn visible_label(&self, spaced: Option<bool>) -> Cow<'_, str> {
        if self.auto_insert_space.or(spaced).unwrap_or(true)
            && self.icon.is_none()
            && !matches!(self.variant, ButtonVariant::Link | ButtonVariant::Text)
        {
            let mut chars = self.label.chars();
            if let (Some(first), Some(second), None) = (chars.next(), chars.next(), chars.next())
                && ('\u{4e00}'..='\u{9fa5}').contains(&first)
                && ('\u{4e00}'..='\u{9fa5}').contains(&second)
            {
                return Cow::Owned(format!("{first} {second}"));
            }
        }
        Cow::Borrowed(self.label.as_ref())
    }

    /// Draw the expanding Ant Design wave around an actionable button. Example: a primary click produces a blue ring.
    fn paint_wave(
        ui: &Ui,
        response: &Response,
        bounds: egui::Rect,
        radius: egui::CornerRadius,
        paint: &Paint,
        theme: &Theme,
        effect: ButtonWaveEffect,
    ) {
        let id = response.id.with("button click wave");
        if matches!(effect, ButtonWaveEffect::Disabled) {
            ui.data_mut(|data| data.remove::<ButtonWave>(id));
            return;
        }
        let now = ui.input(|input| input.time);
        if response.clicked() {
            let color = [paint.border, paint.fill]
                .into_iter()
                .find(|color| color.a() != 0 && *color != Color32::WHITE)
                .unwrap_or(theme.primary.normal);
            ui.data_mut(|data| {
                data.insert_temp(
                    id,
                    ButtonWave {
                        start: now,
                        color,
                        origin: response.interact_pointer_pos().unwrap_or(bounds.center()),
                    },
                )
            });
        }
        let wave = ui.data(|data| data.get_temp::<ButtonWave>(id));
        if let Some(wave) = wave {
            let elapsed = (now - wave.start).max(0.0) as f32;
            if let ButtonWaveEffect::Paint(render) = effect {
                if render(
                    ui,
                    ButtonWaveFrame {
                        bounds,
                        radius,
                        origin: wave.origin,
                        elapsed,
                        color: wave.color,
                    },
                ) {
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                } else {
                    ui.data_mut(|data| data.remove::<ButtonWave>(id));
                }
                return;
            }
            if elapsed < 2.0 {
                let ease = |progress| css_bezier(progress, 0.08, 0.82, 0.17, 1.0);
                let width = 6.0 * ease((elapsed / 0.4).min(1.0));
                let opacity = 0.2 * (1.0 - ease(elapsed / 2.0));
                ui.painter().rect_stroke(
                    bounds,
                    radius,
                    Stroke::new(width, wave.color.gamma_multiply(opacity)),
                    StrokeKind::Outside,
                );
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            } else {
                ui.data_mut(|data| data.remove::<ButtonWave>(id));
            }
        }
    }

    /// Resolve the loading request at the current frame time. Example: a 200 ms request starts on frame 12 at 60 Hz.
    fn is_loading(&self, ui: &Ui) -> bool {
        if !self.loading || self.loading_delay.is_zero() {
            return self.loading;
        }
        let id = ui.auto_id_with("antd button loading delay");
        let now = ui.input(|input| input.time);
        let frame = ui.ctx().cumulative_frame_nr();
        let deadline = ui.data_mut(|data| {
            let pending = data.get_temp_mut_or_insert_with(id, || LoadingDelay {
                delay: self.loading_delay,
                deadline: now + self.loading_delay.as_secs_f64(),
                last_frame: frame,
            });
            // A missing frame means the button was removed or completed its earlier request.
            // Restart the delay so the next operation can still finish without showing a spinner.
            if pending.delay != self.loading_delay || frame.saturating_sub(pending.last_frame) > 1 {
                pending.delay = self.loading_delay;
                pending.deadline = now + self.loading_delay.as_secs_f64();
            }
            pending.last_frame = frame;
            pending.deadline
        });
        let remaining = deadline - now;
        if remaining > 0.0 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(remaining.min(3600.0)));
        }
        remaining <= 0.0
    }

    /// Resolve button colors. Example: a hovered primary solid button uses the primary hover fill.
    fn paint(
        &self,
        theme: &Theme,
        accent: Accent,
        enabled: bool,
        hovered: bool,
        pressed: bool,
    ) -> Paint {
        let transparent = Color32::TRANSPARENT;
        if !enabled {
            let borderless = matches!(self.variant, ButtonVariant::Link | ButtonVariant::Text);
            // The standard disabled CSS colors are translucent and also apply on colored surfaces.
            // Stock Theme values hold the flat colors for other components. Respect custom tokens.
            let (stock, muted, fill) = if theme.is_dark() {
                (
                    Theme::DARK,
                    Color32::from_white_alpha(64),
                    Color32::from_white_alpha(20),
                )
            } else {
                (
                    Theme::LIGHT,
                    Color32::from_black_alpha(64),
                    Color32::from_black_alpha(10),
                )
            };
            return Paint {
                text: if theme.muted == stock.muted {
                    muted
                } else {
                    theme.muted
                },
                fill: if borderless {
                    transparent
                } else if theme.disabled_fill == stock.disabled_fill {
                    fill
                } else {
                    theme.disabled_fill
                },
                border: if borderless {
                    transparent
                } else {
                    theme.border
                },
            };
        }

        let neutral = self.color == ButtonColor::Default;
        let accent_color = match (pressed, hovered) {
            (true, _) => accent.active,
            (_, true) => accent.hover,
            _ => accent.normal,
        };
        let label = if neutral && !pressed && !hovered {
            theme.text
        } else {
            accent_color
        };
        let subtle = match (neutral, pressed, hovered) {
            (true, true, _) => theme.active_fill,
            (true, _, true) => theme.hover_fill,
            (true, _, _) => theme.disabled_fill,
            (_, true, _) => accent.background_active,
            (_, _, true)
                if self.color == ButtonColor::Danger && self.variant == ButtonVariant::Filled =>
            {
                // Danger Filled uses the midpoint between colorErrorBg and colorErrorBorder.
                accent
                    .background
                    .lerp_to_gamma(accent.background_active, 0.5)
            }
            (_, _, true) => accent.background_hover,
            _ => accent.background,
        };
        match self.variant {
            ButtonVariant::Outlined | ButtonVariant::Dashed => Paint {
                text: label,
                fill: theme.surface,
                border: if neutral && !hovered && !pressed {
                    theme.border
                } else {
                    accent_color
                },
            },
            ButtonVariant::Solid => {
                let (text, fill) = if neutral {
                    default_solid(theme.is_dark(), hovered, pressed)
                } else {
                    (theme.on_accent, accent_color)
                };
                Paint {
                    text,
                    fill,
                    border: transparent,
                }
            }
            ButtonVariant::Filled | ButtonVariant::Text => Paint {
                text: if neutral {
                    theme.text
                } else if self.variant == ButtonVariant::Filled {
                    accent.normal
                } else {
                    accent_color
                },
                fill: match (self.variant, pressed, hovered) {
                    (ButtonVariant::Filled, _, _) | (_, true, _) => subtle,
                    (_, _, true) if neutral => theme.disabled_fill,
                    (_, _, true) => accent.background,
                    _ => transparent,
                },
                border: transparent,
            },
            ButtonVariant::Link => Paint {
                text: if neutral && hovered && !pressed {
                    accent.border_hover
                } else {
                    accent_color
                },
                fill: transparent,
                border: transparent,
            },
        }
    }
}

impl Widget for Button<'_> {
    /// Allocate, interact and paint in the current frame. Example: `ui.add(Button::primary("Save"))`.
    fn ui(mut self, ui: &mut Ui) -> Response {
        // Ant applies Ghost to the surface variants and resolves a solid ghost to outlined.
        // Resolve it once so disabled borders and compact layout use the same variant.
        if self.ghost {
            match self.variant {
                ButtonVariant::Solid => self.variant = ButtonVariant::Outlined,
                ButtonVariant::Text | ButtonVariant::Link => self.ghost = false,
                _ => {}
            }
        }
        let tokens = ComponentTokens::current(ui).button.unwrap_or_default();
        let theme = self.theme.copied().unwrap_or_else(|| {
            let theme = Theme::current(ui);
            tokens
                .primary
                .map_or(theme, |primary| primary.resolve(theme))
        });
        let metrics = ThemeMetrics::current(ui);
        let compact = crate::layout::CompactItem::current(ui);
        let size = self
            .size
            .or(compact.and_then(|item| item.size))
            .or(ComponentDefaults::current(ui).size)
            .unwrap_or_default();
        let enabled = self.enabled && ui.is_enabled();
        let loading = self.is_loading(ui);
        let actionable = enabled && !loading;
        let control_height = metrics.height(size);
        let default_padding = if self.shape == ButtonShape::Circle {
            // Ant's circular shape keeps only its two borders beside the content.
            1.0
        } else if size == Size::Small {
            tokens
                .padding_inline_small
                .filter(|value| value.is_finite())
                .unwrap_or(8.0)
        } else {
            tokens
                .padding_inline
                .filter(|value| value.is_finite())
                .unwrap_or(16.0)
        }
        .max(0.0);
        let padding = self
            .style
            .padding_x
            .filter(|value| value.is_finite())
            .unwrap_or(default_padding)
            .max(0.0);
        let (icon, spin) = if loading {
            self.loading_icon.map_or_else(
                || (OfficialIcon::find("loading", IconStyle::Outlined), true),
                |(icon, spin)| (Some(icon), spin),
            )
        } else {
            (self.icon, false)
        };
        let font = metrics.font(size);
        let icon_size = if icon.is_some() {
            tokens
                .icon_size
                .filter(|size| size.is_finite() && *size > 0.0)
                .unwrap_or(font.size)
        } else {
            0.0
        };
        let gap = if icon.is_some() && !self.label.is_empty() {
            8.0
        } else {
            0.0
        };
        let indicator_width = icon_size + gap;
        let line_height = ThemeMetrics::line_height(font.size).round();
        let label = layout_label(ui, &self.visible_label(tokens.auto_insert_space), font);
        let height = self
            .style
            .padding_y
            .filter(|value| value.is_finite())
            .map_or(control_height, |padding| {
                line_height.max(icon_size) + padding.max(0.0) * 2.0
            });
        let width = if self.label.is_empty() && icon.is_some() {
            height
        } else {
            (label.width + 2.0 * padding + indicator_width).max(height)
        };
        let block = self.block || compact.is_some_and(|item| item.full_width);
        let width = if block && ui.available_width().is_finite() {
            ui.available_width().max(height)
        } else {
            width
        };
        let sense = if actionable {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width.max(height), height), sense);
        let name = self.accessible_name.as_deref().unwrap_or(&self.label);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, actionable, name));
        if !ui.is_rect_visible(rect) {
            return response;
        }

        let hovered = enabled && response.hovered();
        let pressed = actionable && response.is_pointer_button_down_on();
        let accent = self.color.accent(&theme);
        let mut paint = self.paint(&theme, accent, enabled, hovered, pressed);
        if !enabled {
            let disabled_fill = match (self.color, self.variant) {
                (_, ButtonVariant::Dashed) => tokens.dashed_bg_disabled,
                (ButtonColor::Default, ButtonVariant::Outlined) => tokens.default_bg_disabled,
                _ => None,
            };
            paint.fill = disabled_fill.unwrap_or(paint.fill);
        }
        if enabled
            && self.variant == ButtonVariant::Solid
            && self.color == ButtonColor::Primary
            && let Some(color) = tokens.primary_text
        {
            paint.text = color;
        }
        if enabled && self.ghost {
            paint.fill = Color32::TRANSPARENT;
            if self.color == ButtonColor::Default
                && !hovered
                && !pressed
                && matches!(
                    self.variant,
                    ButtonVariant::Outlined | ButtonVariant::Dashed
                )
            {
                paint.text = theme.surface;
                paint.border = theme.surface;
            }
        }
        if self.filled_search {
            paint.fill = if enabled && pressed {
                theme.active_fill
            } else if enabled && hovered {
                theme.hover_fill
            } else {
                theme.disabled_fill
            };
        }
        if enabled {
            paint.fill = self.style.fill.unwrap_or(paint.fill);
            paint.text = self.style.text.unwrap_or(paint.text);
            paint.border = self.style.border.unwrap_or(paint.border);
        }
        if loading {
            paint.fill = paint.fill.gamma_multiply(0.65);
            paint.text = paint.text.gamma_multiply(0.65);
            paint.border = paint.border.gamma_multiply(0.65);
        }
        let mut radius = match self.shape {
            ButtonShape::Default => metrics.radius(size),
            ButtonShape::Circle | ButtonShape::Round => {
                egui::CornerRadius::same((height * 0.5).round() as u8)
            }
        };
        if let Some(override_radius) = self.style.radius {
            radius = egui::CornerRadius::same(override_radius);
        }
        if self.joined_left {
            radius.nw = 0;
            radius.sw = 0;
        }
        if let Some(compact) = compact {
            radius = compact.round(radius);
        }
        let painter = ui.painter();
        let animate_wave = actionable
            && metrics.motion
            && !matches!(self.variant, ButtonVariant::Link | ButtonVariant::Text);
        let wave_effect = tokens.wave.unwrap_or(ButtonWaveEffect::Default);
        if animate_wave && !matches!(wave_effect, ButtonWaveEffect::Paint(_)) {
            Self::paint_wave(ui, &response, rect, radius, &paint, &theme, wave_effect);
        }
        if enabled && let Some(shadow) = self.style.shadow {
            painter.add(shadow.as_shape(rect, radius));
        } else if enabled
            && !self.ghost
            && matches!(
                self.variant,
                ButtonVariant::Solid | ButtonVariant::Outlined | ButtonVariant::Dashed
            )
        {
            let shadow = self.color.shadow(&theme, accent);
            let shadow_rect = rect.translate(vec2(0.0, 2.0));
            if self.color == ButtonColor::Default && self.variant == ButtonVariant::Solid {
                // CSS clips the outer shadow outside the border box. The default solid fill is
                // translucent in some states, so painting under the fill changes its color.
                painter
                    .with_clip_rect(egui::Rect::from_min_max(
                        rect.left_bottom(),
                        shadow_rect.right_bottom(),
                    ))
                    .rect_filled(shadow_rect, radius, shadow);
            } else {
                painter.rect_filled(shadow_rect, radius, shadow);
            }
        }
        painter.rect_filled(rect, radius, paint.fill);
        if enabled
            && !self.ghost
            && self.variant == ButtonVariant::Solid
            && self.color == ButtonColor::Primary
            && let Some(gradient) = self.gradient
        {
            let visibility = ui.ctx().animate_bool_with_time(
                response.id.with("button gradient visible"),
                !hovered,
                if metrics.motion { 0.3 } else { 0.0 },
            );
            if visibility > 0.0 {
                gradient.paint(
                    ui,
                    rect,
                    radius,
                    visibility * if loading { 0.65 } else { 1.0 },
                );
            }
        }
        if enabled
            && !self.ghost
            && self.variant == ButtonVariant::Solid
            && let Some(compact) = compact
        {
            let color = match self.color {
                ButtonColor::Default => {
                    let (_, fill) = default_solid(theme.is_dark(), true, false);
                    theme.surface.blend(fill.gamma_multiply(0.75))
                }
                _ => accent.hover,
            };
            compact.paint_button_seam(ui, rect, color, hovered);
        }
        if self.variant == ButtonVariant::Dashed {
            let mut outline = Vec::new();
            path::rounded_rectangle(&mut outline, RoundedRect::new(rect.shrink(0.5), radius));
            if let Some(first) = outline.first().copied() {
                outline.push(first);
                painter.extend(Shape::dashed_line(
                    &outline,
                    Stroke::new(1.0, paint.border),
                    4.0,
                    3.0,
                ));
            }
        } else {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, paint.border),
                StrokeKind::Inside,
            );
        }

        // Mouse focus and keyboard focus share an egui ID. Record how focus was acquired
        // so moving the pointer away doesn't introduce a keyboard-only outline.
        let focus_id = response.id.with("keyboard_focus");
        let keyboard_focus = if response.has_focus() && (response.gained_focus() || pressed) {
            let keyboard = !pressed && !response.clicked_by(egui::PointerButton::Primary);
            ui.data_mut(|data| data.insert_temp(focus_id, keyboard));
            keyboard
        } else {
            response.has_focus() && ui.data(|data| data.get_temp(focus_id).unwrap_or(false))
        };
        // Inset effects paint over the surface and under the label, so they remain visible and readable.
        if animate_wave && matches!(wave_effect, ButtonWaveEffect::Paint(_)) {
            Self::paint_wave(ui, &response, rect, radius, &paint, &theme, wave_effect);
        }
        if actionable && keyboard_focus {
            crate::theme::focus_ring(ui, rect, radius);
        }

        let text_width = label.width;
        let inset = (rect.height() * 0.35).round();
        let content_left = match self.field {
            true => rect.left() + inset,
            false => rect.center().x - (text_width + indicator_width) * 0.5,
        };
        let start = self.icon_placement == IconPlacement::Start;
        let text_position = pos2(
            content_left + if start { indicator_width } else { 0.0 },
            rect.center().y - label.galley.size().y * 0.5,
        );
        let mut shown = rect;
        if self.field {
            // A long label ends before the icon.
            shown.max.x -= inset + indicator_width;
        }
        painter
            .with_clip_rect(shown)
            .galley(text_position, label.galley, paint.text);
        let center = pos2(
            match self.field {
                true => rect.right() - inset - icon_size * 0.5,
                false => {
                    content_left + icon_size * 0.5 + if start { 0.0 } else { text_width + gap }
                }
            },
            rect.center().y,
        );
        if let Some(icon) = icon {
            let angle = if spin && metrics.motion {
                ui.ctx().request_repaint_after(Duration::from_millis(16));
                ui.input(|input| input.time.fract() as f32) * std::f32::consts::TAU
            } else {
                0.0
            };
            icon.paint_rotated(
                ui,
                egui::Rect::from_center_size(center, egui::Vec2::splat(icon_size)),
                IconColors {
                    primary: paint.text,
                    secondary: theme.primary.background_active,
                },
                angle,
            );
        }
        if !enabled {
            response.on_hover_cursor(CursorIcon::NotAllowed)
        } else if actionable {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}
