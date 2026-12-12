//! [4] Basic output subroutines, tftopl.web §26–§43: writing the PL file
//! (`out`, `out_ln`, `left`, `right`) and its value formats (BCPL strings,
//! octal, characters, face codes, `fix_word`s).

use super::globals::Globals;
use super::unpacked::VANILLA;

/// §27 `ASCII_04`: characters `@'40..@'77`.
pub const ASCII_04: &[u8; 32] = b" !\"#$%&'()*+,-./0123456789:;<=>?";
/// §27 `ASCII_10`: characters `@'100..@'137`.
pub const ASCII_10: &[u8; 32] = b"@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_";
/// §27 `ASCII_14`: characters `@'140..@'176` and a blank.
pub const ASCII_14: &[u8; 32] = b"`abcdefghijklmnopqrstuvwxyz{|}~ ";
/// §27 `MBL_string`: face weights.
pub const MBL_STRING: &[u8; 3] = b"MBL";
/// §27 `RI_string`: face slopes.
pub const RI_STRING: &[u8; 3] = b"RI ";
/// §27 `RCE_string`: face expansions.
pub const RCE_STRING: &[u8; 3] = b"RCE";

impl Globals {
    /// §26 `out(#)`: `write(pl_file, #)`.
    /// Example: `out("(CHECKSUM")`.
    pub fn out(&mut self, s: &str) {
        self.pl_file.extend_from_slice(s.as_bytes());
    }

    /// §26 `out(c)` for one character of the external character set.
    /// Example: `out_byte(b'A')`.
    pub fn out_byte(&mut self, c: u8) {
        self.pl_file.push(c);
    }

    /// §30 `out_digs(j)`: outputs `dig[j-1]…dig[0]`.
    /// Example: `dig = [3,2,1]`, `out_digs(3)` -> `123`.
    pub fn out_digs(&mut self, mut j: i32) {
        loop {
            j -= 1;
            let d = self.dig[j];
            self.out(&d.to_string());
            if j == 0 {
                break;
            }
        }
    }

    /// §30 `print_digs(j)`: prints `dig[j-1]…dig[0]` on `output`.
    /// Example: `dig = [1,0,1]`, `print_digs(3)` -> `101`.
    pub fn print_digs(&mut self, mut j: i32) {
        loop {
            j -= 1;
            let d = self.dig[j];
            self.print(&d.to_string());
            if j == 0 {
                break;
            }
        }
    }

    /// §31 `print_octal(c)`: an apostrophe and three octal digits.
    /// Example: `print_octal(65)` -> `'101`.
    pub fn print_octal(&mut self, mut c: i32) {
        self.print("'"); // an apostrophe indicates the octal notation
        for j in 0..=2 {
            self.dig[j] = c % 8;
            c /= 8;
        }
        self.print_digs(3);
    }

    /// §34 `out_ln`: finishes one line, indents the next.
    /// Example: at level 2 -> a line end and six blanks.
    pub fn out_ln(&mut self) {
        self.out_byte(b'\n');
        for _ in 1..=self.level {
            self.out("   ");
        }
    }

    /// §34 `left`: outputs a left parenthesis.
    /// Example: `left; out('FAMILY')` -> `(FAMILY`.
    pub fn left(&mut self) {
        self.level += 1;
        self.out("(");
    }

    /// §34 `right`: outputs a right parenthesis and finishes a line.
    /// Example: `)` and a line end.
    pub fn right(&mut self) {
        self.level -= 1;
        self.out(")");
        self.out_ln();
    }

    /// §35 `out_BCPL(k)`: the BCPL string at `tfm[k]`, after a blank.
    /// Example: `11 "UNSPECIFIED"` -> ` UNSPECIFIED`.
    pub fn out_bcpl(&mut self, mut k: i32) {
        self.out(" ");
        let mut l = self.tfm[k]; // the number of bytes remaining
        while l > 0 {
            k += 1;
            l -= 1;
            let b = self.tfm[k];
            match b / 0o40 {
                1 => self.out_byte(ASCII_04[(b % 0o40) as usize]),
                2 => self.out_byte(ASCII_10[(b % 0o40) as usize]),
                3 => self.out_byte(ASCII_14[(b % 0o40) as usize]),
                _ => {}
            }
        }
    }

    /// §36 `out_octal(k,l)`: `l<=4` bytes from `tfm[k]` in octal.
    /// Example: bytes `D1 1F 58 D1` -> ` O 32107654321`.
    pub fn out_octal(&mut self, k: i32, mut l: i32) {
        self.out(" O "); // specify octal format
        let mut a = 0; // accumulator for bits not yet output
        let mut b = 0; // the number of significant bits in a
        let mut j = 0; // the number of digits of output
        while l > 0 {
            // §37 Reduce l by one, preserving the invariants
            l -= 1;
            if self.tfm[k + l] != 0 {
                while b > 2 {
                    self.dig[j] = a % 8;
                    a /= 8;
                    b -= 3;
                    j += 1;
                }
                match b {
                    0 => a = self.tfm[k + l],
                    1 => a += 2 * self.tfm[k + l],
                    2 => a += 4 * self.tfm[k + l],
                    _ => {}
                }
            }
            b += 8;
        }
        while a > 0 || j == 0 {
            self.dig[j] = a % 8;
            a /= 8;
            j += 1;
        }
        self.out_digs(j);
    }

    /// §38 `out_char(c)`: a character, as `C x` for letters and digits
    /// (in vanilla fonts), else in octal.
    /// Example: `out_char(65)` -> ` C A`; `out_char(0)` -> ` O 0`.
    pub fn out_char(&mut self, c: i32) {
        if self.font_type > VANILLA {
            self.tfm[0] = c;
            self.out_octal(0, 1);
        } else if c >= b'0' as i32 && c <= b'9' as i32 {
            self.out(&format!(" C {}", c - b'0' as i32));
        } else if c >= b'A' as i32 && c <= b'Z' as i32 {
            self.out(" C ");
            self.out_byte(ASCII_10[(c - b'A' as i32 + 1) as usize]);
        } else if c >= b'a' as i32 && c <= b'z' as i32 {
            self.out(" C ");
            self.out_byte(ASCII_14[(c - b'a' as i32 + 1) as usize]);
        } else {
            self.tfm[0] = c;
            self.out_octal(0, 1);
        }
    }

    /// §39 `out_face(k)`: the face byte `tfm[k]` as `F MRR`…, or in octal
    /// if it is 18 or more.
    /// Example: 13 -> ` F MIE`.
    pub fn out_face(&mut self, k: i32) {
        if self.tfm[k] >= 18 {
            self.out_octal(k, 1);
        } else {
            self.out(" F "); // specify face-code format
            let s = self.tfm[k] % 2; // the slope
            let b = self.tfm[k] / 2; // the weight and expansion
            self.out_byte(MBL_STRING[(b % 3) as usize]);
            self.out_byte(RI_STRING[s as usize]);
            self.out_byte(RCE_STRING[(b / 3) as usize]);
        }
    }

    /// §40 `out_fix(k)`: the `fix_word` at `tfm[k]` in decimal, with just
    /// enough digits for PLtoTF to recover it (§41–§43).
    /// Example: `FF F0 00 00` -> ` R -1.0`.
    pub fn out_fix(&mut self, k: i32) {
        self.out(" R "); // specify real format
        let mut a = (self.tfm[k] * 16) + (self.tfm[k + 1] / 16); // integer part
        let mut f = ((self.tfm[k + 1] % 16) * 0o400 + self.tfm[k + 2]) * 0o400 + self.tfm[k + 3];
        if a > 0o3777 {
            // §43 Reduce negative to positive
            self.out("-");
            a = 0o10000 - a;
            if f > 0 {
                f = 0o4000000 - f;
                a -= 1;
            }
        }
        // §41 Output the integer part, a, in decimal notation
        let mut j = 0;
        loop {
            self.dig[j] = a % 10;
            a /= 10;
            j += 1;
            if a == 0 {
                break;
            }
        }
        self.out_digs(j);
        // §42 Output the fraction part, f/2^20, in decimal notation
        self.out(".");
        f = 10 * f + 5;
        let mut delta = 10; // amount of allowable inaccuracy
        loop {
            if delta > 0o4000000 {
                f = f + 0o2000000 - (delta / 2);
            }
            self.out(&(f / 0o4000000).to_string());
            f = 10 * (f % 0o4000000);
            delta *= 10;
            if f <= delta {
                break;
            }
        }
    }
}
