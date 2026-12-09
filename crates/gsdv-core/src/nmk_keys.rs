//! Prompt edits recovered from encoded terminal input, for observing what a user typed.
//!
//! Both frontends encode keys natively (legacy bytes, kitty `CSI … u`, bracketed paste);
//! NMK only needs to know which bytes reached the prompt line and where Enter was pressed.

/// One edit recognized in a terminal input stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A byte appended to the prompt line (UTF-8 continuation bytes included).
    Byte(u8),
    /// Submit the prompt: `\r`, `\n` or kitty `ESC[13u`.
    Enter,
    /// Delete the previous character: BS, DEL or kitty `ESC[127u`.
    Erase,
    /// Clear the prompt line: Ctrl-U (legacy or kitty).
    Clear,
    /// An edit the observer cannot replay, e.g. an arrow key or a newline inside a paste.
    Other,
}

/// Split keyboard bytes into prompt edits.
///
/// Example: `b"do\x1b[13u"` -> `[Byte(b'd'), Byte(b'o'), Enter]`.
pub fn keys(bytes: &[u8]) -> Vec<Key> {
    let mut out = Vec::with_capacity(bytes.len());
    // Inside `ESC[200~ … ESC[201~` a newline is text, not a submit.
    let mut pasting = false;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        at += 1;
        if byte != 0x1b {
            out.push(match byte {
                _ if pasting => pasted(byte),
                b'\r' | b'\n' => Key::Enter,
                8 | 127 => Key::Erase,
                21 => Key::Clear,
                32..=126 | 128..=255 => Key::Byte(byte),
                _ => Key::Other,
            });
            continue;
        }
        match bytes.get(at) {
            Some(b'[') => {
                let (params, last, next) = csi(bytes, at + 1);
                at = next;
                match (params, last) {
                    (b"200", Some(b'~')) => pasting = true,
                    (b"201", Some(b'~')) => pasting = false,
                    (params, Some(b'u')) => out.push(kitty(params)),
                    _ => out.push(Key::Other),
                }
            }
            // SS3 (`ESC O A`) or Alt+key: one more byte belongs to the escape.
            Some(_) => {
                at += 1;
                out.push(Key::Other);
            }
            None => out.push(Key::Other),
        }
    }
    out
}

/// Classify one byte of pasted text. Example: b'a' -> Byte, b'\n' -> Other.
pub fn pasted(byte: u8) -> Key {
    match byte {
        32..=126 | 128..=255 => Key::Byte(byte),
        _ => Key::Other,
    }
}

/// Read a CSI sequence after `ESC [`: (parameters, final byte, next index).
///
/// Example: `b"13u"` from 0 -> (`b"13"`, Some(b'u'), 3).
fn csi(bytes: &[u8], start: usize) -> (&[u8], Option<u8>, usize) {
    let mut at = start;
    // Parameter and intermediate bytes end at the first final byte 0x40..=0x7e.
    while let Some(&byte) = bytes.get(at) {
        if (0x40..=0x7e).contains(&byte) {
            return (&bytes[start..at], Some(byte), at + 1);
        }
        at += 1;
    }
    (&bytes[start..], None, at)
}

/// Map a kitty `CSI code;mods u` key. Example: `b"13"` -> Enter, `b"117;5"` -> Clear.
fn kitty(params: &[u8]) -> Key {
    let text = std::str::from_utf8(params).unwrap_or_default();
    let mut fields = text.split(';');
    // Alternate keys follow ':' in each field; only the primary value matters.
    let number = |field: Option<&str>, default: u32| {
        field
            .and_then(|field| field.split(':').next())
            .filter(|value| !value.is_empty())
            .map_or(Some(default), |value| value.parse().ok())
    };
    let code = number(fields.next(), 0);
    let mods = number(fields.next(), 1);
    match (code, mods) {
        (Some(13), Some(1)) => Key::Enter,
        (Some(127), Some(1)) => Key::Erase,
        (Some(117), Some(5)) => Key::Clear,
        (Some(code @ 32..=126), Some(1)) => Key::Byte(code as u8),
        _ => Key::Other,
    }
}
