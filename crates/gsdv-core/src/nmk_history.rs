//! When each change, and each mark of an M, was in which phase: the past the overview draws. The
//! journal keeps it as `phase` rows; [`read`] takes them from `events.jsonl` and its rotated
//! `.1` once, and the runtime adds each row it writes from then on ([`History::note`]).
use crate::nmk_read::{Phase, Stage, Why};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::Path;

/// From when on a change was in a stage, e.g. {at: 10:32, stage: Dev because of 「重名」}.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    /// Unix ms when gsdv saw it.
    at: u64,
    /// Unix ms since when the ledger says it lasts; only used where nothing is known before,
    /// e.g. the first row an upgraded gsdv writes about c34.
    since: Option<u64>,
    /// The stage; None from when it ended or gsdv did not run.
    stage: Option<Stage>,
}

/// One stretch in one phase, e.g. Verify from 10:29 to 10:32.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span<'a> {
    /// The phase.
    pub phase: Phase,
    /// The last reason known in it, e.g. Case("重名").
    pub why: Option<&'a Why>,
    /// Unix ms when it began.
    pub from: u64,
    /// Unix ms when it ended; None while it lasts.
    pub to: Option<u64>,
}

/// The phases of everything the journal knows, by change ID ("c34") or M mark ("m1/behind").
#[derive(Debug, Clone, Default)]
pub struct History {
    /// Oldest first per subject.
    marks: BTreeMap<String, Vec<Mark>>,
}

/// A `phase` row of the journal, e.g. {"at":…,"ev":"phase","of":"c34","phase":"dev"}.
#[derive(Deserialize)]
struct PhaseRow {
    /// Unix ms.
    at: u64,
    /// Its subject, e.g. "c34" or "m1/behind".
    of: String,
    /// The ledger's own time of it, when it is older than the row.
    #[serde(default)]
    since: Option<u64>,
    /// The phase; None: over.
    #[serde(default)]
    phase: Option<Phase>,
    /// Its reason.
    #[serde(default)]
    why: Option<Why>,
}

/// The time of any journal row, e.g. {"at":1764633600123,…}.
#[derive(Deserialize)]
struct RowTime {
    /// Unix ms.
    at: u64,
}

impl History {
    /// Add what gsdv sees now about `of`. Example: ("c34", 10:32, None, Some(Dev)) -> its Verify
    /// ends at 10:32.
    pub fn note(&mut self, of: &str, at: u64, since: Option<u64>, stage: Option<Stage>) {
        let marks = self.marks.entry(of.to_owned()).or_default();
        marks.push(Mark { at, since, stage });
    }

    /// Everything going on ends at `at`: gsdv did not run from then on. Example: c34 in Dev, the
    /// last row before a restart at 22:10 -> Dev ends at 22:10.
    fn pause(&mut self, at: u64) {
        for marks in self.marks.values_mut() {
            if marks.last().is_some_and(|mark| mark.stage.is_some()) {
                marks.push(Mark {
                    at,
                    since: None,
                    stage: None,
                });
            }
        }
    }

    /// Put what the journal file holds before what this process noted, which has everything since
    /// it began. Example: file [Dev 10:00, Verify 10:30], noted [Verify 10:30, Dev 10:32] -> [Dev,
    /// Verify, Dev].
    pub fn absorb(&mut self, file: History) {
        for (of, mut marks) in file.marks {
            let noted = self.marks.entry(of).or_default();
            if let Some(first) = noted.first() {
                marks.retain(|mark| mark.at < first.at);
            }
            marks.append(noted);
            *noted = marks;
        }
    }

    /// The stretches of `of`, oldest first; neighbours in one phase are one, with the last reason
    /// known. Example: "c34" -> [Dev 10:00-10:29, Verify 10:29-10:32, Dev 10:32- because of
    /// 「重名」]; unknown -> [].
    pub fn spans(&self, of: &str) -> Vec<Span<'_>> {
        let mut spans: Vec<Span<'_>> = Vec::new();
        for mark in self.marks.get(of).into_iter().flatten() {
            let from = match mark.since {
                Some(since) if spans.is_empty() => since.min(mark.at),
                _ => mark.at,
            };
            let open = spans.last_mut().filter(|span| span.to.is_none());
            match (open, &mark.stage) {
                (Some(span), Some(stage)) if span.phase == stage.phase => {
                    if stage.why.is_some() {
                        span.why = stage.why.as_ref();
                    }
                    continue;
                }
                (Some(span), _) => span.to = Some(from),
                (None, _) => {}
            }
            if let Some(stage) = &mark.stage {
                spans.push(Span {
                    phase: stage.phase,
                    why: stage.why.as_ref(),
                    from,
                    to: None,
                });
            }
        }
        spans
    }
}

/// The history the journal at `journal` holds, its rotated `.1` first; missing files hold
/// nothing. An `open` row ends what went on at the row before it: gsdv did not run in between.
/// Blocking file IO: run it off the drain. Example: <dir>/events.jsonl -> {c34: [Dev, Verify,
/// Dev]}.
pub fn read(journal: &Path) -> std::io::Result<History> {
    let mut history = History::default();
    let mut rotated = journal.as_os_str().to_owned();
    rotated.push(".1");
    // The row before the current one, for the time gsdv last ran.
    let mut before: Vec<u8> = Vec::new();
    for path in [Path::new(&rotated), journal] {
        let file = match std::fs::File::open(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            other => other?,
        };
        let mut reader = std::io::BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            // Most rows are about other things: only the ones that name these events are parsed.
            let text = std::str::from_utf8(&line).unwrap_or_default();
            if text.contains("\"ev\":\"phase\"") {
                if let Ok(row) = serde_json::from_str::<PhaseRow>(text) {
                    let stage = row.phase.map(|phase| Stage {
                        phase,
                        why: row.why,
                    });
                    history.note(&row.of, row.at, row.since, stage);
                }
            } else if text.contains("\"ev\":\"open\"")
                && let Ok(row) = serde_json::from_slice::<RowTime>(&before)
            {
                history.pause(row.at);
            }
            std::mem::swap(&mut before, &mut line);
            line.clear();
        }
    }
    Ok(history)
}
