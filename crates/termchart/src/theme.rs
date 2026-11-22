//! 主题：终端版的 G2 主题 token（`src/theme/create.ts`）。
//!
//! 默认主题 `terminal` 的文字颜色跟随终端前景色（`None`），背景透明，所以深色、浅色终端都可读。
//! `light` / `dark` / `classic` / `classicDark` / `academy` / `gsdv` 给出明确颜色。

use crate::color::Rgb;
use crate::opts::Opt;
use crate::palette;
use crate::raster::{Style, attr};

/// 主题。
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// 名字。
    pub name: String,
    /// 背景色；`None` 为终端默认（透明）。
    pub background: Option<Rgb>,
    /// 主要文字（标题、标签）。
    pub text: Style,
    /// 次要文字（刻度标签、图例、副标题）。
    pub muted: Style,
    /// 坐标轴线与刻度。
    pub axis: Style,
    /// 网格线。
    pub grid: Style,
    /// 默认图元颜色（没有 color 通道时）。
    pub color: Rgb,
    /// 分类色板（≤10 类）。
    pub category10: Vec<Rgb>,
    /// 分类色板（>10 类）。
    pub category20: Vec<Rgb>,
    /// tooltip 边框与背景。
    pub tooltip: Style,
    /// 非激活图元向背景混合的比例（高亮时其余图元变暗）。
    pub inactive_fade: f64,
    /// 网格字符（横）。
    pub grid_h: char,
    /// 网格字符（竖）。
    pub grid_v: char,
}

impl Default for Theme {
    fn default() -> Self {
        Theme::terminal()
    }
}

fn c(hex: &str) -> Rgb {
    Rgb::parse(hex).unwrap_or_default()
}

impl Theme {
    /// 跟随终端配色的默认主题。
    pub fn terminal() -> Theme {
        Theme {
            name: "terminal".into(),
            background: None,
            text: Style::default(),
            muted: Style::default().with(attr::DIM),
            axis: Style::default().with(attr::DIM),
            grid: Style::default().with(attr::DIM),
            color: c("#1783FF"),
            category10: palette::categorical("category10").unwrap_or_default(),
            category20: palette::categorical("category20").unwrap_or_default(),
            tooltip: Style::default(),
            inactive_fade: 0.65,
            grid_h: '┄',
            grid_v: '┆',
        }
    }

    /// G2 light：白底深字。
    pub fn light() -> Theme {
        let text = c("#1D2129");
        Theme {
            name: "light".into(),
            background: Some(c("#ffffff")),
            text: Style::fg(text),
            muted: Style::fg(c("#1D2129").lerp(c("#ffffff"), 0.35)),
            axis: Style::fg(c("#1D2129").lerp(c("#ffffff"), 0.55)),
            grid: Style::fg(c("#1D2129").lerp(c("#ffffff"), 0.85)),
            tooltip: Style {
                fg: Some(text),
                bg: Some(c("#ffffff")),
                attrs: 0,
            },
            ..Theme::terminal()
        }
    }

    /// G2 dark：深底浅字。
    pub fn dark() -> Theme {
        let bg = c("#141414");
        Theme {
            name: "dark".into(),
            background: Some(bg),
            text: Style::fg(c("#ffffff")),
            muted: Style::fg(c("#ffffff").lerp(bg, 0.35)),
            axis: Style::fg(c("#ffffff").lerp(bg, 0.55)),
            grid: Style::fg(c("#ffffff").lerp(bg, 0.85)),
            tooltip: Style {
                fg: Some(c("#ffffff")),
                bg: Some(c("#1f1f1f")),
                attrs: 0,
            },
            ..Theme::terminal()
        }
    }

    /// G2 classic：经典 AntV 色板。
    pub fn classic() -> Theme {
        let palette = palette::categorical("classic").unwrap_or_default();
        Theme {
            name: "classic".into(),
            color: palette[0],
            category10: palette.clone(),
            ..Theme::light()
        }
    }

    /// G2 classicDark。
    pub fn classic_dark() -> Theme {
        let palette = palette::categorical("classic").unwrap_or_default();
        Theme {
            name: "classicDark".into(),
            color: palette[0],
            category10: palette.clone(),
            ..Theme::dark()
        }
    }

    /// G2 academy：学术风灰阶强调。
    pub fn academy() -> Theme {
        let palette: Vec<Rgb> = [
            "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
            "#9c755f", "#bab0ab",
        ]
        .iter()
        .map(|h| c(h))
        .collect();
        Theme {
            name: "academy".into(),
            color: palette[0],
            category10: palette,
            ..Theme::light()
        }
    }

    /// gsdv 设计规范（`docs/design/`）：主色 #2563EB，浅边框。
    pub fn gsdv() -> Theme {
        let mut palette = vec![c("#2563EB")];
        palette.extend(
            palette::categorical("category10")
                .unwrap_or_default()
                .into_iter()
                .skip(1),
        );
        Theme {
            name: "gsdv".into(),
            color: c("#2563EB"),
            category10: palette,
            background: None,
            ..Theme::terminal()
        }
    }

    /// 按名字取主题；未知名字返回 `None`。
    pub fn by_name(name: &str) -> Option<Theme> {
        Some(match name {
            "terminal" | "default" => Theme::terminal(),
            "light" => Theme::light(),
            "dark" => Theme::dark(),
            "classic" => Theme::classic(),
            "classicDark" => Theme::classic_dark(),
            "academy" => Theme::academy(),
            "gsdv" => Theme::gsdv(),
            _ => return None,
        })
    }

    /// 由 spec 的 `theme`（名字或 `{type, ...tokens}`）生成。
    pub fn from_opt(o: &Opt) -> Theme {
        let base = o
            .str()
            .or_else(|| o.get("type").str())
            .and_then(Theme::by_name)
            .unwrap_or_default();
        let mut theme = base;
        if let Some(bg) = o
            .get("background")
            .str()
            .or_else(|| o.at("view.viewFill").str())
        {
            theme.background = Rgb::parse(bg);
            // gsdv 暗色模式：主色换成设计规范的暗色主色 #60A5FA（#2563EB 在深底上对比度不足 3.5）。
            if theme.name == "gsdv" && theme.background.is_some_and(|b| b.luminance() < 0.2) {
                let primary = c("#60A5FA");
                theme.color = primary;
                if let Some(first) = theme.category10.first_mut() {
                    *first = primary;
                }
            }
        }
        if let Some(color) = o.get("color").str().and_then(Rgb::parse) {
            theme.color = color;
        }
        let colors: Vec<Rgb> = o
            .get("category10")
            .arr()
            .iter()
            .filter_map(|c| c.str().and_then(Rgb::parse))
            .collect();
        if !colors.is_empty() {
            theme.category10 = colors;
        }
        let colors: Vec<Rgb> = o
            .get("category20")
            .arr()
            .iter()
            .filter_map(|c| c.str().and_then(Rgb::parse))
            .collect();
        if !colors.is_empty() {
            theme.category20 = colors;
        }
        theme
    }

    /// 分类色板：按类别数选 10 或 20 色。
    pub fn categorical(&self, count: usize) -> &[Rgb] {
        if count <= self.category10.len() {
            &self.category10
        } else {
            &self.category20
        }
    }

    /// 把颜色按透明度混合到背景上（终端没有 alpha）。背景未知时与子像素画布一样：低于
    /// [`crate::color::DIM_BELOW`] 用弱化属性，并按透明度压暗（保持色相，[`Rgb::unknown_backdrop`]）。
    pub fn apply_opacity(&self, color: Rgb, opacity: f64) -> (Rgb, u8) {
        if opacity >= 0.999 {
            return (color, 0);
        }
        match self.background {
            Some(bg) => (bg.lerp(color, opacity), 0),
            None => match color.unknown_backdrop(opacity) {
                (c, true) => (c, attr::DIM),
                (c, false) => (c, 0),
            },
        }
    }

    /// 按白色页面选的颜色在终端底色上的可读版本：与底色（主题背景；未知时假定深色底
    /// [`crate::raster::ASSUMED_DARK`]，只会把太暗的颜色调亮）对比度不足 `min` 时保持色相调亮度。
    pub fn legible(&self, color: Rgb, min: f64) -> Rgb {
        color.legible_on(self.background.unwrap_or(crate::raster::ASSUMED_DARK), min)
    }

    /// 同 [`Theme::legible`]，但按半透明之后看到的颜色（背景已知时与背景混合，未知时按弱化 / 压暗的
    /// 近似）算对比度：半透明的文字调得更亮（深色底上），弱化之后仍然可读。
    pub fn legible_translucent(&self, color: Rgb, opacity: f64, min: f64) -> Rgb {
        let page = self.background.unwrap_or(crate::raster::ASSUMED_DARK);
        let seen = |c: Rgb| match self.background {
            _ if opacity >= 0.999 => c,
            Some(bg) => bg.lerp(c, opacity),
            None => match c.unknown_backdrop(opacity) {
                (d, true) => crate::raster::dim_bg(d),
                (d, false) => d,
            },
        };
        let mut target = min;
        loop {
            let c = color.legible_on(page, target);
            if seen(c).contrast(page) >= min || target >= 21.0 {
                return c;
            }
            target = (target * 1.5).min(21.0);
        }
    }

    /// 变暗（非激活状态）。
    pub fn fade(&self, color: Rgb) -> Rgb {
        let target = self.background.unwrap_or(Rgb(110, 110, 110));
        color.lerp(target, self.inactive_fade)
    }
}
