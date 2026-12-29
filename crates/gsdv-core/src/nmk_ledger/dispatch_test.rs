use super::*;

const TASK: &str = "shop#p1/t1";
const A1: &str = "shop#p1/t1/a1";
const B2: &str = "shop#p1/t1/b2";

/// n1 of shop, n2 of shop#p1/t2.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.open_n_of("shop", "shop", FIRST_NS).unwrap();
    ledger.open_n_of("shop#p1/t2", "导入", FIRST_NS).unwrap();
    ledger
}

#[test]
fn the_last_one_that_sent_a_document_out_is_its_dispatcher() {
    let mut ledger = setup();
    let who = |ledger: &Ledger, node: &str| ledger.dispatcher(node, None).map(str::to_owned);
    ledger.dispatch(TASK, "n1", Reach::All, 1);
    ledger.dispatch(B2, "n2", Reach::Own, 2);
    // The introduction of the task takes over no step.
    ledger.dispatch(TASK, "c-main", Reach::Own, 3);
    assert_eq!(who(&ledger, A1).as_deref(), Some("n1"));
    assert_eq!(who(&ledger, B2).as_deref(), Some("n2"));
    assert_eq!(who(&ledger, TASK).as_deref(), Some("c-main"));
    assert_eq!(who(&ledger, "shop#p1"), None);
    // The whole project later: everything under it.
    ledger.dispatch("shop#p1", "n2", Reach::All, 4);
    assert_eq!(who(&ledger, A1).as_deref(), Some("n2"));
    assert_eq!(ledger.dispatched.len(), 1);
    // A direct commit is nobody's.
    ledger.dispatch(A1, "git", Reach::Own, 5);
    assert_eq!(who(&ledger, A1).as_deref(), Some("n2"));
    // The latest is gone: the one before it.
    ledger.dispatch(A1, "n1", Reach::Own, 6);
    ledger.agents.remove("n1");
    assert_eq!(who(&ledger, A1).as_deref(), Some("n2"));
}

#[test]
fn the_dispatches_are_kept_in_the_file_and_an_older_file_has_none() {
    let mut ledger = setup();
    ledger.dispatch(TASK, "n1", Reach::All, 1);
    ledger.dispatch(TASK, "n2", Reach::Own, 2);
    let written = serde_json::to_value(&ledger).unwrap();
    let kept =
        serde_json::json!({TASK: {"all": {"by": "n1", "at": 1}, "own": {"by": "n2", "at": 2}}});
    assert_eq!(written["dispatched"], kept);
    let old = serde_json::json!({"doc_active": {TASK: true}});
    let old: Ledger = serde_json::from_value(old).unwrap();
    assert!(old.active(A1) && old.dispatched.is_empty());
}
