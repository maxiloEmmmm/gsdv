use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;

const TASK: &str = "shop#p1/t1";
const A1: &str = "shop#p1/t1/a1";
const T2: &str = "shop#p1/t2";

/// shop > p1 > [t1 > a1 (to do), t2]; m1 and n1 ("ui", no document) in Main; NS "search" with m2.
fn setup() -> (Ledger, Vec<NmkRequirement>) {
    let mut ledger = Ledger::default();
    ledger.add_agent(FIRST_NS, AgentRole::M, "alpha").unwrap();
    ledger.add_agent(FIRST_NS, AgentRole::N, "ui").unwrap();
    ledger.add_ns("search", "Search", 0).unwrap();
    ledger.add_agent("search", AgentRole::M, "beta").unwrap();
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
        node(T2, Kind::Task),
    ];
    // Main wrote the repository's document, so everything of it is Main's.
    let seen = DocSeen {
        repo: PathBuf::new(),
        digest: 0,
        ns: Some(FIRST_NS.to_owned()),
    };
    ledger.doc_seen.insert("shop".to_owned(), seen);
    (ledger, docs)
}

#[test]
fn a_removed_document_goes_with_everything_under_it_from_its_ns_alone() {
    let (mut ledger, docs) = setup();
    ledger.unlist(TASK, FIRST_NS, &docs).unwrap();
    assert_eq!(ledger.unlisted_by(A1, FIRST_NS), Some(TASK));
    assert_eq!(ledger.unlisted_by("shop#p1/t1/new", FIRST_NS), Some(TASK));
    assert_eq!(ledger.unlisted_by(T2, FIRST_NS), None);
    assert_eq!(ledger.unlisted_by(A1, "search"), None);
    assert!(
        ledger
            .unlist(A1, FIRST_NS, &docs)
            .unwrap_err()
            .contains(TASK)
    );
    // The document above takes it in; back means all of it.
    ledger.unlist("shop", FIRST_NS, &docs).unwrap();
    assert_eq!(ledger.unlisted[FIRST_NS].len(), 1);
    assert!(ledger.relist(TASK, FIRST_NS).unwrap_err().contains("shop"));
    ledger.relist("shop", FIRST_NS).unwrap();
    assert!(ledger.unlisted.is_empty());
    assert!(ledger.relist("shop", FIRST_NS).is_err());
}

#[test]
fn work_under_way_is_not_removed_and_the_reason_is_named() {
    let (mut ledger, docs) = setup();
    ledger.set_active(TASK, true);
    let why = ledger.unlist("shop", FIRST_NS, &docs).unwrap_err();
    assert!(why.contains("1 个开始了、没做完的 step"), "{why}");
    let change = ledger.open_change("m1", A1, "导出", 1).unwrap();
    let why = ledger.unlist(TASK, FIRST_NS, &docs).unwrap_err();
    assert!(why.contains(&change), "{why}");
    ledger.unlist(T2, FIRST_NS, &docs).unwrap();
    // "Not now" stops the change; then it can go, the change stays as it is.
    ledger.set_active(TASK, false);
    ledger.follow_active(&[], 2);
    ledger.unlist(TASK, FIRST_NS, &docs).unwrap();
    assert!(ledger.changes[&change].is_open());
    // What is no row of an N list.
    assert!(ledger.unlist("c-main", FIRST_NS, &docs).is_err());
    assert!(ledger.unlist("m1", FIRST_NS, &docs).is_err());
    assert!(ledger.unlist("n1", "search", &docs).is_err());
    assert!(ledger.unlist(T2, "search", &docs).is_err());
    ledger.unlist("n1", FIRST_NS, &docs).unwrap();
    assert_eq!(ledger.unlisted_by("n1", FIRST_NS), Some("n1"));
}

#[test]
fn a_question_that_waits_keeps_its_row() {
    let (mut ledger, docs) = setup();
    let change = ledger.open_change("m1", A1, "导出", 1).unwrap();
    let asker = Asker::M {
        id: "m1".to_owned(),
    };
    let draft = QuestionDraft::ask(asker, Some(&change), "哪一种？");
    let id = ledger.ask(draft, 2).unwrap();
    ledger.changes.get_mut(&change).unwrap().paused_at = Some(3);
    let why = ledger.unlist(TASK, FIRST_NS, &docs).unwrap_err();
    assert!(why.contains(&id), "{why}");
}

#[test]
fn work_that_goes_out_brings_it_back() {
    let (ledger, docs) = setup();
    let gone = |key: &str| {
        let mut ledger = ledger.clone();
        ledger.unlist(key, FIRST_NS, &docs).unwrap();
        ledger
    };
    let mut one = gone("shop");
    one.set_active(TASK, false);
    assert!(!one.unlisted.is_empty(), "leaving it alone is no work");
    one.set_active(TASK, true);
    assert!(one.unlisted.is_empty(), "begun below");
    let mut one = gone(TASK);
    one.set_active("shop#p1", true);
    assert!(one.unlisted.is_empty(), "begun above");
    let mut one = gone("shop");
    one.assign(T2, "m1", 1).unwrap();
    assert!(one.unlisted.is_empty(), "given to an M");
    let mut one = gone(TASK);
    one.open_change("m1", A1, "导出", 1).unwrap();
    assert!(one.unlisted.is_empty(), "a change");
    // The work of another NS under it is listed there: Main still leaves it out.
    let mut one = gone("shop");
    one.assign(T2, "m2", 1).unwrap();
    one.open_change("m2", "shop#p1/t2/b2", "导入", 1).unwrap();
    assert_eq!(one.unlisted_by(TASK, FIRST_NS), Some("shop"));
    assert_eq!(one.unlisted_by(T2, "search"), None);
}

#[test]
fn a_write_of_an_agent_brings_it_back_and_a_direct_commit_does_not() {
    let (mut ledger, docs) = setup();
    let load = |digest: u64, written: Option<&str>| DocsRead {
        read: BTreeMap::from([("svc".into(), "main".to_owned())]),
        nodes: ["shop", TASK]
            .map(|id| DocRead {
                id: id.to_owned(),
                repo: "svc".into(),
                digest,
                digest_with_ids: digest,
            })
            .to_vec(),
        written: written
            .map(|ns| (TASK.to_owned(), Some(ns.to_owned())))
            .into_iter()
            .collect(),
        ..DocsRead::default()
    };
    ledger.see_docs(load(1, None));
    ledger.unlist(TASK, FIRST_NS, &docs).unwrap();
    ledger.see_docs(load(2, None));
    assert!(!ledger.unlisted.is_empty(), "a direct commit");
    ledger.see_docs(load(3, Some(FIRST_NS)));
    assert!(ledger.unlisted.is_empty(), "written by an agent");
}
