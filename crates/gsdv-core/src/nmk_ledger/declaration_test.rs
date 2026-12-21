use super::*;
use crate::nmk_model::NmkTaskKind;

/// m1 with open changes c1, c2, c3 and m2 with c4.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.add_agent(MAIN_NS, AgentRole::M, "ship").unwrap();
    for (m, node) in [("m1", "s1"), ("m1", "s2"), ("m1", "s3"), ("m2", "s4")] {
        ledger
            .open_change(m, node, NmkTaskKind::Development, m, "做", 1)
            .unwrap();
    }
    ledger
}

#[test]
fn declare_replaces_moves_between_k_and_drops_with_none() {
    let mut ledger = setup();
    ledger.declare("m1", "k13", &["c1", "c2"]).unwrap();
    assert_eq!(
        ledger.k_changes("m1", "k13"),
        std::collections::BTreeSet::from(["c1", "c2"])
    );
    assert_eq!(ledger.change_k("c1"), Some("k13"));

    ledger.declare("m1", "k13", &["c1", "c3"]).unwrap();
    assert_eq!(
        ledger.k_changes("m1", "k13"),
        std::collections::BTreeSet::from(["c1", "c3"])
    );
    assert_eq!(ledger.change_k("c2"), None);

    ledger.declare("m1", "k14", &["c3"]).unwrap();
    assert_eq!(
        ledger.k_changes("m1", "k13"),
        std::collections::BTreeSet::from(["c1"])
    );
    assert_eq!(ledger.change_k("c3"), Some("k14"));

    ledger.declare("m1", "k13", &[]).unwrap();
    assert!(ledger.k_changes("m1", "k13").is_empty());
    assert_eq!(ledger.declarations_of("m1").unwrap().len(), 1);
    ledger.declare("m1", "k14", &[]).unwrap();
    assert!(ledger.declarations_of("m1").is_none());
}

#[test]
fn declare_refuses_bad_names_and_foreign_or_closed_changes() {
    let mut ledger = setup();
    assert_eq!(
        ledger.declare("m1", "worker", &["c1"]),
        Err(LedgerError::BadKLabel("worker".into()))
    );
    assert_eq!(
        ledger.declare("m1", "k1", &["c4"]),
        Err(LedgerError::ChangeOfOtherM {
            change: "c4".into(),
            m: "m2".into()
        })
    );
    assert_eq!(
        ledger.declare("m1", "k1", &["c9"]),
        Err(LedgerError::UnknownChange("c9".into()))
    );
    ledger.changes.get_mut("c1").unwrap().landed_at = Some(5);
    assert_eq!(
        ledger.declare("m1", "k1", &["c1"]),
        Err(LedgerError::ChangeClosed("c1".into()))
    );
    assert!(ledger.declarations.is_empty());
}

#[test]
fn k_label_rule() {
    assert!(is_k_label("k13"));
    assert!(!is_k_label("k"));
    assert!(!is_k_label("k1a"));
    assert!(!is_k_label("m1"));
}
