//! 配色与字体。

use egui::{Color32, FontFamily};
use vizshape::geom::{Font, FontSize};
use vizshape::style::FontRoles;
use vizshape::style::Rgb;

/// 图的配色。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// 背景（边标签底色、片段标签页的混色基准）。
    pub bg: Color32,
    /// 文字。
    pub text: Color32,
    /// 节点填充。
    pub node_fill: Color32,
    /// 节点描边。
    pub node_stroke: Color32,
    /// 边。
    pub edge: Color32,
    /// 子图填充。
    pub cluster_fill: Color32,
    /// 子图描边。
    pub cluster_stroke: Color32,
    /// 边标签底色。
    pub label_bg: Color32,
    /// 序列图生命线。
    pub lifeline: Color32,
    /// 序列图消息线。
    pub message: Color32,
    /// 便签填充。
    pub note_fill: Color32,
    /// 便签描边。
    pub note_stroke: Color32,
    /// 激活条填充。
    pub activation_fill: Color32,
    /// 激活条描边。
    pub activation_stroke: Color32,
    /// 片段框线。
    pub fragment: Color32,
    /// 片段标签页底色。
    pub fragment_tab: Color32,
    /// `box` 分组底色。
    pub group_fill: Color32,
    /// `rect` 背景块底色。
    pub block_fill: Color32,
    /// 自动编号圆点。
    pub badge: Color32,
    /// 自动编号文字。
    pub badge_text: Color32,
    /// 参与者填充。
    pub actor_fill: Color32,
    /// 参与者描边。
    pub actor_stroke: Color32,
}

/// 主题基色（宿主应用的表面、文字、次要文字、主色），[`Palette::from_base`] 由它派生全部配色。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BaseColors {
    /// 表面色。
    pub bg: Color32,
    /// 正文色。
    pub text: Color32,
    /// 次要文字色。
    pub muted: Color32,
    /// 主色。
    pub primary: Color32,
    /// 深色主题。
    pub dark: bool,
}

/// 线性混色（`t = 0` 是 `a`）。
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()))
}

pub(crate) fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

impl Palette {
    /// 由宿主主题派生（gsdv：白 / 深色表面，`#2563EB` 主色，浅边框）。
    pub fn from_base(base: BaseColors) -> Palette {
        let BaseColors {
            bg,
            text,
            muted,
            primary,
            dark,
        } = base;
        let amber = hex(0xEAB308);
        let violet = hex(0x8B5CF6);
        let node_fill = mix(bg, primary, if dark { 0.16 } else { 0.07 });
        let node_stroke = mix(primary, bg, if dark { 0.1 } else { 0.2 });
        Palette {
            bg,
            text,
            node_fill,
            node_stroke,
            edge: mix(muted, text, if dark { 0.15 } else { 0.25 }),
            cluster_fill: mix(bg, muted, if dark { 0.08 } else { 0.05 }),
            cluster_stroke: mix(bg, muted, if dark { 0.45 } else { 0.35 }),
            label_bg: bg,
            lifeline: mix(bg, muted, 0.6),
            message: mix(text, muted, 0.25),
            note_fill: mix(bg, amber, if dark { 0.16 } else { 0.14 }),
            note_stroke: mix(bg, amber, if dark { 0.6 } else { 0.7 }),
            activation_fill: mix(bg, muted, if dark { 0.25 } else { 0.14 }),
            activation_stroke: mix(bg, muted, 0.7),
            fragment: mix(bg, violet, if dark { 0.75 } else { 0.8 }),
            fragment_tab: mix(bg, violet, if dark { 0.2 } else { 0.1 }),
            group_fill: mix(bg, muted, if dark { 0.06 } else { 0.04 }),
            block_fill: mix(bg, primary, if dark { 0.08 } else { 0.05 }),
            badge: primary,
            badge_text: Color32::WHITE,
            actor_fill: node_fill,
            actor_stroke: node_stroke,
        }
    }

    /// 浅色（白底、`#2563EB` 主色）。
    pub fn light() -> Palette {
        Palette::from_base(BaseColors {
            bg: Color32::WHITE,
            text: hex(0x1F2937),
            muted: hex(0x6B7280),
            primary: hex(0x2563EB),
            dark: false,
        })
    }

    /// 深色。
    pub fn dark() -> Palette {
        Palette::from_base(BaseColors {
            bg: hex(0x111827),
            text: hex(0xE5E7EB),
            muted: hex(0x9CA3AF),
            primary: hex(0x60A5FA),
            dark: true,
        })
    }

    /// mermaid 默认主题（`theme: default`，`themes/theme-default.js`）：对照参考图时用。
    pub fn mermaid_default() -> Palette {
        let border1 = hex(0x9370DB);
        let main_bkg = hex(0xECECFF);
        Palette {
            bg: Color32::WHITE,
            text: hex(0x333333),
            node_fill: main_bkg,
            node_stroke: border1,
            edge: hex(0x333333),
            cluster_fill: hex(0xFFFFDE),
            cluster_stroke: hex(0xAAAA33),
            // rgba(232, 232, 232, 0.8) 叠在白底上。
            label_bg: hex(0xEDEDED),
            lifeline: border1,
            message: hex(0x333333),
            note_fill: hex(0xFFF5AD),
            note_stroke: hex(0xAAAA33),
            activation_fill: hex(0xF4F4F4),
            activation_stroke: hex(0x666666),
            fragment: border1,
            fragment_tab: main_bkg,
            group_fill: hex(0xF4F4F4),
            block_fill: hex(0xF4F4F4),
            badge: hex(0x333333),
            badge_text: Color32::WHITE,
            actor_fill: main_bkg,
            actor_stroke: border1,
        }
    }

    /// mermaid 的具名主题（`default` / `neutral` / `forest` / `dark` / `base`，近似 `themes/theme-*.js`）；
    /// 不认识的名字返回 `None`。
    pub fn mermaid_named(name: &str) -> Option<Palette> {
        let d = Palette::mermaid_default();
        Some(match name {
            "default" => d,
            "neutral" => Palette {
                text: hex(0x333333),
                node_fill: hex(0xEEEEEE),
                node_stroke: hex(0x999999),
                edge: hex(0x666666),
                cluster_fill: hex(0xF4F4F4),
                cluster_stroke: hex(0x999999),
                label_bg: Color32::WHITE,
                lifeline: hex(0x999999),
                message: hex(0x333333),
                note_fill: hex(0x666666),
                note_stroke: hex(0x999999),
                fragment: hex(0x999999),
                fragment_tab: hex(0xEEEEEE),
                actor_fill: hex(0xEEEEEE),
                actor_stroke: hex(0x999999),
                ..d
            },
            "forest" => Palette {
                node_fill: hex(0xCDE498),
                node_stroke: hex(0x13540C),
                edge: hex(0x008000),
                cluster_fill: hex(0xCDFFB2),
                cluster_stroke: hex(0x6EAA49),
                label_bg: hex(0xE8E8E8),
                lifeline: hex(0x13540C),
                fragment: hex(0x13540C),
                fragment_tab: hex(0xCDE498),
                actor_fill: hex(0xCDE498),
                actor_stroke: hex(0x13540C),
                note_stroke: hex(0x6EAA49),
                ..d
            },
            "dark" => Palette {
                bg: hex(0x333333),
                text: hex(0xCCCCCC),
                node_fill: hex(0x1F2020),
                node_stroke: hex(0xCCCCCC),
                edge: hex(0xD3D3D3),
                cluster_fill: hex(0x474949),
                cluster_stroke: hex(0x777777),
                label_bg: hex(0x181818),
                lifeline: hex(0xCCCCCC),
                message: hex(0xD3D3D3),
                note_fill: hex(0x474949),
                note_stroke: hex(0x777777),
                activation_fill: hex(0x474949),
                activation_stroke: hex(0xCCCCCC),
                fragment: hex(0xCCCCCC),
                fragment_tab: hex(0x1F2020),
                group_fill: hex(0x474949),
                block_fill: hex(0x474949),
                badge: hex(0xD3D3D3),
                badge_text: hex(0x333333),
                actor_fill: hex(0x1F2020),
                actor_stroke: hex(0xCCCCCC),
            },
            "base" => Palette {
                node_fill: hex(0xFFF4DD),
                node_stroke: hex(0x9B8D6F),
                cluster_fill: hex(0xFFFFFF),
                cluster_stroke: hex(0x9B9B9B),
                fragment_tab: hex(0xFFF4DD),
                actor_fill: hex(0xFFF4DD),
                actor_stroke: hex(0x9B8D6F),
                lifeline: hex(0x9B8D6F),
                fragment: hex(0x9B8D6F),
                ..d
            },
            _ => return None,
        })
    }

    /// 按 mermaid `themeVariables` 覆盖（`primaryColor`、`lineColor` 等；见 `termdiagram::Parsed::theme`）。
    pub fn with_overrides(mut self, vars: &[(String, Rgb)]) -> Palette {
        for (name, c) in vars {
            let c = rgb(*c);
            match name.as_str() {
                "primaryColor" | "mainBkg" | "nodeBkg" => {
                    self.node_fill = c;
                    self.actor_fill = c;
                    self.fragment_tab = c;
                }
                "primaryBorderColor" | "nodeBorder" | "border1" => {
                    self.node_stroke = c;
                    self.actor_stroke = c;
                }
                "primaryTextColor" | "textColor" | "nodeTextColor" => self.text = c,
                "lineColor" | "defaultLinkColor" => {
                    self.edge = c;
                    self.message = c;
                }
                "clusterBkg" | "secondaryColor" | "secondBkg" => self.cluster_fill = c,
                "clusterBorder" | "border2" => self.cluster_stroke = c,
                "edgeLabelBackground" => self.label_bg = c,
                "background" => self.bg = c,
                "actorBkg" => self.actor_fill = c,
                "actorBorder" => self.actor_stroke = c,
                "actorLineColor" => self.lifeline = c,
                "signalColor" => self.message = c,
                "noteBkgColor" => self.note_fill = c,
                "noteBorderColor" => self.note_stroke = c,
                "activationBkgColor" => self.activation_fill = c,
                "activationBorderColor" => self.activation_stroke = c,
                "labelBoxBorderColor" => self.fragment = c,
                "labelBoxBkgColor" => self.fragment_tab = c,
                "sequenceNumberColor" => self.badge_text = c,
                _ => {}
            }
        }
        self
    }
}

/// 绘制与测量共用的外观：配色、字族、字号。
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// 配色。
    pub palette: Palette,
    /// 正文字族。
    pub body: FontFamily,
    /// 粗体字族（没有单独的粗体字族时与正文相同）。
    pub strong: FontFamily,
    /// 正文字号（px / pt）。mermaid 默认 16px。
    pub font_size: f32,
    /// 跟随图里指定的 mermaid 主题名（`theme: forest`）。宿主有自己的主题时通常关掉；
    /// `themeVariables` 的颜色总是生效（与 `classDef` 一样是作者明确写的颜色）。
    pub follow_diagram_theme: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            palette: Palette::light(),
            body: FontFamily::Proportional,
            strong: FontFamily::Proportional,
            font_size: 16.0,
            follow_diagram_theme: false,
        }
    }
}

impl Style {
    /// mermaid 默认主题与字号（对照用），跟随图里的主题名。
    pub fn mermaid() -> Style {
        Style {
            palette: Palette::mermaid_default(),
            follow_diagram_theme: true,
            ..Style::default()
        }
    }

    /// 画这张图实际用的配色：图里的主题名（[`Style::follow_diagram_theme`] 时）与 `themeVariables`。
    pub fn palette_for(&self, geom: &vizshape::geom::Geometry) -> Palette {
        let base = geom
            .theme
            .as_deref()
            .filter(|_| self.follow_diagram_theme)
            .and_then(Palette::mermaid_named)
            .unwrap_or(self.palette);
        base.with_overrides(&geom.theme_variables)
    }

    /// 字号角色（正文、小字、标题）：按 `font_size` 在 `f32` 里换算（`em × 0.86`、`em × 1.3`）。
    /// 布局（`diagram::metrics::Measured`）把它写进几何，绘制与测量再按 [`Style::font_px`] 取回同一个 `f32`。
    /// 为什么用 `f32`：egui 绘制按 `f32` 取字号，`f64` 的乘积在多数 em 下差一个 ulp，测量与绘制会对不上。
    ///
    /// 示例：`font_size 16` -> 16 / 13.76 / 20.8（`f32` 乘积）。
    pub fn fonts(&self) -> FontRoles {
        FontRoles::scaled_f32(self.font_size)
    }

    /// 几何里的字号 → egui 用的 px（`f32`）。由 [`Style::fonts`] 来的字号是精确的 `f32`，取回不变。
    ///
    /// 示例：`FontSize::px(13.76f32 as f64)` -> `13.76f32`。
    pub fn font_px(&self, size: FontSize) -> f32 {
        size.get() as f32
    }

    /// 行高（与 `PixelMetrics::line_height` 相同：1.5 em 取整）。
    pub fn line_height(&self, font: Font) -> f64 {
        (f64::from(self.font_px(font.size)) * 1.5).round()
    }
}
