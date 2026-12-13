//! A PostScript scanner just large enough for the font and Private
//! dictionaries of a Type 1 font program (PostScript Language Reference
//! Manual §3.2 "Syntax"): numbers (integer, real, radix), names, literal
//! names, strings, hex strings, comments and the delimiters `[ ] { } << >>`.
//! Nothing is executed; the font parser reads the token stream.
//!
//! Binary charstrings follow `RD` (or `-|`) "by exactly one blank character"
//! (black book §2.4), so the scanner consumes exactly one white-space byte
//! after a name or number, as the PostScript scanner does, and
//! [`Lexer::binary`] then takes the next `n` bytes as they are.

use crate::error::Error;

/// One token of the font program text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Token<'a> {
    /// An integer, e.g. `256` or `8#377`.
    Int(i64),
    /// A real, e.g. `0.001` or `1e-3`; integers too large for `i64` too.
    Real(f64),
    /// An executable name, e.g. `dup`, `RD`, `-|`.
    Name(&'a [u8]),
    /// A literal name without its `/`, e.g. `CharStrings`.
    Literal(&'a [u8]),
    /// A string's bytes between `(` and `)`, escapes left as they are.
    Str(&'a [u8]),
    /// A hex string's bytes between `<` and `>`, undecoded.
    HexStr(&'a [u8]),
    /// `[`
    ArrayOpen,
    /// `]`
    ArrayClose,
    /// `{`
    ProcOpen,
    /// `}`
    ProcClose,
    /// `<<`
    DictOpen,
    /// `>>`
    DictClose,
}

/// Scanner over a font program text.
pub struct Lexer<'a> {
    /// The text.
    data: &'a [u8],
    /// Next unread byte.
    pos: usize,
    /// A token read by [`Lexer::peek`] and not yet returned by [`Lexer::token`].
    peeked: Option<Token<'a>>,
}

impl<'a> Lexer<'a> {
    /// A scanner at the start of `data`.
    /// Example: `Lexer::new(b"/FontName /CMR10 def")`.
    pub fn new(data: &'a [u8]) -> Self {
        Lexer {
            data,
            pos: 0,
            peeked: None,
        }
    }

    /// Byte offset of the next unread byte (after a peeked token).
    /// Example: after `token()` on `b"eexec\r..."` -> 6.
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// The next token, `None` at the end of the text.
    /// Example: `b"dup 0 /Gamma put"` -> `Name(dup)`, `Int(0)`, `Literal(Gamma)`, `Name(put)`, `None`.
    pub fn token(&mut self) -> Result<Option<Token<'a>>, Error> {
        if let Some(t) = self.peeked.take() {
            return Ok(Some(t));
        }
        self.scan()
    }

    /// The next token without consuming it.
    /// Example: `peek()` then `token()` on `b"ND"` -> `Name(ND)` both times.
    pub fn peek(&mut self) -> Result<Option<Token<'a>>, Error> {
        if self.peeked.is_none() {
            self.peeked = self.scan()?;
        }
        Ok(self.peeked)
    }

    /// The `n` bytes right after the blank that ended the last token, as
    /// `readstring` reads them after `RD` (black book §2.4).
    /// Example: `b"5 RD abcde ND"`: after `Int(5)`, `Name(RD)` -> `b"abcde"`.
    pub fn binary(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if self.peeked.is_some() {
            return Err(Error::Syntax("binary data after a peeked token"));
        }
        let end = self
            .pos
            .checked_add(n)
            .ok_or(Error::Syntax("binary length overflows"))?;
        let bytes = self
            .data
            .get(self.pos..end)
            .ok_or(Error::Syntax("truncated binary data"))?;
        self.pos = end;
        Ok(bytes)
    }

    /// PLRM §3.2: skips white space and comments, then reads one token.
    /// Example: `b"  % note\n[1 2]"` -> `ArrayOpen`.
    fn scan(&mut self) -> Result<Option<Token<'a>>, Error> {
        loop {
            let Some(&b) = self.data.get(self.pos) else {
                return Ok(None);
            };
            if is_white(b) {
                self.pos += 1;
            } else if b == b'%' {
                // A comment runs to the end of the line.
                while let Some(&c) = self.data.get(self.pos) {
                    if c == b'\r' || c == b'\n' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
        let b = self.data[self.pos];
        self.pos += 1;
        let token = match b {
            b'[' => Token::ArrayOpen,
            b']' => Token::ArrayClose,
            b'{' => Token::ProcOpen,
            b'}' => Token::ProcClose,
            b'(' => Token::Str(self.string()?),
            b'<' if self.data.get(self.pos) == Some(&b'<') => {
                self.pos += 1;
                Token::DictOpen
            }
            b'<' => {
                let start = self.pos;
                let len = self.data[start..]
                    .iter()
                    .position(|&c| c == b'>')
                    .ok_or(Error::Syntax("unterminated hex string"))?;
                self.pos = start + len + 1;
                Token::HexStr(&self.data[start..start + len])
            }
            b'>' if self.data.get(self.pos) == Some(&b'>') => {
                self.pos += 1;
                Token::DictClose
            }
            b'>' | b')' => return Err(Error::Syntax("unbalanced delimiter")),
            b'/' => {
                // `//name` (immediately evaluated) is read like `/name`.
                if self.data.get(self.pos) == Some(&b'/') {
                    self.pos += 1;
                }
                Token::Literal(self.regular())
            }
            _ => {
                self.pos -= 1;
                let text = self.regular();
                number(text).unwrap_or(Token::Name(text))
            }
        };
        Ok(Some(token))
    }

    /// Reads regular characters up to a delimiter or white space and
    /// consumes one terminating white-space byte (black book §2.4).
    /// Example: at `b"RD abc"` -> `b"RD"`, position on `a`.
    fn regular(&mut self) -> &'a [u8] {
        let start = self.pos;
        while let Some(&c) = self.data.get(self.pos) {
            if is_white(c) || is_delimiter(c) {
                break;
            }
            self.pos += 1;
        }
        let text = &self.data[start..self.pos];
        if self.data.get(self.pos).is_some_and(|&c| is_white(c)) {
            self.pos += 1;
        }
        text
    }

    /// Reads a `(...)` string after its `(`: balanced parentheses, `\`
    /// escapes the next byte (PLRM §3.2.2).
    /// Example: at `b"a(b)\\)c) x"` -> `b"a(b)\\)c"`.
    fn string(&mut self) -> Result<&'a [u8], Error> {
        let start = self.pos;
        let mut depth = 1usize;
        while let Some(&c) = self.data.get(self.pos) {
            self.pos += 1;
            match c {
                b'\\' => self.pos += 1,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(&self.data[start..self.pos - 1]);
                    }
                }
                _ => {}
            }
        }
        Err(Error::Syntax("unterminated string"))
    }
}

/// PLRM §3.2.2 white space: NUL, tab, LF, FF, CR, space.
/// Example: `is_white(0x0C)` -> `true`.
fn is_white(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

/// PLRM §3.2.2 delimiters: `( ) < > [ ] { } / %`.
/// Example: `is_delimiter(b'{')` -> `true`; `is_delimiter(b'-')` -> `false`.
fn is_delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// PLRM §3.2.4: the number a regular token denotes, if any: a signed
/// integer, `base#digits` (base 2-36) or a real with `.` and/or exponent.
/// Example: `b"-12"` -> `Int(-12)`; `b"16#FF"` -> `Int(255)`; `b".5"` -> `Real(0.5)`; `b"RD"` -> `None`.
fn number(text: &[u8]) -> Option<Token<'static>> {
    let s = std::str::from_utf8(text).ok()?;
    let first = *text.first()?;
    if !(first.is_ascii_digit() || matches!(first, b'+' | b'-' | b'.')) {
        return None;
    }
    if let Some((base, digits)) = s.split_once('#') {
        let base: u32 = base.parse().ok()?;
        if !(2..=36).contains(&base) || digits.is_empty() {
            return None;
        }
        return i64::from_str_radix(digits, base).ok().map(Token::Int);
    }
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
        return Some(match s.parse::<i64>() {
            Ok(v) => Token::Int(v),
            // "an integer that exceeds the implementation limit ... is converted to a real".
            Err(_) => Token::Real(s.parse().ok()?),
        });
    }
    let real_chars = digits
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'));
    if real_chars && digits.bytes().any(|c| c.is_ascii_digit()) {
        return s.parse::<f64>().ok().map(Token::Real);
    }
    None
}

#[cfg(test)]
#[path = "token_test.rs"]
mod tests;
