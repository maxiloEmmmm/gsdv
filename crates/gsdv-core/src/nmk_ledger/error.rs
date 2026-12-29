//! Why a ledger operation was refused, e.g. an answer to a question of another agent.
use super::AgentRole;

/// A refused ledger operation; the ledger is unchanged. Example: binding n1 to an unknown M ->
/// `UnknownAgent("m9")`, "no agent m9".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    /// Blank text where a message is required.
    EmptyText,
    /// No NS with this ID, e.g. "search".
    UnknownNs(String),
    /// An NS with this ID already exists.
    NsExists(String),
    /// A removed NS is called so, and can come back, e.g. "Main".
    NsRemoved(String),
    /// Too long for a name (more than this many characters), or not one line.
    BadName(usize),
    /// Its name is not its own: that of a Main conversation is its NS's, that of a document's N the
    /// document's title, e.g. "n3".
    NamedAfter(String),
    /// Not a valid NS ID (lowercase ASCII letters, digits and '-'), e.g. "Bad Name".
    BadNsId(String),
    /// No agent with this ID, e.g. "m9".
    UnknownAgent(String),
    /// The agent exists but has another role, e.g. ("m1", N) for an N-only operation.
    WrongRole {
        /// The agent, e.g. "m1".
        id: String,
        /// The role the operation needs, e.g. N.
        want: AgentRole,
    },
    /// A Main conversation is created only with its NS, e.g. "c-main".
    MainAgentFixed(String),
    /// The N and the M are in different NS, e.g. ("n1", "m3").
    CrossNs {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m3".
        m: String,
    },
    /// The N is not bound to this M, e.g. ("n1", "m2").
    NotBound {
        /// The N, e.g. "n1".
        n: String,
        /// The M, e.g. "m2".
        m: String,
    },
    /// `--yes` on a "which M" item that recommends no M, e.g. ("d7", [m1, m2]).
    NoRecommendation {
        /// The item, e.g. "d7".
        question: String,
        /// The M to choose from, e.g. ["m1", "m2"].
        ms: Vec<String>,
    },
    /// No change with this ID, e.g. "c9".
    UnknownChange(String),
    /// The change belongs to another M, e.g. ("c34", "m2").
    ChangeOfOtherM {
        /// The change, e.g. "c34".
        change: String,
        /// Its M, e.g. "m2".
        m: String,
    },
    /// The change has landed or was cancelled, e.g. "c34".
    ChangeClosed(String),
    /// The change's delivery is accepted and landing: too late to change its cases, e.g. "c34".
    ChangeAccepted(String),
    /// Not a K label (`k` and digits), e.g. "worker1".
    BadKLabel(String),
    /// A K asks only about one of its M's changes.
    AskerNeedsChange,
    /// The K is not declared on that change by its M, e.g. ("m1:k14", "c34").
    NotDeclared {
        /// The K, e.g. "m1:k14".
        k: String,
        /// The change, e.g. "c34".
        change: String,
    },
    /// No question with this ID, e.g. "d9".
    UnknownQuestion(String),
    /// The question is no longer pending, e.g. "d155".
    QuestionClosed(String),
    /// Another agent talks this question over with the user, e.g. ("d155", "n3").
    NotYours {
        /// The question, e.g. "d155".
        question: String,
        /// Who answers it, e.g. "n3".
        by: String,
    },
    /// A "which M" item takes an M, --yes or --no, not a conclusion in words, e.g. "d7".
    NeedsVerdict(String),
    /// Only a "which M" item takes --yes or --no, e.g. "d8".
    NoVerdict(String),
    /// The gate item closes only by settling the test-machine lease, e.g. "d3".
    GateOpen(String),
    /// Only the asker or its NS's Main may withdraw, e.g. ("d155", "m2").
    NotAsker {
        /// The question, e.g. "d155".
        question: String,
        /// Who tried, e.g. "m2".
        by: String,
    },
}

impl std::fmt::Display for LedgerError {
    /// One-line reason for a command reply, e.g. Unbound("n1") -> "n1 is bound to no M".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyText => write!(f, "a nonempty text is required"),
            Self::UnknownNs(ns) => write!(f, "no NS {ns}"),
            Self::NsExists(ns) => write!(f, "NS {ns} already exists"),
            Self::NsRemoved(name) => write!(
                f,
                "a removed NS is called {name}: `ns new` with that name brings it back"
            ),
            Self::BadName(most) => write!(f, "a name is one line of at most {most} characters"),
            Self::NamedAfter(id) => write!(
                f,
                "{id} has no name of its own: a main dialogue is called as its NS (`ns rename`), the N of a document as the document"
            ),
            Self::BadNsId(ns) => {
                write!(f, "bad NS ID {ns:?}: use lowercase letters, digits and '-'")
            }
            Self::UnknownAgent(id) => write!(f, "no agent {id}"),
            Self::WrongRole { id, want } => write!(f, "{id} is not {}", want.title()),
            Self::MainAgentFixed(id) => {
                write!(f, "{id} is a Main conversation; it comes only with its NS")
            }
            Self::CrossNs { n, m } => write!(f, "{n} and {m} are in different NS"),
            Self::NotBound { n, m } => write!(f, "{n} is not bound to {m}"),
            Self::NoRecommendation { question, ms } => write!(
                f,
                "{question} recommends no M: `answer {question} M` names one of {}, `answer {question} --yes NAME` creates one",
                ms.join(", ")
            ),
            Self::UnknownChange(change) => write!(f, "no change {change}"),
            Self::ChangeOfOtherM { change, m } => write!(f, "{change} belongs to {m}"),
            Self::ChangeClosed(change) => write!(f, "{change} has landed or was cancelled"),
            Self::ChangeAccepted(change) => write!(
                f,
                "{change} is accepted and landing: too late to amend it. Edit the document; its M opens a new change for the step"
            ),
            Self::BadKLabel(label) => write!(f, "bad K name {label:?}: use k and digits, e.g. k13"),
            Self::AskerNeedsChange => write!(f, "a K asks about one of its changes"),
            Self::NotDeclared { k, change } => write!(f, "{k} is not declared on {change}"),
            Self::UnknownQuestion(id) => write!(f, "no question {id}"),
            Self::QuestionClosed(id) => write!(f, "{id} is no longer pending"),
            Self::NotYours { question, by } => write!(f, "{question} is answered by {by}"),
            Self::NeedsVerdict(id) => write!(f, "{id} takes an M's ID, --yes or --no"),
            Self::NoVerdict(id) => write!(f, "{id} takes a text answer"),
            Self::GateOpen(id) => write!(
                f,
                "{id} closes by itself once the test-machine lease is settled: `gsdv lease setup gsdv|local`, or the lease-acquire, lease-release, lease-take and lease-list targets in the workspace Makefile"
            ),
            Self::NotAsker { question, by } => {
                write!(f, "{by} did not ask {question} and is not its Main")
            }
        }
    }
}

impl std::error::Error for LedgerError {}
