use super::*;
use crate::nmk_model::NmkTaskKind;

#[test]
fn agents_get_serial_ids_per_role_and_never_reuse_them() {
    let mut ledger = Ledger::default();
    assert_eq!(ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap(), "n1");
    assert_eq!(
        ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap(),
        "m1"
    );
    assert_eq!(
        ledger.add_agent(MAIN_NS, AgentRole::N, "api").unwrap(),
        "n2"
    );
    ledger.remove_agent("n2").unwrap();
    assert_eq!(ledger.add_agent(MAIN_NS, AgentRole::N, "db").unwrap(), "n3");
    assert_eq!(
        ledger.add_agent(MAIN_NS, AgentRole::Main, "x"),
        Err(LedgerError::MainAgentFixed("c-main".into()))
    );
    assert_eq!(
        ledger.add_agent("nope", AgentRole::N, "x"),
        Err(LedgerError::UnknownNs("nope".into()))
    );
}

#[test]
fn main_conversation_is_not_removed_alone() {
    let mut ledger = Ledger::default();
    assert_eq!(
        ledger.remove_agent("c-main"),
        Err(LedgerError::MainAgentFixed("c-main".into()))
    );
}

#[test]
fn m_with_open_change_is_busy_and_idle_m_takes_its_records_along() {
    let mut ledger = Ledger::default();
    let n = ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.bind(&n, &m).unwrap();
    ledger.assign("shop#p1", &m).unwrap();
    let change = ledger
        .open_change(&m, "shop#p1/t1/s1", NmkTaskKind::Development, &m, "do", 1)
        .unwrap();
    ledger.declare(&m, "k1", &[&change]).unwrap();
    assert_eq!(
        ledger.remove_agent(&m),
        Err(LedgerError::AgentBusy(m.clone()))
    );

    ledger.changes.get_mut(&change).unwrap().landed_at = Some(2);
    ledger.remove_agent(&m).unwrap();
    assert!(ledger.bindings.is_empty());
    assert!(ledger.doc_owner.is_empty());
    assert!(ledger.declarations.is_empty());
}

#[test]
fn stop_mark_applies_only_to_m() {
    let mut ledger = Ledger::default();
    let n = ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.set_stopped_by_main(&m, true).unwrap();
    assert!(ledger.agents[&m].stopped_by_main);
    assert_eq!(
        ledger.set_stopped_by_main(&n, true),
        Err(LedgerError::WrongRole {
            id: n,
            want: AgentRole::M
        })
    );
}
