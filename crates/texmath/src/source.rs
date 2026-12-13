//! A formula's source as TeX reads it: the bytes of its in-memory file,
//! and the mapping from TeX's input position (line, column) back to a
//! character offset in the caller's string.

/// The source of one formula.
pub(crate) struct Source<'a> {
    /// The caller's text.
    text: &'a str,
    /// The file TeX reads: `text` with tabs and carriage returns made
    /// blanks, so that every byte keeps its offset.
    bytes: Vec<u8>,
    /// Byte offset of each line TeX reads (line `n` starts at `[n-1]`).
    line_starts: Vec<usize>,
    /// Byte length without trailing white space: content ends here.
    content_end: usize,
}

impl<'a> Source<'a> {
    /// Splits `text` into the lines `input_ln` will read. A tab or a
    /// carriage return becomes a blank (LaTeX gives `^^I` catcode 10, and
    /// a `\r\n` line end is a line end); rtex reads other control
    /// characters as tex.web does.
    /// Example: `"a\r\nb"` -> bytes `"a \nb"`, lines at 0 and 3.
    pub(crate) fn new(text: &'a str) -> Source<'a> {
        let bytes: Vec<u8> = text
            .bytes()
            .map(|b| if b == b'\t' || b == b'\r' { b' ' } else { b })
            .collect();
        let mut line_starts = vec![0];
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' && i + 1 < bytes.len() {
                line_starts.push(i + 1);
            }
        }
        let content_end = text.trim_end().len();
        Source {
            text,
            bytes,
            line_starts,
            content_end,
        }
    }

    /// The bytes of the formula's file. Example: `"x"` -> `b"x"`.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The byte offset of TeX's position `column` (characters read) on
    /// line `line`, at most the end of that line.
    /// Example: `"ab\ncd"`, line 2, column 1 -> `4`.
    pub(crate) fn byte_offset(&self, line: i32, column: i32) -> usize {
        let Some(&start) = self.line_starts.get((line.max(1) - 1) as usize) else {
            return self.bytes.len();
        };
        let end = self.bytes[start..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(self.bytes.len(), |n| start + n);
        (start + column.max(0) as usize).min(end)
    }

    /// The end of the source in bytes. Example: `"ab"` -> `2`.
    pub(crate) fn len(&self) -> usize {
        self.bytes.len()
    }

    /// `true` when nothing but white space follows byte `offset`.
    /// Example: `"a} "`, offset 2 -> `true`.
    pub(crate) fn is_at_end(&self, offset: usize) -> bool {
        offset >= self.content_end
    }

    /// The character offset of byte `offset`, rounded up to a character
    /// boundary. Example: `"αx"`, byte 2 -> `1`.
    pub(crate) fn char_offset(&self, offset: usize) -> usize {
        let mut b = offset.min(self.text.len());
        while !self.text.is_char_boundary(b) {
            b += 1;
        }
        self.text[..b].chars().count()
    }

    /// `true` when the source ends with an escape character that starts
    /// nothing yet: an odd run of `\` at the very end (white space after
    /// it would make it a control space). Example: `"x = \"` -> `true`,
    /// `"x \\"` -> `false`.
    pub(crate) fn ends_with_lone_escape(&self) -> bool {
        let run = self.text.bytes().rev().take_while(|&b| b == b'\\').count();
        run % 2 == 1
    }

    /// The name of the control word the source ends inside: `\` (an
    /// escape, not the second half of `\\`) and letters with nothing after
    /// them, so that more letters may still extend the name.
    /// Example: `"x + \mat"` -> `Some("mat")`, `"\R "` -> `None`, `"\\ab"` -> `None`.
    pub(crate) fn trailing_control_word(&self) -> Option<&str> {
        let t = self.text.as_bytes();
        let letters = t
            .iter()
            .rev()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        if letters == 0 || letters == t.len() {
            return None;
        }
        let before = &t[..t.len() - letters];
        let run = before.iter().rev().take_while(|&&b| b == b'\\').count();
        (run % 2 == 1).then(|| &self.text[t.len() - letters..])
    }
}
