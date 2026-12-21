use super::*;
use crate::nmk_model::NmkTaskKind;

/// m1 with changes c1, c2; k13 declared on c1; c2 undeclared.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    for node in ["s1", "s2"] {
        ledger
            .open_change("m1", node, NmkTaskKind::Development, "m1", "做", 1)
            .unwrap();
    }
    ledger.declare("m1", "k13", &["c1"]).unwrap();
    ledger
}

#[test]
fn m_reads_its_own_mail_in_full_and_change_mail_as_a_wake_line_per_k() {
    let mut ledger = setup();
    ledger
        .append_mail("m1", None, MailKind::Resume, "恢复", 2)
        .unwrap();
    ledger
        .append_mail("m1", Some("c1"), MailKind::DocChange, "a", 3)
        .unwrap();
    ledger
        .append_mail("m1", Some("c1"), MailKind::DocChange, "b", 4)
        .unwrap();
    ledger
        .append_mail("m1", Some("c2"), MailKind::Conflict, "冲突", 5)
        .unwrap();
    assert_eq!(ledger.unread_m("m1"), 4);
    assert_eq!(ledger.unread_k("m1", "k13"), 2);

    let inbox = ledger.read_inbox_m("m1");
    let full: Vec<&str> = inbox.mail.iter().map(|mail| mail.text.as_str()).collect();
    assert_eq!(full, ["恢复", "冲突"]);
    assert_eq!(
        inbox.wake,
        [Wake {
            k: "k13".into(),
            change: "c1".into(),
            unread: 2
        }]
    );
    assert_eq!(ledger.unread_m("m1"), 0);
    // M's read marks leave the K's unread.
    assert_eq!(ledger.unread_k("m1", "k13"), 2);
    assert_eq!(ledger.read_inbox_m("m1"), MInbox::default());
}

#[test]
fn k_reads_mail_of_all_its_changes_once_and_m_needs_not_wake_it() {
    let mut ledger = setup();
    ledger.declare("m1", "k13", &["c1", "c2"]).unwrap();
    ledger
        .append_mail("m1", Some("c1"), MailKind::DocChange, "a", 2)
        .unwrap();
    ledger
        .append_mail("m1", Some("c2"), MailKind::DocChange, "b", 3)
        .unwrap();
    ledger
        .append_mail("m1", None, MailKind::Resume, "own", 4)
        .unwrap();

    let read: Vec<String> = ledger
        .read_inbox_k("m1", "k13")
        .into_iter()
        .map(|mail| mail.text)
        .collect();
    assert_eq!(read, ["a", "b"]);
    assert_eq!(ledger.unread_k("m1", "k13"), 0);
    assert!(ledger.read_inbox_k("m1", "k13").is_empty());
    // Only the M's own mail is left for it.
    assert_eq!(ledger.unread_m("m1"), 1);
}

#[test]
fn unread_change_mail_follows_the_change_to_its_new_k_and_is_read_once() {
    let mut ledger = setup();
    ledger
        .append_mail("m1", Some("c1"), MailKind::DocChange, "a", 2)
        .unwrap();
    ledger.declare("m1", "k14", &["c1"]).unwrap();
    assert_eq!(ledger.unread_k("m1", "k13"), 0);
    assert_eq!(ledger.unread_k("m1", "k14"), 1);
    assert_eq!(ledger.read_inbox_k("m1", "k14").len(), 1);
    ledger.declare("m1", "k13", &["c1"]).unwrap();
    assert_eq!(ledger.unread_k("m1", "k13"), 0);
}

#[test]
fn mail_of_undeclared_change_is_full_text_for_m() {
    let mut ledger = setup();
    ledger.declare("m1", "k13", &[]).unwrap();
    ledger
        .append_mail("m1", Some("c1"), MailKind::DocChange, "a", 2)
        .unwrap();
    let inbox = ledger.read_inbox_m("m1");
    assert_eq!(inbox.mail.len(), 1);
    assert!(inbox.wake.is_empty());
}

#[test]
fn mail_is_only_for_an_m_and_its_own_changes() {
    let mut ledger = setup();
    let n = ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    assert_eq!(
        ledger.append_mail(&n, None, MailKind::Resume, "x", 1),
        Err(LedgerError::WrongRole {
            id: n,
            want: AgentRole::M
        })
    );
    ledger.add_agent(MAIN_NS, AgentRole::M, "ship").unwrap();
    assert_eq!(
        ledger.append_mail("m2", Some("c1"), MailKind::Resume, "x", 1),
        Err(LedgerError::ChangeOfOtherM {
            change: "c1".into(),
            m: "m1".into()
        })
    );
}
