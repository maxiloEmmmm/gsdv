//! The lines of a file from its end backwards, in blocks, never the whole file in memory.
use std::fs::File;
use std::io::{Read, Result, Seek, SeekFrom};
use std::path::Path;

/// Bytes read at a time.
const BLOCK: u64 = 256 * 1024;
/// Longest line kept, e.g. an inline image of 9 MB is dropped: its rest is no JSON row.
const LONGEST: usize = 4 * 1024 * 1024;

/// A file read line by line towards its start, e.g. "a\nb\n" -> b, then a.
pub(super) struct Lines {
    /// The file.
    file: File,
    /// Where reading ends, e.g. 0.
    start: u64,
    /// File position of the first byte of `buffer`.
    at: u64,
    /// The bytes read and not given out yet, without the newline of the last line.
    buffer: Vec<u8>,
}

impl Lines {
    /// The lines of `path` between position `start` and `before` (None: the end). Example:
    /// ("a\nb\nc\n", 0, Some(4)) -> b, then a.
    pub(super) fn open(path: &Path, start: u64, before: Option<u64>) -> Result<Self> {
        let file = File::open(path)?;
        let end = file.metadata()?.len();
        Ok(Self {
            file,
            start,
            at: before.unwrap_or(end).min(end).max(start),
            buffer: Vec::new(),
        })
    }

    /// The next line towards the start with its file position; None at the start. Example:
    /// "a\nb\n" -> (2, "b"), then (0, "a"), then None.
    pub(super) fn previous(&mut self) -> Result<Option<(u64, Vec<u8>)>> {
        loop {
            if let Some(end) = self.buffer.iter().rposition(|byte| *byte == b'\n') {
                let line = self.buffer.split_off(end + 1);
                self.buffer.pop();
                if line.is_empty() {
                    continue;
                }
                return Ok(Some((self.at + end as u64 + 1, line)));
            }
            if self.at == self.start {
                let line = std::mem::take(&mut self.buffer);
                return Ok((!line.is_empty()).then_some((self.at, line)));
            }
            if self.buffer.len() > LONGEST {
                self.buffer.clear();
            }
            let from = self.at.saturating_sub(BLOCK).max(self.start);
            let mut block = vec![0; (self.at - from) as usize];
            self.file.seek(SeekFrom::Start(from))?;
            self.file.read_exact(&mut block)?;
            block.append(&mut self.buffer);
            self.buffer = block;
            self.at = from;
        }
    }
}
