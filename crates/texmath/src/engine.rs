//! A formula typesetting session: one rtex engine, cloned from a
//! [`Snapshot`], that sets the formulas of one document one after the
//! other in the same LaTeX document.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rtex::globals::Globals;
use rtex::host::ErrorRecord;
use rtex::prelude::*;

use crate::classify::{Diagnostic, MathError, Run, classify, position};
use crate::extract::extract;
use crate::mathbox::MathBox;
use crate::placement::{FORMULA_FILE, Mode, placement, wrapper};
use crate::snapshot::{Snapshot, at_top_level, pop_ended_token_lists};
use crate::source::Source;

/// One document's engine. Formulas share its state as in one LaTeX
/// document (a `\newcommand` in one formula is defined in the next,
/// equation numbers count on); [`Engine::begin_document`] starts a new
/// document from the snapshot, and a fatal error does so by itself.
pub struct Engine {
    /// The snapshot to restore from (shared, read-only).
    snapshot: Arc<Snapshot>,
    /// This engine's own TeX state.
    g: Box<Globals>,
    /// The interrupt signal of this engine (rtex's `interrupt_signal`),
    /// attached to `g` again after every restore.
    interrupt: Arc<AtomicBool>,
}

/// The message of a formula stopped through [`Engine::interrupt_handle`].
pub const INTERRUPTED: &str = "Interruption (time limit)";

impl Engine {
    /// A new engine at the start of a document (a clone of the snapshot).
    /// Example: `Engine::new(snapshot.clone())`.
    pub fn new(snapshot: Arc<Snapshot>) -> Engine {
        let interrupt = Arc::new(AtomicBool::new(false));
        let mut g = snapshot.globals.clone();
        g.interrupt_signal = Some(interrupt.clone());
        Engine {
            snapshot,
            g,
            interrupt,
        }
    }

    /// The handle by which another thread stops this engine's running
    /// [`Engine::typeset`], e.g. a watchdog's time limit: storing `true`
    /// makes TeX stop at its next interrupt check (§96, after at most a
    /// few token-list ends; rtex's `interrupt_signal`), and the call
    /// returns `MathError::Fatal` with the message [`INTERRUPTED`]; the
    /// snapshot is restored as for every fatal error. `typeset` lowers the
    /// signal when it starts, so a signal raised between two calls (a
    /// late watchdog) never stops the next formula; the handle stays the
    /// same over restores.
    /// Example: a thread stores `true` 200 ms into `typeset("\\def\\a{\\a}\\a", ..)`
    /// -> `Err(Fatal(d))` with `d.message == INTERRUPTED`.
    pub fn interrupt_handle(&self) -> Arc<AtomicBool> {
        self.interrupt.clone()
    }

    /// Starts a new document: every definition, counter and font loaded
    /// since the snapshot is forgotten.
    /// Example: after `\newcommand\R{x}`, `begin_document()` -> `\R` undefined.
    pub fn begin_document(&mut self) {
        self.g = self.snapshot.globals.clone();
        self.g.interrupt_signal = Some(self.interrupt.clone()); // a clone has none
    }

    /// Typesets `source` as an inline formula (`\hbox{$..$}`) or a display
    /// (`\vbox` of `\linewidth` holding `\[..\]`, or the source itself when
    /// it starts with a top-level display environment) and returns the
    /// box, or why it could not be set (see [`MathError`]).
    /// Example: `typeset("\\frac{a}{b}", Mode::Inline)` -> `Ok(box)` with
    /// width 441558 sp; `typeset("\\frac{a}{", Mode::Inline)` ->
    /// `Err(Incomplete(..))`.
    pub fn typeset(&mut self, source: &str, mode: Mode) -> Result<MathBox, MathError> {
        // stale: a signal (or an interrupt §96 had not yet acted on) was
        // meant for an earlier call
        self.interrupt.store(false, Ordering::Relaxed);
        self.g.interrupt = 0;
        let src = Source::new(source);
        let (line, input_end) = wrapper(placement(source, mode));
        self.g
            .fs
            .local
            .insert(FORMULA_FILE.to_string(), Arc::from(src.bytes()));
        self.g.error_records.clear();
        self.g.error_count = 0; // as at a paragraph's end: count per formula
        self.g.host_terminal_line(line.as_bytes());
        let jumped = self.g.catch_jump(|g| g.main_control());
        let records = std::mem::take(&mut self.g.error_records);
        if let AlphaFile::TermBuffer(b) = &mut self.g.term_out {
            b.clear();
        }
        if jumped.is_some() {
            let mut d = fatal_diagnostic(&records, &src, input_end);
            if self.g.interrupt != 0 {
                // §98 took the host's signal: its `error` asked the
                // terminal, which has no line (§71, `Emergency stop`), so
                // `interrupt:=0` was never reached. Locate the formula at
                // the `Interruption` record.
                if let Some(r) = records.iter().rfind(|r| r.message == "Interruption") {
                    d = fatal_diagnostic(std::slice::from_ref(r), &src, input_end);
                }
                d.message = INTERRUPTED.to_string();
            } else if self.g.error_count == 100 {
                d.message = format!("That makes 100 errors; please try again ({})", d.message);
            }
            self.begin_document();
            return Err(MathError::Fatal(d));
        }
        if let Some(why) = self.unclean(line.len()) {
            let mut d = fatal_diagnostic(&records, &src, input_end);
            d.message = format!("{why} ({})", d.message);
            self.begin_document();
            return Err(MathError::Fatal(d));
        }
        let run = Run {
            src: &src,
            input_end,
            groups_left: self.count_register("texmath@n").unwrap_or(0) > 0,
        };
        let g = &self.g;
        if let Some(e) = classify(&records, &run, &mut |name| can_grow(g, name)) {
            return Err(e);
        }
        let b = self.g.box_(0);
        Ok(extract(&mut self.g, b))
    }

    /// The value of LaTeX counter `name` (the `\count` register
    /// `\c@name`), or `None` if there is no such counter. A host may carry
    /// counters such as `equation` over a [`Engine::begin_document`].
    /// Example: after two numbered equations, `counter("equation")` -> `Some(2)`.
    pub fn counter(&mut self, name: &str) -> Option<i32> {
        self.count_register(&format!("c@{name}"))
    }

    /// The value of the `\count` register that control sequence `\cs` is
    /// (`\countdef`), or `None`. The name is looked up as §374 does for
    /// `\csname`: copied to the free part of `buffer`, then `id_lookup`
    /// (§259) without entering new names. Registers 0–255 are in `eqtb`
    /// (`assign_int`, §1224); e-TeX's registers above 255, which LaTeX
    /// allocates once the first 256 are used, are sparse array elements
    /// (`register`, §1555).
    /// Example: `count_register("c@equation")` -> `Some(0)` in a new document.
    fn count_register(&mut self, cs: &str) -> Option<i32> {
        let g = &mut self.g;
        let j = g.first;
        if j + cs.len() as i32 >= BUF_SIZE {
            return None;
        }
        for (k, b) in cs.bytes().enumerate() {
            g.buffer[j + k as i32] = b as i32;
        }
        let saved = g.no_new_control_sequence;
        g.no_new_control_sequence = true;
        let p = g.id_lookup(j, cs.len() as i32);
        g.no_new_control_sequence = saved;
        match g.eq_type(p) {
            ASSIGN_INT => Some(g.eqtb[g.equiv(p)].int()),
            REGISTER if g.sa_type(g.equiv(p)) == INT_VAL => Some(g.sa_int(g.equiv(p))),
            _ => None,
        }
    }

    /// Why the document is not ready for the next formula, if it is not:
    /// `\texmathend` must have ended the placement line (not an `\end`
    /// inside the formula), and the formula must have left no group,
    /// conditional, mode or page material behind.
    /// Example: after `\iftrue` stayed open -> `Some("The formula left a conditional open")`.
    fn unclean(&mut self, line_len: usize) -> Option<&'static str> {
        pop_ended_token_lists(&mut self.g);
        let g = &self.g;
        let base = self.snapshot.baseline;
        if g.input_ptr != 0
            || ((g.cur_input.loc_field - g.cur_input.start_field) as usize) < line_len
        {
            return Some("The formula ended the job");
        }
        if !at_top_level(g) {
            return Some("The formula left material outside its box");
        }
        if g.cur_level != base.cur_level
            || g.cur_group != base.cur_group
            || g.save_ptr != base.save_ptr
        {
            return Some("The formula left a group open or closed the document's");
        }
        if g.cond_ptr != base.cond_ptr {
            return Some("The formula left a conditional open");
        }
        None
    }
}

/// `true` when some defined multiletter control sequence (§256 `hash`)
/// has a name that starts with `name` and is longer, so that an
/// undefined `\name` at the end of a stream may still become it. Names
/// that `\csname` made `\relax` do not count.
/// Example: `"mat"` -> `true` (`\mathbf`); `"degree"` -> `false`.
fn can_grow(g: &Globals, name: &str) -> bool {
    let name = name.as_bytes();
    (HASH_BASE..FROZEN_CONTROL_SEQUENCE).any(|p| {
        let t = g.text(p);
        if t == 0 || g.eq_type(p) == UNDEFINED_CS || g.eq_type(p) == RELAX {
            return false;
        }
        let (a, b) = (g.str_start[t], g.str_start[t + 1]);
        (b - a) as usize > name.len()
            && name
                .iter()
                .enumerate()
                .all(|(k, &c)| g.str_pool[a + k as i32] == c)
    })
}

/// The diagnostic of a fatal stop: the last error TeX reported (the
/// `Emergency stop`, capacity overflow, or hundredth error), located in
/// the formula when it was being read.
/// Example: `TeX capacity exceeded, sorry [input stack size=10000]`.
fn fatal_diagnostic(records: &[ErrorRecord], src: &Source, input_end: usize) -> Diagnostic {
    match records.last() {
        Some(r) => Diagnostic {
            message: r.message.clone(),
            help: r.help.clone(),
            position: position(r, src, input_end),
        },
        None => Diagnostic {
            message: "TeX stopped".to_string(),
            help: Vec::new(),
            position: 0,
        },
    }
}
