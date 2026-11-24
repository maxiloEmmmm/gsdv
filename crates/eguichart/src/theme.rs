//! G2 主题（`src/theme/create.ts` + `light.ts` / `dark.ts`）：与 G2 一样是一棵选项树，组件样式
//! 按 `deepMix(theme.axis, theme.axisBottom, 用户选项)` 合并后按键读取。
//!
//! 移植自 AntV G2 v5（MIT）。

use egui::Color32;
use termchart::color::Rgb;
use termchart::opt;
use termchart::opts::Opt;

/// 主题 token（G2 `create({...})` 的参数）。
#[derive(Debug, Clone)]
pub struct Tokens {
    /// 主要文字、坐标轴颜色。
    pub black: &'static str,
    /// 反色（条内标签）。
    pub white: &'static str,
    /// 辅助线条（lineX / rangeX / connector）。
    pub stroke: &'static str,
    /// 默认图元颜色。
    pub default: &'static str,
    /// 背景（`None` 透明）。
    pub background: Option<&'static str>,
    /// 网格透明度（light 0.1，dark 0.15）。
    pub alpha10: f64,
    /// 次要文字 / 刻度线透明度（light 0.45；dark 0.65，深底上 ≈ #A6A6A6，保证可读）。
    pub alpha45: f64,
    /// 深色主题（tooltip 底色等跟着切换）。
    pub dark: bool,
}

impl Tokens {
    /// G2 light。
    pub const LIGHT: Tokens = Tokens {
        black: "#1D2129",
        white: "#ffffff",
        stroke: "#416180",
        default: "#1783FF",
        background: None,
        alpha10: 0.1,
        alpha45: 0.45,
        dark: false,
    };

    /// G2 dark（`colorBackground: 'transparent'`：视图不铺底色，深色底由页面 / 宿主给，
    /// 例如 G2 示例 `style/theme/dark` 显式写 `view.viewFill: '#141414'`）。
    pub const DARK: Tokens = Tokens {
        black: "#ffffff",
        white: "#000000",
        stroke: "#416180",
        default: "#1783FF",
        background: None,
        alpha10: 0.15,
        alpha45: 0.65,
        dark: true,
    };

    /// 宿主给了深色背景（如 gsdv 暗色主题）：深色 token，但视图不铺 #141414，透出宿主背景。
    pub const DARK_HOST: Tokens = Tokens {
        background: None,
        ..Tokens::DARK
    };

    /// gsdv 浅色：刻度文字透明度 0.5（G2 的 0.45 在白底上对比度 2.8，略低于 WCAG 3）。
    pub const GSDV_LIGHT: Tokens = Tokens {
        alpha45: 0.5,
        ..Tokens::LIGHT
    };
}

fn arr(v: &[f64]) -> Opt {
    Opt::Arr(v.iter().map(|x| Opt::Num(*x)).collect())
}

/// 按 token 生成主题树（G2 `create`）。
pub fn create(t: &Tokens) -> Opt {
    let (black, white, stroke, default) = (t.black, t.white, t.stroke, t.default);
    let (p1, p2) = (8.0, 12.0);
    let (a90, a65, a45, a25, a10) = (0.9, 0.65, t.alpha45, 0.25, t.alpha10);
    opt! {
        "padding" => "auto",
        "margin" => 16.0,
        "color" => default,
        // elementHighlight / elementSelect 的默认描边（G2 写死 `#000`；深色主题用 G2 dark 的
        // `colorBlack` #fff，否则黑描边在深底上看不见）。
        "stateStroke" => if t.dark { "#ffffff" } else { "#000000" },
        "viewFill" => t.background.map_or(Opt::Null, Opt::from),
        "enter" => opt!{"duration" => 300.0, "delay" => 0.0},
        "update" => opt!{"duration" => 300.0, "delay" => 0.0},
        "exit" => opt!{"duration" => 300.0, "delay" => 0.0},
        "line" => opt!{"line" => opt!{"lineWidth" => 1.0, "strokeOpacity" => 1.0, "lineCap" => "round"}},
        "point" => opt!{
            "point" => opt!{"r" => 3.0, "fillOpacity" => 0.95, "lineWidth" => 0.0},
            "hollow" => opt!{"r" => 3.0, "strokeOpacity" => 0.95, "lineWidth" => 1.0},
            "plus" => opt!{"r" => 3.0, "strokeOpacity" => 0.95, "lineWidth" => 3.0},
            "diamond" => opt!{"r" => 3.0, "strokeOpacity" => 0.95, "lineWidth" => 1.0}
        },
        "interval" => opt!{
            "rect" => opt!{"fillOpacity" => 0.95},
            "hollow" => opt!{"strokeOpacity" => 1.0, "lineWidth" => 2.0}
        },
        "area" => opt!{"area" => opt!{"fillOpacity" => 0.85, "lineWidth" => 0.0}},
        "polygon" => opt!{"polygon" => opt!{"fillOpacity" => 0.95}},
        "cell" => opt!{
            "cell" => opt!{"fillOpacity" => 0.95},
            "hollow" => opt!{"strokeOpacity" => 1.0, "lineWidth" => 2.0}
        },
        "rect" => opt!{
            "rect" => opt!{"fillOpacity" => 0.95},
            "hollow" => opt!{"strokeOpacity" => 1.0, "lineWidth" => 2.0}
        },
        "link" => opt!{"link" => opt!{"strokeOpacity" => 1.0}},
        "vector" => opt!{"vector" => opt!{"fillOpacity" => 1.0}},
        "box" => opt!{"box" => opt!{"fillOpacity" => 0.95, "stroke" => black, "lineWidth" => 1.0}},
        "text" => opt!{"text" => opt!{
            "fill" => if t.dark { black } else { "#1D2129" }, "fontSize" => 12.0, "lineWidth" => 0.0,
            "connectorStroke" => stroke, "connectorStrokeOpacity" => 0.45, "connectorLineWidth" => 1.0,
            "backgroundFill" => stroke, "backgroundFillOpacity" => 0.15, "backgroundPadding" => arr(&[2.0, 4.0]),
            "startMarkerSymbol" => "circle", "startMarkerSize" => 4.0,
            "endMarkerSymbol" => "circle", "endMarkerSize" => 4.0
        }},
        "lineX" => opt!{"line" => opt!{"stroke" => stroke, "strokeOpacity" => 0.45, "lineWidth" => 1.0}},
        "lineY" => opt!{"line" => opt!{"stroke" => stroke, "strokeOpacity" => 0.45, "lineWidth" => 1.0}},
        "rangeX" => opt!{"range" => opt!{"fill" => stroke, "fillOpacity" => 0.15, "lineWidth" => 0.0}},
        "rangeY" => opt!{"range" => opt!{"fill" => stroke, "fillOpacity" => 0.15, "lineWidth" => 0.0}},
        "connector" => opt!{"connector" => opt!{
            "stroke" => stroke, "strokeOpacity" => 0.45, "lineWidth" => 1.0, "connectLength1" => 12.0,
            "endMarker" => true, "endMarkerSize" => 6.0, "endMarkerFill" => stroke, "endMarkerFillOpacity" => 0.95
        }},
        "axis" => opt!{
            "arrow" => false,
            "gridLineDash" => arr(&[3.0, 4.0]),
            "gridLineWidth" => 0.5,
            "gridStroke" => black,
            "gridStrokeOpacity" => a10,
            "labelAlign" => "horizontal",
            "labelFill" => black,
            "labelOpacity" => a45,
            "labelFontSize" => 12.0,
            "labelFontWeight" => "normal",
            "labelSpacing" => p1,
            "line" => false,
            "lineLineWidth" => 0.5,
            "lineStroke" => black,
            "lineStrokeOpacity" => a45,
            "tickLength" => 4.0,
            "tickLineWidth" => 1.0,
            "tickStroke" => black,
            "tickOpacity" => a45,
            "titleFill" => black,
            "titleOpacity" => a90,
            "titleFontSize" => 12.0,
            "titleFontWeight" => "normal",
            "titleSpacing" => 12.0,
            "lineArrowOffset" => 6.0,
            "lineArrowSize" => 6.0
        },
        "axisTop" => opt!{"titleSpacing" => 12.0, "labelSpacing" => 4.0},
        "axisBottom" => opt!{"titleSpacing" => 12.0, "labelSpacing" => 4.0},
        "axisLeft" => opt!{"labelSpacing" => 4.0, "titleSpacing" => 12.0},
        "axisRight" => opt!{"labelSpacing" => 4.0, "titleSpacing" => 12.0},
        "axisLinear" => opt!{"titleSpacing" => 0.0},
        "axisArc" => opt!{"title" => false, "line" => false, "tick" => true, "labelSpacing" => 4.0},
        "axisRadar" => opt!{"gridStrokeOpacity" => 0.3, "tick" => false},
        "legendCategory" => opt!{
            "itemLabelFill" => black,
            "itemLabelFillOpacity" => a90,
            "itemLabelFontSize" => 12.0,
            "itemMarkerFillOpacity" => 1.0,
            "itemMarkerSize" => 8.0,
            "itemSpacing" => arr(&[p1, p1, p1 / 2.0]),
            "itemValueFill" => black,
            "itemValueFillOpacity" => 0.65,
            "itemValueFontSize" => 12.0,
            "navButtonFill" => black,
            "navButtonFillOpacity" => 0.65,
            "navPageNumFill" => black,
            "navPageNumFillOpacity" => 0.45,
            "navPageNumFontSize" => 12.0,
            "titleFill" => black,
            "titleFillOpacity" => 0.65,
            "titleFontSize" => 12.0,
            "titleSpacing" => 4.0,
            "rowPadding" => p1,
            "colPadding" => p2,
            "maxRows" => 3.0,
            "maxCols" => 3.0
        },
        "legendContinuous" => opt!{
            "handleHeight" => 12.0,
            "labelFill" => black,
            "labelFillOpacity" => a45,
            "labelFontSize" => 12.0,
            "labelSpacing" => 3.0,
            "tick" => true,
            "tickLength" => 12.0,
            "ribbonSize" => 12.0,
            "ribbonFill" => "#aaa",
            "handleIconSize" => 12.0 / 1.8,
            "titleFontSize" => 12.0,
            "titleSpacing" => 4.0,
            "titleFill" => black,
            "titleFillOpacity" => a90,
            "tickStroke" => black,
            "tickStrokeOpacity" => a45
        },
        "label" => opt!{
            "fill" => black,
            "fillOpacity" => a65,
            "fontSize" => 12.0,
            "offset" => 12.0,
            "connectorStroke" => black,
            "connectorStrokeOpacity" => a45,
            "connectorLineWidth" => 1.0,
            "connectorLength" => 12.0,
            "connectorLength2" => 8.0,
            "connectorDistance" => 4.0
        },
        "innerLabel" => opt!{"fill" => white, "fontSize" => 12.0, "fillOpacity" => 0.85, "offset" => 0.0},
        "slider" => opt!{
            "trackSize" => 16.0,
            "trackFill" => stroke,
            "trackFillOpacity" => 1.0,
            "selectionFill" => default,
            "selectionFillOpacity" => 0.15,
            "handleIconSize" => 10.0,
            "handleIconFill" => "#f7f7f7",
            "handleIconStroke" => black,
            "handleIconStrokeOpacity" => a25,
            "handleLabelFill" => black,
            "handleLabelFillOpacity" => a45,
            "handleLabelFontSize" => 12.0
        },
        "scrollbar" => opt!{
            "trackSize" => 6.0,
            "trackFill" => "#e5e5e5",
            "trackFillOpacity" => 0.0,
            "thumbFill" => if t.dark { "#fff" } else { "#000" },
            "thumbFillOpacity" => 0.15
        },
        "title" => opt!{
            "spacing" => 8.0,
            "titleFill" => black,
            "titleFillOpacity" => a90,
            "titleFontSize" => 16.0,
            "titleFontWeight" => "bold",
            "subtitleFill" => black,
            "subtitleFillOpacity" => a65,
            "subtitleFontSize" => 12.0
        },
        // tooltip（G2 的 HTML tooltip：浅色白底、深色 `dark.ts` 的 #1f1f1f × 0.95、文字 #A6A6A6；
        // 十字线 light #1b1e23 / dark #fff，透明度 0.25）。
        "tooltip" => if t.dark {
            opt!{
                "color" => black,
                "background" => "#1f1f1f", "opacity" => 0.95,
                "titleColor" => "#A6A6A6", "nameColor" => "#A6A6A6", "valueColor" => "#A6A6A6",
                "crosshairsStroke" => "#ffffff", "crosshairsStrokeOpacity" => 0.25,
                "markerStroke" => "#1f1f1f",
            }
        } else {
            opt!{
                "color" => black,
                "background" => "#ffffff", "opacity" => 1.0,
                "titleColor" => "rgba(29,33,41,0.65)", "nameColor" => "rgba(29,33,41,0.65)",
                "valueColor" => "rgba(29,33,41,0.9)",
                "crosshairsStroke" => "#1b1e23", "crosshairsStrokeOpacity" => 0.25,
                "markerStroke" => "#ffffff",
            }
        }
    }
}

/// 按主题名与背景取 token：`dark` / `classicDark` 为深色；其余主题背景是深色（如 gsdv 暗色模式
/// 注入的宿主背景）时用深色 token 但不铺视图底色，否则为浅色（gsdv 主题略提高刻度文字对比度）。
pub fn tokens_for(name: &str, background: Option<Rgb>) -> &'static Tokens {
    match name {
        "dark" | "classicDark" => &Tokens::DARK,
        _ if background.is_some_and(is_dark) => &Tokens::DARK_HOST,
        "gsdv" => &Tokens::GSDV_LIGHT,
        _ => &Tokens::LIGHT,
    }
}

/// 深色背景：WCAG 相对亮度 < 0.2（白字对比度 > 4）。
pub fn is_dark(background: Rgb) -> bool {
    background.luminance() < 0.2
}

/// 视图的主题树：内置 token 生成的树，再合并 spec 里的 `theme`（对象部分，G2 `deepMix`）。
pub fn view_theme(name: &str, background: Option<Rgb>, spec_theme: &Opt) -> Opt {
    let tokens = tokens_for(name, background);
    let mut t = create(tokens);
    // 仪表盘轴心：G2 写死 `pinFill: '#fff'`，意思是"纸色"；深色主题里白色圆心上的灰字读不清，
    // 改用实际背景色（主题铺的底色 > 宿主背景 > 白）。浅色下仍是白色，与 G2 一致。
    let paper = tokens
        .background
        .map(str::to_string)
        .or_else(|| background.map(|c| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)))
        .unwrap_or_else(|| "#ffffff".to_string());
    t.obj_mut().set("gauge", opt! {"pinFill" => paper});
    // gsdv 宿主主题：横轴只在标签相撞（或总宽放不下）时转 90°；首尾标签伸出绘图区时加宽自动留白。
    // G2 的 overflowX 连伸出边缘也转（G2 快照 temperatures3AreaBandGradient），宽预览里一个
    // `Nov 22` 就让整条轴竖排、绘图区只剩一半高。其余主题保持 G2 行为。
    if name == "gsdv" {
        t.obj_mut().set("axisLabelEdgeFit", Opt::from(true));
    }
    if spec_theme.as_obj().is_some() {
        t.merge(spec_theme);
    }
    t
}

/// 颜色字符串 + 透明度 → egui 颜色（解析失败时用 `fallback`）。`rgba()` 自带的透明度相乘。
pub fn color(text: Option<&str>, opacity: f64, fallback: Rgb) -> Color32 {
    let rgb = text.and_then(Rgb::parse).unwrap_or(fallback);
    let alpha = text.and_then(Rgb::parse_alpha).unwrap_or(1.0) * opacity;
    rgba(rgb, alpha)
}

/// RGB + 透明度。
pub fn rgba(c: Rgb, alpha: f64) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.0, c.1, c.2, a)
}

/// 选项里的颜色（键名 + 透明度键名），按 G2 的命名：`labelFill` + `labelOpacity` / `labelFillOpacity`。
pub fn style_color(o: &Opt, fill: &str, opacity_keys: &[&str], fallback: Rgb) -> Option<Color32> {
    let value = o.get(fill);
    if value.is_false() {
        return None;
    }
    let text = value.str();
    if matches!(text, Some("none" | "transparent" | "")) {
        return None;
    }
    let mut alpha = 1.0;
    for k in opacity_keys {
        if let Some(a) = o.get(k).num() {
            alpha *= a;
        }
    }
    Some(color(text, alpha, fallback))
}

/// G2 `deepMix`：对象递归合并；与 `Opt::merge` 不同，`null` 也会覆盖（`gridLineDash: null` 表示实线）。
pub fn deep_mix(dst: &mut Opt, src: &Opt) {
    match (dst as &mut Opt, src) {
        (Opt::Obj(a), Opt::Obj(b)) => {
            for (k, v) in &b.0 {
                match a.0.iter_mut().find(|(ka, _)| ka == k) {
                    Some((_, existing)) => deep_mix(existing, v),
                    None => a.0.push((k.clone(), v.clone())),
                }
            }
        }
        (slot, value) => *slot = value.clone(),
    }
}

/// 数值选项。
pub fn num(o: &Opt, key: &str, default: f64) -> f64 {
    o.get(key).num().unwrap_or(default)
}

/// G2 `subObject`：取出带前缀的键并去掉前缀（`labelFill` → `fill`）。
pub fn sub(o: &Opt, prefix: &str) -> Opt {
    let mut out = Opt::obj();
    let Some(obj) = o.as_obj() else { return out };
    for (k, v) in obj.iter() {
        let Some(rest) = k.strip_prefix(prefix) else {
            continue;
        };
        let mut chars = rest.chars();
        let Some(first) = chars.next() else { continue };
        if !first.is_ascii_uppercase() {
            continue;
        }
        let key = first.to_ascii_lowercase().to_string() + chars.as_str();
        out.obj_mut().set(&key, v.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 主题树里 `fill` 按 `opacity` 合成到背景上的颜色。
    fn shown(t: &Opt, group: &str, fill: &str, opacity: &str, bg: Rgb) -> Rgb {
        let g = t.get(group);
        let c = g.get(fill).str().and_then(Rgb::parse).expect(fill);
        bg.lerp(c, g.get(opacity).num().unwrap_or(1.0))
    }

    /// gsdv 宿主注入 `{type: "gsdv", background}` 后，坐标轴 / 图例文字与图元主色在浅色、深色背景上都可读。
    #[test]
    fn host_light_and_dark_backgrounds_keep_text_contrast_at_least_3() {
        for bg_hex in ["#FFFFFF", "#0B1016"] {
            let bg = Rgb::parse(bg_hex).unwrap();
            let spec = opt! {"type" => "gsdv", "background" => bg_hex};
            let core = termchart::theme::Theme::from_opt(&spec);
            let t = view_theme(&core.name, core.background, &spec);
            for (group, fill, opacity) in [
                ("axis", "labelFill", "labelOpacity"),
                ("axis", "titleFill", "titleOpacity"),
                ("legendCategory", "itemLabelFill", "itemLabelFillOpacity"),
                ("legendContinuous", "labelFill", "labelFillOpacity"),
                ("label", "fill", "fillOpacity"),
                ("title", "titleFill", "titleFillOpacity"),
            ] {
                let c = shown(&t, group, fill, opacity, bg);
                assert!(
                    c.contrast(bg) >= 3.0,
                    "{bg_hex} {group}.{fill}: {:.2}",
                    c.contrast(bg)
                );
            }
            assert!(core.color.contrast(bg) >= 3.0, "{bg_hex} primary");
            // 深色背景不铺 G2 的 #141414，透出宿主背景。
            assert!(t.get("viewFill").str().is_none());
        }
    }

    /// 仪表盘轴心是"纸色"：浅色白（同 G2），深色主题 / 深色宿主用背景色，灰字不再压在白圆上。
    #[test]
    fn gauge_pin_fill_follows_the_paper_colour() {
        let pin = |name: &str, bg: Option<&str>| {
            view_theme(name, bg.and_then(Rgb::parse), &Opt::Null)
                .at("gauge.pinFill")
                .str()
                .map(str::to_string)
        };
        assert_eq!(pin("light", None).as_deref(), Some("#ffffff"));
        assert_eq!(pin("gsdv", Some("#ffffff")).as_deref(), Some("#ffffff"));
        assert_eq!(pin("dark", Some("#141414")).as_deref(), Some("#141414"));
        assert_eq!(pin("gsdv", Some("#0B1016")).as_deref(), Some("#0b1016"));
    }

    #[test]
    fn named_dark_theme_is_transparent_like_g2() {
        // G2 5.x 的 dark / classicDark：`colorBackground: 'transparent'`，视图不铺底色。
        let t = view_theme("dark", None, &Opt::Null);
        assert!(t.get("viewFill").str().is_none());
        assert!(
            view_theme("classicDark", None, &Opt::Null)
                .get("viewFill")
                .is_null()
        );
        let light = view_theme("light", Rgb::parse("#ffffff"), &Opt::Null);
        assert_eq!(light.at("axis.labelFill").str(), Some("#1D2129"));
    }
}
