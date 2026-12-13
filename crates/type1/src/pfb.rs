//! PFB segment framing (Adobe Technical Note #5040 "Supporting Downloadable
//! PostScript Language Fonts", §3.3 "IBM PC Format"). A PFB file is a list
//! of segments, each `128, type, length (4 bytes, least significant first),
//! data`; type 1 is ASCII text, type 2 binary data, type 3 the end of file.
//! "There can be any number of segments in the file; lengths can be odd
//! numbers, and there can be several sequential segments of the same type."
//!
//! Joining the payloads gives the font program as a PostScript interpreter
//! would read it after downloading: the clear text up to `eexec`, then the
//! eexec bytes in binary form (black book §7.2 accepts binary as well as
//! hexadecimal eexec input). A PFA file already is that program.

use std::borrow::Cow;

use crate::error::Error;

/// §3.3 byte 1 of a segment header: "always 128".
const SEGMENT_MARK: u8 = 128;
/// §3.3 segment type: ASCII text.
const TYPE_ASCII: u8 = 1;
/// §3.3 segment type: binary data.
const TYPE_BINARY: u8 = 2;
/// §3.3 segment type: end of file.
const TYPE_EOF: u8 = 3;

/// Returns the font program inside a PFB (payloads joined) or a PFA (as is).
/// A PFB ending without a type-3 segment, exactly at a segment boundary,
/// is accepted.
/// Example: `[128,1,2,0,0,0,b'%',b'!',128,3]` -> `b"%!"`; `b"%!PS..."` -> same bytes.
pub fn program(data: &[u8]) -> Result<Cow<'_, [u8]>, Error> {
    if data.first() != Some(&SEGMENT_MARK) {
        return Ok(Cow::Borrowed(data));
    }
    let mut out = Vec::with_capacity(data.len());
    let mut pos = 0;
    while pos < data.len() {
        let header = data
            .get(pos..pos + 2)
            .ok_or(Error::Pfb("truncated segment header"))?;
        if header[0] != SEGMENT_MARK {
            return Err(Error::Pfb("segment does not start with 128"));
        }
        match header[1] {
            TYPE_EOF => break,
            TYPE_ASCII | TYPE_BINARY => {}
            _ => return Err(Error::Pfb("unknown segment type")),
        }
        let len = data
            .get(pos + 2..pos + 6)
            .ok_or(Error::Pfb("truncated segment length"))?;
        // Bytes 3-6: "length of data segment, with byte 6 as the most significant byte".
        let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
        let start = pos + 6;
        let end = start
            .checked_add(len)
            .ok_or(Error::Pfb("segment length overflows"))?;
        out.extend_from_slice(
            data.get(start..end)
                .ok_or(Error::Pfb("truncated segment data"))?,
        );
        pos = end;
    }
    Ok(Cow::Owned(out))
}

#[cfg(test)]
#[path = "pfb_test.rs"]
mod tests;
