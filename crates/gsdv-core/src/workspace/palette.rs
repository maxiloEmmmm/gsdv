//! Color values shared by the desktop and terminal views.
pub use crate::data::ThemeMode;
use std::sync::atomic::{AtomicBool, Ordering};
/// Terminal palette color in sRGB channel order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color32([u8; 4]);
impl Color32 {
    pub const RED: Self = Self::from_rgb(255, 0, 0);
    pub const TRANSPARENT: Self = Self([0; 4]);
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }
    pub const fn from_gray(v: u8) -> Self {
        Self::from_rgb(v, v, v)
    }
    pub const fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }
    pub fn a(self) -> u8 {
        self.0[3]
    }
    pub fn r(self) -> u8 {
        self.0[0]
    }
    pub fn g(self) -> u8 {
        self.0[1]
    }
    pub fn b(self) -> u8 {
        self.0[2]
    }
    pub fn linear_multiply(self, factor: f32) -> Self {
        Self(
            self.0
                .map(|component| (component as f32 * factor).round() as u8),
        )
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface_elevated: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub primary: Color32,
    pub primary_soft: Color32,
    pub on_primary: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub success_border: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub warning_border: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,
    pub hover: Color32,
    pub primary_border: Color32,
    pub terminal_text: Color32,
    pub terminal_white: Color32,
    pub terminal_bright_white: Color32,
    pub notification_text: Color32,
    pub list_text: Color32,
    pub diff_insert_bg: Color32,
    pub diff_delete_bg: Color32,
    pub diff_hunk_bg: Color32,
    pub diff_metadata_bg: Color32,
    pub code_bg: Color32,
    pub markdown_text: Color32,
    pub markdown_heading: Color32,
    pub markdown_link: Color32,
}

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    surface: Color32::from_rgb(0xF6, 0xF7, 0xF9),
    surface_elevated: Color32::from_rgb(0xFB, 0xFC, 0xFD),
    border: Color32::from_rgb(0xE5, 0xE7, 0xEB),
    text: Color32::from_rgb(0x1F, 0x23, 0x28),
    muted: Color32::from_rgb(0x6B, 0x72, 0x80),
    primary: Color32::from_rgb(0x25, 0x63, 0xEB),
    primary_soft: Color32::from_rgb(0xDB, 0xE8, 0xFF),
    on_primary: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    success: Color32::from_rgb(0x16, 0xA3, 0x4A),
    success_soft: Color32::from_rgb(0xE8, 0xF8, 0xEE),
    success_border: Color32::from_rgb(0x9F, 0xDD, 0xB8),
    warning: Color32::from_rgb(0xD9, 0x77, 0x06),
    warning_soft: Color32::from_rgb(0xFF, 0xF4, 0xD6),
    warning_border: Color32::from_rgb(0xF6, 0xD3, 0x8E),
    danger: Color32::from_rgb(0xDC, 0x26, 0x26),
    danger_soft: Color32::from_rgb(0xFE, 0xF0, 0xF2),
    danger_border: Color32::from_rgb(0xF0, 0xB0, 0xB8),
    hover: Color32::from_rgb(0xF2, 0xF5, 0xFB),
    primary_border: Color32::from_rgb(0xBF, 0xD4, 0xFF),
    terminal_text: Color32::from_rgb(0x1F, 0x23, 0x28),
    terminal_white: Color32::from_rgb(0x1F, 0x23, 0x28),
    terminal_bright_white: Color32::from_rgb(0x11, 0x18, 0x27),
    notification_text: Color32::from_rgb(0x1F, 0x23, 0x28),
    list_text: Color32::from_rgb(0x1F, 0x23, 0x28),
    diff_insert_bg: Color32::from_rgb(0xEC, 0xF8, 0xF0),
    diff_delete_bg: Color32::from_rgb(0xFE, 0xF0, 0xF2),
    diff_hunk_bg: Color32::from_rgb(0xF3, 0xF6, 0xFC),
    diff_metadata_bg: Color32::from_rgb(0xF8, 0xFA, 0xFC),
    code_bg: Color32::from_rgb(0xF1, 0xF5, 0xF9),
    markdown_text: Color32::from_rgb(0x20, 0x2A, 0x37),
    markdown_heading: Color32::from_rgb(0x1D, 0x4E, 0x89),
    markdown_link: Color32::from_rgb(0x25, 0x63, 0xEB),
};

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x0B, 0x10, 0x16),
    surface: Color32::from_rgb(0x11, 0x18, 0x21),
    surface_elevated: Color32::from_rgb(0x16, 0x20, 0x2B),
    border: Color32::from_rgb(0x29, 0x36, 0x46),
    text: Color32::from_rgb(0xE6, 0xED, 0xF3),
    muted: Color32::from_rgb(0x91, 0xA4, 0xB7),
    primary: Color32::from_rgb(0x60, 0xA5, 0xFA),
    primary_soft: Color32::from_rgb(0x17, 0x2C, 0x4A),
    on_primary: Color32::from_rgb(0x08, 0x12, 0x1E),
    success: Color32::from_rgb(0x34, 0xD3, 0x99),
    success_soft: Color32::from_rgb(0x0E, 0x2B, 0x24),
    success_border: Color32::from_rgb(0x1D, 0x73, 0x59),
    warning: Color32::from_rgb(0xF5, 0xB8, 0x4B),
    warning_soft: Color32::from_rgb(0x32, 0x25, 0x12),
    warning_border: Color32::from_rgb(0x8E, 0x64, 0x1F),
    danger: Color32::from_rgb(0xFB, 0x71, 0x85),
    danger_soft: Color32::from_rgb(0x35, 0x16, 0x21),
    danger_border: Color32::from_rgb(0x9A, 0x3B, 0x4B),
    hover: Color32::from_rgb(0x1D, 0x2A, 0x38),
    primary_border: Color32::from_rgb(0x2C, 0x5F, 0x9F),
    terminal_text: Color32::from_rgb(0xB8, 0xC2, 0xCC),
    terminal_white: Color32::from_rgb(0xAE, 0xB8, 0xC4),
    terminal_bright_white: Color32::from_rgb(0xCB, 0xD5, 0xE1),
    notification_text: Color32::from_rgb(0xB8, 0xC2, 0xCC),
    list_text: Color32::from_rgb(0xB8, 0xC2, 0xCC),
    diff_insert_bg: Color32::from_rgb(0x0D, 0x2A, 0x20),
    diff_delete_bg: Color32::from_rgb(0x35, 0x16, 0x21),
    diff_hunk_bg: Color32::from_rgb(0x13, 0x24, 0x3A),
    diff_metadata_bg: Color32::from_rgb(0x12, 0x1B, 0x25),
    code_bg: Color32::from_rgb(0x13, 0x1D, 0x29),
    markdown_text: Color32::from_rgb(0xA3, 0xAE, 0xBB),
    markdown_heading: Color32::from_rgb(0x93, 0xC5, 0xFD),
    markdown_link: Color32::from_rgb(0x67, 0xE8, 0xF9),
};

static DARK_MODE: AtomicBool = AtomicBool::new(true);

pub const RADIUS_SM: u8 = 6;

pub const RADIUS_MD: u8 = 8;

pub const RADIUS_LG: u8 = 8;

/// Select the palette used by the current frontend, e.g. Dark → terminal background.
pub fn set_mode(mode: ThemeMode) {
    DARK_MODE.store(mode == ThemeMode::Dark, Ordering::Relaxed);
}

pub fn current_mode() -> ThemeMode {
    if DARK_MODE.load(Ordering::Relaxed) {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub fn bg() -> Color32 {
    palette().bg
}

pub fn surface() -> Color32 {
    palette().surface
}

pub fn text() -> Color32 {
    palette().text
}

pub fn muted() -> Color32 {
    palette().muted
}

pub fn primary() -> Color32 {
    palette().primary
}

pub fn success() -> Color32 {
    palette().success
}

pub fn warning() -> Color32 {
    palette().warning
}

pub fn danger() -> Color32 {
    palette().danger
}

pub fn hover() -> Color32 {
    palette().hover
}

pub fn terminal_bright_white() -> Color32 {
    palette().terminal_bright_white
}

pub fn markdown_text() -> Color32 {
    palette().markdown_text
}

pub fn bg_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).bg
}

pub fn muted_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).muted
}

pub fn primary_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).primary
}

pub fn success_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).success
}

pub fn warning_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).warning
}

pub fn danger_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).danger
}

pub fn terminal_bright_white_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).terminal_bright_white
}

pub fn terminal_text_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).terminal_text
}

pub fn terminal_white_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).terminal_white
}

pub fn markdown_text_for(mode: ThemeMode) -> Color32 {
    palette_for(mode).markdown_text
}

pub fn palette() -> Palette {
    palette_for(current_mode())
}

pub fn palette_for(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => LIGHT,
        ThemeMode::Dark => DARK,
    }
}
