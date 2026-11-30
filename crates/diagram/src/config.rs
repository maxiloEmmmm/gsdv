//! 解释过的配置（曲线、间距、序列图选项、主题）。前端把自己的配置写法映射到这里
//! （mermaid 的 frontmatter / `%%{init}%%` 见 `mermaid::config`），布局与后端只读它。

use crate::geom::Curve;
use crate::style::Rgb;

/// 解释过的配置。`None` 表示没写，用默认值。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// `flowchart.curve`：边的曲线。
    pub curve: Option<Curve>,
    /// `flowchart.nodeSpacing`（px）：同层节点间距。
    pub node_spacing: Option<f64>,
    /// `flowchart.rankSpacing`（px）：层间距。
    pub rank_spacing: Option<f64>,
    /// `flowchart.wrappingWidth`（px）：标签折行宽度。
    pub wrapping_width: Option<f64>,
    /// `sequence.mirrorActors`：底部是否再画一排参与者（默认是）。
    pub mirror_actors: Option<bool>,
    /// `sequence.actorMargin`（px）：参与者之间的间距。
    pub actor_margin: Option<f64>,
    /// `sequence.messageMargin`（px）：消息之间的间距。
    pub message_margin: Option<f64>,
    /// `sequence.width`（px）：参与者框的最小宽度。
    pub actor_width: Option<f64>,
    /// `sequence.height`（px）：参与者框的高度。
    pub actor_height: Option<f64>,
    /// `sequence.wrap` / `%%{wrap}%%`：序列图的消息与便签按参与者宽度折行。
    pub wrap: Option<bool>,
    /// `theme`（`default` / `neutral` / `dark` / `forest` / `base`）。
    pub theme: Option<String>,
    /// `themeVariables.*` 里能解析成颜色的项（`primaryColor` → `#BB2528`）。
    pub theme_variables: Vec<(String, Rgb)>,
    /// `themeVariables.fontSize` / `fontSize`（px）。
    pub font_size: Option<f64>,
    /// 没有解释的键（摊平后的名字，去重、按出现顺序）。
    pub ignored: Vec<String>,
}
