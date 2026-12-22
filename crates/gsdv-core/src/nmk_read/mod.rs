//! Front-end-neutral read model of one workspace's NMK ledger, shared by the `gsdv nmk` read
//! commands and the views: where each change is ([`change_state`]), each M's row with its open
//! changes and marks ([`m_rows`], with the runtime's [`Marks`]), what its time goes to
//! ([`stage`](stage())), what is left to do ([`todo`](todo())) and the tail of the event journal ([`tail`]). The document
//! tree is [`crate::nmk_tree`].
mod journal_tail;
mod m_row;
mod marks;
mod phase;
mod state;
mod todo;

pub use journal_tail::{LogFilter, tail};
pub use m_row::{Flight, Live, MRow, flight, m_rows, serial};
pub use marks::{Behind, Marks, identity_note, unconnected_note};
pub use phase::{Down, Phase, Stage, Why, asked, stage};
pub use state::{change_state, needs_m, stamps};
pub use todo::{Todo, TodoScope, TodoStep, todo};
