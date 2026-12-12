//! [3] Input and output (tex.web §25–§37).
//!
//! Pascal file variables become Rust values: [`AlphaFile`] (text),
//! [`ByteFile`] (`packed file of eight_bits`) and [`WordFile`]
//! (`file of memory_word`). The open/close routines of §27–§28 take the
//! file and `name_of_file` explicitly because a Rust method on `Globals`
//! cannot borrow one global file mutably while reading another global.

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Stdout, Write};

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §25 `alpha_file`: a file that contains textual data.
#[derive(Default)]
pub enum AlphaFile {
    /// Not open.
    #[default]
    Closed,
    /// Opened by `a_open_in`.
    In(BufReader<File>),
    /// Opened by `a_open_out`.
    Out(BufWriter<File>),
    /// §32 `term_in`, opened by `t_open_in`.
    TermIn,
    /// §32 `term_out`, opened by `t_open_out`.
    TermOut(BufWriter<Stdout>),
}

impl AlphaFile {
    /// Reads one text line without its end-of-line; `None` at `eof`.
    /// This is the Pascal `eof`/`eoln`/`get` walk of §31 in one call.
    /// Example: file `"ab\ncd"` -> `Some("ab")`, `Some("cd")`, `None`.
    pub fn read_line(&mut self) -> Option<Vec<u8>> {
        let mut line = Vec::new();
        let n = match self {
            AlphaFile::In(r) => r.read_until(b'\n', &mut line).ok()?,
            AlphaFile::TermIn => std::io::stdin().lock().read_until(b'\n', &mut line).ok()?,
            _ => return None,
        };
        if n == 0 {
            return None;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        Some(line)
    }

    /// Pascal `write(f, ...)` of raw characters. Example: `write(b"x")`.
    pub fn write(&mut self, bytes: &[u8]) {
        let _ = match self {
            AlphaFile::Out(w) => w.write_all(bytes),
            AlphaFile::TermOut(w) => w.write_all(bytes),
            _ => Ok(()),
        };
    }

    /// Pascal `write_ln(f)`: ends the current line.
    pub fn write_ln(&mut self) {
        self.write(b"\n");
    }

    /// §34 `update_terminal` (`break(term_out)`): flush buffered output.
    pub fn flush(&mut self) {
        let _ = match self {
            AlphaFile::Out(w) => w.flush(),
            AlphaFile::TermOut(w) => w.flush(),
            _ => Ok(()),
        };
    }
}

/// §25 `byte_file`: a file that contains binary data, with the Pascal
/// buffer variable `f^` (`cur`) for input.
#[derive(Default)]
pub enum ByteFile {
    /// Not open.
    #[default]
    Closed,
    /// Opened by `b_open_in`; `cur` is `f^`, `eof` is Pascal `eof(f)`.
    In {
        /// The underlying reader.
        r: BufReader<File>,
        /// The buffer variable `f^`.
        cur: u8,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// Opened by `b_open_out`.
    Out(BufWriter<File>),
}

impl ByteFile {
    /// Pascal `get(f)`: advance `f^` to the next byte.
    /// Example: bytes `[1,2]` -> `f^=1`, `get`, `f^=2`.
    pub fn get(&mut self) {
        if let ByteFile::In { r, cur, eof } = self {
            let mut b = [0u8; 1];
            match r.read(&mut b) {
                Ok(1) => *cur = b[0],
                _ => {
                    *cur = 0;
                    *eof = true;
                }
            }
        }
    }
    /// Pascal `f^` for input byte files. Example: first byte -> `cur`.
    pub fn cur(&self) -> i32 {
        match self {
            ByteFile::In { cur, .. } => *cur as i32,
            _ => 0,
        }
    }
    /// Pascal `eof(f)`.
    pub fn eof(&self) -> bool {
        match self {
            ByteFile::In { eof, .. } => *eof,
            _ => true,
        }
    }
    /// Pascal `write(f, bytes)` for output byte files.
    pub fn write(&mut self, bytes: &[u8]) {
        if let ByteFile::Out(w) = self {
            let _ = w.write_all(bytes);
        }
    }
}

/// §113 `word_file`: a file of `memory_word` (the format file).
#[derive(Default)]
pub enum WordFile {
    /// Not open.
    #[default]
    Closed,
    /// Opened by `w_open_in`; `cur` is `f^`.
    In {
        /// The underlying reader.
        r: BufReader<File>,
        /// The buffer variable `f^`.
        cur: MemoryWord,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// Opened by `w_open_out`.
    Out(BufWriter<File>),
}

impl WordFile {
    /// Pascal `get(f)`: advance `f^` to the next word.
    pub fn get(&mut self) {
        if let WordFile::In { r, cur, eof } = self {
            let mut b = [0u8; 8];
            match r.read_exact(&mut b) {
                Ok(()) => *cur = MemoryWord(u64::from_le_bytes(b)),
                Err(_) => {
                    *cur = MemoryWord(0);
                    *eof = true;
                }
            }
        }
    }
    /// Pascal `f^` for the format file.
    pub fn cur(&self) -> MemoryWord {
        match self {
            WordFile::In { cur, .. } => *cur,
            _ => MemoryWord(0),
        }
    }
    /// Pascal `eof(f)`.
    pub fn eof(&self) -> bool {
        match self {
            WordFile::In { eof, .. } => *eof,
            _ => true,
        }
    }
    /// Pascal `f^:=w; put(f)`.
    pub fn put(&mut self, w: MemoryWord) {
        if let WordFile::Out(o) = self {
            let _ = o.write_all(&w.0.to_le_bytes());
        }
    }
}

/// Selects which global `alpha_file` an input routine reads, standing in
/// for a Pascal `var f:alpha_file` argument of `input_ln` (§31).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InFile {
    /// `term_in`.
    TermIn,
    /// `input_file[i]` (`cur_file` is `input_file[index]`).
    Input(i32),
    /// `read_file[i]`.
    Read(i32),
}

/// Converts `name_of_file[1..name_length]` into a path string.
/// Example: `"story.tex"` padded with blanks -> `"story.tex"`.
pub fn file_path(name_of_file: &PArray<u8>, name_length: i32) -> String {
    let bytes: Vec<u8> = (1..=name_length).map(|k| name_of_file[k]).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// §27 `a_open_in`: open a text file for input.
/// Example: existing `"a.tex"` -> `true`, missing file -> `false`.
pub fn a_open_in(f: &mut AlphaFile, path: &str) -> bool {
    match File::open(path) {
        Ok(fl) if fl.metadata().map(|m| m.is_file()).unwrap_or(false) => {
            *f = AlphaFile::In(BufReader::new(fl));
            true
        }
        _ => false,
    }
}

/// §27 `a_open_out`: open a text file for output.
/// Example: writable `"a.log"` -> `true`.
pub fn a_open_out(f: &mut AlphaFile, path: &str) -> bool {
    match File::create(path) {
        Ok(fl) => {
            *f = AlphaFile::Out(BufWriter::new(fl));
            true
        }
        Err(_) => false,
    }
}

/// §27 `b_open_in`: open a binary file for input; `f^` holds byte 0.
/// Example: existing `"trip.tfm"` -> `true`.
pub fn b_open_in(f: &mut ByteFile, path: &str) -> bool {
    match File::open(path) {
        Ok(fl) if fl.metadata().map(|m| m.is_file()).unwrap_or(false) => {
            *f = ByteFile::In {
                r: BufReader::new(fl),
                cur: 0,
                eof: false,
            };
            f.get();
            true
        }
        _ => false,
    }
}

/// §27 `b_open_out`: open a binary file for output.
/// Example: writable `"a.dvi"` -> `true`.
pub fn b_open_out(f: &mut ByteFile, path: &str) -> bool {
    match File::create(path) {
        Ok(fl) => {
            *f = ByteFile::Out(BufWriter::new(fl));
            true
        }
        Err(_) => false,
    }
}

/// §27 `w_open_in`: open a word file for input; `f^` holds word 0.
/// Example: existing `"plain.fmt"` -> `true`.
pub fn w_open_in(f: &mut WordFile, path: &str) -> bool {
    match File::open(path) {
        Ok(fl) if fl.metadata().map(|m| m.is_file()).unwrap_or(false) => {
            *f = WordFile::In {
                r: BufReader::new(fl),
                cur: MemoryWord(0),
                eof: false,
            };
            f.get();
            true
        }
        _ => false,
    }
}

/// §27 `w_open_out`: open a word file for output.
/// Example: writable `"plain.fmt"` -> `true`.
pub fn w_open_out(f: &mut WordFile, path: &str) -> bool {
    match File::create(path) {
        Ok(fl) => {
            *f = WordFile::Out(BufWriter::new(fl));
            true
        }
        Err(_) => false,
    }
}

/// §28 `a_close`: close a text file (flushing output first).
pub fn a_close(f: &mut AlphaFile) {
    f.flush();
    *f = AlphaFile::Closed;
}

/// §28 `b_close`: close a binary file (flushing output first).
pub fn b_close(f: &mut ByteFile) {
    if let ByteFile::Out(w) = f {
        let _ = w.flush();
    }
    *f = ByteFile::Closed;
}

/// §28 `w_close`: close a word file (flushing output first).
pub fn w_close(f: &mut WordFile) {
    if let WordFile::Out(w) = f {
        let _ = w.flush();
    }
    *f = WordFile::Closed;
}

impl Globals {
    /// §31 `input_ln` — `function input_ln(var f:alpha_file;bypass_eoln:boolean):boolean;`
    /// Inputs the next line of `f` into `buffer[first..last)` with trailing
    /// blanks removed, or returns `false` at end of file. `bypass_eoln` is
    /// implicit: `read_line` always consumes the previous end-of-line.
    /// Example: line `"ab  "` -> `buffer[first..last]="ab"`, `true`.
    pub fn input_ln(&mut self, f: InFile, bypass_eoln: bool) -> bool {
        let _ = bypass_eoln;
        let line = match f {
            InFile::TermIn => self.term_in.read_line(),
            InFile::Input(i) => self.input_file[i].read_line(),
            InFile::Read(i) => self.read_file[i].read_line(),
        };
        self.last = self.first; // cf. Matthew 19:30
        let Some(line) = line else {
            return false;
        };
        self.buffer_line(line);
        true
    }

    /// §31 the `while not eoln(f)` loop of `input_ln`: moves one line into
    /// `buffer[first..last)`, removing trailing blanks, with the §35
    /// overflow check. Example: `b"ab "` -> `last=first+2`.
    fn buffer_line(&mut self, line: Vec<u8>) {
        self.last = self.first;
        let mut last_nonblank = self.first;
        for b in line {
            if self.last >= self.max_buf_stack {
                self.max_buf_stack = self.last + 1;
                if self.max_buf_stack == BUF_SIZE {
                    // §35 Report overflow of the input buffer, and abort
                    if self.format_ident == 0 {
                        self.wterm_ln(b"Buffer size exceeded!");
                        std::panic::panic_any(JumpOut(FINAL_END));
                    } else {
                        self.cur_input.loc_field = self.first;
                        self.cur_input.limit_field = self.last - 1;
                        self.overflow("buffer size", BUF_SIZE);
                    }
                }
            }
            self.buffer[self.last] = self.xord[b as i32];
            self.last += 1;
            if self.buffer[self.last - 1] != b' ' as i32 {
                last_nonblank = self.last;
            }
        }
        self.last = last_nonblank;
    }

    /// §37 `init_terminal`: gets the terminal input started. As §37
    /// permits, a command line (`Globals::command_line`) is used as the
    /// first line before prompting with `**`.
    /// Example: `rtex story` -> `buffer[loc..last]="story"`, `true`.
    pub fn init_terminal(&mut self) -> bool {
        self.term_in = AlphaFile::TermIn; // t_open_in
        if let Some(cmd) = self.command_line.take() {
            self.buffer_line(cmd);
            self.cur_input.loc_field = self.first;
            while self.cur_input.loc_field < self.last
                && self.buffer[self.cur_input.loc_field] == b' ' as i32
            {
                self.cur_input.loc_field += 1;
            }
            if self.cur_input.loc_field < self.last {
                return true;
            }
        }
        loop {
            self.wterm(b"**");
            self.update_terminal();
            if !self.input_ln(InFile::TermIn, true) {
                // this shouldn't happen
                self.wterm_cr();
                self.wterm(b"! End of file on the terminal... why?");
                return false;
            }
            self.cur_input.loc_field = self.first;
            while self.cur_input.loc_field < self.last
                && self.buffer[self.cur_input.loc_field] == b' ' as i32
            {
                self.cur_input.loc_field += 1;
            }
            if self.cur_input.loc_field < self.last {
                return true; // return unless the line was all blank
            }
            self.wterm_ln(b"Please type the name of your input file.");
        }
    }
}
