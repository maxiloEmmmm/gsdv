use super::*;

/// m1 with c1 declared to k13; NS "search" with m2.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_agent(FIRST_NS, AgentRole::M, "pay").unwrap();
    ledger.open_change("m1", "s1", "做", 1).unwrap();
    ledger.declare("m1", "k13", &["c1"]).unwrap();
    ledger.add_ns("search", "Search", 0).unwrap();
    ledger.add_agent("search", AgentRole::M, "index").unwrap();
    ledger
}

/// k13 of m1 asking on c1.
fn k13() -> Asker {
    Asker::K {
        m: "m1".into(),
        label: "k13".into(),
    }
}

/// `setup` with d1 on step a1 and d2 on step b2 of shop#p1/t1 and d3 about no document, m1's.
fn asked() -> Ledger {
    let mut ledger = setup();
    let m1 = || Asker::M { id: "m1".into() };
    ledger.open_change("m1", "shop#p1/t1/a1", "做", 1).unwrap();
    ledger.open_change("m1", "shop#p1/t1/b2", "做", 1).unwrap();
    for (change, text) in [
        (Some("c2"), "CSV？"),
        (Some("c3"), "去重？"),
        (None, "拆吗？"),
    ] {
        let draft = QuestionDraft::ask(m1(), change, text);
        ledger.ask(draft, 2).unwrap();
    }
    ledger
}

/// Who talks item `id` over, e.g. Agent("n1").
fn whose(ledger: &Ledger, id: &str) -> Answerer {
    ledger.answerer(id, &ledger.questions[id], None)
}

/// Agent `id` as an answerer.
fn agent(id: &str) -> Answerer {
    Answerer::Agent(id.to_owned())
}

#[test]
fn an_item_goes_back_to_the_agent_that_dispatched_its_work_and_stays_with_it() {
    let mut ledger = asked();
    let shop = ledger.open_n_of("shop", "shop", FIRST_NS).unwrap();
    let step = ledger.open_n_of("shop#p1/t1/a1", "CSV", FIRST_NS).unwrap();
    let other = ledger.open_n_of("shop#p1/t2", "导入", FIRST_NS).unwrap();
    let ask = |ledger: &mut Ledger, change: &str| {
        let m1 = Asker::M { id: "m1".into() };
        let draft = QuestionDraft::ask(m1, Some(change), "？");
        ledger.ask(draft, 9).unwrap()
    };
    // Asked before anybody dispatched it: who does now, not the N it is in talk with.
    ledger.note_told(&step, vec!["d1".into()]);
    ledger.dispatch("shop#p1/t1", &shop, Reach::All, 3);
    assert_eq!(whose(&ledger, "d1"), agent(&shop));
    assert_eq!(whose(&ledger, "d3"), agent("c-main"));
    let (a, b) = (ask(&mut ledger, "c2"), ask(&mut ledger, "c3"));
    // Another agent sends one step out again: what is asked about it from then on.
    ledger.dispatch("shop#p1/t1/b2", &other, Reach::Own, 4);
    let (a2, b2) = (ask(&mut ledger, "c2"), ask(&mut ledger, "c3"));
    for id in [&a, &b, &a2] {
        assert_eq!(whose(&ledger, id), agent(&shop), "{id}");
    }
    assert_eq!(whose(&ledger, &b2), agent(&other));
    // The whole task.
    ledger.dispatch("shop#p1/t1", &other, Reach::All, 5);
    let a3 = ask(&mut ledger, "c2");
    assert_eq!(whose(&ledger, &a3), agent(&other));
    assert_eq!(whose(&ledger, &a), agent(&shop));

    // It may settle it, like the N of the documents; no other.
    let refused = LedgerError::NotYours {
        question: a.clone(),
        by: shop.clone(),
    };
    assert_eq!(ledger.answer(&other, &a, "x", 6), Err(refused));
    ledger.check_answerer(&step, &a).unwrap();
    ledger.answer(&other, &b2, "去重", 6).unwrap();
    // The one it was asked under is gone: who dispatched it last.
    ledger.agents.remove(&shop);
    assert_eq!(whose(&ledger, &a), agent(&other));
}

#[test]
fn dispatched_by_nobody_the_items_go_to_the_nearest_n_above_or_a_new_one_of_the_task() {
    let mut ledger = asked();
    ledger.set_active("shop", true);
    assert_eq!(whose(&ledger, "d1"), Answerer::NewN("shop#p1/t1".into()));
    // A document the load does not have any more: the main dialogue.
    let gone = ledger.answerer("d1", &ledger.questions["d1"], Some(&[]));
    assert_eq!(gone, agent("c-main"));
    let step = ledger.open_n_of("shop#p1/t1/a1", "CSV", FIRST_NS).unwrap();
    assert_eq!(whose(&ledger, "d1"), agent(&step));
    let shop = ledger.open_n_of("shop", "shop", FIRST_NS).unwrap();
    assert_eq!(whose(&ledger, "d1"), agent(&shop));
    assert_eq!(whose(&ledger, "d2"), agent(&shop));
    // In talk it stays where it is.
    ledger.note_told(&shop, vec!["d1".into()]);
    let task = ledger.open_n_of("shop#p1/t1", "导出", FIRST_NS).unwrap();
    assert_eq!(whose(&ledger, "d1"), agent(&shop));
    assert_eq!(whose(&ledger, "d2"), agent(&task));

    let other = ledger.open_n_of("shop#p1/t2", "导入", FIRST_NS).unwrap();
    let refused = |by: &str| {
        Err(LedgerError::NotYours {
            question: "d1".to_owned(),
            by: by.to_owned(),
        })
    };
    assert_eq!(ledger.answer(&other, "d1", "x", 5), refused(&shop));
    ledger.answer(&task, "d1", "CSV", 6).unwrap();
    assert!(ledger.agents[&shop].told.is_empty());
    ledger.answer(&task, "d2", "去重", 6).unwrap();
    ledger.answer("c-main", "d3", "拆", 6).unwrap();
    assert!(ledger.pending(None).is_empty());
}

#[test]
fn answer_reaches_a_k_on_its_change_and_an_m_in_its_mailbox() {
    let mut ledger = setup();
    let d1 = ledger
        .ask(QuestionDraft::ask(k13(), Some("c1"), "CSV 还是 Excel？"), 2)
        .unwrap();
    ledger
        .answer("c-main", &d1, "只要 CSV", 3)
        .unwrap()
        .unwrap();
    assert!(ledger.pending(None).is_empty());
    assert_eq!(
        ledger.questions[&d1].state,
        QState::Answered {
            answer: "只要 CSV".into(),
            at: 3
        }
    );
    let mail = ledger.read_inbox_k("m1", "k13");
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0].kind, MailKind::Answer);
    assert!(mail[0].text.contains("只要 CSV"));

    let d2 = ledger
        .ask(
            QuestionDraft::ask(Asker::M { id: "m1".into() }, None, "拆吗？"),
            4,
        )
        .unwrap();
    ledger.answer("c-main", &d2, "拆", 5).unwrap();
    let inbox = ledger.read_inbox_m("m1");
    assert_eq!(inbox.mail.len(), 1);
    assert_eq!(inbox.mail[0].change, None);
}

#[test]
fn the_gate_item_is_raised_once_and_only_gsdv_closes_it() {
    let mut ledger = setup();
    let missing = crate::workspace_env::Missing {
        lease: true,
        verify: true,
    };
    let d1 = ledger.raise_gate(missing, 2).unwrap();
    assert_eq!(ledger.raise_gate(missing, 3).unwrap(), d1);
    assert_eq!(ledger.questions[&d1].ns, FIRST_NS);
    let open = Err(LedgerError::GateOpen(d1.clone()));
    assert_eq!(ledger.answer("c-main", &d1, "lab1", 4), open);
    assert_eq!(ledger.withdraw(&d1, "c-main", "不管了", 4), open);
    assert_eq!(ledger.withdraw(&d1, "gsdv", "定了", 5), Ok(None));
    assert_eq!(ledger.pending_gate(), None);
    assert!(ledger.mail.is_empty());
}

#[test]
fn withdraw_by_asker_is_silent_and_by_main_tells_the_asker() {
    let mut ledger = setup();
    let d1 = ledger
        .ask(QuestionDraft::ask(k13(), Some("c1"), "a?"), 2)
        .unwrap();
    let d2 = ledger
        .ask(QuestionDraft::ask(k13(), Some("c1"), "b?"), 3)
        .unwrap();
    assert_eq!(
        ledger.withdraw(&d1, "m2", "x", 4),
        Err(LedgerError::NotAsker {
            question: d1.clone(),
            by: "m2".into()
        })
    );
    assert_eq!(ledger.withdraw(&d1, "m1:k13", "自己解决了", 4), Ok(None));
    assert!(
        ledger
            .withdraw(&d2, "c-main", "不做了", 5)
            .unwrap()
            .is_some()
    );
    assert!(ledger.pending(None).is_empty());
    let mail = ledger.read_inbox_k("m1", "k13");
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0].kind, MailKind::Withdrawn);
    assert_eq!(
        ledger.withdraw(&d2, "c-main", "again", 6),
        Err(LedgerError::QuestionClosed(d2))
    );
}

#[test]
fn k_asks_only_on_a_change_declared_to_it() {
    let mut ledger = setup();
    assert_eq!(
        ledger.ask(QuestionDraft::ask(k13(), None, "?"), 2),
        Err(LedgerError::AskerNeedsChange)
    );
    let k14 = Asker::K {
        m: "m1".into(),
        label: "k14".into(),
    };
    assert_eq!(
        ledger.ask(QuestionDraft::ask(k14, Some("c1"), "?"), 2),
        Err(LedgerError::NotDeclared {
            k: "m1:k14".into(),
            change: "c1".into()
        })
    );
    assert_eq!(
        ledger.ask(
            QuestionDraft::ask(Asker::M { id: "m2".into() }, Some("c1"), "?"),
            2
        ),
        Err(LedgerError::ChangeOfOtherM {
            change: "c1".into(),
            m: "m1".into()
        })
    );
    assert!(ledger.questions.is_empty());
}
