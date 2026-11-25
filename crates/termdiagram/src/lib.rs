//! termdiagram：Mermaid 子集（`flowchart` / `graph` 与 `sequenceDiagram`）的解析、布局与终端渲染。
//!
//! 流程：
//!
//! ```text
//! 源码 ──parse──▶ Parsed（AST + 警告） ──layout(Metrics)──▶ Geometry（与后端无关的几何 IR）
//!                                                        └──render::draw──▶ Grid（字符格）
//! ```
//!
//! - 解析、布局、渲染全部自己实现，不依赖任何图表 / 布局库。
//! - [`metrics::Metrics`] 决定单位：[`metrics::CellMetrics`] 按字符格排（终端），
//!   [`metrics::PixelMetrics`]（或 GUI 自己的实现）按像素排。
//! - [`TermDiagram`] 解析一次、按宽度缓存布局与渲染结果，放不下时依次收紧间距、折行，
//!   仍放不下就返回需要的宽度（宿主可以横向滚动）。

pub mod check;
pub mod config;
pub mod diag;
pub mod flowchart;
pub mod geom;
pub mod grid;
pub mod markdown;
pub mod metrics;
pub mod outline;
pub mod render;
pub mod sequence;
pub mod source;
pub mod style;
pub mod text;
pub mod validate;

use diag::{Diagnostic, Error, Limits};
use geom::Geometry;
use metrics::{CellMetrics, Metrics};
use render::Theme;
use source::DiagramKind;

/// 解析出的图。
#[derive(Debug, Clone)]
pub enum Diagram {
    /// flowchart / graph。
    Flowchart(flowchart::Flowchart),
    /// sequenceDiagram。
    Sequence(sequence::Sequence),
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

/// 用默认上限解析。
pub fn parse(src: &str) -> Result<Parsed, Error> {
    parse_with(src, &Limits::default())
}

/// 解析。
pub fn parse_with(src: &str, limits: &Limits) -> Result<Parsed, Error> {
    let prepared = source::prepare(src, limits)?;
    let mut warnings = prepared.warnings.clone();
    let (diagram, title) = match prepared.kind {
        DiagramKind::Flowchart => (
            Diagram::Flowchart(flowchart::parse(&prepared, limits, &mut warnings)?),
            prepared.title.clone(),
        ),
        DiagramKind::Sequence => {
            let seq = sequence::parse(&prepared, limits, &mut warnings)?;
            let title = seq.title.clone().or(prepared.title.clone());
            (Diagram::Sequence(seq), title)
        }
    };
    Ok(Parsed {
        diagram,
        title,
        warnings,
        config: prepared.config.clone(),
    })
}

/// 布局：按 `metrics` 的单位输出几何。
pub fn layout(
    parsed: &Parsed,
    metrics: &dyn Metrics,
    options: &LayoutOptions,
) -> Result<Geometry, Error> {
    let cfg = &parsed.config;
    // 配置里的间距（px）只用于像素度量；字符格有自己的紧凑间距。
    let adapted;
    let metrics: &dyn Metrics = if metrics.spacing().grid {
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
    };
    geom.theme = cfg.theme.clone();
    geom.theme_variables = cfg.theme_variables.clone();
    if let Some(title) = &parsed.title {
        add_title(&mut geom, title, metrics, options);
    }
    Ok(geom)
}

/// 在图上方加标题（居中，图整体下移）。序列图自己的 `title` 也走这里。
fn add_title(geom: &mut Geometry, title: &str, metrics: &dyn Metrics, options: &LayoutOptions) {
    use geom::{Align, Font, FontSize, Prim, Rect, Role};
    let font = Font {
        size: FontSize::Title,
        bold: true,
    };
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
        role: Role::Title,
    });
}

/// 终端渲染结果。
#[derive(Debug, Clone)]
pub struct Rendered {
    /// 字符格。
    pub grid: grid::Grid,
    /// 这张图至少需要的宽度（列）。
    pub needed_width: usize,
    /// 是否放进了请求的宽度；为 false 时 `grid` 比请求的宽，宿主可以横向滚动。
    pub fits: bool,
    /// 用的是第几档排版（见 [`TermDiagram::geometry`]）。
    pub attempt: usize,
}

/// 依次尝试的终端排版：先舒展，再紧凑，再逐步收窄标签折行宽度。
const ATTEMPTS: [(bool, Option<f64>); 5] = [
    (false, None),
    (true, None),
    (true, Some(24.0)),
    (true, Some(16.0)),
    (true, Some(10.0)),
];

/// 排版档数（见 [`TermDiagram::geometry`]）。
pub const ATTEMPT_COUNT: usize = ATTEMPTS.len();

/// 终端用的图：解析一次，各档排版按需计算并缓存，`render(width)` 选第一个放得下的。
pub struct TermDiagram {
    parsed: Parsed,
    limits: Limits,
    theme: Theme,
    layouts: Vec<Option<Result<Geometry, Error>>>,
    last: Option<(usize, Rendered)>,
}

impl TermDiagram {
    /// 解析源码。
    pub fn new(src: &str) -> Result<TermDiagram, Error> {
        TermDiagram::with_limits(src, Limits::default())
    }

    /// 用自定义上限解析。
    pub fn with_limits(src: &str, limits: Limits) -> Result<TermDiagram, Error> {
        let parsed = parse_with(src, &limits)?;
        Ok(TermDiagram {
            parsed,
            limits,
            theme: Theme::default(),
            layouts: vec![None; ATTEMPTS.len()],
            last: None,
        })
    }

    /// 解析结果。
    pub fn parsed(&self) -> &Parsed {
        &self.parsed
    }

    /// 警告。
    pub fn warnings(&self) -> &[Diagnostic] {
        &self.parsed.warnings
    }

    /// 换配色（清掉渲染缓存，布局缓存保留）。
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        self.last = None;
    }

    fn attempt(&mut self, i: usize) -> &Result<Geometry, Error> {
        if self.layouts[i].is_none() {
            let (compact, wrap) = ATTEMPTS[i];
            let metrics = if compact {
                CellMetrics::compact()
            } else {
                CellMetrics::comfortable()
            };
            let options = LayoutOptions {
                max_label_width: wrap,
                limits: self.limits,
            };
            let result = layout(&self.parsed, &metrics, &options).and_then(|g| {
                let (w, h) = render::grid_size(&g);
                if w.saturating_mul(h) > self.limits.max_cells {
                    Err(Error::at(
                        0,
                        0,
                        format!("diagram needs {w}×{h} cells, more than the cell limit"),
                    ))
                } else {
                    Ok(g)
                }
            });
            self.layouts[i] = Some(result);
        }
        self.layouts[i].as_ref().expect("刚算过")
    }

    /// 某一档的布局（字符格单位，`0..ATTEMPT_COUNT`，越往后越紧凑）。
    pub fn geometry(&mut self, attempt: usize) -> Result<&Geometry, Error> {
        let i = attempt.min(ATTEMPTS.len() - 1);
        self.attempt(i).as_ref().map_err(Clone::clone)
    }

    /// 按宽度渲染：返回第一个放得下的排版；都放不下时返回最窄的那个（`fits = false`）。
    pub fn render(&mut self, width: usize) -> Result<&Rendered, Error> {
        if self.last.as_ref().is_some_and(|(w, _)| *w == width) {
            return Ok(&self.last.as_ref().expect("刚检查过").1);
        }
        let mut best: Option<(usize, usize)> = None; // (档位, 宽度)
        for i in 0..ATTEMPTS.len() {
            let w = match self.attempt(i) {
                Ok(g) => render::grid_size(g).0,
                Err(e) if i == 0 => return Err(e.clone()),
                Err(_) => continue,
            };
            if w <= width {
                best = Some((i, w));
                break;
            }
            if best.is_none_or(|(_, bw)| w < bw) {
                best = Some((i, w));
            }
        }
        let (i, w) = best.expect("第一档成功");
        let geom = self.layouts[i]
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .expect("成功过");
        let grid = render::draw(geom, &self.theme);
        self.last = Some((
            width,
            Rendered {
                grid,
                needed_width: w,
                fits: w <= width,
                attempt: i,
            },
        ));
        Ok(&self.last.as_ref().expect("刚写入").1)
    }
}
