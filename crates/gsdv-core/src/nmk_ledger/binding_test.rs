use super::*;
use crate::nmk_model::NmkTaskKind;

/// Main NS with n1, m1, m2 and NS "search" with m3; no bindings.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.add_agent(MAIN_NS, AgentRole::M, "ship").unwrap();
    ledger.add_ns("search", "Search").unwrap();
    ledger.add_agent("search", AgentRole::M, "index").unwrap();
    ledger
}

#[test]
fn bind_checks_roles_and_ns_and_unbind_needs_a_binding() {
    let mut ledger = setup();
    ledger.bind("n1", "m1").unwrap();
    ledger.bind("n1", "m1").unwrap();
    assert_eq!(ledger.bound_ms("n1"), ["m1"]);
    assert_eq!(
        ledger.bind("n1", "m3"),
        Err(LedgerError::CrossNs {
            n: "n1".into(),
            m: "m3".into()
        })
    );
    assert_eq!(
        ledger.bind("m1", "m2"),
        Err(LedgerError::WrongRole {
            id: "m1".into(),
            want: AgentRole::N
        })
    );
    ledger.unbind("n1", "m1").unwrap();
    assert_eq!(
        ledger.unbind("n1", "m1"),
        Err(LedgerError::NotBound {
            n: "n1".into(),
            m: "m1".into()
        })
    );
}

#[test]
fn route_prefers_the_nearest_owner_then_the_editors_single_binding() {
    let mut ledger = setup();
    ledger.assign("shop#p1/t1", "m2").unwrap();
    assert_eq!(ledger.route("shop#p1/t1/s1", "n1"), Ok("m2"));
    assert_eq!(ledger.route("shop#p1/t1", "c-main"), Ok("m2"));

    assert_eq!(
        ledger.route("shop#p2/t1/s1", "n1"),
        Err(LedgerError::NoOwner("shop#p2/t1/s1".into()))
    );
    ledger.bind("n1", "m1").unwrap();
    assert_eq!(ledger.route("shop#p2/t1/s1", "n1"), Ok("m1"));
    assert_eq!(
        ledger.route("shop#p2/t1/s1", "c-main"),
        Err(LedgerError::NoOwner("shop#p2/t1/s1".into()))
    );
    ledger.bind("n1", "m2").unwrap();
    assert_eq!(
        ledger.route("shop#p2/t1/s1", "n1"),
        Err(LedgerError::Ambiguous {
            node: "shop#p2/t1/s1".into(),
            ms: vec!["m1".into(), "m2".into()]
        })
    );
}

#[test]
fn doc_change_goes_to_the_open_change_of_its_node_else_to_the_owner_in_full() {
    let mut ledger = setup();
    ledger.assign("shop#p1", "m1").unwrap();
    let first = ledger
        .route_doc_change("shop#p1/t1/s1", "n1", "导出只保留 CSV", 1)
        .unwrap();
    assert_eq!(first.m, "m1");
    assert_eq!(first.change, None);

    let change = ledger
        .open_change(
            "m1",
            "shop#p1/t1/s1",
            NmkTaskKind::Development,
            "m1",
            "导出",
            2,
        )
        .unwrap();
    assert_eq!(ledger.changes[&change].branch, format!("nmk/main/{change}"));
    // The node now belongs to m2, but the open change keeps its M.
    ledger.assign("shop#p1", "m2").unwrap();
    let second = ledger
        .route_doc_change("shop#p1/t1/s1", "c-main", "加上表头", 3)
        .unwrap();
    assert_eq!(second.m, "m1");
    assert_eq!(second.change.as_deref(), Some(change.as_str()));

    assert_eq!(
        ledger.route_doc_change("other#p1", "c-main", "x", 4),
        Err(LedgerError::NoOwner("other#p1".into()))
    );
    assert_eq!(ledger.unread_m("m1"), 2);
}

#[test]
fn smoke_request_routes_like_a_doc_change_or_to_a_named_bound_m() {
    let mut ledger = setup();
    ledger.bind("n1", "m1").unwrap();
    let change = ledger
        .request("n1", "shop#p1", NmkTaskKind::Smoke, "跑一遍", None, 1)
        .unwrap();
    assert_eq!(ledger.changes[&change].m, "m1");
    assert_eq!(ledger.changes[&change].source, "n1");
    assert_eq!(ledger.mail.back().unwrap().kind, MailKind::Request);
    assert_eq!(
        ledger.mail.back().unwrap().change.as_deref(),
        Some(change.as_str())
    );

    assert_eq!(
        ledger.request("n1", "shop#p1", NmkTaskKind::Research, "查", Some("m2"), 2),
        Err(LedgerError::NotBound {
            n: "n1".into(),
            m: "m2".into()
        })
    );
    let by_main = ledger
        .request(
            "c-main",
            "shop#p1",
            NmkTaskKind::Research,
            "查",
            Some("m2"),
            3,
        )
        .unwrap();
    assert_eq!(ledger.changes[&by_main].m, "m2");
    assert_eq!(
        ledger.request(
            "c-main",
            "shop#p1",
            NmkTaskKind::Research,
            "查",
            Some("m3"),
            4
        ),
        Err(LedgerError::CrossNs {
            n: "c-main".into(),
            m: "m3".into()
        })
    );
    assert_eq!(
        ledger.request("n1", "shop#p1", NmkTaskKind::Development, "做", None, 5),
        Err(LedgerError::NotRequestKind)
    );
    ledger.bind("n1", "m2").unwrap();
    assert!(matches!(
        ledger.request("n1", "shop#p9", NmkTaskKind::Smoke, "跑", None, 6),
        Err(LedgerError::Ambiguous { .. })
    ));
}
