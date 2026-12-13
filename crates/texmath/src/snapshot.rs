//! The snapshot every engine starts from: rtex with the LaTeX format
//! loaded once from memory, the preamble read and `\begin{document}`
//! done, waiting in batch mode for the first formula.

use std::fmt;
use std::sync::{Arc, Once};

use rtex::globals::Globals;
use rtex::host::{ErrorRecord, FileSystem, MemFiles, OutputTarget, Terminal};
use rtex::main_program::install_jump_out_hook;
use rtex::prelude::*;

/// The text of [`DEFAULT_PREAMBLE`], for `concat!`.
///
/// `\mathscr` (Ralph Smith's Formal Script, the `rsfs` fonts) is declared
/// here instead of loading `mathrsfs.sty` and its `ursfs.fd`: those two
/// files are GPL-2 and gsdv does not bundle them (texbundle). The lines
/// are the same NFSS interface calls with the same size mapping (5 and
/// 6 pt `rsfs5`, 7 pt `rsfs7`, 8 pt and up `rsfs10`; skew character 127),
/// at mathrsfs's place in the package list, so the math family numbers
/// and every box are the same as with the package (all 818 corpus
/// samples and `\mathscr` at 14 sizes compared, box trees and errors).
macro_rules! default_preamble {
    () => {
        r"\documentclass{article}
\usepackage{amsmath,amssymb,mathtools,bm}
\DeclareFontFamily{U}{rsfs}{\skewchar\font127 }
\DeclareFontShape{U}{rsfs}{m}{n}{<5><6>rsfs5<7>rsfs7<8><9><10><10.95><12><14.4><17.28><20.74><24.88>rsfs10}{}
\DeclareSymbolFont{rsfs}{U}{rsfs}{m}{n}
\DeclareSymbolFontAlphabet{\mathscr}{rsfs}
\usepackage{xcolor,cancel}
\renewcommand\encodingdefault{OT1}
\renewcommand\rmdefault{cmr}
\renewcommand\sfdefault{cmss}
\renewcommand\ttdefault{cmtt}
\pagestyle{empty}
"
    };
}

/// The preamble of the formula corpus's reference (the corpus README),
/// in effect: `article`, the AMS packages, `mathtools`, `bm`, `\mathscr`
/// (declared, see `default_preamble!`), `xcolor`, `cancel`, and Computer
/// Modern OT1 text fonts.
pub const DEFAULT_PREAMBLE: &str = default_preamble!();

/// [`DEFAULT_PREAMBLE`] with PGF/TikZ (CTAN's pgf, unmodified) and the
/// TikZ libraries that pictures written by people and LLMs use most.
/// PGF's system layer is gsdv's own driver, `pgfsys-gsdv.def`
/// ([`crate::pgf`]; every snapshot can read it): PDF content-stream
/// operators with their resources inline in `\special{gsdv1:…}`, which
/// need no primitive besides `\special`. Without `\pgfsysdriver` PGF
/// would take `pgfsys-dvips.def` (`pgfsys-\Gin@driver`, graphics'
/// `dvips.def`), PostScript specials.
/// Libraries belong here: `\usetikzlibrary` inside a picture's group
/// loses the library's local definitions when the group ends, while the
/// library stays marked as loaded.
pub const TIKZ_PREAMBLE: &str = concat!(
    default_preamble!(),
    r"\def\pgfsysdriver{pgfsys-gsdv.def}
\usepackage{tikz}
\usetikzlibrary{arrows.meta,arrows,bending,positioning,calc,through,
  intersections,shapes.geometric,shapes.misc,shapes.arrows,
  shapes.multipart,shapes.symbols,shapes.callouts,
  decorations.pathmorphing,decorations.pathreplacing,decorations.markings,
  decorations.text,backgrounds,fit,matrix,chains,scopes,graphs,quotes,
  angles,patterns,shadings,fadings,shadows,plotmarks,automata,trees,
  mindmap,petri,3d,svg.path,babel}
"
);

/// Name of the format in the snapshot's own files while it loads.
const FORMAT_FILE: &str = "texmath.fmt";
/// Name of the setup file (`\input texmathsetup`).
const SETUP_FILE: &str = "texmathsetup.tex";
/// The first line (§37): load the format, read the setup, stop.
const FIRST_LINE: &[u8] = b"&texmath \\input texmathsetup \\texmathend";

/// The state a formula must leave the document in (checked after each).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Baseline {
    /// §271 `cur_level` inside the `document` environment.
    pub(crate) cur_level: i32,
    /// §271 `cur_group`.
    pub(crate) cur_group: i32,
    /// §271 `save_ptr`.
    pub(crate) save_ptr: i32,
    /// §489 `cond_ptr`.
    pub(crate) cond_ptr: i32,
}

/// rtex with LaTeX loaded and the document begun, never modified: every
/// [`crate::Engine`] clones it. Share it with `Arc` between engines and
/// threads.
pub struct Snapshot {
    /// The engine state to clone.
    pub(crate) globals: Box<Globals>,
    /// The document's state between formulas.
    pub(crate) baseline: Baseline,
}

/// Why a snapshot could not be made.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SnapshotError {
    /// TeX stopped while loading the format or reading the preamble; the
    /// terminal output says why (e.g. a format from another rtex build).
    Stopped {
        /// What TeX wrote on the terminal.
        terminal: String,
        /// The errors it reported.
        errors: Vec<ErrorRecord>,
    },
    /// The preamble produced errors.
    Preamble(Vec<ErrorRecord>),
    /// After `\begin{document}` TeX was not at the document's top level
    /// (something in the preamble left material or groups behind).
    NotAtTopLevel,
}

impl fmt::Display for SnapshotError {
    /// A one-line description. Example: `preamble error: Undefined control sequence`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnapshotError::Stopped { terminal, .. } => {
                write!(f, "TeX stopped while starting: {}", terminal.trim())
            }
            SnapshotError::Preamble(e) => write!(
                f,
                "preamble error: {}",
                e.first().map_or("", |r| r.message.as_str())
            ),
            SnapshotError::NotAtTopLevel => write!(f, "not at the document's top level"),
        }
    }
}

impl std::error::Error for SnapshotError {}

/// What the setup file does after the preamble.
///
/// - `\begin{document}`; the formulas are set at its top level.
/// - The engine's control sequences, copied while the catcodes are
///   LaTeX's: `\texmathend` (primitive `\end`, which stops
///   `main_control`), `\texmathinput` (primitive `\input`),
///   `\texmathfence` (an `\outer` macro that expands to nothing: it
///   stops argument scanning that starts after the formula, §336) and
///   `\texmathzeroskips` (the corpus reference's `\gsdvzeroskips`).
/// - `\texmathclose`: after a formula's placement, closes every group the
///   formula left open down to the document's level (e-TeX's
///   `\currentgrouplevel`, `\currentgrouptype`), each with its own closer
///   (`}`, `\endgroup`, `$`/`$$`, `\right.`), at most 200 times. TeX's
///   recovery from `\end` cannot leave internal vertical mode (§1054), so
///   without this an unclosed group inside a `\vbox` placement would make
///   TeX read past the line.
/// - MathJax's scoping for `\newcommand`, `\renewcommand`,
///   `\providecommand`, `\newenvironment` and `\renewenvironment`: they
///   define globally, so that a definition in one formula holds in the
///   next although each formula is a box (a group). `\l@ngrel@x`, the
///   prefix these kernel macros put before their `\def`s (latex.ltx
///   `\@star@or@long`, `\@yargd@f`, `\@newenv`), gains `\global`, and
///   `\@xargdef` (commands with an optional argument) uses `\gdef`.
///   `\def`, `\let` and `\DeclareRobustCommand` keep TeX's scoping.
/// - An empty `\everyjob`, so each later `main_control` starts with the
///   formula.
const SETUP_DOCUMENT: &str = r##"\begin{document}
\makeatletter
\global\let\texmathend\@@end
\global\let\texmathinput\@@input
\outer\gdef\texmathfence{}
\gdef\texmathzeroskips{\parskip=0pt \abovedisplayskip=0pt \belowdisplayskip=0pt
  \abovedisplayshortskip=0pt \belowdisplayshortskip=0pt}
\xdef\texmath@level{\the\currentgrouplevel}
\global\let\texmath@egroup\egroup
\global\let\texmath@endgroup\endgroup
\global\let\texmath@right\right
\global\let\texmath@dollar=$
\gdef\texmath@ddollar{\texmath@dollar\texmath@dollar}
\@tempcnta\@ne
\loop
  \global\expandafter\let\csname texmath@c\the\@tempcnta\endcsname\texmath@egroup
  \advance\@tempcnta\@ne
\ifnum\@tempcnta<14 \repeat
\global\expandafter\let\csname texmath@c14\endcsname\texmath@endgroup
\expandafter\gdef\csname texmath@c15\endcsname{%
  \ifinner\expandafter\texmath@dollar\else\expandafter\texmath@ddollar\fi}
\expandafter\gdef\csname texmath@c16\endcsname{\texmath@right.}
\newcount\texmath@n
\gdef\texmathclose{\global\texmath@n\z@\texmath@close}
\gdef\texmath@close{%
  \ifnum\currentgrouplevel>\texmath@level\relax
    \ifnum\texmath@n<200 \texmath@step\fi
  \fi}
\long\gdef\texmath@step#1\fi\fi{\fi\fi
  \global\advance\texmath@n\@ne
  \csname texmath@c\number\currentgrouptype\endcsname
  \texmath@close}
\gdef\@star@or@long#1{%
  \@ifstar{\def\l@ngrel@x{\global}#1}{\def\l@ngrel@x{\long\global}#1}}
\long\gdef\@xargdef#1[#2][#3]#4{%
  \@ifdefinable#1{%
     \expandafter\gdef\expandafter#1\expandafter{%
          \expandafter
          \@protected@testopt
          \expandafter
          #1%
          \csname\string#1\endcsname
          {#3}}%
       \expandafter\@yargdef
          \csname\string#1\endcsname
           \tw@
           {#2}%
           {#4}}}
\global\everyjob{}%
\makeatother
"##;

/// The setup file: batch mode, the preamble, then [`SETUP_DOCUMENT`].
/// Example: `setup_source("\\documentclass{article}\n")` -> `"\\batchmode\n\\documentclass…"`.
fn setup_source(preamble: &str) -> String {
    format!("\\batchmode\n{preamble}\n{SETUP_DOCUMENT}")
}

/// Quiets the panic hook for rtex's `JumpOut` unwinding (§81), once per
/// process. Example: two snapshots install it once.
pub(crate) fn install_hook_once() {
    static HOOK: Once = Once::new();
    HOOK.call_once(install_jump_out_hook);
}

impl Snapshot {
    /// Loads the format `fmt` (bytes that rtex's INITEX dumped, e.g.
    /// `latex.fmt`), with the input files `files` (keyed as TeX opens
    /// them: `amsmath.sty`, `TeXfonts/cmr10.tfm`, …), reads `preamble`
    /// and `\begin{document}`. Nothing is read from or written to disk.
    /// Example: `Snapshot::new(fmt, files, DEFAULT_PREAMBLE)` -> `Ok(..)`
    /// in about 0.2 s.
    pub fn new(fmt: Arc<[u8]>, files: MemFiles, preamble: &str) -> Result<Snapshot, SnapshotError> {
        install_hook_once();
        let mut g = Globals::new();
        let mut local = MemFiles::new();
        local.insert(FORMAT_FILE.to_string(), fmt);
        local.insert(
            SETUP_FILE.to_string(),
            Arc::from(setup_source(preamble).into_bytes()),
        );
        local.insert(
            crate::pgf::DRIVER_FILE.to_string(),
            Arc::from(crate::pgf::DRIVER.as_bytes()),
        );
        g.fs = FileSystem {
            shared: Arc::new(files),
            local,
            dir: None,
            output: OutputTarget::Discard,
        };
        g.terminal = Terminal::Host;
        g.record_errors = true;
        g.command_line = Some(FIRST_LINE.to_vec());
        let jumped = g.catch_jump(|g| {
            g.start_tex();
            g.main_control();
        });
        let errors = std::mem::take(&mut g.error_records);
        if jumped.is_some() {
            let terminal = match &g.term_out {
                AlphaFile::TermBuffer(b) => String::from_utf8_lossy(b).into_owned(),
                _ => String::new(),
            };
            return Err(SnapshotError::Stopped { terminal, errors });
        }
        if !errors.is_empty() {
            return Err(SnapshotError::Preamble(errors));
        }
        pop_ended_token_lists(&mut g);
        if g.input_ptr != 0 || !at_top_level(&g) {
            return Err(SnapshotError::NotAtTopLevel);
        }
        g.fs.local.clear(); // the format, setup and driver are read
        g.term_out = AlphaFile::TermBuffer(Vec::new());
        let baseline = Baseline {
            cur_level: g.cur_level,
            cur_group: g.cur_group,
            save_ptr: g.save_ptr,
            cond_ptr: g.cond_ptr,
        };
        Ok(Snapshot {
            globals: g,
            baseline,
        })
    }
}

/// §325's stack conservation: removes token lists that have been read to
/// their end (`loc=null`) from the top of the input stack.
/// Example: after `\end` came back from `back_input` -> `input_ptr=0`.
pub(crate) fn pop_ended_token_lists(g: &mut Globals) {
    while g.input_ptr > 0 && g.cur_input.state_field == TOKEN_LIST && g.cur_input.loc_field == NULL
    {
        g.end_token_list();
    }
}

/// `true` when TeX is in the outer vertical list with nothing on the
/// page or the contribution list (what `its_all_over`, §1054, needs).
/// Example: right after `\begin{document}` -> `true`.
pub(crate) fn at_top_level(g: &Globals) -> bool {
    g.nest_ptr == 0
        && g.cur_list.mode_field == VMODE
        && g.page_tail == PAGE_HEAD
        && g.cur_list.head_field == g.cur_list.tail_field
}
