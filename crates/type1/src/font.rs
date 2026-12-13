//! The font program (black book chapter 2, "Font Program Organization"):
//! the clear text font dictionary (§2.3: FontName, FontMatrix, FontBBox,
//! Encoding) and, after `eexec`, the Private dictionary (§2.4, ch. 5:
//! lenIV, Subrs) and the CharStrings dictionary (ch. 6). The text is read as
//! a token stream (no PostScript is executed); every key is recognised by
//! the shape §2.3 and §2.4 give it:
//!
//! ```text
//! /Encoding 256 array 0 1 255 {1 index exch /.notdef put} for dup 0 /Gamma put ... readonly def
//! /Subrs 43 array dup 0 15 RD ~15 binary bytes~ NP ... ND
//! 2 index /CharStrings 190 dict dup begin /Alpha 186 RD ~186 binary bytes~ ND ... end
//! ```

use std::collections::HashMap;

use crate::charstring;
use crate::eexec;
use crate::error::Error;
use crate::outline::Glyph;
use crate::standard_encoding;
use crate::token::{Lexer, Token};

/// §7.3: lenIV when the Private dictionary has none.
const DEFAULT_LEN_IV: i64 = 4;

/// A parsed Type 1 font.
#[derive(Clone, Debug)]
pub struct Font {
    /// `/FontName`, e.g. `CMR10`; empty if the program has none.
    pub name: String,
    /// `/FontMatrix` `[a b c d tx ty]`, character space to text space.
    pub matrix: [f64; 6],
    /// `/FontBBox` `[llx lly urx ury]` in character space.
    pub bbox: [f64; 4],
    /// `/Encoding`: glyph name of each code, `None` for `.notdef`.
    encoding: Vec<Option<String>>,
    /// Private `/Subrs`, decrypted, lenIV bytes dropped; `None` for holes.
    pub(crate) subrs: Vec<Option<Vec<u8>>>,
    /// `/CharStrings`, decrypted, lenIV bytes dropped.
    pub(crate) charstrings: HashMap<String, Vec<u8>>,
}

impl Font {
    /// Parses a PFB or PFA file.
    /// Example: `Font::parse(&std::fs::read("cmr10.pfb")?)?.name` -> `"CMR10"`.
    pub fn parse(data: &[u8]) -> Result<Font, Error> {
        let program = crate::pfb::program(data)?;
        let private: Vec<u8>;
        let mut st = State::default();
        let mut clear = Lexer::new(&program);
        // §2.3: the clear text ends with `currentfile eexec`.
        if scan(&mut clear, &mut st, b"eexec")? {
            private = eexec::decrypt_eexec(&program[clear.pos()..]);
            // §2.4: `mark currentfile closefile` ends the encrypted part.
            scan(&mut Lexer::new(&private), &mut st, b"closefile")?;
        }
        if st.charstrings.is_empty() {
            return Err(Error::Syntax("no CharStrings"));
        }
        let len_iv = st.len_iv.unwrap_or(DEFAULT_LEN_IV);
        let plain = |cs: &[u8]| -> Vec<u8> {
            // §7.3: n = lenIV random bytes. A negative lenIV (-1) marks
            // unencrypted charstrings, as later Type 1 implementations accept.
            match usize::try_from(len_iv) {
                Ok(n) => eexec::decrypt(cs, eexec::CHARSTRING_KEY, n),
                Err(_) => cs.to_vec(),
            }
        };
        Ok(Font {
            name: st.name.unwrap_or_default(),
            matrix: st.matrix.unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]),
            bbox: st.bbox.unwrap_or([0.0; 4]),
            encoding: st.encoding.unwrap_or_else(|| vec![None; 256]),
            subrs: st.subrs.iter().map(|s| s.map(plain)).collect(),
            charstrings: st
                .charstrings
                .into_iter()
                .map(|(k, v)| (k, plain(v)))
                .collect(),
        })
    }

    /// Glyph name the Encoding gives `code`, `None` for `.notdef`.
    /// Example: cmr10 `encoding(0)` -> `Some("Gamma")`.
    pub fn encoding(&self, code: u8) -> Option<&str> {
        self.encoding[code as usize].as_deref()
    }

    /// The glyph the Encoding maps `code` to.
    /// Example: cmr10 `glyph_by_code(40)` -> the `parenleft` glyph.
    pub fn glyph_by_code(&self, code: u8) -> Option<Glyph> {
        self.glyph_by_name(self.encoding(code)?)
    }

    /// The glyph of a CharStrings name; `None` if absent or malformed.
    /// Example: cmr10 `glyph_by_name("A")` -> advance 750.
    pub fn glyph_by_name(&self, name: &str) -> Option<Glyph> {
        self.glyph(name).ok()
    }

    /// The glyph of a CharStrings name, with the reason when it fails.
    /// Example: `glyph("nosuch")` -> `Err(Error::NoGlyph)`.
    pub fn glyph(&self, name: &str) -> Result<Glyph, Error> {
        charstring::interpret(self, name)
    }

    /// All CharStrings names, in no particular order.
    /// Example: cmr10 -> 132 names including `.notdef`.
    pub fn glyph_names(&self) -> impl Iterator<Item = &str> {
        self.charstrings.keys().map(String::as_str)
    }

    /// The decrypted charstring of a glyph (lenIV bytes dropped).
    /// Example: §6.6's "C" -> `[0xBD, 0xF9, 0xB4, 0x0D, ...]`.
    pub fn charstring(&self, name: &str) -> Option<&[u8]> {
        self.charstrings.get(name).map(Vec::as_slice)
    }
}

/// What the token scan has found so far.
#[derive(Default)]
struct State<'a> {
    /// `/FontName`.
    name: Option<String>,
    /// `/FontMatrix`.
    matrix: Option<[f64; 6]>,
    /// `/FontBBox`.
    bbox: Option<[f64; 4]>,
    /// `/Encoding`, 256 entries.
    encoding: Option<Vec<Option<String>>>,
    /// Private `/lenIV`.
    len_iv: Option<i64>,
    /// Private `/Subrs`, still encrypted.
    subrs: Vec<Option<&'a [u8]>>,
    /// `/CharStrings`, still encrypted.
    charstrings: HashMap<String, &'a [u8]>,
    /// Inside `/CharStrings n dict dup begin` ... `end`.
    in_charstrings: bool,
}

/// Reads tokens into `st` until the executable name `stop` (returns
/// `true`) or the end of the text (`false`).
/// Example: the clear text of cmr10 with stop `eexec` -> `true`, name/matrix/bbox/encoding set.
fn scan<'a>(lx: &mut Lexer<'a>, st: &mut State<'a>, stop: &[u8]) -> Result<bool, Error> {
    while let Some(tok) = lx.token()? {
        match tok {
            Token::Name(n) if n == stop => return Ok(true),
            Token::Name(b"end") if st.in_charstrings => st.in_charstrings = false,
            // §2.4: `/name len RD ~len binary bytes~ ND`.
            Token::Literal(name) if st.in_charstrings => {
                let cs = binary_after_rd(lx)?;
                st.charstrings
                    .insert(String::from_utf8_lossy(name).into_owned(), cs);
            }
            Token::Literal(b"FontName") => {
                if let Some(Token::Literal(n)) = lx.peek()? {
                    st.name = Some(String::from_utf8_lossy(n).into_owned());
                }
            }
            Token::Literal(b"FontMatrix") => st.matrix = Some(numbers(lx)?),
            Token::Literal(b"FontBBox") => st.bbox = Some(numbers(lx)?),
            Token::Literal(b"Encoding") => {
                if let Some(e) = encoding(lx)? {
                    st.encoding = Some(e);
                }
            }
            Token::Literal(b"lenIV") => {
                if let Some(Token::Int(v)) = lx.peek()? {
                    st.len_iv = Some(v);
                }
            }
            Token::Literal(b"Subrs") => {
                if let Some(Token::Int(n)) = lx.peek()? {
                    lx.token()?;
                    st.subrs = subrs(lx, n)?;
                }
            }
            // §2.4: `/CharStrings 190 dict dup begin`; the entries follow.
            Token::Literal(b"CharStrings") => {
                if let Some(Token::Int(_)) = lx.peek()? {
                    st.in_charstrings = true;
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

/// §2.4: after a charstring's or subroutine's index/name, reads `len RD`
/// and the `len` bytes after the single blank. `RD` may have any name
/// (`-|` in some fonts).
/// Example: `b"5 RD abcde ND"` -> `b"abcde"`.
fn binary_after_rd<'a>(lx: &mut Lexer<'a>) -> Result<&'a [u8], Error> {
    let Some(Token::Int(len)) = lx.token()? else {
        return Err(Error::Syntax("charstring length expected"));
    };
    let Some(Token::Name(_)) = lx.token()? else {
        return Err(Error::Syntax("RD expected"));
    };
    let len = usize::try_from(len).map_err(|_| Error::Syntax("negative charstring length"))?;
    lx.binary(len)
}

/// Reads `/Subrs n array` entries `dup i len RD ~bytes~ NP` (§2.4) while
/// the next token is `dup`; `NP`, `|` or `noaccess put` between them are
/// skipped.
/// Example: `b"dup 0 3 RD abc NP ND"` with `n = 1` -> `[Some(b"abc")]`, `ND` left unread.
fn subrs<'a>(lx: &mut Lexer<'a>, n: i64) -> Result<Vec<Option<&'a [u8]>>, Error> {
    let n = usize::try_from(n).map_err(|_| Error::Syntax("negative Subrs count"))?;
    if n > 1 << 16 {
        return Err(Error::Syntax("too many Subrs"));
    }
    let mut out = vec![None; n];
    if let Some(Token::Name(b"array")) = lx.peek()? {
        lx.token()?;
    }
    while let Some(Token::Name(b"dup")) = lx.peek()? {
        lx.token()?;
        let Some(Token::Int(i)) = lx.token()? else {
            return Err(Error::Syntax("Subrs index expected"));
        };
        let slot = usize::try_from(i)
            .ok()
            .and_then(|i| out.get_mut(i))
            .ok_or(Error::Syntax("Subrs index out of range"))?;
        *slot = Some(binary_after_rd(lx)?);
        while let Some(Token::Name(b"NP" | b"|" | b"noaccess" | b"put" | b"readonly")) =
            lx.peek()?
        {
            lx.token()?;
        }
    }
    Ok(out)
}

/// Reads `[n1 ... nN]` or `{n1 ... nN}` (FontMatrix, FontBBox; §2.3).
/// Example: `b"[0.001 0 0 0.001 0 0 ]"` -> `[0.001, 0.0, 0.0, 0.001, 0.0, 0.0]`.
fn numbers<const N: usize>(lx: &mut Lexer<'_>) -> Result<[f64; N], Error> {
    match lx.token()? {
        Some(Token::ArrayOpen | Token::ProcOpen) => {}
        _ => return Err(Error::Syntax("number array expected")),
    }
    let mut out = [0.0; N];
    let mut k = 0;
    loop {
        match lx.token()? {
            Some(Token::ArrayClose | Token::ProcClose) if k == N => return Ok(out),
            Some(Token::Int(v)) if k < N => out[k] = v as f64,
            Some(Token::Real(v)) if k < N => out[k] = v,
            _ => return Err(Error::Syntax("malformed number array")),
        }
        k += 1;
    }
}

/// Reads the value of `/Encoding` (§2.3): `StandardEncoding`, or
/// `256 array` filled by `dup code /name put` up to `def`, or a literal
/// `[/name ...]` array. `None` when the value has another form.
/// Example: `b"256 array dup 65 /A put readonly def"` -> entry 65 = `A`, others `None`.
fn encoding(lx: &mut Lexer<'_>) -> Result<Option<Vec<Option<String>>>, Error> {
    let name = |n: &[u8]| (n != b".notdef").then(|| String::from_utf8_lossy(n).into_owned());
    match lx.peek()? {
        Some(Token::Name(b"StandardEncoding")) => {
            lx.token()?;
            Ok(Some(
                (0..=255u8)
                    .map(|c| name(standard_encoding::name(c).as_bytes()))
                    .collect(),
            ))
        }
        Some(Token::Int(_)) => {
            lx.token()?;
            let mut e = vec![None; 256];
            while let Some(tok) = lx.token()? {
                match tok {
                    Token::Name(b"def") => break,
                    Token::Name(b"dup") => {
                        // `dup code /name put`; other `dup`s are skipped.
                        if let (Some(Token::Int(code)), Some(Token::Literal(n))) =
                            (lx.token()?, lx.token()?)
                            && let Some(slot) =
                                usize::try_from(code).ok().and_then(|c| e.get_mut(c))
                        {
                            *slot = name(n);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Some(e))
        }
        Some(Token::ArrayOpen) => {
            lx.token()?;
            let mut e = Vec::with_capacity(256);
            while let Some(Token::Literal(n)) = lx.token()? {
                e.push(name(n));
            }
            e.resize(256, None);
            Ok(Some(e))
        }
        _ => Ok(None),
    }
}
