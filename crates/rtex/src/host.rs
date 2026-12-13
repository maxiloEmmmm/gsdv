//! The host interface: the system-dependent parts of tex.web that a
//! program embedding rtex provides (not a tex.web chapter).
//!
//! - [`FileSystem`]: where §27's `a_open_in`/`b_open_in`/`w_open_in` and
//!   the `*_open_out` routines find and put files — in-memory files of the
//!   host (shared by every engine cloned from one snapshot, plus the
//!   engine's own), an optional directory on disk, and output on disk, in
//!   memory or discarded; §28's close routines hand a closed in-memory
//!   output file to the engine's own files. `\pdffilesize` (pdftex.web
//!   §497) looks files up the same way.
//! - `interrupt_signal` (a `Globals` field): §96's `interrupt` raised by
//!   another thread of the host, as an operating system's interrupt
//!   handler would raise it; `check_interrupt` takes it over.
//! - [`Terminal`]: what §33's `t_open_in`/`t_open_out` connect to.
//! - [`ErrorRecord`]: every error that starts with `print_err` (§73) is
//!   recorded with its message, its help (§79, or `\errhelp`, §1283) and
//!   where TeX was reading (§300–§313), when `Globals::record_errors` is
//!   set; printing is unchanged.
//! - `host_terminal_line`: §360's terminal step with a line from the host,
//!   for a host that drives `main_control` itself in batch mode.
//!
//! The defaults (`FileSystem::default()`, `Terminal::Stdio`, no
//! recording) are tex.web's behavior as the command-line rtex has it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// In-memory files by the name TeX opens them with (`name_of_file`, e.g.
/// `amsmath.sty`, `TeXfonts/cmr10.tfm`, `latex.fmt`).
/// Example: `{"a.tex": b"x"}` makes `\input a` read `x`.
pub type MemFiles = HashMap<String, Arc<[u8]>>;

/// System-dependent: where the `*_open_out` routines of §27 put files.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum OutputTarget {
    /// Files on disk, in [`FileSystem::dir`] (tex.web's behavior).
    #[default]
    Disk,
    /// Every output file opens and its contents are dropped.
    Discard,
    /// Every output file opens in memory; when it is closed (§28) it
    /// becomes [`FileSystem::local`]`[name]` (replacing a file of that
    /// name), where the input routines and the host find it. An INITEX
    /// run dumps its format this way without touching the disk.
    Memory,
}

/// System-dependent (§27): the files TeX can open.
///
/// Input names are looked up in `local`, then `shared`, then `dir` on
/// disk; output goes to `output`. The default is the working directory
/// on disk for both, as tex.web has it.
/// Example: `FileSystem { shared: Arc::new(files), dir: None, output: OutputTarget::Discard, .. }`
/// runs without touching the disk; with `OutputTarget::Memory` its output
/// files end up in `local`.
#[derive(Clone, Debug)]
pub struct FileSystem {
    /// Read-only files shared by every engine cloned from one snapshot.
    pub shared: Arc<MemFiles>,
    /// Files of this engine only, looked up before `shared`; closed
    /// output files land here with [`OutputTarget::Memory`].
    pub local: MemFiles,
    /// Directory for disk input and disk output; `None` disables disk
    /// input. The default is the working directory (`""`).
    pub dir: Option<PathBuf>,
    /// Where output files go.
    pub output: OutputTarget,
}

impl Default for FileSystem {
    /// No memory files, disk input and output in the working directory.
    /// Example: `FileSystem::default().dir -> Some("")`.
    fn default() -> FileSystem {
        FileSystem {
            shared: Arc::new(MemFiles::new()),
            local: MemFiles::new(),
            dir: Some(PathBuf::new()),
            output: OutputTarget::Disk,
        }
    }
}

/// System-dependent (§516, host layer): the key of file `path` among the
/// in-memory files, which lie in the working directory: a leading `./`
/// names the same file, as on disk. latex.ltx probes `./texsys.aux`
/// right after writing `texsys.aux` to find the directory syntax.
/// Example: `"./texsys.aux"` -> `"texsys.aux"`; `"a/b.tex"` -> `"a/b.tex"`.
fn mem_key(mut path: &str) -> &str {
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    path
}

/// Where an input name was found.
enum Found {
    /// An in-memory file.
    Mem(Arc<[u8]>),
    /// A regular file on disk.
    Disk(File),
}

impl FileSystem {
    /// Finds input file `path`: memory first, then disk (a regular file).
    /// Example: `"a.tex"` in `local` -> `Some(Found::Mem(..))`.
    fn find(&self, path: &str) -> Option<Found> {
        let key = mem_key(path);
        if let Some(d) = self.local.get(key).or_else(|| self.shared.get(key)) {
            return Some(Found::Mem(d.clone()));
        }
        let f = File::open(self.dir.as_ref()?.join(path)).ok()?;
        f.metadata().ok()?.is_file().then_some(Found::Disk(f))
    }

    /// The disk path of output file `path`. Example: dir `"out"`, `"a.log"` -> `"out/a.log"`.
    fn out_path(&self, path: &str) -> PathBuf {
        self.dir.clone().unwrap_or_default().join(path)
    }

    /// §27 `a_open_in`: open a text file for input.
    /// Example: existing `"a.tex"` -> `true`, missing file -> `false`.
    pub fn a_open_in(&self, f: &mut AlphaFile, path: &str) -> bool {
        match self.find(path) {
            Some(Found::Mem(d)) => *f = AlphaFile::Mem(MemIn::new(d)),
            Some(Found::Disk(fl)) => *f = AlphaFile::In(BufReader::new(fl)),
            None => return false,
        }
        true
    }

    /// §27 `b_open_in`: open a binary file for input; `f^` holds byte 0.
    /// Example: existing `"TeXfonts/cmr10.tfm"` -> `true`.
    pub fn b_open_in(&self, f: &mut ByteFile, path: &str) -> bool {
        match self.find(path) {
            Some(Found::Mem(d)) => {
                *f = ByteFile::Mem {
                    r: MemIn::new(d),
                    cur: 0,
                    eof: false,
                }
            }
            Some(Found::Disk(fl)) => {
                *f = ByteFile::In {
                    r: BufReader::new(fl),
                    cur: 0,
                    eof: false,
                }
            }
            None => return false,
        }
        f.get();
        true
    }

    /// §27 `w_open_in`: open a word file (a format) for input; `f^` holds
    /// word 0. In memory, the format's bytes are the host's.
    /// Example: existing `"latex.fmt"` -> `true`.
    pub fn w_open_in(&self, f: &mut WordFile, path: &str) -> bool {
        match self.find(path) {
            Some(Found::Mem(d)) => {
                *f = WordFile::Mem {
                    r: MemIn::new(d),
                    cur: MemoryWord(0),
                    eof: false,
                }
            }
            Some(Found::Disk(fl)) => {
                *f = WordFile::In {
                    r: BufReader::new(fl),
                    cur: MemoryWord(0),
                    eof: false,
                }
            }
            None => return false,
        }
        f.get();
        true
    }

    /// §27 `a_open_out`: open a text file for output.
    /// Example: writable `"a.log"` -> `true`; `Discard`/`Memory` -> always `true`.
    pub fn a_open_out(&self, f: &mut AlphaFile, path: &str) -> bool {
        match self.output {
            OutputTarget::Discard => *f = AlphaFile::Discard,
            OutputTarget::Memory => *f = AlphaFile::MemOut(MemOut::new(path)),
            OutputTarget::Disk => match File::create(self.out_path(path)) {
                Ok(fl) => *f = AlphaFile::Out(BufWriter::new(fl)),
                Err(_) => return false,
            },
        }
        true
    }

    /// §27 `b_open_out`: open a binary file for output.
    /// Example: writable `"a.dvi"` -> `true`.
    pub fn b_open_out(&self, f: &mut ByteFile, path: &str) -> bool {
        match self.output {
            OutputTarget::Discard => *f = ByteFile::Discard,
            OutputTarget::Memory => *f = ByteFile::MemOut(MemOut::new(path)),
            OutputTarget::Disk => match File::create(self.out_path(path)) {
                Ok(fl) => *f = ByteFile::Out(BufWriter::new(fl)),
                Err(_) => return false,
            },
        }
        true
    }

    /// §27 `w_open_out`: open a word file for output.
    /// Example: writable `"plain.fmt"` -> `true`.
    pub fn w_open_out(&self, f: &mut WordFile, path: &str) -> bool {
        match self.output {
            OutputTarget::Discard => *f = WordFile::Discard,
            OutputTarget::Memory => *f = WordFile::MemOut(MemOut::new(path)),
            OutputTarget::Disk => match File::create(self.out_path(path)) {
                Ok(fl) => *f = WordFile::Out(BufWriter::new(fl)),
                Err(_) => return false,
            },
        }
        true
    }

    /// Hands a closed in-memory output file to `local` (§28, host layer).
    /// Example: `MemOut { path: "a.log", data: b"x" }` -> `local["a.log"] = "x"`.
    fn keep(&mut self, m: MemOut) {
        self.local
            .insert(mem_key(&m.path).to_string(), Arc::from(m.data));
    }

    /// §28 `a_close`: close a text file (flushing output first); an
    /// in-memory output file becomes `local[name]`.
    /// Example: `a_close(&mut log_file)` -> `log_file` is `Closed`.
    pub fn a_close(&mut self, f: &mut AlphaFile) {
        f.flush();
        if let AlphaFile::MemOut(m) = std::mem::take(f) {
            self.keep(m);
        }
    }

    /// §28 `b_close`: close a binary file (flushing output first); an
    /// in-memory output file becomes `local[name]`.
    /// Example: `b_close(&mut dvi_file)` -> `dvi_file` is `Closed`.
    pub fn b_close(&mut self, f: &mut ByteFile) {
        match std::mem::take(f) {
            ByteFile::Out(mut w) => {
                let _ = w.flush();
            }
            ByteFile::MemOut(m) => self.keep(m),
            _ => {}
        }
    }

    /// §28 `w_close`: close a word file (flushing output first); an
    /// in-memory output file becomes `local[name]`.
    /// Example: after `\dump` to memory, `w_close` -> `local["latex.fmt"]`.
    pub fn w_close(&mut self, f: &mut WordFile) {
        match std::mem::take(f) {
            WordFile::Out(mut w) => {
                let _ = w.flush();
            }
            WordFile::MemOut(m) => self.keep(m),
            _ => {}
        }
    }

    /// pdfTeX's `getfilesize` lookup (pdftex.web §497): the size in bytes
    /// of input file `path`, found as `a_open_in` would find it.
    /// Example: `"latex.ltx"` -> `Some(540518)`.
    pub fn file_size(&self, path: &str) -> Option<u64> {
        match self.find(path)? {
            Found::Mem(d) => Some(d.len() as u64),
            Found::Disk(fl) => fl.metadata().ok().map(|m| m.len()),
        }
    }
}

/// System-dependent (§32–§33): what the terminal is.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Terminal {
    /// stdin and stdout (tex.web's terminal).
    #[default]
    Stdio,
    /// `term_in` reads the lines the host queued in
    /// `AlphaFile::TermLines` (none left: end of file); `term_out`
    /// writes into `AlphaFile::TermBuffer`, which the host may drain.
    Host,
}

/// Which kind of line input an input level reads (§300–§304, §313).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LineSource {
    /// The terminal (`name=0`), including lines inserted after errors.
    Terminal,
    /// `\read n` from the terminal or a file (`name=n+1`, 1..17).
    Read(i32),
    /// An e-TeX pseudo file of `\scantokens` (`name=18` or `19`).
    Pseudo,
    /// A file opened by `\input`, named as TeX opened it.
    File(String),
}

/// Where one line-reading input level was when an error occurred
/// (the data `show_context`, §311–§313, prints as `l.N`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LinePosition {
    /// What the level reads.
    pub source: LineSource,
    /// Line number in that file (`line`, or `line_stack[index+1]` for an
    /// outer file); 0 for the terminal.
    pub line: i32,
    /// Characters of the current line already read: `loc-start`; it is
    /// past `limit-start` once the whole line, end-of-line included, is read.
    pub column: i32,
    /// `limit-start`: where the line's `end_line_char` sits (or its last
    /// character when `\endlinechar` is inactive).
    pub limit: i32,
    /// No further line follows in this file (or `\endinput` was given).
    pub at_eof: bool,
}

/// One error as TeX reported it (§72–§98), for a host.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ErrorRecord {
    /// The message after `! ` up to `error`'s final `.`, with the
    /// characters TeX printed (bytes above 127 as they are; a new-line
    /// character as `\n`). Example: `Undefined control sequence`.
    pub message: String,
    /// The help lines (§79), or the `\errhelp` text (§1283) split at new
    /// lines; empty when the error has none.
    pub help: Vec<String>,
    /// Every line-reading input level, outermost first; the last one is
    /// where TeX was reading.
    pub levels: Vec<LinePosition>,
}

impl Globals {
    /// §73 hook of `print_err`: a recorded error starts; what is printed
    /// until `error` (or `show_context`, or the next `print_err`) is its
    /// message. A message still open is recorded first (without help).
    /// Example: `print_err("Missing number")` opens a capture.
    pub(crate) fn begin_error_record(&mut self) {
        if self.record_errors {
            self.end_error_record(false);
            self.error_capture = Some(Vec::new());
        }
    }

    /// §82 hook of `error` (`with_help`), and of `show_context` and
    /// `print_err` (no help): closes an open capture into an
    /// [`ErrorRecord`] with the help and the input levels of this moment.
    /// Example: after `print_err("x"); help(&["h"])` -> record `x` / `["h"]`.
    pub(crate) fn end_error_record(&mut self, with_help: bool) {
        let Some(bytes) = self.error_capture.take() else {
            return;
        };
        let mut help = Vec::new();
        if with_help {
            if self.use_err_help {
                // §1284 give_err_help, printed nowhere and captured
                let (selector, tally) = (self.selector, self.tally);
                self.selector = NO_PRINT;
                self.error_capture = Some(Vec::new());
                self.token_show(self.err_help());
                let text = self.error_capture.take().unwrap_or_default();
                self.selector = selector;
                self.tally = tally;
                help = String::from_utf8_lossy(&text)
                    .split('\n')
                    .map(str::to_string)
                    .collect();
            } else {
                // §89/§90 order: help_line[help_ptr-1] first
                help = (0..self.help_ptr as usize)
                    .rev()
                    .map(|k| self.help_line[k].to_string())
                    .collect();
            }
        }
        let levels = self.line_positions();
        self.error_records.push(ErrorRecord {
            message: String::from_utf8_lossy(&bytes).into_owned(),
            help,
            levels,
        });
    }

    /// Capture of one printed character `c` for an open error record:
    /// characters that go to the terminal, the log, or nowhere.
    /// Example: `print_char(65)` while capturing appends `A`.
    #[inline]
    pub(crate) fn capture_error_char(&mut self, c: u8) {
        if self.selector >= NO_PRINT && self.selector <= TERM_AND_LOG {
            if let Some(v) = self.error_capture.as_mut() {
                v.push(c);
            }
        }
    }

    /// §311–§313 the line-reading levels of the input stack, outermost
    /// first, as `show_context` finds them.
    /// Example: `\input a` on the terminal -> `[Terminal, File("a.tex")]`.
    pub fn line_positions(&mut self) -> Vec<LinePosition> {
        self.input_stack[self.input_ptr] = self.cur_input; // store current state
        let mut levels = Vec::new();
        for i in 0..=self.input_ptr {
            let r = self.input_stack[i];
            if r.state_field == TOKEN_LIST {
                continue;
            }
            let index = r.index_field;
            let line = if index == self.in_open {
                self.line
            } else {
                self.line_stack[index + 1]
            };
            let (source, at_eof) = match r.name_field {
                0 => (LineSource::Terminal, self.term_in.at_eof()),
                n @ 1..=17 => (LineSource::Read(n - 1), false),
                18 | 19 => (LineSource::Pseudo, false),
                n => {
                    let name = (self.str_start[n]..self.str_start[n + 1])
                        .map(|k| self.str_pool[k])
                        .collect::<Vec<u8>>();
                    let ended = index == self.in_open && self.force_eof;
                    (
                        LineSource::File(String::from_utf8_lossy(&name).into_owned()),
                        ended || self.input_file[index].at_eof(),
                    )
                }
            };
            levels.push(LinePosition {
                source,
                line: if r.name_field == 0 { 0 } else { line },
                column: r.loc_field - r.start_field,
                limit: r.limit_field - r.start_field,
                at_eof,
            });
        }
        levels
    }

    /// §360 the terminal branch of "Move to next line of file", with the
    /// line supplied by the host instead of `prompt_input("*")` (§71):
    /// the bottom input level gets `line` and TeX reads it next. For a
    /// host that runs `main_control` once per line in batch mode, where
    /// §360 would otherwise stop with `*** (job aborted, no legal \end
    /// found)`. Needs `input_ptr=0` (only the terminal level is open).
    /// Example: `host_terminal_line(b"\\count1=5 \\end")`, then `main_control`.
    pub fn host_terminal_line(&mut self, line: &[u8]) {
        assert!(
            self.input_ptr == 0 && self.cur_input.state_field != TOKEN_LIST,
            "host_terminal_line needs the terminal level alone"
        );
        self.first = self.cur_input.start_field;
        self.buffer_line(line);
        self.cur_input.limit_field = self.last;
        if self.end_line_char_inactive() {
            self.cur_input.limit_field -= 1;
        } else {
            self.buffer[self.cur_input.limit_field] = self.end_line_char();
        }
        self.first = self.cur_input.limit_field + 1;
        self.cur_input.loc_field = self.cur_input.start_field;
        self.cur_input.state_field = NEW_LINE;
    }
}
