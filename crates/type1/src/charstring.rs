//! Type 1 BuildChar: the charstring interpreter (black book chapter 6
//! "CharStrings Dictionary", chapter 8 "Using Subroutines", Appendix 3
//! "OtherSubrs Programs"; Technical Note #5015 Appendix E for `seac`).
//!
//! Numbers and commands are decoded as §6.2 and §6.3 say and run on the
//! Type 1 BuildChar operand stack (24 entries, §6.1). Commands marked with
//! the stack-bottom symbol in §6.4 take their arguments from the bottom of
//! the stack and clear it; `callsubr`, `return`, `callothersubr`, `pop` and
//! `div` work from the top. Hints (`hstem`, `vstem`, `hstem3`, `vstem3`,
//! `dotsection`) are read and dropped: the outline is the unhinted,
//! device-independent one.
//!
//! `callothersubr` is emulated on a model of the PostScript operand stack:
//! the arguments go onto it reversed (§6.4), OtherSubrs 0-3 act as the
//! Appendix 3 procedures do, any other entry leaves its arguments, so
//! `pop` returns `arg1`, `arg2`, ... (§8 "the results for the pop commands
//! must be taken from the arguments").

use crate::error::Error;
use crate::font::Font;
use crate::outline::{Glyph, Outline, Point, Segment};
use crate::standard_encoding;

/// §6.1: "This stack holds up to 24 numeric entries."
const STACK_LIMIT: usize = 24;
/// §6.4 callsubr: "Subroutine calls may be nested 10 deep."
const CALL_DEPTH: usize = 10;
/// Guard against charstrings whose subroutine calls multiply into
/// endless work (not in the spec; real glyphs run a few thousand steps).
const STEP_LIMIT: u32 = 1 << 20;

/// Runs the charstring `name` of `font` and returns its glyph.
/// Example: cmr10 `one` -> advance 500, its cupped foot drawn by flex.
pub fn interpret(font: &Font, name: &str) -> Result<Glyph, Error> {
    let cs = font.charstrings.get(name).ok_or(Error::NoGlyph)?;
    let mut m = Machine::new(font);
    let end = m.run(cs, Part::Whole)?;
    let advance = m.width.ok_or(Error::Charstring("no hsbw or sbw"))?;
    if let End::Seac {
        asb,
        adx,
        ady,
        bchar,
        achar,
    } = end
    {
        // §6.4 seac: base and accent are looked up by their StandardEncoding names.
        let component = |code: f64| -> Result<&[u8], Error> {
            let code = code_of(code)?;
            font.charstrings
                .get(standard_encoding::name(code))
                .map(Vec::as_slice)
                .ok_or(Error::Charstring("seac component missing"))
        };
        let (base, accent) = (component(bchar)?, component(achar)?);
        let sb = m.sb;
        m.restart(Point::default());
        m.run(base, Part::Base)?;
        // 5015 App. E: adx, ady are "the offset of the left sidebearing
        // points"; the accent's own sidebearing is asb, so its origin is
        // the composite's sidebearing point + (adx - asb, ady).
        m.restart(Point {
            x: sb.x + adx - asb,
            y: sb.y + ady,
        });
        m.run(accent, Part::Accent)?;
    }
    m.outline.finish();
    Ok(Glyph {
        name: name.to_string(),
        advance,
        outline: m.outline,
    })
}

/// Which charstring of a glyph is running.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The glyph's own charstring: its hsbw/sbw sets width and sidebearing.
    Whole,
    /// `seac`'s base character, at the composite's origin.
    Base,
    /// `seac`'s accent, at the offset `seac` gives.
    Accent,
}

/// How a charstring ended.
enum End {
    /// `endchar`.
    EndChar,
    /// `seac asb adx ady bchar achar` (§6.4), the last command of the glyph.
    Seac {
        /// x of the accent's left sidebearing.
        asb: f64,
        /// x offset of the accent's sidebearing point from the composite's.
        adx: f64,
        /// y offset of the accent's sidebearing point.
        ady: f64,
        /// StandardEncoding code of the base character.
        bchar: f64,
        /// StandardEncoding code of the accent.
        achar: f64,
    },
}

/// Type 1 BuildChar state while one glyph is built.
struct Machine<'f> {
    /// The font (Subrs).
    font: &'f Font,
    /// The Type 1 BuildChar operand stack (§6.1).
    stack: Vec<f64>,
    /// Model of the PostScript operand stack between `callothersubr` and `pop`.
    ps: Vec<f64>,
    /// Current point in the glyph's character space.
    point: Point,
    /// Origin of the running part (non-zero only for a `seac` accent).
    origin: Point,
    /// The path built so far.
    outline: Outline,
    /// A subpath is open: path commands extend the last contour.
    open: bool,
    /// Between OtherSubrs 1 and 0: the flex starting point (§8.3).
    flex_start: Option<Point>,
    /// `wx` of the glyph's own hsbw/sbw.
    width: Option<f64>,
    /// Left sidebearing point of the glyph's own hsbw/sbw.
    sb: Point,
    /// Commands and numbers run so far (see [`STEP_LIMIT`]).
    steps: u32,
}

impl<'f> Machine<'f> {
    /// A fresh BuildChar for one glyph of `font`.
    /// Example: `Machine::new(&font).stack.len()` -> 0.
    fn new(font: &'f Font) -> Self {
        Machine {
            font,
            stack: Vec::with_capacity(STACK_LIMIT),
            ps: Vec::new(),
            point: Point::default(),
            origin: Point::default(),
            outline: Outline::default(),
            open: false,
            flex_start: None,
            width: None,
            sb: Point::default(),
            steps: 0,
        }
    }

    /// Resets the stacks and the current point for the next `seac` part,
    /// whose character space starts at `origin`; the path is kept.
    /// Example: `restart(Point { x: 160.0, y: 200.0 })` before the accent.
    fn restart(&mut self, origin: Point) {
        self.stack.clear();
        self.ps.clear();
        self.origin = origin;
        self.point = origin;
        self.open = false;
        self.flex_start = None;
    }

    /// Runs one charstring to `endchar` or `seac`, following `callsubr`
    /// and `return`.
    /// Example: §6.6's "C" -> `End::EndChar`, one contour of 8 lines.
    fn run(&mut self, code: &'f [u8], part: Part) -> Result<End, Error> {
        let mut calls: Vec<(&'f [u8], usize)> = Vec::new();
        let (mut cs, mut pos) = (code, 0usize);
        loop {
            self.steps += 1;
            if self.steps > STEP_LIMIT {
                return Err(Error::Charstring("step limit exceeded"));
            }
            let Some(&v) = cs.get(pos) else {
                return Err(Error::Charstring(
                    "charstring ends without endchar or return",
                ));
            };
            pos += 1;
            // §6.2 number encoding.
            if v >= 32 {
                let n = match v {
                    32..=246 => v as i32 - 139,
                    247..=250 => {
                        let w = *cs.get(pos).ok_or(Error::Charstring("truncated number"))?;
                        pos += 1;
                        (v as i32 - 247) * 256 + w as i32 + 108
                    }
                    251..=254 => {
                        let w = *cs.get(pos).ok_or(Error::Charstring("truncated number"))?;
                        pos += 1;
                        -(v as i32 - 251) * 256 - w as i32 - 108
                    }
                    _ => {
                        let b = cs
                            .get(pos..pos + 4)
                            .ok_or(Error::Charstring("truncated number"))?;
                        pos += 4;
                        i32::from_be_bytes([b[0], b[1], b[2], b[3]])
                    }
                };
                self.push(n as f64)?;
                continue;
            }
            // §6.3 command encoding; 12 escapes to a second byte.
            let op = if v == 12 {
                let w = *cs.get(pos).ok_or(Error::Charstring("truncated escape"))?;
                pos += 1;
                256 + w as u16
            } else {
                v as u16
            };
            match op {
                // hstem (1), vstem (3), dotsection (12 0), vstem3 (12 1), hstem3 (12 2): hints, dropped.
                1 | 3 | 256 | 257 | 258 => self.stack.clear(),
                // vmoveto (4): 0 dy rmoveto.
                4 => {
                    let [dy] = self.args()?;
                    self.rmoveto(0.0, dy);
                }
                // rlineto (5).
                5 => {
                    let [dx, dy] = self.args()?;
                    self.rlineto(dx, dy);
                }
                // hlineto (6): dx 0 rlineto.
                6 => {
                    let [dx] = self.args()?;
                    self.rlineto(dx, 0.0);
                }
                // vlineto (7): 0 dy rlineto.
                7 => {
                    let [dy] = self.args()?;
                    self.rlineto(0.0, dy);
                }
                // rrcurveto (8).
                8 => {
                    let [dx1, dy1, dx2, dy2, dx3, dy3] = self.args()?;
                    self.rrcurveto(dx1, dy1, dx2, dy2, dx3, dy3);
                }
                // closepath (9): closes the subpath; the current point stays.
                9 => {
                    self.stack.clear();
                    self.open = false;
                }
                // callsubr (10): subr# from the top.
                10 => {
                    let n = self.pop()?;
                    if calls.len() >= CALL_DEPTH {
                        return Err(Error::Charstring("subroutines nested too deep"));
                    }
                    let sub = usize::try_from(int_of(n)?)
                        .ok()
                        .and_then(|i| self.font.subrs.get(i))
                        .and_then(|s| s.as_deref())
                        .ok_or(Error::Charstring("callsubr to a missing subroutine"))?;
                    calls.push((cs, pos));
                    (cs, pos) = (sub, 0);
                }
                // return (11).
                11 => {
                    (cs, pos) = calls
                        .pop()
                        .ok_or(Error::Charstring("return outside a subroutine"))?
                }
                // hsbw (13): sidebearing (sbx, 0), width (wx, 0).
                13 => {
                    let [sbx, wx] = self.args()?;
                    self.sidebearing(part, Point { x: sbx, y: 0.0 }, wx);
                }
                // endchar (14).
                14 => return Ok(End::EndChar),
                // rmoveto (21).
                21 => {
                    let [dx, dy] = self.args()?;
                    self.rmoveto(dx, dy);
                }
                // hmoveto (22): dx 0 rmoveto.
                22 => {
                    let [dx] = self.args()?;
                    self.rmoveto(dx, 0.0);
                }
                // vhcurveto (30): 0 dy1 dx2 dy2 dx3 0 rrcurveto.
                30 => {
                    let [dy1, dx2, dy2, dx3] = self.args()?;
                    self.rrcurveto(0.0, dy1, dx2, dy2, dx3, 0.0);
                }
                // hvcurveto (31): dx1 0 dx2 dy2 0 dy3 rrcurveto.
                31 => {
                    let [dx1, dx2, dy2, dy3] = self.args()?;
                    self.rrcurveto(dx1, 0.0, dx2, dy2, 0.0, dy3);
                }
                // seac (12 6): the last command of an accented character.
                262 => {
                    if part != Part::Whole {
                        return Err(Error::Charstring("seac inside a seac component"));
                    }
                    let [asb, adx, ady, bchar, achar] = self.args()?;
                    return Ok(End::Seac {
                        asb,
                        adx,
                        ady,
                        bchar,
                        achar,
                    });
                }
                // sbw (12 7): sidebearing (sbx, sby), width (wx, wy).
                263 => {
                    let [sbx, sby, wx, _wy] = self.args()?;
                    self.sidebearing(part, Point { x: sbx, y: sby }, wx);
                }
                // div (12 12): num1 num2 -> num1/num2, from the top.
                268 => {
                    let num2 = self.pop()?;
                    let num1 = self.pop()?;
                    if num2 == 0.0 {
                        return Err(Error::Charstring("div by zero"));
                    }
                    self.push(num1 / num2)?;
                }
                // callothersubr (12 16): arg1 ... argn n othersubr#.
                272 => self.callothersubr()?,
                // pop (12 17): PostScript operand stack -> BuildChar stack.
                273 => {
                    let v = self
                        .ps
                        .pop()
                        .ok_or(Error::Charstring("pop without an OtherSubrs result"))?;
                    self.push(v)?;
                }
                // setcurrentpoint (12 33): absolute coordinates of the running part.
                289 => {
                    let [x, y] = self.args()?;
                    self.point = Point {
                        x: self.origin.x + x,
                        y: self.origin.y + y,
                    };
                }
                _ => return Err(Error::Charstring("reserved command")),
            }
        }
    }

    /// hsbw/sbw (§6.4): sets the current point to the sidebearing point;
    /// the glyph's own charstring also fixes width and sidebearing, a
    /// `seac` part's width is ignored (it must equal the composite's).
    /// Example: `50 800 hsbw` -> point (50, 0), width 800.
    fn sidebearing(&mut self, part: Part, sb: Point, wx: f64) {
        self.point = Point {
            x: self.origin.x + sb.x,
            y: self.origin.y + sb.y,
        };
        if part == Part::Whole {
            self.width = Some(wx);
            self.sb = sb;
        }
    }

    /// rmoveto (§6.4). Between OtherSubrs 1 and 0 the move only updates
    /// the current point: Appendix 3's OtherSubrs 1 and 2 run it on a
    /// path that `gsave`/`grestore` discard (§8.3).
    /// Example: `0 0 rmoveto` after `50 800 hsbw` -> a contour starting at (50, 0).
    fn rmoveto(&mut self, dx: f64, dy: f64) {
        self.point = Point {
            x: self.point.x + dx,
            y: self.point.y + dy,
        };
        if self.flex_start.is_none() {
            self.outline.move_to(self.point);
            self.open = true;
        }
    }

    /// rlineto (§6.4).
    /// Example: `700 hlineto` from (50, 0) -> line to (750, 0).
    fn rlineto(&mut self, dx: f64, dy: f64) {
        self.begin_segment();
        self.point = Point {
            x: self.point.x + dx,
            y: self.point.y + dy,
        };
        self.outline.push(Segment::Line(self.point));
    }

    /// rrcurveto (§6.4): each pair is relative to the previous point.
    /// Example: `15 0 10 10 25 0` from (100, -10) -> curve (115,-10) (125,0) (150,0).
    fn rrcurveto(&mut self, dx1: f64, dy1: f64, dx2: f64, dy2: f64, dx3: f64, dy3: f64) {
        self.begin_segment();
        let c1 = Point {
            x: self.point.x + dx1,
            y: self.point.y + dy1,
        };
        let c2 = Point {
            x: c1.x + dx2,
            y: c1.y + dy2,
        };
        self.point = Point {
            x: c2.x + dx3,
            y: c2.y + dy3,
        };
        self.outline.push(Segment::Cubic(c1, c2, self.point));
    }

    /// Opens a subpath at the current point when none is open (path
    /// commands after `closepath` without `rmoveto`).
    /// Example: `closepath 10 hlineto` -> a new contour from the old current point.
    fn begin_segment(&mut self) {
        if !self.open {
            self.outline.move_to(self.point);
            self.open = true;
        }
    }

    /// callothersubr (§6.4, §8): takes othersubr#, n and n arguments from
    /// the top, pushes the arguments reversed (`arg1` on top) onto the
    /// PostScript stack model and runs the entry as Appendix 3 defines it.
    /// Example: `subr# 1 3 callothersubr` -> PostScript stack `[subr#]`.
    fn callothersubr(&mut self) -> Result<(), Error> {
        let which = int_of(self.pop()?)?;
        let n = usize::try_from(int_of(self.pop()?)?)
            .map_err(|_| Error::Charstring("negative OtherSubrs argument count"))?;
        if n > self.stack.len() {
            return Err(Error::Charstring("callothersubr stack underflow"));
        }
        let args = self.stack.split_off(self.stack.len() - n);
        self.ps.extend(args.iter().rev());
        match which {
            // OtherSubrs 0, end of flex: `3 0 callothersubr` from Subrs 0.
            0 => self.flex_end(n),
            // OtherSubrs 1, start of flex: `gsave currentpoint newpath moveto`.
            1 => {
                self.flex_start = Some(self.point);
                Ok(())
            }
            // OtherSubrs 2, flex point: `currentpoint grestore gsave currentpoint newpath moveto`
            // leaves the current point on the PostScript stack.
            2 => {
                if self.flex_start.is_none() {
                    return Err(Error::Charstring("flex point outside flex"));
                }
                self.ps.push(self.point.x - self.origin.x);
                self.ps.push(self.point.y - self.origin.y);
                Ok(())
            }
            // OtherSubrs 3, hint replacement: an interpreter that can change
            // hints leaves subr# (arg1) on the stack (§8.1); `pop callsubr`
            // then runs the hint subroutine, whose hints are dropped.
            // Every other entry leaves its arguments for `pop` (§8).
            _ => Ok(()),
        }
    }

    /// OtherSubrs 0 (Appendix 3, FlxProc): consumes `dmin epX epY` and the
    /// 7 points OtherSubrs 2 collected (reference point, then curve 3 and
    /// curve 4 of the procedure), restores the flex starting point and
    /// draws `c3 c4` as two curves, or a line to the end point when the
    /// joining point shares x or y with it (`x2 x5 eq y2 y5 eq or`).
    /// The device-dependent branch (flex height below dmin pixels, joining
    /// point snapped to the pixel grid) vanishes without hinting. Leaves
    /// `epY epX` for Subrs 0's `pop pop setcurrentpoint`.
    /// Example: §8.3's example -> curves (115,-10) (125,0) (150,0) and (175,0) (185,-10) (200,-10).
    fn flex_end(&mut self, n: usize) -> Result<(), Error> {
        let start = self
            .flex_start
            .take()
            .ok_or(Error::Charstring("flex end without flex start"))?;
        if n != 3 || self.ps.len() < 3 + 14 {
            return Err(Error::Charstring("malformed flex"));
        }
        // `/dmin exch abs 100 div def /epX exdef /epY exdef`.
        let _dmin = self.ps.pop();
        let ep_x = self.ps.pop().unwrap_or_default();
        let ep_y = self.ps.pop().unwrap_or_default();
        // `/c4y2 exdef ... /c1x2 exdef`: 14 numbers, the reference point first.
        let c = self.ps.split_off(self.ps.len() - 14);
        let o = self.origin;
        let p = |i: usize| Point {
            x: o.x + c[2 * i],
            y: o.y + c[2 * i + 1],
        };
        let (x0, x1, x2, x3, x4, x5) = (p(1), p(2), p(3), p(4), p(5), p(6));
        // `grestore`: back to the path and current point before the flex.
        self.point = start;
        self.begin_segment();
        if x2.x == x5.x || x2.y == x5.y {
            self.outline.push(Segment::Line(x5));
        } else {
            self.outline.push(Segment::Cubic(x0, x1, x2));
            self.outline.push(Segment::Cubic(x3, x4, x5));
        }
        self.point = x5;
        self.ps.push(ep_y);
        self.ps.push(ep_x);
        Ok(())
    }

    /// Pushes a number onto the BuildChar stack.
    /// Example: `push(50.0)` on an empty stack -> `[50]`.
    fn push(&mut self, v: f64) -> Result<(), Error> {
        if self.stack.len() >= STACK_LIMIT {
            return Err(Error::Charstring("operand stack overflow"));
        }
        self.stack.push(v);
        Ok(())
    }

    /// Pops the top of the BuildChar stack.
    /// Example: `[1, 2]` -> 2, leaving `[1]`.
    fn pop(&mut self) -> Result<f64, Error> {
        self.stack
            .pop()
            .ok_or(Error::Charstring("operand stack underflow"))
    }

    /// The `N` bottom-most entries for a stack-clearing command; clears the stack.
    /// Example: `[50, 800]` with `N = 2` -> `[50, 800]`, stack empty.
    fn args<const N: usize>(&mut self) -> Result<[f64; N], Error> {
        if self.stack.len() < N {
            return Err(Error::Charstring("operand stack underflow"));
        }
        let mut out = [0.0; N];
        out.copy_from_slice(&self.stack[..N]);
        self.stack.clear();
        Ok(out)
    }
}

/// An operand that must be an integer (subroutine numbers, counts).
/// Example: `int_of(3.0)` -> `Ok(3)`; `int_of(2.5)` -> error.
fn int_of(v: f64) -> Result<i64, Error> {
    if v.fract() != 0.0 || v.abs() > i32::MAX as f64 {
        return Err(Error::Charstring("integer operand expected"));
    }
    Ok(v as i64)
}

/// A `seac` character code: an integer 0-255.
/// Example: `code_of(65.0)` -> `Ok(65)`.
fn code_of(v: f64) -> Result<u8, Error> {
    u8::try_from(int_of(v)?).map_err(|_| Error::Charstring("seac code out of range"))
}
