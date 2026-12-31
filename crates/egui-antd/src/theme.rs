use egui::{Color32, CornerRadius, FontId};

/// State colors for an accent. Supply the full palette when changing the primary color.
#[derive(Clone, Copy, Debug)]
pub struct Accent {
    /// Resting fill, text or border when the accent is in use.
    pub normal: Color32,
    /// Hovered fill or text.
    pub hover: Color32,
    /// Pressed fill or text.
    pub active: Color32,
    /// Subtle fill.
    pub background: Color32,
    /// Hovered subtle fill.
    pub background_hover: Color32,
    /// Pressed subtle fill or keyboard focus outline.
    pub background_active: Color32,
    /// Hovered validation border.
    pub border_hover: Color32,
    /// Focus halo.
    pub outline: Color32,
}

/// A component's primary color override.
#[derive(Clone, Copy, Debug)]
pub enum PrimaryToken {
    /// Override the resting color and inherit the other themed states.
    Color(Color32),
    /// Derive all primary state colors from a seed in the active light or dark mode.
    Seed(Color32),
    /// Set every primary state color directly.
    Palette(Accent),
}

impl PrimaryToken {
    /// Apply a token to a component palette. Example: a seed also updates hover and pressed colors.
    pub(crate) fn resolve(self, theme: Theme) -> Theme {
        match self {
            Self::Color(normal) => Theme {
                primary: Accent {
                    normal,
                    ..theme.primary
                },
                ..theme
            },
            Self::Seed(color) => theme.with_primary_color(color),
            Self::Palette(primary) => Theme { primary, ..theme },
        }
    }
}

/// Theme overrides for Button's default and interactive styles.
#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonTokens {
    /// Optional replacement for the default click wave.
    pub wave: Option<crate::ButtonWaveEffect>,
    /// Primary color override.
    pub primary: Option<PrimaryToken>,
    /// Horizontal padding for the middle and large sizes, including the border.
    pub padding_inline: Option<f32>,
    /// Horizontal padding for the small size, including the border.
    pub padding_inline_small: Option<f32>,
    /// Icon and loading indicator side length.
    pub icon_size: Option<f32>,
    /// Color of the primary button's label.
    pub primary_text: Option<Color32>,
    /// Disabled fill for a neutral outlined button. Example: 10% black.
    pub default_bg_disabled: Option<Color32>,
    /// Disabled fill for any dashed button. Example: 40% black.
    pub dashed_bg_disabled: Option<Color32>,
    /// Whether to space a label of exactly two Chinese characters, true by default. Example: false
    /// -> "部署" stays "部署".
    pub auto_insert_space: Option<bool>,
}

impl ButtonTokens {
    /// Resolve unset button values from the parent scope. Example: a local color keeps the parent padding.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            wave: self.wave.or(parent.wave),
            primary: self.primary.or(parent.primary),
            padding_inline: self.padding_inline.or(parent.padding_inline),
            padding_inline_small: self.padding_inline_small.or(parent.padding_inline_small),
            icon_size: self.icon_size.or(parent.icon_size),
            primary_text: self.primary_text.or(parent.primary_text),
            default_bg_disabled: self.default_bg_disabled.or(parent.default_bg_disabled),
            dashed_bg_disabled: self.dashed_bg_disabled.or(parent.dashed_bg_disabled),
            auto_insert_space: self.auto_insert_space.or(parent.auto_insert_space),
        }
    }
}

/// Theme overrides for the Input family.
#[derive(Clone, Copy, Debug, Default)]
pub struct InputTokens {
    /// Primary color override.
    pub primary: Option<PrimaryToken>,
    /// Horizontal padding, including the border.
    pub padding_inline: Option<u8>,
    /// Border used for the normal validation state on hover.
    pub hover_border: Option<Color32>,
    /// Border used for the normal validation state when focused.
    pub focus_border: Option<Color32>,
    /// Width of the outer focus halo.
    pub focus_outline_width: Option<f32>,
}

impl InputTokens {
    /// Resolve unset input values from the parent scope. Example: a local focus color keeps the parent halo width.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            primary: self.primary.or(parent.primary),
            padding_inline: self.padding_inline.or(parent.padding_inline),
            hover_border: self.hover_border.or(parent.hover_border),
            focus_border: self.focus_border.or(parent.focus_border),
            focus_outline_width: self.focus_outline_width.or(parent.focus_outline_width),
        }
    }
}

/// Arrow and indicator geometry for Carousel.
#[derive(Clone, Copy, Debug, Default)]
pub struct CarouselTokens {
    /// Size of each navigation arrow in points.
    pub arrow_size: Option<f32>,
    /// Distance from each arrow to the carousel edge.
    pub arrow_offset: Option<f32>,
    /// Length of an inactive indicator along the strip.
    pub dot_width: Option<f32>,
    /// Thickness of an indicator across the strip.
    pub dot_height: Option<f32>,
    /// Empty space on each side of every indicator.
    pub dot_gap: Option<f32>,
    /// Distance from the indicator strip to the carousel edge.
    pub dot_offset: Option<f32>,
    /// Length of the active indicator along the strip.
    pub dot_active_width: Option<f32>,
}

impl CarouselTokens {
    /// Inherit each unset value. Example: a local arrow offset keeps the provider's indicator length.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            arrow_size: self.arrow_size.or(parent.arrow_size),
            arrow_offset: self.arrow_offset.or(parent.arrow_offset),
            dot_width: self.dot_width.or(parent.dot_width),
            dot_height: self.dot_height.or(parent.dot_height),
            dot_gap: self.dot_gap.or(parent.dot_gap),
            dot_offset: self.dot_offset.or(parent.dot_offset),
            dot_active_width: self.dot_active_width.or(parent.dot_active_width),
        }
    }
}

/// Color overrides for Tabs.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabsTokens {
    /// Stacking value of the overflow menu.
    pub z_index_popup: Option<i32>,
    /// Card tab height for middle Tabs, in points.
    pub card_height: Option<f32>,
    /// Card tab height for small Tabs, in points.
    pub card_height_small: Option<f32>,
    /// Card tab height for large Tabs, in points.
    pub card_height_large: Option<f32>,
    /// Tab heading font size for middle Tabs, in points.
    pub title_font_size: Option<f32>,
    /// Tab heading font size for small Tabs, in points.
    pub title_font_size_small: Option<f32>,
    /// Tab heading font size for large Tabs, in points.
    pub title_font_size_large: Option<f32>,
    /// Horizontal and vertical insets of a card tab for middle Tabs, in points.
    pub card_padding: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a card tab for small Tabs, in points.
    pub card_padding_small: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a card tab for large Tabs, in points.
    pub card_padding_large: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a horizontal line tab for middle Tabs, in points.
    pub horizontal_item_padding: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a horizontal line tab for small Tabs, in points.
    pub horizontal_item_padding_small: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a horizontal line tab for large Tabs, in points.
    pub horizontal_item_padding_large: Option<egui::Vec2>,
    /// Horizontal and vertical insets of a vertical line tab.
    pub vertical_item_padding: Option<egui::Vec2>,
    /// Gap between adjacent card tabs.
    pub card_gutter: Option<f32>,
    /// Gap between adjacent horizontal line tabs.
    pub horizontal_item_gutter: Option<f32>,
    /// Per-edge margins of subsequent vertical headings, overriding vertical_item_margin.
    pub vertical_tab_margin: Option<egui::epaint::MarginF32>,
    /// Per-edge margins of the horizontal tab bar, overriding horizontal_margin.
    pub horizontal_bar_margin: Option<egui::epaint::MarginF32>,
    /// Vertical gap between adjacent line tabs.
    pub vertical_item_margin: Option<f32>,
    /// Distance between the horizontal tab bar and its panel.
    pub horizontal_margin: Option<f32>,
    /// Fill of unselected card tabs.
    pub card_bg: Option<Color32>,
    /// Color of the line indicator.
    pub ink_bar_color: Option<Color32>,
    /// Default heading text color.
    pub item_color: Option<Color32>,
    /// Text color while pressing a heading.
    pub item_active_color: Option<Color32>,
    /// Text color while hovering an unselected heading.
    pub item_hover_color: Option<Color32>,
    /// Text color of the selected heading.
    pub item_selected_color: Option<Color32>,
}

impl TabsTokens {
    /// Inherit unset colors. Example: a local indicator color keeps the parent text colors.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            z_index_popup: self.z_index_popup.or(parent.z_index_popup),
            horizontal_bar_margin: self.horizontal_bar_margin.or(parent.horizontal_bar_margin),
            vertical_tab_margin: self.vertical_tab_margin.or(parent.vertical_tab_margin),
            card_height: self.card_height.or(parent.card_height),
            card_height_small: self.card_height_small.or(parent.card_height_small),
            card_height_large: self.card_height_large.or(parent.card_height_large),
            title_font_size: self.title_font_size.or(parent.title_font_size),
            title_font_size_small: self.title_font_size_small.or(parent.title_font_size_small),
            title_font_size_large: self.title_font_size_large.or(parent.title_font_size_large),
            card_padding: self.card_padding.or(parent.card_padding),
            card_padding_small: self.card_padding_small.or(parent.card_padding_small),
            card_padding_large: self.card_padding_large.or(parent.card_padding_large),
            horizontal_item_padding: self
                .horizontal_item_padding
                .or(parent.horizontal_item_padding),
            horizontal_item_padding_small: self
                .horizontal_item_padding_small
                .or(parent.horizontal_item_padding_small),
            horizontal_item_padding_large: self
                .horizontal_item_padding_large
                .or(parent.horizontal_item_padding_large),
            vertical_item_padding: self.vertical_item_padding.or(parent.vertical_item_padding),
            card_gutter: self.card_gutter.or(parent.card_gutter),
            horizontal_item_gutter: self
                .horizontal_item_gutter
                .or(parent.horizontal_item_gutter),
            vertical_item_margin: self.vertical_item_margin.or(parent.vertical_item_margin),
            horizontal_margin: self.horizontal_margin.or(parent.horizontal_margin),
            card_bg: self.card_bg.or(parent.card_bg),
            ink_bar_color: self.ink_bar_color.or(parent.ink_bar_color),
            item_color: self.item_color.or(parent.item_color),
            item_active_color: self.item_active_color.or(parent.item_active_color),
            item_hover_color: self.item_hover_color.or(parent.item_hover_color),
            item_selected_color: self.item_selected_color.or(parent.item_selected_color),
        }
    }
}

/// Content color and spacing for Message.
#[derive(Clone, Copy, Debug, Default)]
pub struct MessageTokens {
    /// Absolute stacking value of the floating cards.
    pub z_index_popup: Option<i32>,
    /// Fill behind the icon and message text.
    pub content_bg: Option<Color32>,
    /// Insets between the content and the edge of the bubble.
    pub content_padding: Option<egui::Margin>,
}

impl MessageTokens {
    /// Inherit unset fields. Example: local padding keeps the surrounding background color.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            z_index_popup: self.z_index_popup.or(parent.z_index_popup),
            content_bg: self.content_bg.or(parent.content_bg),
            content_padding: self.content_padding.or(parent.content_padding),
        }
    }
}

/// Fill of the Notification timeout progress indicator.
#[derive(Clone, Copy, Debug)]
pub enum NotificationProgressFill {
    /// A single fill color.
    Solid(Color32),
    /// A gradient from the start to the end of the progress track.
    Linear([Color32; 2]),
}

/// Width and status colors for Notification.
#[derive(Clone, Copy, Debug, Default)]
pub struct NotificationTokens {
    /// Absolute stacking value of the floating cards.
    pub z_index_popup: Option<i32>,
    /// Preferred notification width in points.
    pub width: Option<f32>,
    /// Fill of the countdown progress indicator.
    pub progress_bg: Option<NotificationProgressFill>,
    /// Background of the success variant.
    pub success_bg: Option<Color32>,
    /// Background of the error variant.
    pub error_bg: Option<Color32>,
    /// Background of the info variant.
    pub info_bg: Option<Color32>,
    /// Background of the warning variant.
    pub warning_bg: Option<Color32>,
}

impl NotificationTokens {
    /// Inherit unset fields. Example: a local progress fill keeps the parent's width.
    pub(crate) fn with_inherited(self, parent: Self) -> Self {
        Self {
            z_index_popup: self.z_index_popup.or(parent.z_index_popup),
            width: self.width.or(parent.width),
            progress_bg: self.progress_bg.or(parent.progress_bg),
            success_bg: self.success_bg.or(parent.success_bg),
            error_bg: self.error_bg.or(parent.error_bg),
            info_bg: self.info_bg.or(parent.info_bg),
            warning_bg: self.warning_bg.or(parent.warning_bg),
        }
    }
}

/// Scoped overrides for components with independent tokens.
#[derive(Clone, Copy, Debug, Default)]
pub struct ComponentTokens {
    /// Color of text in Space.Compact addon cells. Example: a green suffix inherits its enclosing provider.
    pub space_addon_text: Option<Color32>,
    /// Base stacking value for floating components, 1000 by default.
    pub z_index_popup_base: Option<i32>,
    /// Overrides specific to Button.
    pub button: Option<ButtonTokens>,
    /// Overrides specific to Input and Input-based editors.
    pub input: Option<InputTokens>,
    /// Overrides shared by Skeleton placeholders in the provider.
    pub skeleton: Option<crate::SkeletonTokens>,
    /// Indicator sizes shared by Spin instances in the provider.
    pub spin: Option<crate::SpinTokens>,
    /// Colors and geometry shared by Progress instances in the provider.
    pub progress: Option<crate::ProgressTokens>,
    /// Container and icon dimensions shared by Alert instances.
    pub alert: Option<crate::AlertTokens>,
    /// Typography, icons, and spacing shared by Result panels.
    pub result: Option<crate::ResultTokens>,
    /// Arrow and indicator geometry shared by Carousel instances.
    pub carousel: Option<CarouselTokens>,
    /// Calendar surface colors, selected dates and compact panel dimensions.
    pub calendar: Option<crate::CalendarTokens>,
    /// Colors shared by Tabs headings and indicators.
    pub tabs: Option<TabsTokens>,
    /// Content color and spacing shared by Message bubbles.
    pub message: Option<MessageTokens>,
    /// Width and status colors shared by Notification panels.
    pub notification: Option<NotificationTokens>,
}

/// Shared colors for the components. Start with [`Theme::LIGHT`] to override individual tokens.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Main accent.
    pub primary: Accent,
    /// Informational feedback accent, independent of the primary color.
    pub info: Accent,
    /// Successful operation accent.
    pub success: Accent,
    /// Error and destructive action accent.
    pub error: Accent,
    /// Warning accent.
    pub warning: Accent,
    /// Base control fill.
    pub surface: Color32,
    /// Standard label color.
    pub text: Color32,
    /// Label on solid accent fills.
    pub on_accent: Color32,
    /// Default border.
    pub border: Color32,
    /// Disabled text and placeholder color.
    pub muted: Color32,
    /// Disabled and subtle neutral fill.
    pub disabled_fill: Color32,
    /// Hovered neutral fill.
    pub hover_fill: Color32,
    /// Pressed neutral fill.
    pub active_fill: Color32,
    /// Fill of dark-themed navigation (Layout `siderBg`, Menu `darkItemBg`), `#001529` in both modes.
    pub dark_nav_fill: Color32,
    /// Ink opacity of tertiary text (Ant `colorTextTertiary`, Typography `secondary`) over the
    /// surface. Ant's 0.45 gives #8c8c8c on white, 3.4:1; a host that needs WCAG AA raises it.
    /// Example: 0.58 on white -> #6b6b6b, 5.3:1.
    pub tertiary_text_opacity: f32,
}

impl Theme {
    /// Light palette from Ant Design 6.7.2, expressed as egui colors.
    pub const LIGHT: Self = Self {
        primary: LIGHT_PRIMARY,
        info: Accent {
            hover: rgb(0x69b1ff),
            ..LIGHT_PRIMARY
        },
        success: Accent {
            normal: rgb(0x52c41a),
            hover: rgb(0x95de64),
            active: rgb(0x389e0d),
            background: rgb(0xf6ffed),
            background_hover: rgb(0xd9f7be),
            background_active: rgb(0xb7eb8f),
            border_hover: rgb(0x95de64),
            outline: rgb(0xf6ffed),
        },
        error: Accent {
            normal: rgb(0xff4d4f),
            hover: rgb(0xff7875),
            active: rgb(0xd9363e),
            background: rgb(0xfff2f0),
            background_hover: rgb(0xfff1f0),
            background_active: rgb(0xffccc7),
            border_hover: rgb(0xffa39e),
            outline: rgb(0xfff2f0),
        },
        warning: Accent {
            normal: rgb(0xfaad14),
            hover: rgb(0xffd666),
            active: rgb(0xd48806),
            background: rgb(0xfffbe6),
            background_hover: rgb(0xfff1b8),
            background_active: rgb(0xffe58f),
            border_hover: rgb(0xffd666),
            outline: rgb(0xfffbe6),
        },
        surface: Color32::WHITE,
        text: rgb(0x1f1f1f),
        on_accent: Color32::WHITE,
        border: rgb(0xd9d9d9),
        muted: rgb(0xbfbfbf),
        disabled_fill: rgb(0xf5f5f5),
        hover_fill: rgb(0xf0f0f0),
        active_fill: rgb(0xd9d9d9),
        dark_nav_fill: rgb(0x001529),
        tertiary_text_opacity: 0.45,
    };

    /// Dark palette derived from the Ant Design 6.7.2 dark algorithm.
    pub const DARK: Self = Self {
        primary: dark([0x15325b, 0x15417e, 0x1554ad, 0x1668dc, 0x3c89e8], true),
        info: Accent {
            hover: rgb(0x15417e),
            background: rgb(0x111a2c),
            background_hover: rgb(0x112545),
            ..dark([0x15325b, 0x15417e, 0x1554ad, 0x1668dc, 0x3c89e8], false)
        },
        success: Accent {
            hover: rgb(0x306317),
            background: rgb(0x162312),
            background_hover: rgb(0x1d3712),
            ..dark([0x274916, 0x306317, 0x3c8618, 0x49aa19, 0x6abe39], false)
        },
        error: Accent {
            background: rgb(0x2c1618),
            background_hover: rgb(0x451d1f),
            ..dark([0x5b2526, 0x7e2e2f, 0xad393a, 0xdc4446, 0xe86e6b], false)
        },
        warning: Accent {
            hover: rgb(0x7c5914),
            background: rgb(0x2b2111),
            background_hover: rgb(0x443111),
            ..dark([0x594214, 0x7c5914, 0xaa7714, 0xd89614, 0xe8b339], false)
        },
        surface: rgb(0x141414),
        text: rgb(0xd9d9d9),
        on_accent: Color32::WHITE,
        border: rgb(0x424242),
        muted: rgb(0x595959),
        disabled_fill: rgb(0x272727),
        hover_fill: rgb(0x303030),
        active_fill: rgb(0x3e3e3e),
        dark_nav_fill: rgb(0x001529),
        tertiary_text_opacity: 0.45,
    };

    /// Derive the primary interaction colors from a brand color. Example: `Theme::DARK.with_primary_color(purple)`.
    pub fn with_primary_color(mut self, color: Color32) -> Self {
        self.primary = crate::palette::primary(color, self.is_dark());
        self
    }

    /// Generate a feedback palette independently of the brand. Example: pass Status::Warning and a gold seed.
    pub fn with_status_color(mut self, status: crate::Status, color: Color32) -> Self {
        let accent = crate::palette::feedback(color, self.is_dark(), status);
        match status {
            crate::Status::Info => self.info = accent,
            crate::Status::Success => self.success = accent,
            crate::Status::Warning => self.warning = accent,
            crate::Status::Error => self.error = accent,
        }
        self
    }

    /// Classify the surface for egui foreground and background styling. Example: `Theme::DARK.is_dark()`.
    pub fn is_dark(self) -> bool {
        let [red, green, blue, _] = self.surface.to_srgba_unmultiplied();
        u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114 < 128_000
    }

    /// Resolve the secondary text color over the surface. Example: light returns `#595959`.
    pub(crate) fn secondary_text(self) -> Color32 {
        self.neutral_text(0.65)
    }

    /// Resolve the tertiary text color over the surface at [`Theme::tertiary_text_opacity`].
    /// Example: light returns `#8c8c8c`.
    pub(crate) fn tertiary_text(self) -> Color32 {
        self.neutral_text(self.tertiary_text_opacity)
    }

    /// Composite neutral ink over the surface in sRGB. Example: 45% black on white gives gray 140.
    fn neutral_text(self, opacity: f32) -> Color32 {
        let [red, green, blue, _] = self.surface.to_srgba_unmultiplied();
        let ink = if self.is_dark() { 255.0 } else { 0.0 };
        let [red, green, blue] = [red, green, blue]
            .map(|channel| (f32::from(channel) * (1.0 - opacity) + ink * opacity).round() as u8);
        Color32::from_rgb(red, green, blue)
    }
}

/// Default blue shared by the independent light primary and information accents.
const LIGHT_PRIMARY: Accent = Accent {
    normal: rgb(0x1677ff),
    hover: rgb(0x4096ff),
    active: rgb(0x0958d9),
    background: rgb(0xe6f4ff),
    background_hover: rgb(0xbae0ff),
    background_active: rgb(0x91caff),
    border_hover: rgb(0x69b1ff),
    outline: rgb(0xe6f4ff),
};

/// Map dark shades three through seven to the roles used by native widgets.
const fn dark(colors: [u32; 5], primary: bool) -> Accent {
    let [third, fourth, fifth, sixth, seventh] = colors;
    Accent {
        normal: rgb(sixth),
        hover: rgb(seventh),
        active: rgb(fifth),
        background: rgb(third),
        background_hover: rgb(fourth),
        background_active: rgb(third),
        border_hover: rgb(fourth),
        outline: if primary { rgb(third) } else { rgb(fourth) },
    }
}

/// Convert a web color literal to an opaque egui color. Example: `0xffffff → white`.
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Control heights in egui points, corresponding to Ant Design's small, middle and large sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    /// 24 points.
    Small,
    /// 32 points.
    #[default]
    Middle,
    /// 40 points.
    Large,
}

/// Layout and interaction tokens inherited by components within a config provider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeMetrics {
    /// Height of a middle-sized control, in egui points.
    pub control_height: f32,
    /// Base proportional text size, in egui points.
    pub font_size: f32,
    /// Radius of a middle-sized control, in egui points.
    pub border_radius: u8,
    /// Default gap between egui widgets, in egui points.
    pub spacing: f32,
    /// Show visible keyboard focus outlines on Ant controls.
    pub focus_outline: bool,
    /// Enable optional decorative motion, including loading indicators.
    pub motion: bool,
}

impl ThemeMetrics {
    /// Default density from Ant Design 6.7.2.
    pub const NORMAL: Self = Self {
        control_height: 32.0,
        font_size: 14.0,
        border_radius: 6,
        spacing: 8.0,
        focus_outline: true,
        motion: true,
    };

    /// Reduced font size, height and spacing used by the compact algorithm.
    pub const COMPACT: Self = Self {
        control_height: 28.0,
        font_size: 12.0,
        spacing: 4.0,
        ..Self::NORMAL
    };

    /// Derive the control height for the chosen size. Example: `COMPACT.height(Size::Large) == 35.0`.
    pub fn height(self, size: Size) -> f32 {
        let base = positive(self.control_height, Self::NORMAL.control_height);
        match size {
            Size::Small => base * 0.75,
            Size::Middle => base,
            Size::Large => base * 1.25,
        }
    }

    /// Get a control radius. Example: `NORMAL.radius(Size::Small)` uses four points.
    pub fn radius(self, size: Size) -> CornerRadius {
        let base = self.border_radius;
        let radius = match size {
            Size::Small => match base {
                0..=4 => base,
                5..=6 => 4,
                7 => 5,
                8..=13 => 6,
                14..=15 => 7,
                _ => 8,
            },
            Size::Middle => base,
            Size::Large => match base {
                0..=4 => base,
                5 => 6,
                6..=15 => base + 2,
                _ => 16,
            },
        };
        CornerRadius::same(radius)
    }

    /// Derive a proportional control font. Example: `NORMAL.font(Size::Large)` uses 16 points.
    pub fn font(self, size: Size) -> FontId {
        FontId::proportional(self.font_scale(if size == Size::Large { 1 } else { 0 }))
    }

    /// Ant's font scale step from the base size (`getFontSizes`).
    /// Steps: -1 fontSizeSM, 0 fontSize, 1 fontSizeLG, 2 fontSizeXL, 1..=5 heading 5..=1.
    /// Example: `NORMAL.font_scale(-1) == 12.0`, `COMPACT.font_scale(-1) == 10.0`, `NORMAL.font_scale(3) == 24.0`.
    pub fn font_scale(self, step: i32) -> f32 {
        let base = positive(self.font_size, Self::NORMAL.font_size);
        if step == 0 {
            return base.max(1.0);
        }
        let scaled = base * (step as f32 / 5.0).exp();
        // Ant rounds smaller steps up and larger steps down, then snaps to an even size.
        let whole = if step < 0 {
            scaled.ceil()
        } else {
            scaled.floor()
        };
        ((whole / 2.0).floor() * 2.0).max(1.0)
    }

    /// Scale Ant's base `lineHeight` (22/14, from `(fontSize + 8) / fontSize` at 14pt) to a font size.
    /// Callers round when they need whole-point rows. Example: `ThemeMetrics::line_height(14.0) == 22.0`.
    pub fn line_height(font_size: f32) -> f32 {
        font_size * (22.0 / 14.0)
    }

    /// Derive Ant's small text font (`fontSizeSM`). Example: `NORMAL.small_font()` uses 12 points, `COMPACT` 10.
    pub fn small_font(self) -> FontId {
        FontId::proportional(self.font_scale(-1))
    }

    /// Derive a heading size (`fontSizeHeading1..5`). Example: `NORMAL.heading_size(3) == 24.0`.
    /// Levels outside 1..=5 clamp to the nearest heading.
    pub fn heading_size(self, level: u8) -> f32 {
        self.font_scale(6 - i32::from(level.clamp(1, 5)))
    }
}

/// Use an inherited default for a non-positive or non-finite geometry seed.
fn positive(value: f32, default: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        default
    }
}

impl Size {
    /// Get the control height. Example: `Size::Middle → 32.0`.
    pub fn height(self) -> f32 {
        ThemeMetrics::NORMAL.height(self)
    }
}

/// Paint Ant's keyboard focus outline (`genFocusOutline`) around a focused element's box.
/// The ring is `lineWidthFocus` (3pt) of `colorPrimaryBorder` at `outline-offset: 1`; nothing is
/// drawn when `ThemeMetrics::focus_outline` is off (Ant's `focusOutline: false` sets the width to 0).
/// Example: `focus_ring(ui, button_rect, 6)` → 3pt ring 1pt outside the button with 7pt corners.
pub(crate) fn focus_ring(ui: &egui::Ui, rect: egui::Rect, radius: impl Into<CornerRadius>) {
    if !ThemeMetrics::current(ui).focus_outline {
        return;
    }
    // CSS grows rounded corners by the outline offset and keeps square corners square.
    let grow = |corner: u8| {
        if corner == 0 {
            0
        } else {
            corner.saturating_add(1)
        }
    };
    let radius = radius.into();
    ui.painter().rect_stroke(
        rect.expand(1.0),
        CornerRadius {
            nw: grow(radius.nw),
            ne: grow(radius.ne),
            sw: grow(radius.sw),
            se: grow(radius.se),
        },
        egui::Stroke::new(3.0, Theme::current(ui).primary.background_active),
        egui::StrokeKind::Outside,
    );
}
