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
