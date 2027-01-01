use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;

const TASK: &str = "shop#p1/t1";
const A1: &str = "shop#p1/t1/a1";

/// shop > p1 > t1 > a1 (to do), seen by gsdv and claimed by nobody; Main with m1 and n1 ("ui").
fn setup() -> (Ledger, Vec<NmkRequirement>) {
    let mut ledger = Ledger::default();
    ledger.add_agent(FIRST_NS, AgentRole::M, "alpha").unwrap();
    ledger.add_agent(FIRST_NS, AgentRole::N, "ui").unwrap();
    let node = |id: &str, kind| NmkRequirement {
        id: id.to_owned(),
        label: id.to_owned(),
        kind,
        parent: doc_parent(id).map(str::to_owned),
        path: id.to_owned(),
        document: PathBuf::new(),
        repo: PathBuf::new(),
        repo_document: PathBuf::new(),
        spec_id: id.to_owned(),
        step_path: None,
        docs: Vec::new(),
        has_children: false,
        completed: false,
        digest: 0,
        digest_with_ids: 0,
        lacks_case: false,
        joint_case: false,
    };
    let docs = vec![
        node("shop", Kind::Repo),
        node("shop#p1", Kind::Project),
        node(TASK, Kind::Task),
        node(A1, Kind::Step),
    ];
    for doc in &docs {
        let seen = DocSeen {
            repo: PathBuf::new(),
            digest: 0,
            ns: None,
        };
        ledger.doc_seen.insert(doc.spec_id.clone(), seen);
    }
    (ledger, docs)
}

/// What a restart of gsdv reads back.
fn reload(ledger: &Ledger) -> Ledger {
    store::parse(&serde_json::to_string(ledger).unwrap()).unwrap()
}

#[test]
fn empty_ledger_holds_one_ns_with_its_main_conversation() {
    let ledger = Ledger::default();
    assert_eq!(ledger.ns_ids(), ["main"]);
    assert_eq!(ledger.agents["c-main"].role, AgentRole::Main);
    assert_eq!(ledger.label_of("c-main"), "Main");
}

#[test]
fn an_older_ledger_gets_its_order_and_keeps_one_copy_of_each_name() {
    let older = r#"{
        "ns": {"ops": {"label": "Ops"}, "main": {"label": "Main"}, "api": {"label": "Api"}},
        "agents": {"c-main": {"ns": "main", "role": "main", "label": "Main"},
                   "n1": {"ns": "ops", "role": "n", "label": "导出", "node": "shop#p1/t1"}},
        "doc_seen": {"shop#p1/t1": {"digest": 0}}
    }"#;
    let mut ledger = store::parse(older).unwrap();
    assert_eq!(ledger.ns_ids(), ["main", "api", "ops"]);
    assert!(ledger.agents.contains_key("c-api"));
    // The N made it the document of its NS, which an older gsdv did not write down.
    assert_eq!(ledger.ns_of(TASK), Some("ops"));
    ledger.rename_ns("main", "Shop").unwrap();
    let ledger = reload(&ledger);
    assert_eq!(ledger.label_of("c-main"), "Shop");
    assert_eq!(ledger.ns_ids(), ["main", "api", "ops"]);
}

#[test]
fn a_ledger_whose_main_was_removed_gets_none() {
    let kept = r#"{"ns": {"ops": {"label": "Ops", "order": 2}}, "agents": {}}"#;
    let loaded = store::parse(kept).unwrap();
    assert_eq!(loaded.ns_ids(), ["ops"]);
    assert!(!loaded.agents.contains_key("c-main"));
}

#[test]
fn a_new_name_changes_nothing_but_the_name() {
    let (mut ledger, _) = setup();
    ledger.add_ns("ops", "Ops", 0).unwrap();
    assert_eq!(ledger.rename_ns("main", "  Shop ").unwrap(), "Shop");
    assert_eq!(ledger.rename_agent("m1", "billing").unwrap(), "billing");
    let change = ledger.open_change("m1", A1, "做", 1).unwrap();
    assert_eq!(ledger.changes[&change].branch, "nmk/main/c1");
    assert_eq!(ledger.label_of("c-main"), "Shop");
    // A name stands for its NS; an ID comes first.
    assert_eq!(ledger.find_ns("shop").unwrap(), "main");
    ledger.rename_ns("ops", "main").unwrap();
    assert_eq!(ledger.find_ns("main").unwrap(), "main");
    // Refused: another NS's name, blank, too long, and names that are not their own.
    let taken = LedgerError::NsExists("SHOP".into());
    assert_eq!(ledger.rename_ns("ops", "SHOP"), Err(taken));
    assert_eq!(ledger.rename_ns("ops", " "), Err(LedgerError::EmptyText));
    assert!(ledger.rename_agent("m1", &"长".repeat(41)).is_err());
    assert!(ledger.rename_agent("c-main", "x").is_err());
    let n = ledger.open_n_of(TASK, &"长".repeat(60), "main").unwrap();
    let named = LedgerError::NamedAfter(n.clone());
    assert_eq!(ledger.rename_agent(&n, "x"), Err(named));
}

#[test]
fn a_new_ns_gets_an_id_nobody_has() {
    let mut ledger = Ledger::default();
    ledger.add_ns("ops", "ops", 0).unwrap();
    let exists = Err(LedgerError::NsExists("ops".into()));
    assert_eq!(ledger.add_ns("ops", "ops", 0), exists);
    assert!(ledger.add_ns("Bad Id", "x", 0).is_err());
    ledger.rename_ns("ops", "Backup").unwrap();
    let new = ledger.add_ns("ops", "ops", 0).unwrap();
    assert_eq!((new.id.as_str(), new.back), ("ops-2", false));
    assert_eq!(ledger.label_of("c-ops-2"), "ops");
    assert_eq!(ledger.ns_ids(), ["main", "ops", "ops-2"]);
}

#[test]
fn an_ns_goes_only_when_nothing_of_it_is_under_way() {
    let (mut ledger, docs) = setup();
    let why = |ledger: &Ledger| ledger.keeps_ns("main", &docs).unwrap_or_default();
    assert!(why(&ledger).contains("最后一个"));
    ledger.add_ns("ops", "Ops", 0).unwrap();
    assert_eq!(why(&ledger), "");
    ledger.assign(TASK, "m1", 1).unwrap();
    ledger.set_active(TASK, true);
    assert!(why(&ledger).contains("没做完的 step：shop#p1/t1/a1"));
    let change = ledger.open_change("m1", A1, "做", 1).unwrap();
    assert!(why(&ledger).contains("在途变更 c1"));
    let asker = Asker::M { id: "m1".into() };
    ledger
        .ask(QuestionDraft::ask(asker, Some(&change), "CSV?"), 1)
        .unwrap();
    assert!(why(&ledger).contains("待确认 d1"));
    assert!(ledger.remove_ns("main", &docs, 2).is_err());
    assert_eq!(ledger.ns_ids(), ["main", "ops"]);
    // Left alone, its change stops and its question goes: nothing is under way any more.
    ledger.set_active(TASK, false);
    ledger.follow_active(&[], 2);
    assert_eq!(why(&ledger), "");
    ledger.land_queue.push_back(change);
    assert!(why(&ledger).contains("合入"));
}

#[test]
fn a_removed_ns_is_gone_from_everything_and_comes_back_whole() {
    let (mut ledger, docs) = setup();
    ledger.add_ns("ops", "Ops", 0).unwrap();
    ledger.assign(TASK, "m1", 1).unwrap();
    ledger.open_change("m1", A1, "做", 1).unwrap();
    ledger.follow_active(&[], 1);
    let missing = crate::workspace_env::Missing {
        lease: true,
        verify: false,
    };
    ledger.raise_gate(missing, 1).unwrap();
    let gone = ledger.remove_ns("main", &docs, 2).unwrap();
    assert_eq!(gone, ["c-main", "m1", "n1"]);

    let mut ledger = reload(&ledger);
    assert_eq!(ledger.ns_ids(), ["ops"]);
    assert!(ledger.agents.keys().eq(["c-ops"]));
    assert!(ledger.changes.is_empty() && ledger.owner_of(A1).is_none());
    assert!(ledger.find_ns("Main").is_err());
    // Its documents are nobody's, even for the only NS there is; what only the oldest NS does is
    // the next one's.
    assert_eq!(ledger.ns_of(A1), None);
    assert_eq!(ledger.ns_of("shop"), Some("ops"));
    assert_eq!(ledger.pending(Some("ops")).len(), 1);
    let taken = LedgerError::NsRemoved("main".into());
    assert_eq!(ledger.rename_ns("ops", "main"), Err(taken));

    let new = ledger.add_ns("main", "main", 3).unwrap();
    assert_eq!((new.id.as_str(), new.back), ("main", true));
    assert_eq!(ledger.ns_ids(), ["main", "ops"]);
    assert_eq!(ledger.label_of("c-main"), "Main");
    assert_eq!(ledger.owner_of(A1), Some("m1"));
    assert!(ledger.changes["c1"].is_open());
    assert_eq!(ledger.add_agent("main", AgentRole::M, "x").unwrap(), "m2");
}

#[test]
fn a_step_another_ns_took_over_is_not_worked_on_twice() {
    let (mut ledger, docs) = setup();
    ledger.add_ns("ops", "Ops", 0).unwrap();
    let m = ledger.add_agent("ops", AgentRole::M, "beta").unwrap();
    ledger.assign(TASK, "m1", 1).unwrap();
    ledger.open_change("m1", A1, "做", 1).unwrap();
    ledger.follow_active(&[], 1);
    ledger.remove_ns("main", &docs, 2).unwrap();
    ledger.assign(TASK, &m, 3).unwrap();
    ledger.open_change(&m, A1, "做", 3).unwrap();
    ledger.add_ns("other", "Main", 4).unwrap();
    assert!(ledger.changes["c1"].cancelled.is_some());
    assert!(ledger.changes["c2"].is_open());
    assert_eq!(ledger.owner_of(A1), Some(m.as_str()));
}

#[test]
fn a_document_nobody_claimed_is_the_only_ns_s_and_then_nobodys_until_claimed() {
    let (mut ledger, docs) = setup();
    assert_eq!(ledger.ns_of(A1), Some("main"));
    ledger.add_ns("ops", "Ops", 0).unwrap();
    assert_eq!(ledger.ns_of(A1), None);
    // The question whose M it gets goes to the oldest NS.
    ledger.set_active(TASK, true);
    ledger.ask_which_m(&[A1.to_owned()], &docs, 1);
    assert_eq!(ledger.pending(Some("main")).len(), 1);
    // Its N opened in ops: ops has the whole task from now on, nothing above it.
    ledger.open_n_of(A1, "导出", "ops").unwrap();
    assert_eq!(ledger.ns_of(TASK), Some("ops"));
    assert_eq!(ledger.ns_of("shop#p1"), None);
    // One taken off a list by hand stays off it; put back, it is that NS's.
    ledger
        .unlisted
        .insert("main".into(), ["shop#p1".to_owned()].into());
    assert_eq!(ledger.unlisted_in("shop#p1"), ["main"]);
    ledger.relist("shop#p1", "main").unwrap();
    assert_eq!(ledger.ns_of("shop#p1"), Some("main"));
    assert_eq!(ledger.ns_of(TASK), Some("ops"));
}
