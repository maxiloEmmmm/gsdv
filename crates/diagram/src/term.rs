//! 终端排版（feature `term`）：把 [`Parsed`] 按宽度排成字符格，放不下时依次收紧间距、折行。
//!
//! 布局在这里（[`crate::layout`] + [`CellLayout`]），画字符格交给 `termdiagram`（[`render::draw`]）。
//!
//! 示例：`TermDiagram::new(mermaid::parse(src)?).render(80)` -> 第一个放得下 80 列的排版的字符格。

use crate::diag::{Diagnostic, Error, Limits};
use crate::geom::Geometry;
use crate::metrics::CellLayout;
use crate::{LayoutOptions, Parsed, layout};
use termdiagram::render::{self, Theme};
use termdiagram::{CellMetrics, grid};

/// 终端渲染结果。
#[derive(Debug, Clone)]
pub struct Rendered {
    /// 字符格。
    pub grid: grid::Grid,
    /// 这张图至少需要的宽度（列，最窄一档）。
    pub needed_width: usize,
    /// 是否放进了请求的宽度；为 false 时 `grid` 是正常间距的排版（比请求的宽），宿主横向浏览（`termdiagram::view`）。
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
    /// 节点-边图的迭代式布局（力导向等）只算一次的像素布局，各换算档复用。
    placed: Option<Result<graphlayout::Positions, Error>>,
    last: Option<(usize, Rendered)>,
}

impl TermDiagram {
    /// 包装一张已解析的图（默认上限）。
    ///
    /// 示例：`TermDiagram::new(mermaid::parse("flowchart LR\nA-->B")?)` -> `render(80)` 画出两个框一条边。
    pub fn new(parsed: Parsed) -> TermDiagram {
        TermDiagram::with_limits(parsed, Limits::default())
    }

    /// 同 [`TermDiagram::new`]，布局与字符格数用 `limits`（应与解析时的上限相同）。
    ///
    /// 示例：`with_limits(parsed, Limits { max_cells: 100, .. })` -> 大图 `render` 返回"超过字符格上限"的错误。
    pub fn with_limits(parsed: Parsed, limits: Limits) -> TermDiagram {
        TermDiagram {
            parsed,
            limits,
            theme: Theme::default(),
            layouts: vec![None; ATTEMPTS.len()],
            placed: None,
            last: None,
        }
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
                CellLayout::compact(&CellMetrics)
            } else {
                CellLayout::comfortable(&CellMetrics)
            };
            let options = LayoutOptions {
                max_label_width: wrap,
                limits: self.limits,
            };
            // 节点-边图按换算档（每列 8 → 16px）收紧，而不是间距与折行档。
            let laid = match &self.parsed.diagram {
                // 迭代式布局（力导向、MDS、径向等）只跑一次像素布局，各档只按自己的字符格框去重叠；
                // 便宜的布局（网格、分层）按档重跑，间距按放大后的框算。
                crate::Diagram::Network(net) if net.layout.is_iterative() => {
                    let placed = self
                        .placed
                        .get_or_insert_with(|| crate::network::place(net));
                    match placed {
                        Ok(p) => crate::network::layout_cells_placed(
                            net,
                            &CellMetrics,
                            crate::network::CELL_SCALES[i],
                            p,
                        ),
                        Err(e) => Err(e.clone()),
                    }
                }
                crate::Diagram::Network(net) => {
                    crate::network::layout_cells(net, &CellMetrics, crate::network::CELL_SCALES[i])
                }
                _ => layout(&self.parsed, &metrics, &options),
            };
            let result = laid.and_then(|g| {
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

    /// 按宽度渲染：返回第一个放得下的排版；都放不下时返回正常间距的第一档（`fits = false`，宿主横向浏览；
    /// `needed_width` 仍是最窄一档的宽度，终端放宽到它就能放下）。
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
        let (narrowest, w) = best.expect("第一档成功");
        // 哪一档都放不下：用正常间距、不折行的第一档，交给宿主横向浏览（termdiagram::view），
        // 而不是最挤的那档——最挤的档把标签折到 10 列、间距压到最小，照样放不下，还更难读。
        let i = if w <= width { narrowest } else { 0 };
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
