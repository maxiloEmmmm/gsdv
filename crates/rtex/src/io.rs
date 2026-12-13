//! [3] Input and output (tex.web §25–§37).
//!
//! Pascal file variables become Rust values: [`AlphaFile`] (text),
//! [`ByteFile`] (`packed file of eight_bits`) and [`WordFile`]
//! (`file of memory_word`). The open routines of §27 and the close
//! routines of §28 belong to the host's file system
//! ([`crate::host::FileSystem`]: a closed in-memory output file becomes
//! one of its files); they take the file explicitly because a Rust method
//! on `Globals` cannot borrow one global file mutably while reading
//! another global.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Stdout, Write};
use std::sync::Arc;

use crate::globals::Globals;
use crate::host::Terminal;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// System-dependent (§27): the bytes of an input file that the host keeps
/// in memory, with the read position. Cloning shares the bytes.
/// Example: `MemIn::new(Arc::from(&b"ab"[..]))` reads `a`, then `b`.
#[derive(Clone, Debug)]
pub struct MemIn {
    /// The whole file (shared, never modified).
    data: Arc<[u8]>,
    /// Index of the next unread byte.
    pos: usize,
}

impl MemIn {
    /// A reader at the start of `data`. Example: `MemIn::new(d)` reads `d[0]` first.
    pub fn new(data: Arc<[u8]>) -> MemIn {
        MemIn { data, pos: 0 }
    }

    /// The next line without its `\n`, or `None` at the end.
    /// Example: `"ab\ncd"` -> `Some("ab")`, `Some("cd")`, `None`.
    fn read_line(&mut self) -> Option<Vec<u8>> {
        if self.pos >= self.data.len() {
            return None;
        }
        let rest = &self.data[self.pos..];
        let n = rest.iter().position(|&b| b == b'\n');
        let line = rest[..n.unwrap_or(rest.len())].to_vec();
        self.pos += n.map_or(rest.len(), |n| n + 1);
        Some(line)
    }

    /// The next byte, or `None` at the end. Example: `"a"` -> `Some(97)`.
    fn read_byte(&mut self) -> Option<u8> {
        let b = self.data.get(self.pos).copied();
        if b.is_some() {
            self.pos += 1;
        }
        b
    }

    /// The next eight bytes, or `None` if fewer remain.
    /// Example: bytes `1,0,0,0,0,0,0,0` -> `Some([1,0,0,0,0,0,0,0])`.
    fn read_word(&mut self) -> Option<[u8; 8]> {
        let w: [u8; 8] = self.data.get(self.pos..self.pos + 8)?.try_into().ok()?;
        self.pos += 8;
        Some(w)
    }

    /// `true` when every byte has been read. Example: `""` -> `true`.
    fn at_end(&self) -> bool {
        self.pos >= self.data.len()
    }
}

/// System-dependent (§27, host layer): an output file that the host
/// keeps in memory ([`crate::host::OutputTarget::Memory`]): its name and
/// the bytes written so far. §28's close routines hand it to the host's
/// file system. Example: `a_open_out` of `"a.log"`, `write(b"x")` -> data `x`.
#[derive(Clone, Debug)]
pub struct MemOut {
    /// The name TeX opened it with (`name_of_file`), e.g. `latex.fmt`.
    pub path: String,
    /// Everything written so far.
    pub data: Vec<u8>,
}

impl MemOut {
    /// An empty output file named `path`. Example: `MemOut::new("a.log")`.
    pub fn new(path: &str) -> MemOut {
        MemOut {
            path: path.to_string(),
            data: Vec::new(),
        }
    }
}

/// §25 `alpha_file`: a file that contains textual data.
///
/// System-dependent (§27, §32, §33): a file is a disk file, an in-memory
/// file of the host ([`crate::host::FileSystem`]) or an output that the
/// host discards; the terminal is stdin/stdout or, for a host
/// ([`Terminal::Host`]), a queue of lines and a buffer.
#[derive(Default)]
pub enum AlphaFile {
    /// Not open.
    #[default]
    Closed,
    /// A disk file opened by `a_open_in`.
    In(BufReader<File>),
    /// An in-memory file opened by `a_open_in`.
    Mem(MemIn),
    /// A disk file opened by `a_open_out`.
    Out(BufWriter<File>),
    /// An in-memory file opened by `a_open_out`.
    MemOut(MemOut),
    /// An output file opened by `a_open_out` whose text is discarded.
    Discard,
    /// §32 `term_in` on stdin, opened by `t_open_in`.
    TermIn,
    /// §32 `term_in` fed by the host: the lines still to be read.
    TermLines(VecDeque<Vec<u8>>),
    /// §32 `term_out` on stdout, opened by `t_open_out`.
    TermOut(BufWriter<Stdout>),
    /// §32 `term_out` collected for the host.
    TermBuffer(Vec<u8>),
}

impl Clone for AlphaFile {
    /// Duplicates a closed, in-memory, discarded or terminal file.
    /// System-dependent: an open disk file (`In`/`Out`) is an operating
    /// system handle that cannot be duplicated, so cloning one panics; a
    /// host that clones `Globals` (snapshots) keeps its files in memory.
    /// Example: `AlphaFile::Mem(m).clone()` reads on from the same position.
    fn clone(&self) -> AlphaFile {
        match self {
            AlphaFile::Closed => AlphaFile::Closed,
            AlphaFile::Mem(m) => AlphaFile::Mem(m.clone()),
            AlphaFile::MemOut(m) => AlphaFile::MemOut(m.clone()),
            AlphaFile::Discard => AlphaFile::Discard,
            AlphaFile::TermIn => AlphaFile::TermIn,
            AlphaFile::TermLines(l) => AlphaFile::TermLines(l.clone()),
            AlphaFile::TermOut(_) => AlphaFile::TermOut(BufWriter::new(std::io::stdout())),
            AlphaFile::TermBuffer(b) => AlphaFile::TermBuffer(b.clone()),
            AlphaFile::In(_) | AlphaFile::Out(_) => {
                panic!("rtex: an open disk file cannot be cloned (keep files in memory)")
            }
        }
    }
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
            AlphaFile::Mem(m) => return m.read_line(),
            AlphaFile::TermLines(l) => return l.pop_front(),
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

    /// Pascal `eof(f)` of an input text file between lines: `true` when
    /// no further line follows. System-dependent: stdin is not known to
    /// be at its end before a read says so.
    /// Example: `"ab"` after its one line was read -> `true`.
    pub fn at_eof(&mut self) -> bool {
        match self {
            AlphaFile::In(r) => r.fill_buf().map(|b| b.is_empty()).unwrap_or(true),
            AlphaFile::Mem(m) => m.at_end(),
            AlphaFile::TermLines(l) => l.is_empty(),
            AlphaFile::TermIn => false,
            _ => true,
        }
    }

    /// Pascal `write(f, ...)` of raw characters. Example: `write(b"x")`.
    pub fn write(&mut self, bytes: &[u8]) {
        let _ = match self {
            AlphaFile::Out(w) => w.write_all(bytes),
            AlphaFile::TermOut(w) => w.write_all(bytes),
            AlphaFile::TermBuffer(b) | AlphaFile::MemOut(MemOut { data: b, .. }) => {
                b.extend_from_slice(bytes);
                Ok(())
            }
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
    /// A disk file opened by `b_open_in`; `cur` is `f^`, `eof` is Pascal `eof(f)`.
    In {
        /// The underlying reader.
        r: BufReader<File>,
        /// The buffer variable `f^`.
        cur: u8,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// An in-memory file opened by `b_open_in`.
    Mem {
        /// The underlying reader.
        r: MemIn,
        /// The buffer variable `f^`.
        cur: u8,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// A disk file opened by `b_open_out`.
    Out(BufWriter<File>),
    /// An in-memory file opened by `b_open_out`.
    MemOut(MemOut),
    /// An output file opened by `b_open_out` whose bytes are discarded.
    Discard,
}

impl Clone for ByteFile {
    /// Duplicates a closed, in-memory or discarded file; an open disk
    /// file cannot be duplicated (see `AlphaFile::clone`).
    /// Example: `ByteFile::Closed.clone()` -> `Closed`.
    fn clone(&self) -> ByteFile {
        match self {
            ByteFile::Closed => ByteFile::Closed,
            ByteFile::Mem { r, cur, eof } => ByteFile::Mem {
                r: r.clone(),
                cur: *cur,
                eof: *eof,
            },
            ByteFile::MemOut(m) => ByteFile::MemOut(m.clone()),
            ByteFile::Discard => ByteFile::Discard,
            ByteFile::In { .. } | ByteFile::Out(_) => {
                panic!("rtex: an open disk file cannot be cloned (keep files in memory)")
            }
        }
    }
}

impl ByteFile {
    /// Pascal `get(f)`: advance `f^` to the next byte.
    /// Example: bytes `[1,2]` -> `f^=1`, `get`, `f^=2`.
    pub fn get(&mut self) {
        let (next, cur, eof) = match self {
            ByteFile::In { r, cur, eof } => {
                let mut b = [0u8; 1];
                (r.read_exact(&mut b).ok().map(|()| b[0]), cur, eof)
            }
            ByteFile::Mem { r, cur, eof } => (r.read_byte(), cur, eof),
            _ => return,
        };
        match next {
            Some(b) => *cur = b,
            None => {
                *cur = 0;
                *eof = true;
            }
        }
    }
    /// Pascal `f^` for input byte files. Example: first byte -> `cur`.
    pub fn cur(&self) -> i32 {
        match self {
            ByteFile::In { cur, .. } | ByteFile::Mem { cur, .. } => *cur as i32,
            _ => 0,
        }
    }
    /// Pascal `eof(f)`.
    pub fn eof(&self) -> bool {
        match self {
            ByteFile::In { eof, .. } | ByteFile::Mem { eof, .. } => *eof,
            _ => true,
        }
    }
    /// Pascal `write(f, bytes)` for output byte files.
    /// Example: `write(&[247, 2])` appends two bytes.
    pub fn write(&mut self, bytes: &[u8]) {
        match self {
            ByteFile::Out(w) => {
                let _ = w.write_all(bytes);
            }
            ByteFile::MemOut(m) => m.data.extend_from_slice(bytes),
            _ => {}
        }
    }
}

/// §113 `word_file`: a file of `memory_word` (the format file).
#[derive(Default)]
pub enum WordFile {
    /// Not open.
    #[default]
    Closed,
    /// A disk file opened by `w_open_in`; `cur` is `f^`.
    In {
        /// The underlying reader.
        r: BufReader<File>,
        /// The buffer variable `f^`.
        cur: MemoryWord,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// An in-memory file opened by `w_open_in`: the format's bytes come
    /// from the host, and §1303 `load_fmt_file` reads them through `f^`.
    Mem {
        /// The underlying reader.
        r: MemIn,
        /// The buffer variable `f^`.
        cur: MemoryWord,
        /// Pascal `eof(f)`.
        eof: bool,
    },
    /// A disk file opened by `w_open_out`.
    Out(BufWriter<File>),
    /// An in-memory file opened by `w_open_out` (a format dumped for the
    /// host).
    MemOut(MemOut),
    /// An output file opened by `w_open_out` whose words are discarded.
    Discard,
}

impl Clone for WordFile {
    /// Duplicates a closed, in-memory or discarded file; an open disk
    /// file cannot be duplicated (see `AlphaFile::clone`).
    /// Example: `WordFile::Closed.clone()` -> `Closed`.
    fn clone(&self) -> WordFile {
        match self {
            WordFile::Closed => WordFile::Closed,
            WordFile::Mem { r, cur, eof } => WordFile::Mem {
                r: r.clone(),
                cur: *cur,
                eof: *eof,
            },
            WordFile::MemOut(m) => WordFile::MemOut(m.clone()),
            WordFile::Discard => WordFile::Discard,
            WordFile::In { .. } | WordFile::Out(_) => {
                panic!("rtex: an open disk file cannot be cloned (keep files in memory)")
            }
        }
    }
}

impl WordFile {
    /// Pascal `get(f)`: advance `f^` to the next word.
    pub fn get(&mut self) {
        let (next, cur, eof) = match self {
            WordFile::In { r, cur, eof } => {
                let mut b = [0u8; 8];
                (r.read_exact(&mut b).ok().map(|()| b), cur, eof)
            }
            WordFile::Mem { r, cur, eof } => (r.read_word(), cur, eof),
            _ => return,
        };
        match next {
            Some(b) => *cur = MemoryWord(u64::from_le_bytes(b)),
            None => {
                *cur = MemoryWord(0);
                *eof = true;
            }
        }
    }
    /// Pascal `f^` for the format file.
    pub fn cur(&self) -> MemoryWord {
        match self {
            WordFile::In { cur, .. } | WordFile::Mem { cur, .. } => *cur,
            _ => MemoryWord(0),
        }
    }
    /// Pascal `eof(f)`.
    pub fn eof(&self) -> bool {
        match self {
            WordFile::In { eof, .. } | WordFile::Mem { eof, .. } => *eof,
            _ => true,
        }
    }
    /// Pascal `f^:=w; put(f)`: eight bytes, little-endian.
    /// Example: `put(MemoryWord(1))` appends `1,0,0,0,0,0,0,0`.
    pub fn put(&mut self, w: MemoryWord) {
        match self {
            WordFile::Out(o) => {
                let _ = o.write_all(&w.0.to_le_bytes());
            }
            WordFile::MemOut(m) => m.data.extend_from_slice(&w.0.to_le_bytes()),
            _ => {}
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

impl Globals {
    /// §33 `t_open_in`: opens the terminal for text input. System-dependent:
    /// stdin, or for [`Terminal::Host`] the host's line queue (lines that
    /// the host queued in `term_in` before stay there).
    /// Example: `Terminal::Stdio` -> `term_in=TermIn`.
    pub fn t_open_in(&mut self) {
        match self.terminal {
            Terminal::Stdio => self.term_in = AlphaFile::TermIn,
            Terminal::Host => {
                if !matches!(self.term_in, AlphaFile::TermLines(_)) {
                    self.term_in = AlphaFile::TermLines(VecDeque::new());
                }
            }
        }
    }

    /// §33 `t_open_out`: opens the terminal for text output. System-dependent:
    /// stdout, or for [`Terminal::Host`] a buffer that the host reads.
    /// Example: `Terminal::Host` -> `term_out=TermBuffer([])`.
    pub fn t_open_out(&mut self) {
        match self.terminal {
            Terminal::Stdio => {
                self.term_out = AlphaFile::TermOut(BufWriter::new(std::io::stdout()))
            }
            Terminal::Host => {
                if !matches!(self.term_out, AlphaFile::TermBuffer(_)) {
                    self.term_out = AlphaFile::TermBuffer(Vec::new());
                }
            }
        }
    }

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
        self.buffer_line(&line);
        true
    }

    /// §31 the `while not eoln(f)` loop of `input_ln`: moves one line into
    /// `buffer[first..last)`, removing trailing blanks, with the §35
    /// overflow check. Example: `b"ab "` -> `last=first+2`.
    pub(crate) fn buffer_line(&mut self, line: &[u8]) {
        self.last = self.first;
        let mut last_nonblank = self.first;
        for &b in line {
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
        self.t_open_in();
        if let Some(cmd) = self.command_line.take() {
            self.buffer_line(&cmd);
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
