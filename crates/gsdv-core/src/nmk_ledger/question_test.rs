use super::*;

/// m1 with c1 declared to k13; NS "search" with m2.
fn setup() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger.open_change("m1", "s1", "做", 1).unwrap();
    ledger.declare("m1", "k13", &["c1"]).unwrap();
    ledger.add_ns("search", "Search").unwrap();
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

#[test]
fn only_the_last_clicked_question_is_answerable_by_its_ns() {
    let mut ledger = setup();
    let d1 = ledger
        .ask(QuestionDraft::ask(k13(), Some("c1"), "CSV 还是 Excel？"), 2)
        .unwrap();
    let d2 = ledger
        .ask(
            QuestionDraft::ask(Asker::M { id: "m1".into() }, None, "拆吗？"),
            3,
        )
        .unwrap();
    let d3 = ledger
        .ask(
            QuestionDraft::ask(Asker::M { id: "m2".into() }, None, "索引？"),
            4,
        )
        .unwrap();
    assert_eq!(ledger.focus(&d1).unwrap(), MAIN_NS);
    assert_eq!(ledger.focus(&d2).unwrap(), MAIN_NS);
    assert_eq!(ledger.focus(&d3).unwrap(), "search");

    assert_eq!(
        ledger.answer(MAIN_NS, &d1, "CSV", 5),
        Err(LedgerError::NotFocus {
            question: d1.clone(),
            focus: Some(d2.clone())
        })
    );
    assert_eq!(
        ledger.answer(MAIN_NS, &d3, "x", 5),
        Err(LedgerError::WrongNs {
            question: d3.clone(),
            ns: "search".into()
        })
    );
    ledger.answer(MAIN_NS, &d2, "拆", 6).unwrap();
    assert_eq!(ledger.ns[MAIN_NS].focus, None);
    // The earlier click stays pending; it needs clicking again.
    let pending: Vec<&str> = ledger
        .pending(Some(MAIN_NS))
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(pending, [d1.as_str()]);
    assert_eq!(ledger.ns["search"].focus.as_deref(), Some(d3.as_str()));
}

#[test]
fn answer_reaches_a_k_on_its_change_and_an_m_in_its_mailbox() {
    let mut ledger = setup();
    let d1 = ledger
        .ask(QuestionDraft::ask(k13(), Some("c1"), "CSV 还是 Excel？"), 2)
        .unwrap();
    ledger.focus(&d1).unwrap();
    ledger.answer(MAIN_NS, &d1, "只要 CSV", 3).unwrap().unwrap();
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
    ledger.focus(&d2).unwrap();
    ledger.answer(MAIN_NS, &d2, "拆", 5).unwrap();
    let inbox = ledger.read_inbox_m("m1");
    assert_eq!(inbox.mail.len(), 1);
    assert_eq!(inbox.mail[0].change, None);
}

#[test]
fn the_gate_item_is_raised_once_and_only_gsdv_closes_it() {
    let mut ledger = setup();
    let d1 = ledger.raise_gate(2).unwrap();
    assert_eq!(ledger.raise_gate(3).unwrap(), d1);
    assert_eq!(ledger.questions[&d1].ns, MAIN_NS);
    ledger.focus(&d1).unwrap();
    let open = Err(LedgerError::GateOpen(d1.clone()));
    assert_eq!(ledger.answer(MAIN_NS, &d1, "lab1", 4), open);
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
    ledger.focus(&d1).unwrap();
    assert_eq!(
        ledger.withdraw(&d1, "m2", "x", 4),
        Err(LedgerError::NotAsker {
            question: d1.clone(),
            by: "m2".into()
        })
    );
    assert_eq!(ledger.withdraw(&d1, "m1:k13", "自己解决了", 4), Ok(None));
    assert_eq!(ledger.ns[MAIN_NS].focus, None);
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
