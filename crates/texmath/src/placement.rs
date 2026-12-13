//! How a formula is placed in the document: the same boxes as the
//! corpus reference (`tools/run_reference.py` of the formula corpus),
//! written as one terminal line that ends with the engine's stop.

/// How the caller wants a formula set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Text-style math in a line: `$..$`.
    Inline,
    /// A display: `\[..\]`, or the source itself when it starts with a
    /// top-level display environment (`equation`, `align`, …).
    Display,
    /// Text material in a line: `\hbox{..}`, e.g. a `tikzpicture`
    /// environment. The space that the end of the source's last line
    /// makes (§362) is taken off again with `\unskip`.
    Text,
}

/// The placement the engine uses for one formula.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Placement {
    /// `\setbox0\hbox{$tex$}`.
    Inline,
    /// `\setbox0\vbox{\hsize=\linewidth <zero skips> \noindent \[tex\]}`.
    Display,
    /// `\setbox0\vbox{\hsize=\linewidth <zero skips> \noindent tex}`.
    Env,
    /// `\setbox0\hbox{tex\unskip}`.
    Text,
}

/// Top-level display environments placed as they are (the corpus
/// README's `env` rule): LaTeX starts these in a paragraph, not in `\[ \]`.
const TOP_ENVS: &[&str] = &[
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "subequations",
];

/// The name of the formula's file as `\input` gets it; TeX opens
/// `FORMULA_NAME.tex`.
pub(crate) const FORMULA_NAME: &str = "texmathsrc";
/// The file TeX opens for the formula (§537 adds `.tex`).
pub(crate) const FORMULA_FILE: &str = "texmathsrc.tex";

/// Chooses the placement: inline math stays inline; a display is an
/// environment when the source starts (after white space) with
/// `\begin{name}` for one of `TOP_ENVS`.
/// Example: `("\\begin{align}a\\end{align}", Display)` -> `Env`.
pub(crate) fn placement(source: &str, mode: Mode) -> Placement {
    match mode {
        Mode::Inline => return Placement::Inline,
        Mode::Text => return Placement::Text,
        Mode::Display => {}
    }
    let s = source.trim_start();
    let env = s.strip_prefix("\\begin{").and_then(|rest| {
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphabetic() || *c == '*')
            .collect();
        rest[name.len()..].starts_with('}').then_some(name)
    });
    match env {
        Some(name) if TOP_ENVS.contains(&name.as_str()) => Placement::Env,
        _ => Placement::Display,
    }
}

/// The terminal line that typesets the formula's file into box 0, closes
/// whatever the formula left open (`\texmathclose`) and then stops
/// `main_control` (`\texmathend` is the primitive `\end`), with the
/// offset just after the formula's file name, where TeX opens the file.
/// After the placement's first closing token (`$`, `\]`; none for an
/// environment) comes `\texmathfence`, an `\outer` macro that expands to
/// nothing: a macro at the formula's end that reads arguments past it
/// stops there (§336) instead of taking the rest of the line. The first
/// closing token stays right after the formula, so that macros which look
/// at the next token (amsmath's dots, `\\`'s `*` and `[`) see what the
/// corpus reference has there.
/// Example: `Inline` -> `("\\setbox0\\hbox{$\\texmathinput texmathsrc
/// $\\texmathfence}\\texmathclose\\texmathend", 40)`.
pub(crate) fn wrapper(p: Placement) -> (String, usize) {
    let input = format!("\\texmathinput {FORMULA_NAME} ");
    let (head, tail) = match p {
        Placement::Inline => ("\\setbox0\\hbox{$", "$\\texmathfence}"),
        Placement::Display => (
            "\\setbox0\\vbox{\\hsize=\\linewidth \\texmathzeroskips \\noindent \\[",
            "\\]\\texmathfence}",
        ),
        Placement::Env => (
            "\\setbox0\\vbox{\\hsize=\\linewidth \\texmathzeroskips \\noindent ",
            "\\texmathfence}",
        ),
        // the fence expands to nothing, so `\unskip` removes the glue of
        // the space that ends the source's last line (§362)
        Placement::Text => ("\\setbox0\\hbox{", "\\texmathfence\\unskip}"),
    };
    let input_end = head.len() + input.len();
    (
        format!("{head}{input}{tail}\\texmathclose\\texmathend"),
        input_end,
    )
}
