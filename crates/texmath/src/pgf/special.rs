//! The syntax of one special: the gsdv driver's `gsdv1:` specials and
//! the dvips color specials (`color push …`, `color pop`) that LaTeX's
//! color packages write on rtex.

use super::content::{matrix_of, shading};
use super::model::{Color, Matrix, Shading};
use super::pdfobj::object;

/// The prefix of every special of the gsdv driver, protocol version 1.
pub const PREFIX: &str = "gsdv1:";

/// One special, parsed.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Special<'a> {
    /// `gsdv1:begin`: a picture starts; its origin is here.
    Begin,
    /// `gsdv1:end`.
    End,
    /// `gsdv1:box [a b c d e f]` (identity without operands).
    Box(Matrix),
    /// `gsdv1:ebox`.
    EndBox,
    /// `gsdv1:smask W H D` (sp).
    SoftMask(i32, i32, i32),
    /// `gsdv1:esmask`.
    EndSoftMask,
    /// `gsdv1:group LLX LLY URX URY I K` (bp; isolated, knockout as 0/1).
    Group([f64; 4], bool, bool),
    /// `gsdv1:egroup`.
    EndGroup,
    /// `gsdv1:pdf OPS`: content-stream operators.
    Pdf(&'a str),
    /// `gsdv1:shade W H <<dict>>` (sp).
    Shade(i32, i32, Box<Shading>),
    /// `gsdv1:mark NAME`.
    Mark(&'a str),
    /// `color push MODEL VALUES`.
    ColorPush(Color),
    /// `color pop`.
    ColorPop,
    /// Anything else, with the reason: an unsupported feature
    /// (`gsdv1:unsupported WHAT`), a malformed gsdv special, or a special
    /// of another driver.
    Unsupported(String),
}

/// Integers of `text` separated by blanks, exactly `n`.
/// Example: `"1 2 3"`, 3 -> `Some([1, 2, 3])`.
fn ints(text: &str, n: usize) -> Option<Vec<i32>> {
    let v: Vec<i32> = text
        .split_ascii_whitespace()
        .map(|w| w.parse().ok())
        .collect::<Option<_>>()?;
    (v.len() == n).then_some(v)
}

/// Numbers of `text` separated by blanks. Example: `"1.0 .5"` -> `Some([1.0, 0.5])`.
fn floats(text: &str) -> Option<Vec<f64>> {
    text.split_ascii_whitespace()
        .map(|w| object(w).ok()?.number())
        .collect()
}

/// A `gsdv1:` special's kind and argument text, parsed.
/// Example: `("smask", "10 20 0")` -> `Some(SoftMask(10, 20, 0))`.
fn gsdv<'a>(kind: &str, args: &'a str) -> Option<Special<'a>> {
    let bare = args.trim().is_empty();
    Some(match kind {
        "begin" if bare => Special::Begin,
        "end" if bare => Special::End,
        "box" if bare => Special::Box([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        "box" => Special::Box(matrix_of(&floats(args)?)?),
        "ebox" if bare => Special::EndBox,
        "smask" => {
            let v = ints(args, 3)?;
            Special::SoftMask(v[0], v[1], v[2])
        }
        "esmask" if bare => Special::EndSoftMask,
        "group" => {
            let v = floats(args)?;
            let &[llx, lly, urx, ury, i, k] = v.as_slice() else {
                return None;
            };
            let flag = |f: f64| (f == 0.0 || f == 1.0).then_some(f == 1.0);
            Special::Group([llx, lly, urx, ury], flag(i)?, flag(k)?)
        }
        "egroup" if bare => Special::EndGroup,
        "pdf" => Special::Pdf(args),
        "shade" => {
            let mut it = args
                .trim_start()
                .splitn(3, |c: char| c.is_ascii_whitespace());
            let w = it.next()?.parse().ok()?;
            let h = it.next()?.trim().parse().ok()?;
            let d = object(it.next()?).ok()?;
            Special::Shade(w, h, Box::new(shading(&d)?))
        }
        "mark" if !bare => Special::Mark(args.trim()),
        "unsupported" => Special::Unsupported(format!("{PREFIX}unsupported {}", args.trim())),
        _ => return None,
    })
}

/// A dvips color special's color: `rgb R G B`, `cmyk C M Y K`, `gray G`.
/// Example: `"rgb 1 0 0"` -> `Some(Rgb(1.0, 0.0, 0.0))`.
fn color(spec: &str) -> Option<Color> {
    let (model, values) = spec.trim().split_once(' ')?;
    let v = floats(values)?;
    match (model, v.as_slice()) {
        ("rgb", &[r, g, b]) => Some(Color::Rgb(r, g, b)),
        ("cmyk", &[c, m, y, k]) => Some(Color::Cmyk(c, m, y, k)),
        ("gray", &[g]) => Some(Color::Gray(g)),
        _ => None,
    }
}

/// Parses one special's text.
/// Example: `"gsdv1:pdf 0 0 m"` -> `Pdf(" 0 0 m")`; `"ps: 1 0 rlineto"` ->
/// `Unsupported("ps: 1 0 rlineto")`.
pub(crate) fn parse_special(text: &str) -> Special<'_> {
    if let Some(rest) = text.strip_prefix(PREFIX) {
        let kind_end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let (kind, args) = rest.split_at(kind_end);
        return gsdv(kind, args)
            .unwrap_or_else(|| Special::Unsupported(format!("malformed: {}", text.trim())));
    }
    let t = text.trim();
    if t == "color pop" {
        return Special::ColorPop;
    }
    if let Some(c) = t.strip_prefix("color push ").and_then(color) {
        return Special::ColorPush(c);
    }
    Special::Unsupported(t.to_string())
}
