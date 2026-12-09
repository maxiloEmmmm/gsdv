//! diagram：前端无关的图模型、几何 IR 与布局胶水。
//!
//! ```text
//! 前端（mermaid，以后 G6）──▶ Parsed（模型 + 配置 + 警告）
//!     ──layout(&dyn LayoutMetrics)──▶ Geometry（抽象单位）──▶ 后端（termdiagram 字符格 / eguidiagram 矢量）
//! ```
//!
//! - 模型：[`flowchart::Flowchart`]（节点、边、子图）、[`sequence::Sequence`]、[`network::Network`]（G6 的
//!   数据驱动节点-边图：布局用 graphlayout 的网格 / 环形 / 同心圆 / 径向 / 分层）。
//! - 布局：flowchart 经 [`graphlayout`] 的分层布局得到层坐标，再在这里放标签、子图标题与正交走线；
//!   序列图不是图布局，按列 / 按事件排，也在这里。
//! - 动画：模型带前端解析好的过渡配置、边流动与节点循环动效，布局把它们与元素 id（`Geometry::keys`）
//!   一起放进几何；字符格几何里的长度、速度按 [`motion`] 换算到格。
//! - [`metrics::Metrics`] 决定单位：[`metrics::CellMetrics`] 按字符格排（终端），
//!   [`metrics::PixelMetrics`]（或 GUI 自己的实现）按像素排。
//! - [`geom`]：后端只认识的几何 IR；[`style`] / [`config::Config`]：颜色、样式与解释过的配置；
//!   [`diag`]：诊断与不可信输入上限；[`check`]：布局自检。

pub mod check;
pub mod config;
pub mod diag;
pub mod flowchart;
pub use vizshape::geom;
pub mod markdown;
pub mod metrics;
pub mod motion;
pub mod network;
pub mod sequence;
pub use vizshape::style;
#[cfg(feature = "egui")]
pub mod egui;
#[cfg(feature = "term")]
pub mod term;
pub mod text;
#[cfg(feature = "term")]
pub mod validate;

use diag::{Diagnostic, Error, Limits};
use geom::Geometry;
use metrics::LayoutMetrics;

/// 图类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagramKind {
    /// `flowchart` / `graph`。
    Flowchart,
    /// `sequenceDiagram`。
    Sequence,
    /// 数据驱动的节点-边图（G6）。
    Network,
}

/// 解析出的图。
#[derive(Debug, Clone)]
pub enum Diagram {
    /// flowchart / graph。
    Flowchart(flowchart::Flowchart),
    /// sequenceDiagram。
    Sequence(sequence::Sequence),
    /// 节点-边图（G6 前端）。
    Network(network::Network),
}

/// 解析结果：图、标题与警告。
#[derive(Debug, Clone)]
pub struct Parsed {
    /// 图。
    pub diagram: Diagram,
    /// 标题（frontmatter `title:`，序列图也可以用 `title` 语句）。
    pub title: Option<String>,
    /// 警告（不支持的写法已忽略或降级）。
    pub warnings: Vec<Diagnostic>,
    /// frontmatter `config:` 与 `%%{init}%%` 里解释过的配置（曲线、间距、主题……）。
    pub config: config::Config,
}

impl Parsed {
    /// 图类型。
    pub fn kind(&self) -> DiagramKind {
        match self.diagram {
            Diagram::Flowchart(_) => DiagramKind::Flowchart,
            Diagram::Sequence(_) => DiagramKind::Sequence,
            Diagram::Network(_) => DiagramKind::Network,
        }
    }
}

/// 布局选项。
#[derive(Debug, Clone, Default)]
pub struct LayoutOptions {
    /// 标签最大宽度（单位同 Metrics），超过时折行；`None` 不折行（只按 `<br>` 换行）。
    pub max_label_width: Option<f64>,
    /// 上限。
    pub limits: Limits,
}

/// 布局：按 `metrics` 的单位输出几何。
pub fn layout(
    parsed: &Parsed,
    metrics: &dyn LayoutMetrics,
    options: &LayoutOptions,
) -> Result<Geometry, Error> {
    let cfg = &parsed.config;
    // 配置里的间距（px）只用于像素度量；字符格有自己的紧凑间距。
    let adapted;
    let metrics: &dyn LayoutMetrics = if metrics.spacing().grid {
        metrics
    } else {
        let mut spacing = *metrics.spacing();
        if let Some(v) = cfg.node_spacing {
            spacing.node_sep_tb = v;
            spacing.node_sep_lr = v;
        }
        if let Some(v) = cfg.rank_spacing {
            spacing.rank_gap_tb = v;
            spacing.rank_gap_lr = v;
        }
        if let Some(v) = cfg.actor_margin {
            spacing.actor_gap = v;
        }
        if let Some(v) = cfg.actor_width {
            spacing.actor_min_w = v;
        }
        if let Some(v) = cfg.actor_height {
            spacing.actor_min_h = v;
        }
        if let Some(v) = cfg.message_margin {
            spacing.msg_gap = v;
        }
        adapted = metrics::WithSpacing {
            inner: metrics,
            spacing,
        };
        &adapted
    };
    let options = &LayoutOptions {
        max_label_width: match (options.max_label_width, cfg.wrapping_width) {
            (Some(_), Some(w)) if !metrics.spacing().grid => Some(w.max(20.0)),
            // `sequence.wrap`：消息按参与者框宽度折行（字符格有自己的折行档位）。
            (None, _)
                if cfg.wrap == Some(true)
                    && !metrics.spacing().grid
                    && matches!(parsed.diagram, Diagram::Sequence(_)) =>
            {
                Some(metrics.spacing().actor_min_w.max(80.0))
            }
            (w, _) => w,
        },
        ..options.clone()
    };
    let mut geom = match &parsed.diagram {
        Diagram::Flowchart(f) => {
            let mut g = flowchart::layout(f, metrics, options)?;
            g.curve = cfg.curve.unwrap_or_default();
            g.edge_curves = f.edge_curves.clone();
            g
        }
        Diagram::Sequence(s) => sequence::layout(s, metrics, options, cfg)?,
        // 节点-边图自带布局与配色；字符格度量时按最舒展的一档换算。
        Diagram::Network(n) if metrics.grid() => {
            network::layout_cells(n, metrics, network::CELL_SCALES[0])?
        }
        Diagram::Network(n) => network::layout(n, metrics)?,
    };
    // 节点-边图的主题名由前端定（`g6` / `g6-dark`），mermaid 配置不覆盖。
    if !matches!(parsed.diagram, Diagram::Network(_)) {
        geom.theme = cfg.theme.clone();
        geom.theme_variables = cfg.theme_variables.clone();
    }
    if let Some(title) = &parsed.title {
        add_title(&mut geom, title, metrics, options);
    }
    Ok(geom)
}

/// 在图上方加标题（居中，图整体下移）。序列图自己的 `title` 也走这里。
fn add_title(
    geom: &mut Geometry,
    title: &str,
    metrics: &dyn LayoutMetrics,
    options: &LayoutOptions,
) {
    use geom::{Align, Font, Prim, Rect, Role};
    let font = Font::strong(metrics.fonts().title);
    let (label, _) = text::parse_label(title, false, options.limits.max_label_chars);
    if label.is_empty() {
        return;
    }
    let size = metrics.label_size(&label, font);
    let gap = metrics.spacing().title_gap;
    let dy = metrics.snap(size.h + gap);
    geom.translate(0.0, dy);
    let width = geom.width.max(metrics.snap(size.w.ceil()));
    geom.width = width;
    geom.height += dy;
    geom.prims.push(Prim::Text {
        rect: Rect::new(0.0, 0.0, width, size.h),
        label,
        align: Align::Center,
        font,
        color: None,
        background: false,
        angle: 0.0,
        role: Role::Title,
    });
}
