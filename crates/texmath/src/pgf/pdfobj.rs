//! PDF objects and content-stream tokens (PDF 32000-1:2008 §7.2, §7.3,
//! §7.8.2) as the gsdv driver's specials write them: numbers, names,
//! literal strings, arrays, dictionaries and operators.

use std::fmt;

/// A PDF object (§7.3). Streams do not occur: the driver writes a
/// stream's data as a string under the dictionary key `/Stream`.
#[derive(Clone, PartialEq, Debug)]
pub enum Object {
    /// `true` or `false`.
    Bool(bool),
    /// An integer or real number.
    Number(f64),
    /// A name without its slash: `/DeviceRGB` -> `"DeviceRGB"`.
    Name(String),
    /// A literal or hexadecimal string, escapes resolved.
    Str(String),
    /// `[ … ]`.
    Array(Vec<Object>),
    /// `<< … >>`, keys without their slash, in written order.
    Dict(Vec<(String, Object)>),
    /// `null`.
    Null,
}

/// One token of a content stream (§7.8.2): an operand or an operator.
#[derive(Clone, PartialEq, Debug)]
pub enum Token {
    /// An operand.
    Operand(Object),
    /// An operator keyword, e.g. `re`, `f*`, `cm`.
    Operator(String),
}

impl Object {
    /// The value of a dictionary key. Example: `<</CA 0.5>>`, `"CA"` -> `Some(Number(0.5))`.
    pub fn get(&self, key: &str) -> Option<&Object> {
        match self {
            Object::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The number, if this is one. Example: `Number(2.0)` -> `Some(2.0)`.
    pub fn number(&self) -> Option<f64> {
        match self {
            Object::Number(n) => Some(*n),
            _ => None,
        }
    }

    /// An array of numbers. Example: `[0 1]` -> `Some(vec![0.0, 1.0])`.
    pub fn numbers(&self) -> Option<Vec<f64>> {
        match self {
            Object::Array(a) => a.iter().map(Object::number).collect(),
            _ => None,
        }
    }
}

/// `true` for PDF white-space characters (§7.2.2). Example: `b'\n'` -> `true`.
fn is_white(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'\0')
}

/// `true` for PDF delimiters (§7.2.2). Example: `b'['` -> `true`.
fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// A cursor over a special's text.
struct Lexer<'a> {
    /// The text's bytes.
    s: &'a [u8],
    /// The next byte's index.
    i: usize,
}

/// A lexical item: a token, or the start or end of an array or dictionary.
enum Lex {
    /// A complete object or an operator.
    Tok(Token),
    /// `[`.
    ArrayStart,
    /// `]`.
    ArrayEnd,
    /// `<<`.
    DictStart,
    /// `>>`.
    DictEnd,
}

impl Lexer<'_> {
    /// Skips white space and comments; `true` when bytes remain.
    /// Example: `"  % c\n q"` -> stops at `q`.
    fn skip(&mut self) -> bool {
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if is_white(c) {
                self.i += 1;
            } else if c == b'%' {
                while self.i < self.s.len() && !matches!(self.s[self.i], b'\n' | b'\r') {
                    self.i += 1;
                }
            } else {
                return true;
            }
        }
        false
    }

    /// The run of regular characters from the cursor. Example: `"re 0"` -> `"re"`.
    fn regular(&mut self) -> &str {
        let start = self.i;
        while self.i < self.s.len() && !is_white(self.s[self.i]) && !is_delim(self.s[self.i]) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).unwrap_or("")
    }

    /// A literal string after its `(` (§7.3.4.2): balanced parentheses,
    /// backslash escapes. Example: `"a\\)b)"` -> `"a)b"`.
    fn literal_string(&mut self) -> Result<String, String> {
        let mut out = Vec::new();
        let mut depth = 1;
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            match c {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(String::from_utf8_lossy(&out).into_owned());
                    }
                }
                b'\\' if self.i < self.s.len() => {
                    let e = self.s[self.i];
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 {
                                match self.s.get(self.i) {
                                    Some(&d @ b'0'..=b'7') => {
                                        v = v * 8 + (d - b'0') as u32;
                                        self.i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(v as u8);
                        }
                        b'\r' | b'\n' => {
                            if e == b'\r' && self.s.get(self.i) == Some(&b'\n') {
                                self.i += 1;
                            }
                        }
                        _ => out.push(e),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(c);
        }
        Err("unterminated string".to_string())
    }

    /// A hexadecimal string after its `<` (§7.3.4.3). Example: `"4142>"` -> `"AB"`.
    fn hex_string(&mut self) -> Result<String, String> {
        let mut digits = Vec::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            self.i += 1;
            if c == b'>' {
                if digits.len() % 2 == 1 {
                    digits.push(0);
                }
                let bytes: Vec<u8> = digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect();
                return Ok(String::from_utf8_lossy(&bytes).into_owned());
            }
            if let Some(d) = (c as char).to_digit(16) {
                digits.push(d as u8);
            } else if !is_white(c) {
                return Err(format!("bad hex digit {:?}", c as char));
            }
        }
        Err("unterminated hex string".to_string())
    }

    /// The next lexical item, `None` at the end.
    /// Example: `"<</CA 1>>"` -> `DictStart`, then `/CA`, `1`, `DictEnd`.
    fn next(&mut self) -> Result<Option<Lex>, String> {
        if !self.skip() {
            return Ok(None);
        }
        let c = self.s[self.i];
        let two = self.s.get(self.i + 1).copied();
        let lex = match c {
            b'[' => {
                self.i += 1;
                Lex::ArrayStart
            }
            b']' => {
                self.i += 1;
                Lex::ArrayEnd
            }
            b'<' if two == Some(b'<') => {
                self.i += 2;
                Lex::DictStart
            }
            b'>' if two == Some(b'>') => {
                self.i += 2;
                Lex::DictEnd
            }
            b'<' => {
                self.i += 1;
                Lex::Tok(Token::Operand(Object::Str(self.hex_string()?)))
            }
            b'(' => {
                self.i += 1;
                Lex::Tok(Token::Operand(Object::Str(self.literal_string()?)))
            }
            b'/' => {
                self.i += 1;
                Lex::Tok(Token::Operand(Object::Name(name_of(self.regular()))))
            }
            b')' | b'>' | b'{' | b'}' => return Err(format!("unexpected {:?}", c as char)),
            _ => {
                let word = self.regular();
                Lex::Tok(match word {
                    "true" => Token::Operand(Object::Bool(true)),
                    "false" => Token::Operand(Object::Bool(false)),
                    "null" => Token::Operand(Object::Null),
                    _ => match number_of(word) {
                        Some(n) => Token::Operand(Object::Number(n)),
                        None => Token::Operator(word.to_string()),
                    },
                })
            }
        };
        Ok(Some(lex))
    }

    /// The object that `first` starts (arrays and dictionaries read to
    /// their end). Example: `ArrayStart` of `"[1 2]"` -> `Array([1, 2])`.
    fn object(&mut self, first: Lex) -> Result<Object, String> {
        match first {
            Lex::Tok(Token::Operand(o)) => Ok(o),
            Lex::Tok(Token::Operator(op)) => Err(format!("operator {op} inside an object")),
            Lex::ArrayStart => {
                let mut items = Vec::new();
                loop {
                    match self.next()? {
                        Some(Lex::ArrayEnd) => return Ok(Object::Array(items)),
                        Some(l) => items.push(self.object(l)?),
                        None => return Err("unterminated array".to_string()),
                    }
                }
            }
            Lex::DictStart => {
                let mut entries = Vec::new();
                loop {
                    let key = match self.next()? {
                        Some(Lex::DictEnd) => return Ok(Object::Dict(entries)),
                        Some(Lex::Tok(Token::Operand(Object::Name(k)))) => k,
                        Some(_) => return Err("dictionary key is not a name".to_string()),
                        None => return Err("unterminated dictionary".to_string()),
                    };
                    match self.next()? {
                        Some(Lex::DictEnd) | None => {
                            return Err(format!("no value for /{key}"));
                        }
                        Some(l) => entries.push((key, self.object(l)?)),
                    }
                }
            }
            Lex::ArrayEnd => Err("unexpected ]".to_string()),
            Lex::DictEnd => Err("unexpected >>".to_string()),
        }
    }
}

/// A name's characters with `#xx` escapes resolved (§7.3.5).
/// Example: `"A#20B"` -> `"A B"`.
fn name_of(raw: &str) -> String {
    let b = raw.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'#' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(v) = hex {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A PDF number (§7.3.3): optional sign, digits with at most one point.
/// Example: `".5"` -> `Some(0.5)`; `"re"` -> `None`.
fn number_of(word: &str) -> Option<f64> {
    let body = word.strip_prefix(['+', '-']).unwrap_or(word);
    let digits = body.bytes().filter(u8::is_ascii_digit).count();
    let points = body.bytes().filter(|&c| c == b'.').count();
    if digits == 0 || points > 1 || digits + points != body.len() {
        return None;
    }
    let v: f64 = if body.starts_with('.') {
        format!("0{body}").parse().ok()?
    } else {
        body.trim_end_matches('.').parse().ok()?
    };
    Some(if word.starts_with('-') { -v } else { v })
}

/// The tokens of a content stream (§7.8.2). Example: `"0 0 m <</CA .5>> gs"`
/// -> `[0, 0, m, <</CA 0.5>>, gs]`.
pub fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut lx = Lexer {
        s: text.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    while let Some(l) = lx.next()? {
        out.push(match l {
            Lex::Tok(t) => t,
            other => Token::Operand(lx.object(other)?),
        });
    }
    Ok(out)
}

/// The single object of `text`. Example: `"<</A 1>>"` -> `Dict([("A", 1)])`.
pub fn object(text: &str) -> Result<Object, String> {
    let mut t = tokens(text)?;
    match (t.pop(), t.is_empty()) {
        (Some(Token::Operand(o)), true) => Ok(o),
        _ => Err(format!("not one object: {text}")),
    }
}

impl fmt::Display for Object {
    /// PDF syntax that [`object`] reads back as the same object.
    /// Example: `Dict([("CA", Number(0.5))])` -> `<</CA 0.5>>`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Object::Bool(b) => write!(f, "{b}"),
            Object::Number(n) => write!(f, "{n}"),
            Object::Name(n) => write!(f, "/{n}"),
            Object::Str(s) => {
                f.write_str("(")?;
                for c in s.chars() {
                    if matches!(c, '(' | ')' | '\\') {
                        f.write_str("\\")?;
                    }
                    write!(f, "{c}")?;
                }
                f.write_str(")")
            }
            Object::Array(a) => {
                f.write_str("[")?;
                for (k, o) in a.iter().enumerate() {
                    if k > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{o}")?;
                }
                f.write_str("]")
            }
            Object::Dict(d) => {
                f.write_str("<<")?;
                for (k, v) in d {
                    write!(f, "/{k} {v} ")?;
                }
                f.write_str(">>")
            }
            Object::Null => f.write_str("null"),
        }
    }
}

impl fmt::Display for Token {
    /// An operand as [`Object`] writes it, an operator as its keyword.
    /// Example: `Operator("re")` -> `re`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Operand(o) => write!(f, "{o}"),
            Token::Operator(op) => f.write_str(op),
        }
    }
}
