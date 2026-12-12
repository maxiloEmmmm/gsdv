//! [6] Checking for ligature loops, tftopl.web §88–§95: the ordered hash
//! table of character pairs and the mutually recursive `eval` and `f`.

use super::globals::Globals;
use super::intro::HASH_SIZE;
use super::tfm_format::{KERN_FLAG, LIG_TAG, STOP_FLAG};

/// §89 `simple`: f(x,y)=z.
pub const SIMPLE: i32 = 0;
/// §89 `left_z`: f(x,y)=f(z,y).
pub const LEFT_Z: i32 = 1;
/// §89 `right_z`: f(x,y)=f(x,z).
pub const RIGHT_Z: i32 = 2;
/// §89 `both_z`: f(x,y)=f(f(x,z),y).
pub const BOTH_Z: i32 = 3;
/// §89 `pending`: f(x,y) is being evaluated.
pub const PENDING: i32 = 4;

impl Globals {
    /// §90 `Check for ligature cycles`; `false` means `goto final_end`
    /// (no room in the hash table, or an infinite loop, which also writes
    /// `(INFINITE LIGATURE LOOP MUST BE BROKEN!)`).
    /// Example: trip.tfm -> no loop, `true`.
    pub fn check_for_ligature_cycles(&mut self) -> bool {
        self.hash_ptr = 0;
        self.y_lig_cycle = 256;
        for hh in 0..=HASH_SIZE {
            self.hh = hh;
            self.hash[hh] = 0; // clear the hash table
        }
        for c in self.bc..=self.ec {
            self.c = c;
            if self.tag(c) == LIG_TAG {
                self.i = self.remainder(c);
                let s = self.lig_step(self.i);
                if self.tfm[s] > STOP_FLAG {
                    self.i = 256 * self.tfm[s + 2] + self.tfm[s + 3];
                }
                self.enter_data_for_character_c();
            }
        }
        if self.bchar_label < self.nl {
            self.c = 256;
            self.i = self.bchar_label;
            self.enter_data_for_character_c();
        }
        if self.hash_ptr == HASH_SIZE {
            self.print_ln("Sorry, I haven't room for so many ligature/kern pairs!");
            return false;
        }
        for hh in 1..=self.hash_ptr {
            self.hh = hh;
            self.r = self.hash_list[hh];
            if self.class[self.r] > SIMPLE {
                // make sure f is defined
                let r = self.r;
                let key = self.hash[r] - 1;
                self.r = self.f(r, key / 256, key % 256);
            }
        }
        if self.y_lig_cycle < 256 {
            self.print("Infinite ligature loop starting with ");
            if self.x_lig_cycle == 256 {
                self.print("boundary");
            } else {
                let x = self.x_lig_cycle;
                self.print_octal(x);
            }
            self.print(" and ");
            let y = self.y_lig_cycle;
            self.print_octal(y);
            self.print_ln("!");
            self.out("(INFINITE LIGATURE LOOP MUST BE BROKEN!)");
            return false;
        }
        true
    }

    /// §91 `Enter data for character c starting at location i in the hash
    /// table`.
    /// Example: every step of `c`'s program up to its `STOP`.
    fn enter_data_for_character_c(&mut self) {
        loop {
            self.hash_input();
            let s = self.lig_step(self.i);
            self.k = self.tfm[s];
            if self.k >= STOP_FLAG {
                self.i = self.nl;
            } else {
                self.i = self.i + 1 + self.k;
            }
            if self.i >= self.nl {
                break;
            }
        }
    }

    /// §92 `hash_input`: enters the data of character `c` and command `i`
    /// into the ordered hash table (unless masked by an earlier command).
    /// Example: the first `(LIG C i …)` for `f` is entered, a second is not.
    pub fn hash_input(&mut self) {
        if self.hash_ptr == HASH_SIZE {
            return; // goto 30
        }
        // §93 Compute the command parameters y, cc, and zz
        self.k = self.lig_step(self.i);
        let k = self.k;
        let y = self.tfm[k + 1]; // the character after the cursor
        let mut t = self.tfm[k + 2]; // temporary register for swapping
        let mut cc = SIMPLE; // class of data being entered
        let mut zz = self.tfm[k + 3]; // function value or ligature character
        if t >= KERN_FLAG {
            zz = y;
        } else {
            match t {
                0 | 6 => {}           // LIG, /LIG>
                5 | 11 => zz = y,     // LIG/>, /LIG/>>
                1 | 7 => cc = LEFT_Z, // LIG/, /LIG/>
                2 => cc = RIGHT_Z,    // /LIG
                3 => cc = BOTH_Z,     // /LIG/
                _ => {}               // there are no other cases
            }
        }
        let mut key = 256 * self.c + y + 1; // value to be stored in hash
        self.h = (1009 * key) % HASH_SIZE;
        while self.hash[self.h] > 0 {
            let h = self.h;
            if self.hash[h] <= key {
                if self.hash[h] == key {
                    return; // unused ligature command
                }
                // do ordered-hash-table insertion, namely, do a swap
                t = self.hash[h];
                self.hash[h] = key;
                key = t;
                t = self.class[h];
                self.class[h] = cc;
                cc = t;
                t = self.lig_z[h];
                self.lig_z[h] = zz;
                zz = t;
            }
            if self.h > 0 {
                self.h -= 1;
            } else {
                self.h = HASH_SIZE;
            }
        }
        let h = self.h;
        self.hash[h] = key;
        self.class[h] = cc;
        self.lig_z[h] = zz;
        self.hash_ptr += 1;
        self.hash_list[self.hash_ptr] = h;
    }

    /// §94 `eval(x,y)`: f(x,y) with hash table lookup; `y` if the pair has
    /// no program step.
    /// Example: no step for (x,y) -> `y`.
    pub fn eval(&mut self, x: i32, y: i32) -> i32 {
        let key = 256 * x + y + 1; // value sought in hash table
        self.h = (1009 * key) % HASH_SIZE;
        while self.hash[self.h] > key {
            if self.h > 0 {
                self.h -= 1;
            } else {
                self.h = HASH_SIZE;
            }
        }
        if self.hash[self.h] < key {
            y // not in ordered hash table
        } else {
            let h = self.h;
            self.f(h, x, y)
        }
    }

    /// §95 `f(h,x,y)`: f for arguments known to be in `hash[h]`; a pending
    /// entry marks a loop in `x_lig_cycle`, `y_lig_cycle`.
    /// Example: `(/LIG x y)(/LIG y x)` -> a loop.
    pub fn f(&mut self, h: i32, x: i32, y: i32) -> i32 {
        match self.class[h] {
            SIMPLE => {}
            LEFT_Z => {
                self.class[h] = PENDING;
                let z = self.lig_z[h];
                self.lig_z[h] = self.eval(z, y);
                self.class[h] = SIMPLE;
            }
            RIGHT_Z => {
                self.class[h] = PENDING;
                let z = self.lig_z[h];
                self.lig_z[h] = self.eval(x, z);
                self.class[h] = SIMPLE;
            }
            BOTH_Z => {
                self.class[h] = PENDING;
                let z = self.lig_z[h];
                let xz = self.eval(x, z);
                self.lig_z[h] = self.eval(xz, y);
                self.class[h] = SIMPLE;
            }
            PENDING => {
                self.x_lig_cycle = x;
                self.y_lig_cycle = y;
                self.lig_z[h] = 257;
                self.class[h] = SIMPLE;
            } // the value 257 will break all cycles, since it's not in hash
            _ => {}
        }
        self.lig_z[h]
    }
}
