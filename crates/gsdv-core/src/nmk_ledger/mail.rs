//! Mail: content only gsdv keeps. Only M has a mailbox; mail for a K hangs on a change and
//! reaches whichever K the M declared on it. N and Main have none. Reading marks read.
use super::{AgentRole, Ledger, LedgerError, require_text};
use serde::{Deserialize, Serialize};

/// What a mail is about, e.g. a changed document of a node the M owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailKind {
    /// A spec node the M owns changed: the work trigger.
    DocChange,
    /// A standing fact (machine, account, agreement) covering the change was written: the change's
    /// document and plan stay as they are.
    Fact,
    /// A Main gave the M a node: its unfinished steps, now the M's.
    Assigned,
    /// A step a plain agent handed over (`gsdv spec submit`).
    Request,
    /// The user's answer to a question of the M or of a K.
    Answer,
    /// A question of the M or of a K was withdrawn by someone else.
    Withdrawn,
    /// A delivery no longer merges into its target.
    Conflict,
    /// The M came back: which K to bring back and on what.
    Resume,
    /// The run of a delivery's tests on the change failed.
    VerifyFailed,
    /// Everything a K waited for with `depend` is satisfied.
    DependencyMet,
    /// A delivery round of the change was sent back.
    Returned,
    /// The change landed on its target branch.
    Landed,
    /// The change was cancelled (by a Main, an N, or a deletion of its node).
    Cancelled,
    /// Its document became inactive: the change stops where it is.
    Paused,
    /// The user's words changed the expected result of cases of the change (`amend`).
    Amended,
    /// A delivery round waits for the M to read its diff and accept or return it.
    Review,
    /// An accepted change cannot land until something is cleared and the M continues it.
    LandHeld,
    /// Tests the K handed in for a test machine have ended.
    TestsDone,
    /// A machine the K borrowed: it has it now, its time is nearly over, or it was taken back.
    Machine,
    /// The change's target branch was rewritten (e.g. `git pull --rebase`): its K merges the
    /// new target before delivering.
    TargetRewritten,
}

impl MailKind {
    /// Whether mail of this kind on a change waits for a K that stopped, which only the M can wake,
    /// or has to stop one at work: it is told at once. Example: VerifyFailed -> true; Landed, DocChange -> false.
    fn stopped_k(self) -> bool {
        matches!(
            self,
            Self::VerifyFailed
                | Self::Returned
                | Self::Conflict
                | Self::Answer
                | Self::Paused
                | Self::TestsDone
                | Self::Machine
        )
    }
}

/// One mail, oldest first in [`Ledger::mail`], e.g. #7 to m1 on c34: "n1 changed …".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mail {
    /// Sequence number, increasing, e.g. 7.
    pub seq: u64,
    /// The M whose mailbox holds it, e.g. "m1".
    pub m: String,
    /// The change it hangs on, read by the K declared there, e.g. Some("c34"); None for the
    /// M's own mail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// What it is about.
    pub kind: MailKind,
    /// Full text.
    pub text: String,
    /// Unix milliseconds when it was written.
    pub at: u64,
    /// The M has read it in full, or seen it summarized under its K. Read mail leaves the
    /// ledger for the journal once it is of no use ([`Ledger::take_read_mail`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_m: bool,
    /// The K declared on its change read it; one mail is read by one K once, also when the
    /// change moves to another K.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_k: bool,
}

/// A K the M should wake: its change has mail it has not read, e.g. {k13, c34, 2, [Returned]}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wake {
    /// The K label, e.g. "k13".
    pub k: String,
    /// Its change with new mail, e.g. "c34".
    pub change: String,
    /// Mail on that change the K has not read, e.g. 2.
    pub unread: usize,
    /// What that mail is about, each kind once in mail order, e.g. [DocChange, Returned]: the M
    /// tells what needs the K from what only ends the change.
    pub kinds: Vec<MailKind>,
}

/// What an M's `inbox` shows, e.g. {mail: [doc change of s1], wake: [k13 c34 2]}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MInbox {
    /// Its own new mail in full: no change, or a change no K is declared on.
    pub mail: Vec<Mail>,
    /// New mail on declared changes, summarized per K and change.
    pub wake: Vec<Wake>,
}

impl Ledger {
    /// Drop the Resume mail an M has not read: the one of a handover takes its place. Example: m1
    /// restarted twice without reading, then moved to another CLI -> only the handover's mail.
    pub fn drop_unread_resume(&mut self, m: &str) {
        self.mail
            .retain(|mail| mail.m != m || mail.kind != MailKind::Resume || mail.read_m);
    }

    /// Append a mail to an M's mailbox and return its sequence number. Example: ("m1",
    /// Some("c34"), DocChange, "n1 changed …", at) -> 7; a change of m2 -> Err(ChangeOfOtherM).
    pub fn append_mail(
        &mut self,
        m: &str,
        change: Option<&str>,
        kind: MailKind,
        text: &str,
        at: u64,
    ) -> Result<u64, LedgerError> {
        require_text(text)?;
        self.agent_as(m, AgentRole::M)?;
        if let Some(id) = change {
            let owner = &self
                .changes
                .get(id)
                .ok_or_else(|| LedgerError::UnknownChange(id.to_owned()))?
                .m;
            if owner != m {
                return Err(LedgerError::ChangeOfOtherM {
                    change: id.to_owned(),
                    m: owner.clone(),
                });
            }
        }
        self.serials.mail += 1;
        let seq = self.serials.mail;
        self.mail.push_back(Mail {
            seq,
            m: m.to_owned(),
            change: change.map(str::to_owned),
            kind,
            text: text.to_owned(),
            at,
            read_m: false,
            read_k: false,
        });
        Ok(seq)
    }

    /// Add a line to a mail not read yet, e.g. (9, "快照已换成最新 …") -> #9 ends in that line.
    pub fn add_to_mail(&mut self, seq: u64, line: &str) {
        if let Some(mail) = self.mail.iter_mut().find(|mail| mail.seq == seq) {
            mail.text.push('\n');
            mail.text.push_str(line);
        }
    }

    /// The K a mail goes to: the one declared on its change, e.g. mail on c34 -> Some("k13");
    /// the M's own mail or an undeclared change -> None.
    fn mail_k(&self, mail: &Mail) -> Option<&str> {
        self.change_k(mail.change.as_deref()?)
    }

    /// New mail for an M (the "未读 N 条" line), e.g. "m1" -> 3.
    pub fn unread_m(&self, m: &str) -> usize {
        self.mail
            .iter()
            .filter(|mail| mail.m == m && !mail.read_m)
            .count()
    }

    /// Whether an M is to be told of mail it has not read: one a stopped K waits for
    /// ([`MailKind::stopped_k`]) at once, any other when written at or before `waited` (Unix
    /// ms). Example: "m1" with a failed run on c34 just now -> true; only a landing just now
    /// -> false, 30 s later -> true.
    pub fn tell_m(&self, m: &str, waited: u64) -> bool {
        self.mail
            .iter()
            .filter(|mail| mail.m == m && !mail.read_m)
            .any(|mail| mail.at <= waited || (mail.change.is_some() && mail.kind.stopped_k()))
    }

    /// The M wrote mail `seq` itself (its own return): it needs no telling, the K still reads
    /// it. Example: #9 returned by m1 -> unread_m("m1") without #9.
    pub fn own_mail(&mut self, seq: u64) {
        if let Some(mail) = self.mail.iter_mut().find(|mail| mail.seq == seq) {
            mail.read_m = true;
        }
    }

    /// New mail for K `k` of M `m`: unread mail on its declared changes, e.g. ("m1", "k13")
    /// -> 2.
    pub fn unread_k(&self, m: &str, k: &str) -> usize {
        let changes = self.k_changes(m, k);
        self.mail
            .iter()
            .filter(|mail| mail.m == m && !mail.read_k)
            .filter(|mail| mail.change.as_deref().is_some_and(|c| changes.contains(c)))
            .count()
    }

    /// Take out the read mail of `m` that has no use left: its own (no change), and mail on
    /// its closed changes read by the K declared there, or by the M when none is. Unread mail
    /// and mail on open changes stay. Example: #3 (own, read), #5 on landed c34 (read by k13),
    /// #6 on c34 unread, #7 on open c40 read -> [#3, #5].
    pub fn take_read_mail(&mut self, m: &str) -> Vec<Mail> {
        let all = std::mem::take(&mut self.mail);
        let done = |mail: &Mail| match mail.change.as_deref() {
            None => mail.read_m,
            Some(change) => {
                let closed = self.changes.get(change).is_none_or(|c| !c.is_open());
                closed && (mail.read_k || (mail.read_m && self.change_k(change).is_none()))
            }
        };
        let (taken, kept): (Vec<Mail>, Vec<Mail>) =
            all.into_iter().partition(|mail| mail.m == m && done(mail));
        self.mail = kept.into();
        taken
    }

    /// An M reads its inbox: its own new mail in full, new mail on declared changes as one
    /// line per K and change; all of it is then read for the M. Example: n1 changed s1 (no
    /// change) and c34 (k13) got 2 returns -> {mail: [s1], wake: [k13 c34 2 [Returned]]}, then
    /// unread_m = 0.
    pub fn read_inbox_m(&mut self, m: &str) -> MInbox {
        let inbox = self.inbox_m(m);
        for mail in self.mail.iter_mut().filter(|mail| mail.m == m) {
            mail.read_m = true;
        }
        inbox
    }

    /// What [`Self::read_inbox_m`] gives, nothing marked read: a look from outside. Example: 1 unread ->
    /// that mail, and unread_m is still 1.
    pub fn inbox_m(&self, m: &str) -> MInbox {
        let mut inbox = MInbox::default();
        let mut wake: Vec<(String, String)> = Vec::new();
        for mail in self.mail.iter().filter(|mail| mail.m == m && !mail.read_m) {
            match self.mail_k(mail) {
                None => inbox.mail.push(mail.clone()),
                Some(k) => {
                    let pair = (k.to_owned(), mail.change.clone().unwrap_or_default());
                    if !wake.contains(&pair) {
                        wake.push(pair);
                    }
                }
            }
        }
        wake.sort_by_key(|(k, change)| (super::serial_of(k), super::serial_of(change)));
        inbox.wake = wake
            .into_iter()
            .map(|(k, change)| {
                let mut unread = 0;
                let mut kinds = Vec::new();
                for mail in &self.mail {
                    if mail.change.as_deref() == Some(&change) && !mail.read_k {
                        unread += 1;
                        if !kinds.contains(&mail.kind) {
                            kinds.push(mail.kind);
                        }
                    }
                }
                Wake {
                    k,
                    change,
                    unread,
                    kinds,
                }
            })
            .collect();
        inbox
    }

    /// K `k` of M `m` reads its inbox: all unread mail on its declared changes in full, oldest
    /// first; it is then read for the K and needs no waking by the M. Example: ("m1", "k13")
    /// with 2 on c34 -> those 2, then unread_k = 0.
    pub fn read_inbox_k(&mut self, m: &str, k: &str) -> Vec<Mail> {
        let mut read = self.inbox_k(m, k);
        let seqs: std::collections::BTreeSet<u64> = read.iter().map(|mail| mail.seq).collect();
        for mail in self.mail.iter_mut().filter(|mail| seqs.contains(&mail.seq)) {
            mail.read_k = true;
            mail.read_m = true;
        }
        for mail in &mut read {
            mail.read_k = true;
            mail.read_m = true;
        }
        read
    }

    /// What [`Self::read_inbox_k`] gives, nothing marked read. Example: ("m1", "k13") with 2 on c34 ->
    /// those 2, and unread_k is still 2.
    pub fn inbox_k(&self, m: &str, k: &str) -> Vec<Mail> {
        let changes = self.k_changes(m, k);
        let mail = self.mail.iter().filter(|mail| mail.m == m && !mail.read_k);
        mail.filter(|mail| mail.change.as_deref().is_some_and(|c| changes.contains(c)))
            .cloned()
            .collect()
    }
}
