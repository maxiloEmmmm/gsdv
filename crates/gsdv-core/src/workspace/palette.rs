//! Light/dark color tokens: the GUI theme, the TUI Markdown palette and embedded terminals read
//! them. `Rgba` is only the token value type; UI semantics such as toast severity use enums
//! (`ToastLevel`) and each frontend maps them to its own colors.
pub use crate::data::ThemeMode;
use std::sync::atomic::{AtomicBool, Ordering};
/// Palette token color in sRGB channel order, e.g. `Rgba::from_rgb(0x25, 0x63, 0xEB)` -> primary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba([u8; 4]);
impl Rgba {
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
    pub bg: Rgba,
    pub surface: Rgba,
    pub surface_elevated: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub primary: Rgba,
    pub primary_soft: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    /// Fill of what waits for the user (bars, counts); its words use `warning`.
    pub attention: Rgba,
    pub danger: Rgba,
    /// Violet accent apart from the status colors; no NMK view uses it now.
    pub accent: Rgba,
    pub danger_soft: Rgba,
    pub danger_border: Rgba,
    pub hover: Rgba,
    pub primary_border: Rgba,
    pub terminal_text: Rgba,
    pub terminal_white: Rgba,
    pub terminal_bright_white: Rgba,
    pub notification_text: Rgba,
    pub code_bg: Rgba,
    pub markdown_text: Rgba,
    pub markdown_heading: Rgba,
    pub markdown_link: Rgba,
}

pub const LIGHT: Palette = Palette {
    bg: Rgba::from_rgb(0xFF, 0xFF, 0xFF),
    surface: Rgba::from_rgb(0xF6, 0xF7, 0xF9),
    surface_elevated: Rgba::from_rgb(0xFB, 0xFC, 0xFD),
    border: Rgba::from_rgb(0xE5, 0xE7, 0xEB),
    text: Rgba::from_rgb(0x1F, 0x23, 0x28),
    muted: Rgba::from_rgb(0x6B, 0x72, 0x80),
    primary: Rgba::from_rgb(0x25, 0x63, 0xEB),
    // Light enough that primary text on it (a selected tab or row) keeps 4.5:1.
    primary_soft: Rgba::from_rgb(0xEB, 0xF2, 0xFF),
    success: Rgba::from_rgb(0x16, 0xA3, 0x4A),
    // Dark enough for warning text on white (5:1), e.g. a blocked change ID.
    warning: Rgba::from_rgb(0xB4, 0x53, 0x09),
    attention: Rgba::from_rgb(0xF5, 0x9E, 0x0B),
    danger: Rgba::from_rgb(0xDC, 0x26, 0x26),
    accent: Rgba::from_rgb(0x7C, 0x3A, 0xED),
    danger_soft: Rgba::from_rgb(0xFE, 0xF0, 0xF2),
    danger_border: Rgba::from_rgb(0xF0, 0xB0, 0xB8),
    hover: Rgba::from_rgb(0xF2, 0xF5, 0xFB),
    primary_border: Rgba::from_rgb(0xBF, 0xD4, 0xFF),
    terminal_text: Rgba::from_rgb(0x1F, 0x23, 0x28),
    terminal_white: Rgba::from_rgb(0x1F, 0x23, 0x28),
    terminal_bright_white: Rgba::from_rgb(0x11, 0x18, 0x27),
    notification_text: Rgba::from_rgb(0x1F, 0x23, 0x28),
    code_bg: Rgba::from_rgb(0xF1, 0xF5, 0xF9),
    markdown_text: Rgba::from_rgb(0x20, 0x2A, 0x37),
    markdown_heading: Rgba::from_rgb(0x1D, 0x4E, 0x89),
    markdown_link: Rgba::from_rgb(0x25, 0x63, 0xEB),
};

pub const DARK: Palette = Palette {
    bg: Rgba::from_rgb(0x0B, 0x10, 0x16),
    surface: Rgba::from_rgb(0x11, 0x18, 0x21),
    surface_elevated: Rgba::from_rgb(0x16, 0x20, 0x2B),
    border: Rgba::from_rgb(0x29, 0x36, 0x46),
    text: Rgba::from_rgb(0xE6, 0xED, 0xF3),
    muted: Rgba::from_rgb(0x91, 0xA4, 0xB7),
    primary: Rgba::from_rgb(0x60, 0xA5, 0xFA),
    primary_soft: Rgba::from_rgb(0x17, 0x2C, 0x4A),
    success: Rgba::from_rgb(0x34, 0xD3, 0x99),
    warning: Rgba::from_rgb(0xF5, 0xB8, 0x4B),
    attention: Rgba::from_rgb(0xF5, 0xB8, 0x4B),
    danger: Rgba::from_rgb(0xFB, 0x71, 0x85),
    accent: Rgba::from_rgb(0xA7, 0x8B, 0xFA),
    danger_soft: Rgba::from_rgb(0x35, 0x16, 0x21),
    danger_border: Rgba::from_rgb(0x9A, 0x3B, 0x4B),
    hover: Rgba::from_rgb(0x1D, 0x2A, 0x38),
    primary_border: Rgba::from_rgb(0x2C, 0x5F, 0x9F),
    terminal_text: Rgba::from_rgb(0xB8, 0xC2, 0xCC),
    terminal_white: Rgba::from_rgb(0xAE, 0xB8, 0xC4),
    terminal_bright_white: Rgba::from_rgb(0xCB, 0xD5, 0xE1),
    notification_text: Rgba::from_rgb(0xB8, 0xC2, 0xCC),
    code_bg: Rgba::from_rgb(0x13, 0x1D, 0x29),
    markdown_text: Rgba::from_rgb(0xA3, 0xAE, 0xBB),
    markdown_heading: Rgba::from_rgb(0x93, 0xC5, 0xFD),
    markdown_link: Rgba::from_rgb(0x67, 0xE8, 0xF9),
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

pub fn bg() -> Rgba {
    palette().bg
}

pub fn surface() -> Rgba {
    palette().surface
}

pub fn text() -> Rgba {
    palette().text
}

pub fn muted() -> Rgba {
    palette().muted
}

pub fn primary() -> Rgba {
    palette().primary
}

pub fn success() -> Rgba {
    palette().success
}

pub fn warning() -> Rgba {
    palette().warning
}

pub fn attention() -> Rgba {
    palette().attention
}

pub fn danger() -> Rgba {
    palette().danger
}

pub fn hover() -> Rgba {
    palette().hover
}

pub fn markdown_text() -> Rgba {
    palette().markdown_text
}

pub fn bg_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).bg
}

pub fn muted_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).muted
}

pub fn primary_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).primary
}

pub fn success_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).success
}

pub fn warning_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).warning
}

pub fn danger_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).danger
}

pub fn terminal_bright_white_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).terminal_bright_white
}

pub fn terminal_text_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).terminal_text
}

pub fn terminal_white_for(mode: ThemeMode) -> Rgba {
    palette_for(mode).terminal_white
}

pub fn markdown_text_for(mode: ThemeMode) -> Rgba {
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
