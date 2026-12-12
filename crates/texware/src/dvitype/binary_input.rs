//! [4] Input from binary files, dvitype.web §21–§28: `dvi_file` and
//! `tfm_file`, the byte readers, and the random-access routines.
//!
//! System-dependent (§23, §28): the DVI file is named on the command line;
//! `set_pos`/`cur_pos` are those of `pascal_io::ByteFile`. Reading past the
//! end of a file gives 0 instead of a Pascal run-time error.

use super::globals::Globals;
use crate::pascal_io::ByteFile;

impl Globals {
    /// §23 `open_dvi_file`: prepares to read packed bytes in `dvi_file`.
    /// A missing file stops the program, as a Pascal `reset` would.
    /// Example: `dvi_name = "trip.dvi"` -> `cur_loc=0`.
    pub fn open_dvi_file(&mut self) {
        match std::fs::read(&self.dvi_name) {
            Ok(data) => self.dvi_file = ByteFile::from_bytes(data),
            Err(e) => {
                self.output.flush();
                eprintln!("dvitype: cannot open {}: {e}", self.dvi_name);
                std::process::exit(1);
            }
        }
        self.cur_loc = 0;
    }

    /// §23 `open_tfm_file`: `reset(tfm_file, cur_name)`; a file that cannot
    /// be opened is empty, so `eof(tfm_file)` is true at once.
    /// Example: `cur_name = "TeXfonts/trip.tfm"`.
    pub fn open_tfm_file(&mut self) {
        self.tfm_file = ByteFile::open(&self.cur_name);
    }

    /// §26 `read_tfm_word`: the next four TFM bytes into `b0..b3`.
    /// Example: the first word of trip.tfm -> `b0..b3 = 3 11 0 18`.
    pub fn read_tfm_word(&mut self) {
        self.b0 = self.tfm_file.read();
        self.b1 = self.tfm_file.read();
        self.b2 = self.tfm_file.read();
        self.b3 = self.tfm_file.read();
    }

    /// §27 `get_byte`: the next byte, unsigned (0 at the end of the file).
    /// Example: `[0xF7]` -> 247.
    pub fn get_byte(&mut self) -> i32 {
        if self.dvi_file.eof() {
            0
        } else {
            let b = self.dvi_file.read();
            self.cur_loc += 1;
            b
        }
    }

    /// §27 `signed_byte`: the next byte, signed.
    /// Example: `[0xFF]` -> -1.
    pub fn signed_byte(&mut self) -> i32 {
        let b = self.dvi_file.read();
        self.cur_loc += 1;
        if b < 128 { b } else { b - 256 }
    }

    /// §27 `get_two_bytes`: the next two bytes, unsigned.
    /// Example: `[1, 2]` -> 258.
    pub fn get_two_bytes(&mut self) -> i32 {
        let a = self.dvi_file.read();
        let b = self.dvi_file.read();
        self.cur_loc += 2;
        a * 256 + b
    }

    /// §27 `signed_pair`: the next two bytes, signed.
    /// Example: `[0xFF, 0xFE]` -> -2.
    pub fn signed_pair(&mut self) -> i32 {
        let a = self.dvi_file.read();
        let b = self.dvi_file.read();
        self.cur_loc += 2;
        if a < 128 {
            a * 256 + b
        } else {
            (a - 256) * 256 + b
        }
    }

    /// §27 `get_three_bytes`: the next three bytes, unsigned.
    /// Example: `[1, 0, 0]` -> 65536.
    pub fn get_three_bytes(&mut self) -> i32 {
        let a = self.dvi_file.read();
        let b = self.dvi_file.read();
        let c = self.dvi_file.read();
        self.cur_loc += 3;
        (a * 256 + b) * 256 + c
    }

    /// §27 `signed_trio`: the next three bytes, signed.
    /// Example: `[0xFF, 0xFF, 0xFF]` -> -1.
    pub fn signed_trio(&mut self) -> i32 {
        let a = self.dvi_file.read();
        let b = self.dvi_file.read();
        let c = self.dvi_file.read();
        self.cur_loc += 3;
        if a < 128 {
            (a * 256 + b) * 256 + c
        } else {
            ((a - 256) * 256 + b) * 256 + c
        }
    }

    /// §27 `signed_quad`: the next four bytes, signed.
    /// Example: `[0xFF, 0xFF, 0xFF, 0xFF]` -> -1.
    pub fn signed_quad(&mut self) -> i32 {
        let a = self.dvi_file.read();
        let b = self.dvi_file.read();
        let c = self.dvi_file.read();
        let d = self.dvi_file.read();
        self.cur_loc += 4;
        if a < 128 {
            ((a * 256 + b) * 256 + c) * 256 + d
        } else {
            (((a - 256) * 256 + b) * 256 + c) * 256 + d
        }
    }

    /// §28 `dvi_length`: the total number of bytes in `dvi_file` (leaves the
    /// file at its end).
    /// Example: trip.dvi -> its size in bytes.
    pub fn dvi_length(&mut self) -> i32 {
        self.dvi_file.set_pos(-1);
        self.dvi_file.cur_pos()
    }

    /// §28 `move_to_byte(n)`: the next `get_byte` reads byte `n`.
    /// Example: `move_to_byte(0)` -> rereads the preamble.
    pub fn move_to_byte(&mut self, n: i32) {
        self.dvi_file.set_pos(n);
        self.cur_loc = n;
    }
}
