use super::*;

#[test]
fn agents_get_serial_ids_per_role() {
    let mut ledger = Ledger::default();
    assert_eq!(
        ledger.add_agent(FIRST_NS, AgentRole::N, "ui").unwrap(),
        "n1"
    );
    assert_eq!(
        ledger.add_agent(FIRST_NS, AgentRole::M, "pay").unwrap(),
        "m1"
    );
    assert_eq!(
        ledger.add_agent(FIRST_NS, AgentRole::N, "api").unwrap(),
        "n2"
    );
    assert_eq!(
        ledger.add_agent(FIRST_NS, AgentRole::N, "db").unwrap(),
        "n3"
    );
    assert_eq!(
        ledger.add_agent(FIRST_NS, AgentRole::Main, "x"),
        Err(LedgerError::MainAgentFixed("c-main".into()))
    );
    assert_eq!(
        ledger.add_agent("nope", AgentRole::N, "x"),
        Err(LedgerError::UnknownNs("nope".into()))
    );
}

#[test]
fn stop_mark_applies_only_to_m() {
    let mut ledger = Ledger::default();
    let n = ledger.add_agent(FIRST_NS, AgentRole::N, "ui").unwrap();
    let m = ledger.add_agent(FIRST_NS, AgentRole::M, "pay").unwrap();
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
