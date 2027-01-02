//! A workspace's ledger as the runtime holds it: read once with the workspace (off the event
//! drain), changed only in the drain through [`LedgerFile::edit`], and written by the workspace
//! store writer whenever its revision moved past the one on disk.
use super::{Ledger, store};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The ledger of one workspace with its file and revisions, e.g. rev 3, saved 2 -> the writer
/// owes one write.
#[derive(Debug, Clone)]
pub struct LedgerFile {
    /// Where it is written, e.g. ~/.gsdv/nmk/<hash>/ledger.json; None without a home directory
    /// (then it is never written).
    path: Option<PathBuf>,
    /// The ledger, or why ledger.json could not be read: NMK stays off for the workspace and the
    /// file is never overwritten, e.g. Err("ledger.json: expected value at line 1 column 1").
    ledger: Result<Arc<Ledger>, String>,
    /// The file existed when it was read; a ledger that never reached the disk is written once
    /// NMK starts.
    on_disk: bool,
    /// Bumped by every change, e.g. 3 after three changes since it was read.
    rev: u64,
    /// The revision the writer last wrote, e.g. 2.
    saved: u64,
}

/// One ledger the store writer owes, taken from [`LedgerFile::unsaved`].
#[derive(Debug, Clone)]
pub struct LedgerWrite {
    /// The file, e.g. ~/.gsdv/nmk/<hash>/ledger.json.
    pub path: PathBuf,
    /// The revision it holds, e.g. 3.
    pub rev: u64,
    /// The ledger as of that revision.
    pub ledger: Arc<Ledger>,
}

/// Finished records of one ledger whose files the store writer wrote, e.g. ["c30", "d81"].
#[derive(Debug, Clone)]
pub struct DoneWritten {
    /// The ledger they were written from.
    pub write: LedgerWrite,
    /// The records, by ID.
    pub ids: Vec<String>,
}

impl LedgerFile {
    /// Read the ledger of `workspace` (blocking file IO: call it where the store is read).
    /// Example: no ledger.json -> an empty ledger with NS Main, not yet on disk; broken JSON ->
    /// Err with the reason, and the file stays as it is.
    /// One with finished work still in it -> rev 1, owed to the disk.
    pub fn load(workspace: &Path) -> Self {
        let path = store::path(workspace);
        let (ledger, on_disk) = match &path {
            Some(file) => match store::load(file) {
                Ok(ledger) => (Ok(Arc::new(ledger)), file.exists()),
                Err(error) => (Err(format!("{}: {error}", file.display())), true),
            },
            None => (Ok(Arc::new(Ledger::default())), false),
        };
        // An older ledger still has its finished work in full: it owes the write that moves it out.
        let full = on_disk && ledger.as_ref().is_ok_and(|one| !one.finished().is_empty());
        Self {
            path,
            ledger,
            on_disk,
            rev: u64::from(full),
            saved: 0,
        }
    }

    /// A ledger whose workspace closed before its last change was written, reopened: it still
    /// owes that write. Example: close /w with rev 3 unsaved, reopen -> unsaved() is rev 3.
    pub fn reopened(write: LedgerWrite) -> Self {
        Self {
            path: Some(write.path),
            ledger: Ok(write.ledger),
            on_disk: true,
            rev: write.rev,
            saved: 0,
        }
    }

    /// Its file, e.g. ~/.gsdv/nmk/<hash>/ledger.json; None without a home directory.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The ledger, or why it could not be read. Example: a fresh workspace -> Ok(ledger with Main).
    pub fn get(&self) -> Result<&Ledger, &str> {
        self.ledger.as_deref().map_err(String::as_str)
    }

    /// The revision of the ledger in memory: a different value means it changed since, e.g. 3
    /// after three edits. Readers compare it to act once per change.
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Whether the ledger as of revision `rev` is on disk. Example: rev 3, saved 2 -> 2: true, 3: false.
    pub fn has_saved(&self, rev: u64) -> bool {
        rev <= self.saved
    }

    /// The ledger to change; the change is owed to the disk. Example: edit() then unsaved() ->
    /// Some(write of rev 1); an unreadable ledger -> Err and nothing owed.
    pub fn edit(&mut self) -> Result<&mut Ledger, String> {
        let ledger = self.ledger.as_mut().map_err(|error| error.clone())?;
        self.rev += 1;
        Ok(Arc::make_mut(ledger))
    }

    /// Whether NMK ever started on the workspace. Example: a workspace whose N:M:K view was opened
    /// once -> true, whichever view shows now; a fresh one -> false.
    pub fn started(&self) -> bool {
        self.on_disk
    }

    /// Owe a first write of a ledger that is not on disk yet (NMK started on the workspace).
    /// Example: fresh workspace -> ledger.json with NS Main at the next store write; a ledger
    /// read from its file -> nothing.
    pub fn ensure_on_disk(&mut self) {
        if !self.on_disk && self.ledger.is_ok() {
            self.on_disk = true;
            self.rev += 1;
        }
    }

    /// Whether the store writer owes it a write, e.g. rev 3, saved 2 -> true.
    pub fn owes(&self) -> bool {
        self.path.is_some() && self.ledger.is_ok() && self.rev > self.saved
    }

    /// The write the store writer owes, if any. Example: rev 3, saved 2 -> Some(rev 3); no home
    /// directory or nothing changed -> None.
    pub fn unsaved(&self) -> Option<LedgerWrite> {
        let ledger = self.ledger.as_ref().ok()?;
        let path = self.path.clone()?;
        (self.rev > self.saved).then(|| LedgerWrite {
            path,
            rev: self.rev,
            ledger: ledger.clone(),
        })
    }

    /// The writer wrote revision `rev`. Example: saved(3) after rev 3 -> unsaved() is None; a
    /// change made during the write stays owed.
    pub fn saved(&mut self, rev: u64) {
        self.saved = self.saved.max(rev);
    }
}

impl LedgerWrite {
    /// Write it atomically (blocking IO, on the writer's task). Example: a read-only NMK dir ->
    /// Err and the old ledger.json stays.
    pub fn write(&self) -> std::io::Result<()> {
        store::save(&self.path, &self.ledger)
    }
}
