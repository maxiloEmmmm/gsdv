//! The tail of a workspace's NMK event journal (`events.jsonl`, then its rotated `.1`), read
//! backwards in chunks so `log` costs the rows it shows, not the file. Blocking file IO: run it
//! off the drain.
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Bytes read per step backwards, e.g. 64 KiB.
const CHUNK: u64 = 64 * 1024;

/// Which journal rows `log` shows, e.g. {change: Some("c34"), agent: None, limit: 30}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogFilter {
    /// Rows about this change: its `change` field, or any field naming it, e.g. "c34".
    pub change: Option<String>,
    /// Rows of this agent; an M also gets its K's rows ("m1" matches "m1:k13").
    pub agent: Option<String>,
    /// Newest rows kept, e.g. 30.
    pub limit: usize,
}

impl LogFilter {
    /// Whether a row passes. Example: {agent: "m1"} and {"agent":"m1:k13"} -> true;
    /// {change: "c3"} and {"op":"start","change":"c34"} -> false.
    pub fn matches(&self, row: &Value) -> bool {
        let agent_ok = self.agent.as_deref().is_none_or(|agent| {
            row.get("agent").and_then(Value::as_str).is_some_and(|who| {
                who == agent
                    || who
                        .strip_prefix(agent)
                        .is_some_and(|rest| rest.starts_with(':'))
            })
        });
        let change_ok = self
            .change
            .as_deref()
            .is_none_or(|change| names(row, change));
        agent_ok && change_ok
    }
}

/// Whether any string in a row equals `id`, e.g. ({"change":"c34"}, "c34") -> true;
/// ({"waits":["c34","d2"]}, "c34") -> true; ({"change":"c345"}, "c34") -> false.
fn names(value: &Value, id: &str) -> bool {
    match value {
        Value::String(text) => text == id,
        Value::Array(items) => items.iter().any(|item| names(item, id)),
        Value::Object(map) => map.values().any(|item| names(item, id)),
        _ => false,
    }
}

/// The newest `filter.limit` matching rows of the journal at `journal` (and its rotated
/// `.1` when the current file has too few), oldest first; a missing file has none.
/// Example: (<dir>/events.jsonl, {agent: m1, limit: 2}) -> [{"ev":"busy",…}, {"ev":"cmd",…}].
pub fn tail(journal: &Path, filter: &LogFilter) -> std::io::Result<Vec<Value>> {
    let mut newest_first = Vec::new();
    let mut rotated = journal.as_os_str().to_owned();
    rotated.push(".1");
    for path in [journal, Path::new(&rotated)] {
        if newest_first.len() >= filter.limit {
            break;
        }
        match scan_back(path, filter, &mut newest_first) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            other => other?,
        }
    }
    newest_first.reverse();
    Ok(newest_first)
}

/// Read one file from its end, pushing matching rows newest first until `filter.limit` rows
/// are in `out`. Example: a file of rows a, b, c and limit 2 -> out [c, b].
fn scan_back(path: &Path, filter: &LogFilter, out: &mut Vec<Value>) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    let mut end = file.metadata()?.len();
    // The start of the line cut by the previous chunk's lower edge.
    let mut carry: Vec<u8> = Vec::new();
    while end > 0 && out.len() < filter.limit {
        let start = end.saturating_sub(CHUNK);
        let mut chunk = vec![0; (end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&carry);
        let mut lines: Vec<&[u8]> = chunk.split(|byte| *byte == b'\n').collect();
        // Above the chunk's first newline the line goes on in the bytes not read yet.
        let first = if start > 0 {
            lines.remove(0).to_vec()
        } else {
            Vec::new()
        };
        for line in lines.into_iter().rev() {
            let Ok(row) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if filter.matches(&row) {
                out.push(row);
                if out.len() >= filter.limit {
                    return Ok(());
                }
            }
        }
        carry = first;
        end = start;
    }
    Ok(())
}
