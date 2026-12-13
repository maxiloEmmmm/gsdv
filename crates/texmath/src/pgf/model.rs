//! The drawing-instruction model of a box typeset with the gsdv PGF
//! driver: PDF content-stream operators with their resources inline,
//! TeX material, and containers (pictures, text boxes, soft masks,
//! transparency groups) that nest.
//!
//! Units: content-stream operands are in bp (1/72 in), y upwards, in
//! the user space of the enclosing container. TeX positions (`x`, `y`
//! of glyphs, rules and containers) are in sp, y downwards, relative to
//! the enclosing container's origin, as in [`crate::MathBox`].

/// A transformation matrix `[a b c d e f]` (PDF 32000-1 §8.3.4):
/// `(x, y) -> (a x + c y + e, b x + d y + f)`.
pub type Matrix = [f64; 6];

/// sp per bp: 1 bp = 72.27/72 pt, 1 pt = 65536 sp.
pub const SP_PER_BP: f64 = 65536.0 * 72.27 / 72.0;

/// Which points a fill or clip covers (§8.5.3.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FillRule {
    /// Nonzero winding number (`f`, `B`, `W`).
    NonZero,
    /// Even-odd (`f*`, `B*`, `W*`).
    EvenOdd,
}

/// A device color: operands of `g`/`rg`/`k` or of a `color push` special.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Color {
    /// Gray level, 0 black to 1 white.
    Gray(f64),
    /// Red, green, blue in 0..1.
    Rgb(f64, f64, f64),
    /// Cyan, magenta, yellow, black in 0..1.
    Cmyk(f64, f64, f64, f64),
}

/// A color space operand of `cs`/`CS` (§8.6).
#[derive(Clone, PartialEq, Debug)]
pub enum ColorSpace {
    /// `/DeviceGray`.
    Gray,
    /// `/DeviceRGB`.
    Rgb,
    /// `/DeviceCMYK`.
    Cmyk,
    /// `/Pattern` (colored patterns) or `[/Pattern base]` (uncolored
    /// patterns, whose color is given in `base`).
    Pattern(Option<Box<ColorSpace>>),
}

/// An inline graphics-state parameter dictionary, operand of `gs`
/// (§8.4.5); only the entries PGF sets.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct ExtGState {
    /// `/CA`: stroking alpha.
    pub stroke_alpha: Option<f64>,
    /// `/ca`: nonstroking alpha.
    pub fill_alpha: Option<f64>,
    /// `/BM`: blend mode name, e.g. `Multiply`.
    pub blend_mode: Option<String>,
}

/// A tiling pattern (§8.7.3.1), operand of `scn`.
#[derive(Clone, PartialEq, Debug)]
pub struct Pattern {
    /// 1 colored, 2 uncolored (the color comes with `scn`).
    pub paint_type: u8,
    /// Spacing adjustment of the tiles (PGF: 1, constant spacing).
    pub tiling_type: u8,
    /// The cell's bounding box `[llx lly urx ury]` in pattern space.
    pub bbox: [f64; 4],
    /// Horizontal tile spacing.
    pub x_step: f64,
    /// Vertical tile spacing.
    pub y_step: f64,
    /// Pattern space to the top level's space (bp, y up, origin at the
    /// box's reference point): what PDF's default space of the page is
    /// for a pattern, whatever the transformation where it is used.
    pub matrix: Matrix,
    /// The cell's operators.
    pub ops: Vec<Op>,
}

/// A function (§7.10) of a shading.
#[derive(Clone, PartialEq, Debug)]
pub enum Function {
    /// Type 2, `C0 + x^N (C1 - C0)`.
    Exponential {
        /// Input interval.
        domain: Vec<f64>,
        /// Output at 0.
        c0: Vec<f64>,
        /// Output at 1.
        c1: Vec<f64>,
        /// Exponent.
        n: f64,
    },
    /// Type 3, a piecewise function of other functions.
    Stitching {
        /// Input interval.
        domain: Vec<f64>,
        /// The pieces.
        functions: Vec<Function>,
        /// The `k-1` boundaries between the pieces.
        bounds: Vec<f64>,
        /// The interval each piece's input is mapped to (2 per piece).
        encode: Vec<f64>,
    },
    /// Type 4, a PostScript calculator function.
    PostScript {
        /// Input intervals.
        domain: Vec<f64>,
        /// Output intervals.
        range: Vec<f64>,
        /// The code in braces, e.g. `{2 copy add}`.
        code: String,
    },
}

/// A shading (§8.7.4.5) as PGF defines them.
#[derive(Clone, PartialEq, Debug)]
pub enum Shading {
    /// Type 1, color as a function of `(x, y)`.
    Function {
        /// Color space of the function's output.
        color_space: ColorSpace,
        /// `[x0 x1 y0 y1]`.
        domain: [f64; 4],
        /// Shading space to the target space.
        matrix: Matrix,
        /// The function.
        function: Function,
    },
    /// Type 2, colors along the axis from `(x0, y0)` to `(x1, y1)`.
    Axial {
        /// Color space of the function's output.
        color_space: ColorSpace,
        /// `[t0 t1]`.
        domain: [f64; 2],
        /// `[x0 y0 x1 y1]`.
        coords: [f64; 4],
        /// The function of `t`.
        function: Function,
        /// Extend beyond the start and the end.
        extend: [bool; 2],
    },
    /// Type 3, colors between two circles.
    Radial {
        /// Color space of the function's output.
        color_space: ColorSpace,
        /// `[t0 t1]`.
        domain: [f64; 2],
        /// `[x0 y0 r0 x1 y1 r1]`.
        coords: [f64; 6],
        /// The function of `t`.
        function: Function,
        /// Extend beyond the start and the end circle.
        extend: [bool; 2],
    },
}

/// One drawing instruction.
#[derive(Clone, PartialEq, Debug)]
pub enum Op {
    /// `m`: begins a subpath.
    MoveTo {
        /// x in bp.
        x: f64,
        /// y in bp.
        y: f64,
    },
    /// `l`: a straight segment.
    LineTo {
        /// x in bp.
        x: f64,
        /// y in bp.
        y: f64,
    },
    /// `c`: a cubic Bézier segment.
    CurveTo {
        /// First control point x.
        x1: f64,
        /// First control point y.
        y1: f64,
        /// Second control point x.
        x2: f64,
        /// Second control point y.
        y2: f64,
        /// End point x.
        x3: f64,
        /// End point y.
        y3: f64,
    },
    /// `v`: a Bézier segment whose first control point is the current point.
    CurveToV {
        /// Second control point x.
        x2: f64,
        /// Second control point y.
        y2: f64,
        /// End point x.
        x3: f64,
        /// End point y.
        y3: f64,
    },
    /// `y`: a Bézier segment whose second control point is its end point.
    CurveToY {
        /// First control point x.
        x1: f64,
        /// First control point y.
        y1: f64,
        /// End point x.
        x3: f64,
        /// End point y.
        y3: f64,
    },
    /// `re`: a closed rectangle subpath.
    Rect {
        /// Corner x.
        x: f64,
        /// Corner y.
        y: f64,
        /// Width (may be negative).
        width: f64,
        /// Height (may be negative).
        height: f64,
    },
    /// `h`: closes the current subpath.
    ClosePath,
    /// `S`.
    Stroke,
    /// `s`: close, then stroke.
    CloseStroke,
    /// `f`, `f*` (and the obsolete `F`).
    Fill(FillRule),
    /// `B`, `B*`: fill, then stroke.
    FillStroke(FillRule),
    /// `b`, `b*`: close, fill, then stroke.
    CloseFillStroke(FillRule),
    /// `n`: ends the path without painting (and applies a pending clip).
    EndPath,
    /// `W`, `W*`: the current path clips once the path is ended or painted.
    Clip(FillRule),
    /// `q`.
    Save,
    /// `Q`.
    Restore,
    /// `cm`: the matrix is prepended to the current transformation.
    Transform(Matrix),
    /// `w`, in bp of the user space at painting time.
    LineWidth(f64),
    /// `J`: 0 butt, 1 round, 2 projecting square.
    LineCap(u8),
    /// `j`: 0 miter, 1 round, 2 bevel.
    LineJoin(u8),
    /// `M`.
    MiterLimit(f64),
    /// `d`: dash lengths and phase in bp; an empty array is a solid line.
    Dash {
        /// On and off lengths.
        array: Vec<f64>,
        /// Phase.
        phase: f64,
    },
    /// `gs` with an inline parameter dictionary.
    ExtGState(ExtGState),
    /// `g`, `rg`, `k`: the nonstroking color (and color space).
    FillColor(Color),
    /// `G`, `RG`, `K`: the stroking color (and color space).
    StrokeColor(Color),
    /// `cs`: the nonstroking color space.
    FillColorSpace(ColorSpace),
    /// `CS`: the stroking color space.
    StrokeColorSpace(ColorSpace),
    /// `sc`/`scn`: nonstroking color components in the current space,
    /// and the pattern for a pattern space.
    FillColorN {
        /// Components (an uncolored pattern's color).
        components: Vec<f64>,
        /// The pattern, for a pattern color space.
        pattern: Option<Box<Pattern>>,
    },
    /// `SC`/`SCN`: stroking color components and pattern.
    StrokeColorN {
        /// Components (an uncolored pattern's color).
        components: Vec<f64>,
        /// The pattern, for a pattern color space.
        pattern: Option<Box<Pattern>>,
    },
    /// `color push …` (dvips color special): pushes the color on the
    /// color stack and makes it the fill and stroke color; `None` (a
    /// color not understood) pushes the stack's top again (black when
    /// the stack is empty) and leaves fill and stroke as they are.
    ColorPush(Option<Color>),
    /// `color pop`: drops the stack's top; the new top (black when the
    /// stack is empty) becomes the fill and stroke color.
    ColorPop,
    /// `color …` without push: replaces the stack's top (pushes it on an
    /// empty stack) and makes it the fill and stroke color.
    ColorSet(Color),
    /// A character of a TeX font, baseline-left at `(x, y)`.
    Glyph {
        /// sp, right of the container's origin.
        x: i32,
        /// sp, below the container's origin.
        y: i32,
        /// Index into [`crate::MathBox::fonts`].
        font: usize,
        /// Character code.
        code: u8,
    },
    /// A TeX rule, top-left corner at `(x, y)`.
    Rule {
        /// sp, right of the container's origin.
        x: i32,
        /// sp, below the container's origin.
        y: i32,
        /// Width in sp.
        width: i32,
        /// Height in sp.
        height: i32,
    },
    /// A picture (`gsdv1:begin` … `gsdv1:end`): a graphics-state scope
    /// whose user space has its origin at `(x, y)`.
    Picture {
        /// Origin, sp right of the container's origin.
        x: i32,
        /// Origin, sp below the container's origin.
        y: i32,
        /// The picture's instructions.
        ops: Vec<Op>,
    },
    /// A text box (`gsdv1:box` … `gsdv1:ebox`): its contents relative
    /// to `(x, y)`, mapped by `matrix` and then by the current
    /// transformation.
    TextBox {
        /// Origin, sp right of the container's origin.
        x: i32,
        /// Origin, sp below the container's origin.
        y: i32,
        /// Box space (bp, y up, origin at `(x, y)`) to user space.
        matrix: Matrix,
        /// The box's contents.
        ops: Vec<Op>,
    },
    /// A soft mask (`gsdv1:smask` … `gsdv1:esmask`): the luminosity of
    /// the contents, drawn at `(x, y)` under the current transformation
    /// and limited to `[0, width] × [-depth, height]`, becomes the
    /// graphics state's soft mask; the contents are not painted.
    SoftMask {
        /// Origin, sp right of the container's origin.
        x: i32,
        /// Origin, sp below the container's origin.
        y: i32,
        /// Extent to the right, sp.
        width: i32,
        /// Extent upwards, sp.
        height: i32,
        /// Extent downwards, sp.
        depth: i32,
        /// The mask's contents.
        ops: Vec<Op>,
    },
    /// A transparency group (`gsdv1:group` … `gsdv1:egroup`): the
    /// contents are composed on their own, then painted as one object
    /// under the current transformation.
    Group {
        /// Origin, sp right of the container's origin.
        x: i32,
        /// Origin, sp below the container's origin.
        y: i32,
        /// `[llx lly urx ury]` in bp (y up) around the origin: the
        /// group's extent.
        bbox: [f64; 4],
        /// `/I`: isolated.
        isolated: bool,
        /// `/K`: knockout.
        knockout: bool,
        /// The group's contents.
        ops: Vec<Op>,
    },
    /// A shading (`gsdv1:shade`) with its origin at `(x, y)`, clipped to
    /// `[0, width] × [0, height]` of its space.
    Shading {
        /// Lower-left corner, sp right of the container's origin.
        x: i32,
        /// Lower-left corner, sp below the container's origin.
        y: i32,
        /// Width in sp.
        width: i32,
        /// Height in sp.
        height: i32,
        /// The shading; its coordinates are bp from `(x, y)`.
        shading: Box<Shading>,
    },
    /// A position mark (`gsdv1:mark`, PGF's `\pgfsys@markposition`).
    Mark {
        /// sp right of the container's origin.
        x: i32,
        /// sp below the container's origin.
        y: i32,
        /// PGF's name, e.g. `pgfid3`.
        name: String,
    },
    /// Something not understood or not supported: a whole special, an
    /// operator with its operands, or a `gsdv1:unsupported` special.
    Unsupported(String),
}

/// The texts of every [`Op::Unsupported`] in `ops`, containers and
/// pattern cells included, in order.
/// Example: `[Picture { ops: [Unsupported("x")] }]` -> `["x"]`.
pub fn unsupported(ops: &[Op]) -> Vec<&str> {
    let mut out = Vec::new();
    collect_unsupported(ops, &mut out);
    out
}

/// Appends the unsupported texts of `ops` to `out` (see [`unsupported`]).
/// Example: `[Unsupported("a")]` -> `out == ["a"]`.
fn collect_unsupported<'a>(ops: &'a [Op], out: &mut Vec<&'a str>) {
    for op in ops {
        match op {
            Op::Unsupported(t) => out.push(t),
            Op::Picture { ops, .. }
            | Op::TextBox { ops, .. }
            | Op::SoftMask { ops, .. }
            | Op::Group { ops, .. } => collect_unsupported(ops, out),
            Op::FillColorN {
                pattern: Some(p), ..
            }
            | Op::StrokeColorN {
                pattern: Some(p), ..
            } => collect_unsupported(&p.ops, out),
            _ => {}
        }
    }
}
