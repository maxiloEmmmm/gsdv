//! Finished work outside the ledger: what was delivered and judged of a closed change, and the detail
//! and answer of a closed question, go to `done/<ID>.json` beside ledger.json, so the ledger holds what
//! is under way and one short record of everything else. The file holds the record as it was; it is
//! written before the ledger lets go of anything ([`LedgerWrite::write_done`]), stays for good, and is
//! read back when someone asks for that change or question ([`Finished`]).
use super::{Change, Delivery, Ledger, LedgerWrite, QState, Question, Review};
use crate::nmk_block::WaitTarget;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

/// The folder beside ledger.json.
const DIR: &str = "done";

/// Most files one write of the ledger brings along: each is synced to disk, and the other saves wait
/// for it. Letting go of them changes the ledger, so the next write takes the next ones.
const BATCH: usize = 32;

/// What the files of some finished records hold, read for one reply, e.g. of c30 and d81.
#[derive(Debug, Default)]
pub struct Finished {
    /// Of each change what it delivered and its rounds, e.g. {"c30": (…)}.
    changes: BTreeMap<String, (Option<Delivery>, Vec<Review>)>,
    /// Of each question its detail and, when it was answered, the answer, e.g. {"d81": (…)}.
    questions: BTreeMap<String, (Option<String>, Option<String>)>,
    /// What could not be read, in words, e.g. ["done/c30.json: No such file …"].
    pub failed: Vec<String>,
}

/// The file of a finished record, e.g. (…/ledger.json, "c30") -> …/done/c30.json.
fn file(ledger: &Path, id: &str) -> PathBuf {
    ledger.with_file_name(DIR).join(format!("{id}.json"))
}

impl Finished {
    /// Read the files of `ids` beside `ledger` (blocking). Example: (…/ledger.json, ["c30"]) -> what
    /// c30 delivered; a missing file -> named in `failed`, the others are there.
    pub fn read(ledger: &Path, ids: &[String]) -> Self {
        fn record<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
            let text = std::fs::read_to_string(path)?;
            serde_json::from_str(&text).map_err(io::Error::other)
        }
        let mut read = Self::default();
        for id in ids {
            let path = file(ledger, id);
            let one = match id.starts_with('c') {
                true => record::<Change>(&path).map(|change| {
                    let parts = (change.delivery, change.reviews);
                    read.changes.insert(id.clone(), parts);
                }),
                false => record::<Question>(&path).map(|question| {
                    let answer = match question.state {
                        QState::Answered { answer, .. } => Some(answer),
                        _ => None,
                    };
                    let parts = (question.detail, answer);
                    read.questions.insert(id.clone(), parts);
                }),
            };
            if let Err(error) = one {
                read.failed.push(format!("{}: {error}", path.display()));
            }
        }
        read
    }
}

impl Change {
    /// Whether its delivery and rounds may leave the ledger: it is closed, gsdv owes it nothing more
    /// and they are still here. Example: landed and checked off -> true; check-off owed -> false.
    fn finished(&self) -> bool {
        !self.is_open()
            && !self.tick_pending
            && self.verify.is_none()
            && !self.in_done
            && (self.delivery.is_some() || !self.reviews.is_empty())
    }
}

impl Question {
    /// Whether its detail and answer may leave the ledger: it is closed and they are still here.
    fn finished(&self) -> bool {
        let answer = matches!(&self.state, QState::Answered { answer, .. } if !answer.is_empty());
        self.state != QState::Pending && !self.in_done && (self.detail.is_some() || answer)
    }
}

impl Ledger {
    /// The finished changes and questions that are still here in full. A change waiting to land, and a
    /// question an open change waits for (the mail that lets it go on quotes the answer), are not
    /// finished. Example: c30 landed, d81 answered, d9 pending -> ["c30", "d81"].
    pub fn finished(&self) -> Vec<String> {
        let waited: BTreeSet<&str> = self
            .changes
            .values()
            .filter(|change| change.is_open())
            .flat_map(|change| change.blocks.iter().flat_map(|block| &block.waits_for))
            .filter(|target| matches!(target, WaitTarget::Question(_)))
            .map(WaitTarget::id)
            .collect();
        let changes = self.changes.iter();
        let changes = changes.filter(|(id, change)| change.finished() && !self.landing(id));
        let questions = self.questions.iter();
        let questions =
            questions.filter(|(id, one)| one.finished() && !waited.contains(id.as_str()));
        changes
            .map(|(id, _)| id.clone())
            .chain(questions.map(|(id, _)| id.clone()))
            .collect()
    }

    /// Whether record `id`, written to its file from the ledger as it was in `written`, may leave: it
    /// is still finished and nothing about it changed since. Example: c30 as written -> true; landed
    /// after all since it was written as cancelled -> false.
    pub fn may_let_go(&self, id: &str, written: &Self) -> bool {
        let change = match (self.changes.get(id), written.changes.get(id)) {
            (Some(now), Some(then)) => {
                now.finished()
                    && (&now.delivery, &now.reviews) == (&then.delivery, &then.reviews)
                    && (now.landed_at, &now.cancelled) == (then.landed_at, &then.cancelled)
            }
            _ => false,
        };
        let question = match (self.questions.get(id), written.questions.get(id)) {
            (Some(now), Some(then)) => now.finished() && now == then,
            _ => false,
        };
        change || question
    }

    /// Take the long parts of `ids` out: their files have them. Example: ["c30"] -> c30 without its
    /// delivery and rounds, marked `in_done`.
    pub fn let_go(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(change) = self.changes.get_mut(id) {
                change.delivery = None;
                change.reviews = Vec::new();
                change.in_done = true;
            }
            if let Some(question) = self.questions.get_mut(id) {
                question.detail = None;
                if let QState::Answered { answer, .. } = &mut question.state {
                    answer.clear();
                }
                question.in_done = true;
            }
        }
    }

    /// The ledger with the parts in `read` back in place, for a reply that shows them. Example: c30
    /// moved, its file read -> c30 with its delivery and rounds.
    pub fn filled(&self, read: Finished) -> Self {
        let mut full = self.clone();
        for (id, (delivery, reviews)) in read.changes {
            if let Some(change) = full.changes.get_mut(&id).filter(|change| change.in_done) {
                (change.delivery, change.reviews) = (delivery, reviews);
                change.in_done = false;
            }
        }
        for (id, (detail, answer)) in read.questions {
            if let Some(question) = full.questions.get_mut(&id).filter(|one| one.in_done) {
                question.detail = detail;
                question.in_done = false;
                if let (QState::Answered { answer: now, .. }, Some(answer)) =
                    (&mut question.state, answer)
                {
                    *now = answer;
                }
            }
        }
        full
    }
}

impl LedgerWrite {
    /// Write the files of the finished records this ledger still has in full ([`BATCH`] at a time), and
    /// return those that are safe on disk (blocking: the store writer calls it). One that could not be written stays in
    /// the ledger and is tried again with its next write. Example: c30 landed -> done/c30.json,
    /// ["c30"].
    pub fn write_done(&self) -> Vec<String> {
        let mut ids = self.ledger.finished();
        ids.truncate(BATCH);
        let Some(dir) = self.path.parent().filter(|_| !ids.is_empty()) else {
            return Vec::new();
        };
        if let Err(error) = std::fs::create_dir_all(dir.join(DIR)) {
            log::warn!("NMK keeps finished work in the ledger: {error}");
            return Vec::new();
        }
        let write = |id: &String| {
            let json = match (self.ledger.changes.get(id), self.ledger.questions.get(id)) {
                (Some(change), _) => serde_json::to_vec_pretty(change),
                (None, question) => serde_json::to_vec_pretty(&question),
            };
            let json = json.map_err(io::Error::other)?;
            crate::data::write_file_atomic(&file(&self.path, id), json)
        };
        ids.into_iter()
            .filter(|id| match write(id) {
                Ok(()) => true,
                Err(error) => {
                    log::warn!("NMK keeps {id} in the ledger: {error}");
                    false
                }
            })
            .collect()
    }
}
