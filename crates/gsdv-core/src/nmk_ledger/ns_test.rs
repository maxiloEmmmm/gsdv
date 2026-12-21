use super::*;

#[test]
fn empty_ledger_holds_main_ns_with_its_main_conversation() {
    let ledger = Ledger::default();
    assert_eq!(ledger.ns.len(), 1);
    assert_eq!(ledger.ns[MAIN_NS].label, MAIN_NS_LABEL);
    assert_eq!(ledger.agents["c-main"].role, AgentRole::Main);
    assert_eq!(ledger.agents["c-main"].ns, MAIN_NS);
}

#[test]
fn main_ns_cannot_be_removed_and_comes_back_on_load() {
    let mut ledger = Ledger::default();
    assert_eq!(ledger.remove_ns(MAIN_NS), Err(LedgerError::MainNsFixed));
    assert!(ledger.ns.contains_key(MAIN_NS));

    let loaded = store::parse(r#"{"ns": {"search": {"label": "Search"}}}"#).unwrap();
    assert_eq!(loaded.ns[MAIN_NS].label, "Main");
    assert!(loaded.agents.contains_key("c-main"));
    assert!(loaded.agents.contains_key("c-search"));
}

#[test]
fn ns_is_added_renamed_and_removed_with_its_main() {
    let mut ledger = Ledger::default();
    ledger.add_ns("search", "Search").unwrap();
    assert_eq!(ledger.agents["c-search"].ns, "search");
    assert_eq!(
        ledger.add_ns("search", "Again"),
        Err(LedgerError::NsExists("search".into()))
    );
    assert_eq!(
        ledger.add_ns("Bad Id", "x"),
        Err(LedgerError::BadNsId("Bad Id".into()))
    );

    ledger.rename_ns("search", "Find").unwrap();
    assert_eq!(ledger.ns["search"].label, "Find");

    ledger.remove_ns("search").unwrap();
    assert!(!ledger.ns.contains_key("search"));
    assert!(!ledger.agents.contains_key("c-search"));
}

#[test]
fn ns_with_agents_is_not_removed() {
    let mut ledger = Ledger::default();
    ledger.add_ns("search", "Search").unwrap();
    ledger.add_agent("search", AgentRole::N, "query").unwrap();
    assert_eq!(
        ledger.remove_ns("search"),
        Err(LedgerError::NsNotEmpty("search".into()))
    );
}
