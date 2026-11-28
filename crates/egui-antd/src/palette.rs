use egui::{
    Color32,
    ecolor::{hsv_from_rgb, rgb_from_hsv},
};

use crate::{Accent, Theme};

/// Generate the Ant Design primary accent from an sRGB seed. Example: blue produces blue hover and active shades.
pub(crate) fn primary(seed: Color32, dark: bool) -> Accent {
    accent_from_seed(seed, dark, None)
}

/// Map the generated shades to the selected Ant theme role. Example: primary uses darker fills in dark mode.
fn accent_from_seed(seed: Color32, dark: bool, status: Option<crate::Status>) -> Accent {
    let [red, green, blue, _] = seed.to_srgba_unmultiplied();
    let components = [red, green, blue].map(|channel| f32::from(channel) / 255.0);
    let (hue, saturation, value) = hsv_from_rgb(components);
    let base = (hue * 360.0).round() as i32;
    // Store only the shades the current component tokens consume.
    let shades = std::array::from_fn::<_, 7, _>(|index| {
        let offset = index as i32 - 5;
        if offset == 0 {
            seed
        } else {
            shade(base, saturation, value, offset)
        }
    });
    let mut accent = if dark {
        // Ant's dark algorithm maps component backgrounds to the third and fourth dark shades.
        let background = on_dark(shades[5], 0.30);
        let background_hover = on_dark(shades[5], 0.45);
        Accent {
            normal: on_dark(shades[5], 0.85),
            hover: on_dark(shades[4], 0.90),
            active: on_dark(shades[5], 0.65),
            background,
            background_hover,
            background_active: background,
            border_hover: background_hover,
            outline: background,
        }
    } else {
        Accent {
            normal: shades[5],
            hover: shades[4],
            active: shades[6],
            background: shades[0],
            background_hover: shades[1],
            background_active: shades[2],
            border_hover: shades[3],
            outline: shades[0],
        }
    };
    if let Some(status) = status {
        if !matches!(status, crate::Status::Error) {
            accent.hover = accent.border_hover;
        }
        if dark {
            // The dark feedback palette mixes shades eight and seven into its first two backgrounds.
            accent.background = on_dark(shade(base, saturation, value, 2), 0.15);
            accent.background_hover = on_dark(shades[6], 0.25);
            accent.outline = accent.background;
        }
    }
    accent
}

/// Generate feedback state colors for one seed. Example: success hover uses the fourth shade.
pub(crate) fn feedback(seed: Color32, dark: bool, status: crate::Status) -> Accent {
    accent_from_seed(seed, dark, Some(status))
}

/// Produce one light or dark shade. Example: offset -1 selects the hover shade.
fn shade(hue: i32, saturation: f32, value: f32, offset: i32) -> Color32 {
    let direction = if (60..=240).contains(&hue) { 1 } else { -1 };
    let degrees = (hue + direction * offset * 2).rem_euclid(360) as f32;
    let saturation = if saturation == 0.0 {
        0.0
    } else if offset < 0 {
        let upper = if offset == -5 { 0.1 } else { 1.0 };
        (saturation + 0.16 * offset as f32).clamp(0.06, upper)
    } else {
        (saturation + 0.05 * offset as f32).clamp(0.06, 1.0)
    };
    let step = if offset < 0 { 0.05 } else { 0.15 };
    let value = (value - step * offset as f32).clamp(0.0, 1.0);
    let saturation = (saturation * 100.0).round() / 100.0;
    let value = (value * 100.0).round() / 100.0;
    let rgb = rgb_from_hsv((degrees / 360.0, saturation, value))
        .map(|component| (component * 255.0).round() as u8);
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Mix a palette shade over the standard dark surface. Example: the primary uses 85% seed.
fn on_dark(color: Color32, amount: f32) -> Color32 {
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let [red, green, blue] = [red, green, blue]
        .map(|channel| (20.0 + (f32::from(channel) - 20.0) * amount).round() as u8);
    Color32::from_rgb(red, green, blue)
}

/// A named color from Ant Design's built-in palettes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresetColor {
    /// Ant Design blue.
    Blue,
    /// Ant Design purple.
    Purple,
    /// Ant Design cyan.
    Cyan,
    /// Ant Design green.
    Green,
    /// Ant Design magenta.
    Magenta,
    /// Legacy name for Magenta.
    Pink,
    /// Ant Design red.
    Red,
    /// Ant Design orange.
    Orange,
    /// Ant Design yellow.
    Yellow,
    /// Ant Design volcano.
    Volcano,
    /// Ant Design geekblue.
    Geekblue,
    /// Ant Design lime.
    Lime,
    /// Ant Design gold.
    Gold,
}

impl PresetColor {
    /// Resolve shades 1, 3, 6 and 7. Example: a filled Tag gets shade 1 as its background.
    pub(crate) fn shades(self, theme: Theme) -> [Color32; 4] {
        let [first, _, third, sixth, _, seventh] = self.colors(theme.is_dark());
        [first, third, sixth, seventh]
    }

    /// Resolve the three background colors, the base color and its two interaction colors.
    /// Example: light blue has a base of #1677ff and a hover color of #4096ff.
    fn colors(self, dark: bool) -> [Color32; 6] {
        // The exact light and dark values are from Ant Design 6.7.2 getDesignToken.
        let (light, dark_colors) = match self {
            Self::Blue => (
                [0xe6f4ff, 0xbae0ff, 0x91caff, 0x1677ff, 0x4096ff, 0x0958d9],
                [0x111a2c, 0x112545, 0x15325b, 0x1668dc, 0x1554ad, 0x3c89e8],
            ),
            Self::Purple => (
                [0xf9f0ff, 0xefdbff, 0xd3adf7, 0x722ed1, 0x9254de, 0x531dab],
                [0x1a1325, 0x24163a, 0x301c4d, 0x642ab5, 0x51258f, 0x854eca],
            ),
            Self::Cyan => (
                [0xe6fffb, 0xb5f5ec, 0x87e8de, 0x13c2c2, 0x36cfc9, 0x08979c],
                [0x112123, 0x113536, 0x144848, 0x13a8a8, 0x138585, 0x33bcb7],
            ),
            Self::Green => (
                [0xf6ffed, 0xd9f7be, 0xb7eb8f, 0x52c41a, 0x73d13d, 0x389e0d],
                [0x162312, 0x1d3712, 0x274916, 0x49aa19, 0x3c8618, 0x6abe39],
            ),
            Self::Magenta | Self::Pink => (
                [0xfff0f6, 0xffd6e7, 0xffadd2, 0xeb2f96, 0xf759ab, 0xc41d7f],
                [0x291321, 0x40162f, 0x551c3b, 0xcb2b83, 0xa02669, 0xe0529c],
            ),
            Self::Red => (
                [0xfff1f0, 0xffccc7, 0xffa39e, 0xf5222d, 0xff4d4f, 0xcf1322],
                [0x2a1215, 0x431418, 0x58181c, 0xd32029, 0xa61d24, 0xe84749],
            ),
            Self::Orange => (
                [0xfff7e6, 0xffe7ba, 0xffd591, 0xfa8c16, 0xffa940, 0xd46b08],
                [0x2b1d11, 0x442a11, 0x593815, 0xd87a16, 0xaa6215, 0xe89a3c],
            ),
            Self::Yellow => (
                [0xfeffe6, 0xffffb8, 0xfffb8f, 0xfadb14, 0xffec3d, 0xd4b106],
                [0x2b2611, 0x443b11, 0x595014, 0xd8bd14, 0xaa9514, 0xe8d639],
            ),
            Self::Volcano => (
                [0xfff2e8, 0xffd8bf, 0xffbb96, 0xfa541c, 0xff7a45, 0xd4380d],
                [0x2b1611, 0x441d12, 0x592716, 0xd84a1b, 0xaa3e19, 0xe87040],
            ),
            Self::Geekblue => (
                [0xf0f5ff, 0xd6e4ff, 0xadc6ff, 0x2f54eb, 0x597ef7, 0x1d39c4],
                [0x131629, 0x161d40, 0x1c2755, 0x2b4acb, 0x263ea0, 0x5273e0],
            ),
            Self::Lime => (
                [0xfcffe6, 0xf4ffb8, 0xeaff8f, 0xa0d911, 0xbae637, 0x7cb305],
                [0x1f2611, 0x2e3c10, 0x3e4f13, 0x8bbb11, 0x6f9412, 0xa9d134],
            ),
            Self::Gold => (
                [0xfffbe6, 0xfff1b8, 0xffe58f, 0xfaad14, 0xffc53d, 0xd48806],
                [0x2b2111, 0x443111, 0x594214, 0xd89614, 0xaa7714, 0xe8b339],
            ),
        };
        let colors: [u32; 6] = if dark { dark_colors } else { light };
        colors.map(|color| {
            let [_, red, green, blue] = color.to_be_bytes();
            Color32::from_rgb(red, green, blue)
        })
    }
}

/// Resolve the Ant Design named button colors. Example: volcano uses a #fff2e8 light fill.
pub(crate) fn preset_button(preset: PresetColor, dark: bool) -> Accent {
    let [
        background,
        background_hover,
        background_active,
        normal,
        hover,
        active,
    ] = preset.colors(dark);
    Accent {
        normal,
        hover,
        active,
        background,
        background_hover,
        background_active,
        border_hover: hover,
        outline: background,
    }
}
