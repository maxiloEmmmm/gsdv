//! Content-stream operators (PDF 32000-1 §8.2, table 51) into typed
//! [`Op`]s, with the gsdv driver's inline resources: `gs` takes a
//! parameter dictionary, `cs`/`CS` a color space object, `scn`/`SCN` a
//! pattern dictionary whose cell is the string `/Stream`; shading
//! dictionaries come with `gsdv1:shade`.

use super::model::{ColorSpace, ExtGState, FillRule, Function, Matrix, Op, Pattern, Shading};
use super::pdfobj::{Object, Token, tokens};

/// The operators of `text`. A lexical error gives one
/// [`Op::Unsupported`] with the whole text; an unknown operator or
/// wrong operands give one for that operator.
/// Example: `"0 0 m 1 1 l S"` -> `[MoveTo, LineTo, Stroke]`.
pub fn parse_ops(text: &str) -> Vec<Op> {
    let toks = match tokens(text) {
        Ok(t) => t,
        Err(e) => return vec![Op::Unsupported(format!("{e}: {}", text.trim()))],
    };
    let mut out = Vec::new();
    let mut operands: Vec<Object> = Vec::new();
    for t in toks {
        match t {
            Token::Operand(o) => operands.push(o),
            Token::Operator(name) => {
                let op = operator(&name, &operands).unwrap_or_else(|| {
                    let mut s: Vec<String> = operands.iter().map(|o| o.to_string()).collect();
                    s.push(name.clone());
                    Op::Unsupported(s.join(" "))
                });
                out.push(op);
                operands.clear();
            }
        }
    }
    if !operands.is_empty() {
        let s: Vec<String> = operands.iter().map(|o| o.to_string()).collect();
        out.push(Op::Unsupported(format!(
            "operands without operator: {}",
            s.join(" ")
        )));
    }
    out
}

/// The numbers of `operands` when there are exactly `n`, all numbers.
/// Example: `[1, 2]`, 2 -> `Some([1.0, 2.0])`.
fn nums(operands: &[Object], n: usize) -> Option<Vec<f64>> {
    (operands.len() == n)
        .then(|| operands.iter().map(Object::number).collect())
        .flatten()
}

/// A small integer operand (line cap, line join). Example: `[1]` -> `Some(1)`.
fn small_int(operands: &[Object]) -> Option<u8> {
    let v = nums(operands, 1)?[0];
    (v.fract() == 0.0 && (0.0..=255.0).contains(&v)).then_some(v as u8)
}

/// One operator with its operands, `None` when unknown or malformed.
/// Example: `"re"`, `[0, 0, 2, 3]` -> `Some(Rect { .. })`.
fn operator(name: &str, operands: &[Object]) -> Option<Op> {
    use super::model::Color::{Cmyk, Gray, Rgb};
    let none = operands.is_empty();
    Some(match name {
        "m" | "l" => {
            let v = nums(operands, 2)?;
            if name == "m" {
                Op::MoveTo { x: v[0], y: v[1] }
            } else {
                Op::LineTo { x: v[0], y: v[1] }
            }
        }
        "c" => {
            let v = nums(operands, 6)?;
            Op::CurveTo {
                x1: v[0],
                y1: v[1],
                x2: v[2],
                y2: v[3],
                x3: v[4],
                y3: v[5],
            }
        }
        "v" => {
            let v = nums(operands, 4)?;
            Op::CurveToV {
                x2: v[0],
                y2: v[1],
                x3: v[2],
                y3: v[3],
            }
        }
        "y" => {
            let v = nums(operands, 4)?;
            Op::CurveToY {
                x1: v[0],
                y1: v[1],
                x3: v[2],
                y3: v[3],
            }
        }
        "re" => {
            let v = nums(operands, 4)?;
            Op::Rect {
                x: v[0],
                y: v[1],
                width: v[2],
                height: v[3],
            }
        }
        "h" if none => Op::ClosePath,
        "S" if none => Op::Stroke,
        "s" if none => Op::CloseStroke,
        "f" | "F" if none => Op::Fill(FillRule::NonZero),
        "f*" if none => Op::Fill(FillRule::EvenOdd),
        "B" if none => Op::FillStroke(FillRule::NonZero),
        "B*" if none => Op::FillStroke(FillRule::EvenOdd),
        "b" if none => Op::CloseFillStroke(FillRule::NonZero),
        "b*" if none => Op::CloseFillStroke(FillRule::EvenOdd),
        "n" if none => Op::EndPath,
        "W" if none => Op::Clip(FillRule::NonZero),
        "W*" if none => Op::Clip(FillRule::EvenOdd),
        "q" if none => Op::Save,
        "Q" if none => Op::Restore,
        "cm" => Op::Transform(matrix_of(&nums(operands, 6)?)?),
        "w" => Op::LineWidth(nums(operands, 1)?[0]),
        "J" => Op::LineCap(small_int(operands)?),
        "j" => Op::LineJoin(small_int(operands)?),
        "M" => Op::MiterLimit(nums(operands, 1)?[0]),
        "d" => match operands {
            [a, Object::Number(phase)] => Op::Dash {
                array: a.numbers()?,
                phase: *phase,
            },
            _ => return None,
        },
        "gs" => match operands {
            [d @ Object::Dict(_)] => Op::ExtGState(ext_gstate(d)?),
            _ => return None,
        },
        "g" => Op::FillColor(Gray(nums(operands, 1)?[0])),
        "G" => Op::StrokeColor(Gray(nums(operands, 1)?[0])),
        "rg" | "RG" => {
            let v = nums(operands, 3)?;
            let c = Rgb(v[0], v[1], v[2]);
            if name == "rg" {
                Op::FillColor(c)
            } else {
                Op::StrokeColor(c)
            }
        }
        "k" | "K" => {
            let v = nums(operands, 4)?;
            let c = Cmyk(v[0], v[1], v[2], v[3]);
            if name == "k" {
                Op::FillColor(c)
            } else {
                Op::StrokeColor(c)
            }
        }
        "cs" | "CS" => {
            let [o] = operands else { return None };
            let cs = color_space(o)?;
            if name == "cs" {
                Op::FillColorSpace(cs)
            } else {
                Op::StrokeColorSpace(cs)
            }
        }
        "sc" | "scn" | "SC" | "SCN" => {
            let (pattern, comps) = match operands.split_last() {
                Some((d @ Object::Dict(_), rest)) if name.ends_with(['n', 'N']) => {
                    (Some(Box::new(pattern(d)?)), rest)
                }
                _ => (None, operands),
            };
            let components = comps.iter().map(Object::number).collect::<Option<_>>()?;
            if name.starts_with('s') {
                Op::FillColorN {
                    components,
                    pattern,
                }
            } else {
                Op::StrokeColorN {
                    components,
                    pattern,
                }
            }
        }
        _ => return None,
    })
}

/// A matrix from six numbers. Example: `[1,0,0,1,2,3]` -> `Some([1,0,0,1,2,3])`.
pub(crate) fn matrix_of(v: &[f64]) -> Option<Matrix> {
    v.try_into().ok()
}

/// An inline `gs` dictionary; `None` for entries PGF does not write.
/// Example: `<</CA 0.5>>` -> `ExtGState { stroke_alpha: Some(0.5), .. }`.
fn ext_gstate(d: &Object) -> Option<ExtGState> {
    let Object::Dict(entries) = d else {
        return None;
    };
    let mut g = ExtGState::default();
    for (k, v) in entries {
        match (k.as_str(), v) {
            ("CA", Object::Number(a)) => g.stroke_alpha = Some(*a),
            ("ca", Object::Number(a)) => g.fill_alpha = Some(*a),
            ("BM", Object::Name(m)) => g.blend_mode = Some(m.clone()),
            _ => return None,
        }
    }
    Some(g)
}

/// A color space object. Example: `[/Pattern /DeviceRGB]` ->
/// `Pattern(Some(Rgb))`.
fn color_space(o: &Object) -> Option<ColorSpace> {
    match o {
        Object::Name(n) => match n.as_str() {
            "DeviceGray" => Some(ColorSpace::Gray),
            "DeviceRGB" => Some(ColorSpace::Rgb),
            "DeviceCMYK" => Some(ColorSpace::Cmyk),
            "Pattern" => Some(ColorSpace::Pattern(None)),
            _ => None,
        },
        Object::Array(a) => match a.as_slice() {
            [Object::Name(p), base] if p == "Pattern" => {
                Some(ColorSpace::Pattern(Some(Box::new(color_space(base)?))))
            }
            _ => None,
        },
        _ => None,
    }
}

/// `n` numbers of dictionary entry `key`, or `default` when absent.
/// Example: `/BBox [0 0 3 3]`, 4 -> `Some([0, 0, 3, 3])`.
fn entry_nums(d: &Object, key: &str, n: usize, default: Option<Vec<f64>>) -> Option<Vec<f64>> {
    match d.get(key) {
        Some(v) => v.numbers().filter(|v| v.len() == n),
        None => default,
    }
}

/// A number entry. Example: `/XStep 3`, `"XStep"` -> `Some(3.0)`.
fn entry_num(d: &Object, key: &str) -> Option<f64> {
    d.get(key)?.number()
}

/// A tiling pattern dictionary with its cell as `/Stream (…)`.
/// Example: `<</PatternType 1 /PaintType 2 … /Stream (0 0 m 1 1 l S)>>` -> `Pattern`.
fn pattern(d: &Object) -> Option<Pattern> {
    if entry_num(d, "PatternType")? != 1.0 {
        return None;
    }
    let Some(Object::Str(cell)) = d.get("Stream") else {
        return None;
    };
    Some(Pattern {
        paint_type: entry_num(d, "PaintType")? as u8,
        tiling_type: entry_num(d, "TilingType")? as u8,
        bbox: entry_nums(d, "BBox", 4, None)?.try_into().ok()?,
        x_step: entry_num(d, "XStep")?,
        y_step: entry_num(d, "YStep")?,
        matrix: matrix_of(&entry_nums(
            d,
            "Matrix",
            6,
            Some(vec![1., 0., 0., 1., 0., 0.]),
        )?)?,
        ops: parse_ops(cell),
    })
}

/// A function dictionary of type 2, 3 or 4 (type 4: code in `/Stream`).
/// Example: `<</FunctionType 2 /Domain [0 1] /C0 [0] /C1 [1] /N 1>>` -> `Exponential`.
fn function(d: &Object) -> Option<Function> {
    let domain = d.get("Domain")?.numbers()?;
    Some(match entry_num(d, "FunctionType")? as i64 {
        2 => Function::Exponential {
            c0: entry_nums_any(d, "C0").unwrap_or_else(|| vec![0.0]),
            c1: entry_nums_any(d, "C1").unwrap_or_else(|| vec![1.0]),
            n: entry_num(d, "N")?,
            domain,
        },
        3 => {
            let Some(Object::Array(fs)) = d.get("Functions") else {
                return None;
            };
            Function::Stitching {
                functions: fs.iter().map(function).collect::<Option<_>>()?,
                bounds: d.get("Bounds")?.numbers()?,
                encode: d.get("Encode")?.numbers()?,
                domain,
            }
        }
        4 => {
            let Some(Object::Str(code)) = d.get("Stream") else {
                return None;
            };
            Function::PostScript {
                range: d.get("Range")?.numbers()?,
                code: code.clone(),
                domain,
            }
        }
        _ => return None,
    })
}

/// The numbers of an array entry of any length. Example: `/C0 [1 0 0]` -> `Some([1, 0, 0])`.
fn entry_nums_any(d: &Object, key: &str) -> Option<Vec<f64>> {
    d.get(key)?.numbers()
}

/// `/Extend [a b]`, `[false false]` when absent.
/// Example: `[true false]` -> `Some([true, false])`.
fn extend(d: &Object) -> Option<[bool; 2]> {
    match d.get("Extend") {
        None => Some([false, false]),
        Some(Object::Array(a)) => match a.as_slice() {
            [Object::Bool(a), Object::Bool(b)] => Some([*a, *b]),
            _ => None,
        },
        Some(_) => None,
    }
}

/// A shading dictionary of type 1, 2 or 3 (§8.7.4.5).
/// Example: `<</ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 0 1 0] /Function …>>` -> `Axial`.
pub(crate) fn shading(d: &Object) -> Option<Shading> {
    let color_space = color_space(d.get("ColorSpace")?)?;
    let function = function(d.get("Function")?)?;
    Some(match entry_num(d, "ShadingType")? as i64 {
        1 => Shading::Function {
            domain: entry_nums(d, "Domain", 4, Some(vec![0., 1., 0., 1.]))?
                .try_into()
                .ok()?,
            matrix: matrix_of(&entry_nums(
                d,
                "Matrix",
                6,
                Some(vec![1., 0., 0., 1., 0., 0.]),
            )?)?,
            color_space,
            function,
        },
        2 => Shading::Axial {
            domain: entry_nums(d, "Domain", 2, Some(vec![0., 1.]))?
                .try_into()
                .ok()?,
            coords: entry_nums(d, "Coords", 4, None)?.try_into().ok()?,
            extend: extend(d)?,
            color_space,
            function,
        },
        3 => Shading::Radial {
            domain: entry_nums(d, "Domain", 2, Some(vec![0., 1.]))?
                .try_into()
                .ok()?,
            coords: entry_nums(d, "Coords", 6, None)?.try_into().ok()?,
            extend: extend(d)?,
            color_space,
            function,
        },
        _ => return None,
    })
}
