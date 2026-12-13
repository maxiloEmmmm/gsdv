//! Native egui components based on the Ant Design desktop system.
#![doc = include_str!("../docs/overlay-stack.md")]

#[cfg(feature = "gallery")]
extern crate self as egui_antd;

/// Interactive examples shared by the gallery window and its rendering tests.
#[cfg(feature = "gallery")]
#[path = "../gallery/ui.rs"]
pub mod gallery;

mod backdrop;
mod button;
mod color_picker;
mod controls;
mod data_entry;
mod datetime;
mod decimal_input;
mod display;
mod feedback;
mod hover_delay;
mod input;
mod input_actions;
mod layout;
mod media;
mod navigation;
mod official_icons;
mod overlays;
mod palette;
mod provider;
mod regional;
mod scroll_area;
mod scrollbar;
mod selection;
mod slider;
mod stacking;
mod surface;
mod text_match;
mod text_metrics;
mod theme;
mod typography_actions;
mod typography_content;
mod typography_shimmer;

pub use button::{
    Button, ButtonColor, ButtonGradient, ButtonShape, ButtonStyle, ButtonVariant, ButtonWaveEffect,
    ButtonWaveFrame, IconPlacement,
};
pub use color_picker::{
    ColorFormat, ColorPickerOptions, ColorPickerPanel, ColorPickerPanelRenderer,
    ColorPickerPreview, ColorPickerState, ColorPickerTextRenderer, ColorPickerTrigger,
    ColorPickerTriggerRenderer, ColorPickerTriggerState, ColorPickerUpdate, ColorPickerValue,
    ColorPreset, ColorStop, color_picker, color_picker_controlled, color_picker_modes,
    color_picker_optional, color_picker_with, gradient_color_picker,
};
pub use controls::*;
pub use data_entry::*;
pub use datetime::*;
pub use decimal_input::{
    Decimal, DecimalFieldOptions, DecimalInputFormat, DecimalInputOptions, DecimalInputStep,
    input_decimal, input_decimal_with,
};
pub use display::*;
pub use feedback::*;
pub use input::{Input, InputStatus, InputVariant};
pub use input_actions::{
    OtpAppearance, OtpOptions, PasswordOptions, SearchAction, SearchOptions, input_otp,
    input_otp_with, input_password, input_password_with, input_search, input_search_with,
};
pub use layout::*;
pub use media::*;
pub use navigation::*;
pub use official_icons::{
    CustomIcon, IconColors, IconOptions, IconSprite, IconStyle, OfficialIcon, TwoToneColor,
    get_two_tone_color, set_two_tone_color,
};
pub use overlays::*;
pub use provider::{AntApp, ComponentDefaults, ConfigProvider, EmptyComponent};
pub use regional::{AntDirection, AntLocale, RegionalSettings};
pub use scroll_area::AntScrollArea;
pub use selection::*;
pub use slider::{
    SliderMark, SliderOptions, SliderPointsOptions, SliderStyle, slider, slider_points,
    slider_range, slider_with,
};
pub use stacking::{PopupType, with_popup_z_index};
pub use theme::{
    Accent, ButtonTokens, CarouselTokens, ComponentTokens, InputTokens, MessageTokens,
    NotificationProgressFill, NotificationTokens, PrimaryToken, Size, TabsTokens, Theme,
    ThemeMetrics,
};
pub use typography_actions::*;
pub use typography_content::{TypographyBlock, typography_block, typography_inline};
pub use typography_shimmer::{TypographyShimmer, typography_shimmer};
