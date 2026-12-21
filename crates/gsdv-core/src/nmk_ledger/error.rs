//! Why a ledger operation was refused, e.g. a document change no M owns.
use super::AgentRole;

/// A refused ledger operation; the ledger is unchanged. Example: a document change on an
/// unowned node edited by a Main -> `NoOwner(node)`, "no M owns …: assign it to an M".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    /// Blank text where a message is required.
    EmptyText,
    /// No NS with this ID, e.g. "search".
    UnknownNs(String),
    /// An NS with this ID already exists.
    NsExists(String),
    /// Not a valid NS ID (lowercase ASCII letters, digits and '-'), e.g. "Bad Name".
    BadNsId(String),
    /// The default NS "main" cannot be removed.
    MainNsFixed,
    /// The NS still has N, M, open changes or pending questions, e.g. "search".
    NsNotEmpty(String),
    /// No agent with this ID, e.g. "m9".
    UnknownAgent(String),
    /// The agent exists but has another role, e.g. ("m1", N) for an N-only operation.
    WrongRole {
        /// The agent, e.g. "m1".
        id: String,
        /// The role the operation needs, e.g. N.
        want: AgentRole,
    },
    /// A Main conversation is created and removed only with its NS, e.g. "c-main".
    MainAgentFixed(String),
    /// The M still has open changes or pending questions, e.g. "m1".
    AgentBusy(String),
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
    /// No M owns the node and the editor's bindings give none, e.g. "shop#p1/t1/a1b2c3".
    NoOwner(String),
    /// No M owns the node and the editing N is bound to several, e.g. (node, [m1, m2]).
    Ambiguous {
        /// The node, e.g. "shop#p1/t1/a1b2c3".
        node: String,
        /// The editor's bound M, e.g. ["m1", "m2"].
        ms: Vec<String>,
    },
    /// Development starts from document changes; only smoke and research are requested.
    NotRequestKind,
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
    /// The question belongs to another NS than the answering Main, e.g. ("d155", "search").
    WrongNs {
        /// The question, e.g. "d155".
        question: String,
        /// Its NS, e.g. "search".
        ns: String,
    },
    /// Only the NS's focus (the item the user clicked last) is answerable.
    NotFocus {
        /// The question that was answered, e.g. "d150".
        question: String,
        /// The current focus, e.g. Some("d155").
        focus: Option<String>,
    },
    /// A proposal or stop confirmation takes confirm / reject, not a text answer, e.g. "d7".
    NeedsVerdict(String),
    /// Only proposals and stop confirmations take confirm / reject, e.g. "d8".
    NotProposal(String),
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
            Self::BadNsId(ns) => {
                write!(f, "bad NS ID {ns:?}: use lowercase letters, digits and '-'")
            }
            Self::MainNsFixed => write!(f, "the Main NS cannot be removed"),
            Self::NsNotEmpty(ns) => write!(
                f,
                "NS {ns} still has N, M, open changes or pending questions"
            ),
            Self::UnknownAgent(id) => write!(f, "no agent {id}"),
            Self::WrongRole { id, want } => write!(f, "{id} is not {}", want.title()),
            Self::MainAgentFixed(id) => {
                write!(f, "{id} is a Main conversation; it goes only with its NS")
            }
            Self::AgentBusy(id) => write!(f, "{id} still has open changes or pending questions"),
            Self::CrossNs { n, m } => write!(f, "{n} and {m} are in different NS"),
            Self::NotBound { n, m } => write!(f, "{n} is not bound to {m}"),
            Self::NoOwner(node) => write!(f, "no M owns {node}: assign it to an M"),
            Self::Ambiguous { node, ms } => write!(
                f,
                "no M owns {node} and the editor is bound to {}: assign it to one",
                ms.join(", ")
            ),
            Self::NotRequestKind => write!(
                f,
                "development starts from document changes; request only smoke or research"
            ),
            Self::UnknownChange(change) => write!(f, "no change {change}"),
            Self::ChangeOfOtherM { change, m } => write!(f, "{change} belongs to {m}"),
            Self::ChangeClosed(change) => write!(f, "{change} has landed or was cancelled"),
            Self::BadKLabel(label) => write!(f, "bad K name {label:?}: use k and digits, e.g. k13"),
            Self::AskerNeedsChange => write!(f, "a K asks about one of its changes"),
            Self::NotDeclared { k, change } => write!(f, "{k} is not declared on {change}"),
            Self::UnknownQuestion(id) => write!(f, "no question {id}"),
            Self::QuestionClosed(id) => write!(f, "{id} is no longer pending"),
            Self::WrongNs { question, ns } => write!(f, "{question} belongs to NS {ns}"),
            Self::NotFocus { question, focus } => match focus {
                Some(focus) => write!(f, "{question} is not the focus; the user is on {focus}"),
                None => write!(f, "{question} is not the focus; the user has none open"),
            },
            Self::NeedsVerdict(id) => write!(f, "{id} takes --yes or --no"),
            Self::NotProposal(id) => write!(f, "{id} takes a text answer"),
            Self::NotAsker { question, by } => {
                write!(f, "{by} did not ask {question} and is not its Main")
            }
        }
    }
}

impl std::error::Error for LedgerError {}
