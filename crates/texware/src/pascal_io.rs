//! Pascal file and number-formatting semantics shared by the ports.
//!
//! TeXware is written in standard Pascal; its system-dependent parts are the
//! text files it reads (`reset`, `eof`, `eoln`, `read`, `read_ln`), the
//! binary files it reads and writes (`packed file of 0..255`), and the
//! `write(x:w)` / `write(r:w:d)` formatting of the `output` file. This module
//! gives those operations Unix semantics: lines end at `'\n'`, files are
//! byte streams, and `output` is the process's standard output.

use std::fs;
use std::io::{self, Write};

/// A Pascal `text` file opened for reading (`reset`), held in memory.
/// Example: `TextFile::from_bytes(b"ab\n")`: `eoln()` after two `read_char`s.
#[derive(Debug, Default)]
pub struct TextFile {
    /// The whole file.
    data: Vec<u8>,
    /// Position of the next character `read` would return.
    pos: usize,
}

impl TextFile {
    /// `reset(f)` on the file named `path`.
    /// Example: `TextFile::open("trip.pl")` -> the file positioned at line 1.
    pub fn open(path: &str) -> io::Result<Self> {
        Ok(Self::from_bytes(fs::read(path)?))
    }

    /// A text file whose contents are `data`.
    /// Example: `TextFile::from_bytes(b"x".to_vec()).eof()` -> `false`.
    pub fn from_bytes(data: impl Into<Vec<u8>>) -> Self {
        TextFile {
            data: data.into(),
            pos: 0,
        }
    }

    /// `eof(f)`: no characters remain.
    /// Example: an empty file -> `true`.
    pub fn eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// `eoln(f)`: the next character ends a line (or the file has ended,
    /// so a last line without `'\n'` still ends).
    /// Example: `"a\n"` after reading `a` -> `true`.
    pub fn eoln(&self) -> bool {
        self.eof() || self.data[self.pos] == b'\n'
    }

    /// `read(f, ch)`: the next character; a line end reads as a blank, as
    /// Pascal specifies.
    /// Example: `"ab"` -> `b'a'`, then `b'b'`.
    pub fn read_char(&mut self) -> u8 {
        if self.eoln() {
            if !self.eof() {
                self.pos += 1;
            }
            b' '
        } else {
            let c = self.data[self.pos];
            self.pos += 1;
            c
        }
    }

    /// `read_ln(f)`: skips past the end of the current line.
    /// Example: `"ab\ncd"` at `a` -> positioned at `c`.
    pub fn read_ln(&mut self) {
        while !self.eof() && self.data[self.pos] != b'\n' {
            self.pos += 1;
        }
        if !self.eof() {
            self.pos += 1;
        }
    }
}

/// A Pascal `packed file of 0..255` opened for reading, held in memory,
/// with the `set_pos`/`cur_pos` extensions that DVItype §28 assumes.
/// Example: `ByteFile::from_bytes(vec![247, 2])`: `read()` -> 247, 2.
#[derive(Debug, Default)]
pub struct ByteFile {
    /// The whole file.
    data: Vec<u8>,
    /// Position of the next byte `read` would return.
    pos: usize,
}

impl ByteFile {
    /// `reset(f, name)`; a file that cannot be opened reads as empty, so
    /// `eof(f)` is true at once (the convention of DVItype §23).
    /// Example: `ByteFile::open("missing.tfm").eof()` -> `true`.
    pub fn open(path: &str) -> Self {
        Self::from_bytes(fs::read(path).unwrap_or_default())
    }

    /// A byte file whose contents are `data`.
    /// Example: `ByteFile::from_bytes(vec![]).eof()` -> `true`.
    pub fn from_bytes(data: Vec<u8>) -> Self {
        ByteFile { data, pos: 0 }
    }

    /// `eof(f)`: no bytes remain.
    /// Example: after reading the last byte -> `true`.
    pub fn eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    /// `read(f, b)`: the next byte; reading past the end gives 0 (and stays
    /// at the end) instead of a Pascal run-time error.
    /// Example: `[5]` -> 5, then 0.
    pub fn read(&mut self) -> i32 {
        match self.data.get(self.pos) {
            Some(&b) => {
                self.pos += 1;
                b as i32
            }
            None => 0,
        }
    }

    /// `set_pos(f, n)`: moves to byte `n`, or to the end of the file if `n`
    /// is negative or beyond the end.
    /// Example: `set_pos(-1)` -> at the end, `eof()` true.
    pub fn set_pos(&mut self, n: i32) {
        self.pos = if n < 0 || n as usize > self.data.len() {
            self.data.len()
        } else {
            n as usize
        };
    }

    /// `cur_pos(f)`: the current position (the file length at the end).
    /// Example: after `set_pos(-1)` on 100 bytes -> 100.
    pub fn cur_pos(&self) -> i32 {
        self.pos as i32
    }
}

/// The terminal as a Pascal text file for input (`term_in`), read from
/// standard input one line at a time. Its initial state is an empty line,
/// i.e. `eoln` is true, so the first `read_ln` fetches the first line, as
/// on the Pascal systems DVItype §47 was written for.
/// Example: input `2\n` -> `eoln()`, `read_ln()`, `get()` -> `b'2'`.
#[derive(Debug, Default)]
pub struct TermIn {
    /// The current line, without its line end.
    line: Vec<u8>,
    /// Position of `term_in^` in `line`.
    pos: usize,
}

impl TermIn {
    /// `eoln(term_in)`.
    /// Example: an empty answer line -> `true` at once.
    pub fn eoln(&self) -> bool {
        self.pos >= self.line.len()
    }

    /// `read_ln(term_in)`: moves to the next line of standard input (an
    /// empty line once input has ended).
    /// Example: `read_ln()` with `*\n` pending -> `line = "*"`.
    pub fn read_ln(&mut self) {
        let mut s = Vec::new();
        let _ = io::BufRead::read_until(&mut io::stdin().lock(), b'\n', &mut s);
        if s.last() == Some(&b'\n') {
            s.pop();
        }
        self.line = s;
        self.pos = 0;
    }

    /// `term_in^` followed by `get(term_in)`: the current character, then
    /// advance.
    /// Example: line `7227/100` -> `b'7'`, `b'2'`, ….
    pub fn get(&mut self) -> u8 {
        let c = self.line.get(self.pos).copied().unwrap_or(b' ');
        self.pos += 1;
        c
    }
}

/// Pascal's `output` file: the process's standard output, buffered and
/// flushed at the end of the program (or when dropped).
pub struct Output {
    /// Where `print` goes.
    w: Box<dyn Write>,
}

impl Output {
    /// `output` bound to standard output.
    /// Example: `Output::stdout().print("x")` writes `x`.
    pub fn stdout() -> Self {
        Output {
            w: Box::new(io::BufWriter::new(io::stdout())),
        }
    }

    /// A terminal output file (`term_out`) bound to standard error, so that
    /// prompts stay out of a redirected `output`.
    /// Example: `Output::stderr().print("Option: ")`.
    pub fn stderr() -> Self {
        Output {
            w: Box::new(io::stderr()),
        }
    }

    /// `write(output, s)`.
    /// Example: `print("A")` -> `A`.
    pub fn print(&mut self, s: &str) {
        let _ = self.w.write_all(s.as_bytes());
    }

    /// `write(output, c1, c2, …)` for raw `char`s of an input buffer.
    /// Example: `print_bytes(b"(LIG")` -> `(LIG`.
    pub fn print_bytes(&mut self, b: &[u8]) {
        let _ = self.w.write_all(b);
    }

    /// `write_ln(output, s)`.
    /// Example: `print_ln(".")` -> `.` and a line end.
    pub fn print_ln(&mut self, s: &str) {
        let _ = self.w.write_all(s.as_bytes());
        let _ = self.w.write_all(b"\n");
    }

    /// Flushes `output` (used before reading the terminal and at the end).
    /// Example: `flush()` after `print("Option: ")` shows the prompt.
    pub fn flush(&mut self) {
        let _ = self.w.flush();
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Pascal `write(x:w)` for an integer: right-aligned in at least `w` places.
/// Example: `int(7, 3)` -> `"  7"`; `int(-12, 1)` -> `"-12"`.
pub fn int(x: i64, w: usize) -> String {
    format!("{x:>w$}")
}

/// Pascal `write(r:w:d)` for a real: fixed notation with `d` digits after
/// the point, right-aligned in at least `w` places.
/// Example: `real(72.27, 12, 8)` -> `" 72.27000000"`.
pub fn real(r: f64, w: usize, d: usize) -> String {
    format!("{r:>w$.d$}")
}

/// Pascal `round(r)`: nearest integer, halves away from zero.
/// Example: `round(2.5)` -> `3`; `round(-2.5)` -> `-3`.
pub fn round(r: f64) -> i32 {
    r.round() as i32
}
