use super::*;
use crate::nmk_model::NmkTaskKind;

/// A ledger touching every record kind: NS, agents, binding, owner, change, declaration,
/// worktree, question, mail.
fn busy_ledger() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_ns("search", "Search").unwrap();
    let n = ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.bind(&n, &m).unwrap();
    ledger.assign("shop#p1", &m).unwrap();
    let change = ledger
        .open_change(&m, "shop#p1/t1/s1", NmkTaskKind::Development, &m, "做", 1)
        .unwrap();
    ledger.declare(&m, "k13", &[&change]).unwrap();
    ledger.worktrees.insert(
        change.clone(),
        Worktree {
            repo: "".into(),
            path: Worktree::path_for(std::path::Path::new("/nmk"), &change),
            cwd: "/nmk/worktrees/c1".into(),
            seeded: true,
        },
    );
    ledger
        .route_doc_change("shop#p1/t1/s1", &n, "改了", 2)
        .unwrap();
    let asker = Asker::K {
        m: m.clone(),
        label: "k13".into(),
    };
    let id = ledger
        .ask(QuestionDraft::ask(asker, Some(&change), "CSV?"), 3)
        .unwrap();
    ledger.focus(&id).unwrap();
    ledger
        .propose(
            MAIN_NS,
            Proposal::Bind {
                n: n.clone(),
                m: m.clone(),
            },
            "绑定",
            4,
        )
        .unwrap();
    ledger
}

#[test]
fn ledger_round_trips_through_json() {
    let ledger = busy_ledger();
    let json = serde_json::to_string(&ledger).unwrap();
    let back = store::parse(&json).unwrap();
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::to_value(&ledger).unwrap()
    );
    assert_eq!(back.serials, ledger.serials);
    assert_eq!(back.questions, ledger.questions);
    assert_eq!(back.mail, ledger.mail);
}

#[test]
fn save_then_load_restores_and_missing_file_is_an_empty_ledger() {
    let dir = std::env::temp_dir().join(format!("gsdv-nmk-ledger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("ws").join(store::FILE);

    let empty = store::load(&path).unwrap();
    assert_eq!(empty.ns.keys().collect::<Vec<_>>(), [MAIN_NS]);

    let ledger = busy_ledger();
    store::save(&path, &ledger).unwrap();
    let loaded = store::load(&path).unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&ledger).unwrap()
    );
    let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, [store::FILE]);

    std::fs::write(&path, "{broken").unwrap();
    assert_eq!(
        store::load(&path).unwrap_err().kind(),
        std::io::ErrorKind::InvalidData
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
