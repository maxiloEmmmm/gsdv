use super::*;
use crate::nmk_model::NmkTaskKind;

#[test]
fn new_m_proposal_takes_effect_only_when_confirmed_as_focus() {
    let mut ledger = Ledger::default();
    let id = ledger
        .propose(
            MAIN_NS,
            Proposal::NewM {
                label: "pay".into(),
            },
            "支付单独一个 M",
            1,
        )
        .unwrap();
    assert!(!ledger.agents.contains_key("m1"));
    assert_eq!(ledger.pending(Some(MAIN_NS)).len(), 1);
    assert_eq!(
        ledger.confirm(MAIN_NS, &id, 2),
        Err(LedgerError::NotFocus {
            question: id.clone(),
            focus: None
        })
    );

    ledger.focus(&id).unwrap();
    assert_eq!(
        ledger.answer(MAIN_NS, &id, "yes", 2),
        Err(LedgerError::NeedsVerdict(id.clone()))
    );
    assert_eq!(ledger.confirm(MAIN_NS, &id, 3), Ok(Some("m1".into())));
    assert_eq!(ledger.agents["m1"].role, AgentRole::M);
    assert_eq!(ledger.questions[&id].state, QState::Confirmed { at: 3 });
    assert!(ledger.pending(None).is_empty());
    assert_eq!(ledger.ns[MAIN_NS].focus, None);
    // The Main asked; it gets no mail.
    assert!(ledger.mail.is_empty());
}

#[test]
fn rejected_proposal_changes_nothing() {
    let mut ledger = Ledger::default();
    let id = ledger
        .propose(MAIN_NS, Proposal::NewN { label: "ui".into() }, "开个 N", 1)
        .unwrap();
    ledger.focus(&id).unwrap();
    ledger.reject(MAIN_NS, &id, "先不开", 2).unwrap();
    assert!(!ledger.agents.contains_key("n1"));
    assert!(matches!(
        ledger.questions[&id].state,
        QState::Rejected { .. }
    ));
    assert_eq!(
        ledger.confirm(MAIN_NS, &id, 3),
        Err(LedgerError::QuestionClosed(id))
    );
}

#[test]
fn bind_proposal_is_checked_when_proposed_and_again_when_confirmed() {
    let mut ledger = Ledger::default();
    let n = ledger.add_agent(MAIN_NS, AgentRole::N, "ui").unwrap();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    let bind = Proposal::Bind {
        n: n.clone(),
        m: m.clone(),
    };
    assert_eq!(
        ledger.propose(
            MAIN_NS,
            Proposal::Unbind {
                n: n.clone(),
                m: m.clone()
            },
            "解绑",
            1
        ),
        Err(LedgerError::NotBound {
            n: n.clone(),
            m: m.clone()
        })
    );
    let id = ledger.propose(MAIN_NS, bind, "ui 交给 pay", 1).unwrap();
    ledger.focus(&id).unwrap();
    ledger.remove_agent(&m).unwrap();
    assert_eq!(
        ledger.confirm(MAIN_NS, &id, 2),
        Err(LedgerError::UnknownAgent(m))
    );
    assert_eq!(ledger.questions[&id].state, QState::Pending);

    let m2 = ledger.add_agent(MAIN_NS, AgentRole::M, "ship").unwrap();
    let id2 = ledger
        .propose(
            MAIN_NS,
            Proposal::Bind {
                n: n.clone(),
                m: m2.clone(),
            },
            "ui 交给 ship",
            3,
        )
        .unwrap();
    ledger.focus(&id2).unwrap();
    assert_eq!(ledger.confirm(MAIN_NS, &id2, 4), Ok(None));
    assert_eq!(ledger.bound_ms(&n), [m2.as_str()]);
}

#[test]
fn confirmed_stop_marks_the_m_stopped_by_main() {
    let mut ledger = Ledger::default();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    ledger
        .open_change(&m, "shop#s1", NmkTaskKind::Development, &m, "做", 1)
        .unwrap();
    let id = ledger.ask_stop_m(&m, "c1 还在开发", 2).unwrap();
    ledger.focus(&id).unwrap();
    ledger.confirm(MAIN_NS, &id, 3).unwrap();
    assert!(ledger.agents[&m].stopped_by_main);
}

#[test]
fn plain_question_takes_no_verdict() {
    let mut ledger = Ledger::default();
    let m = ledger.add_agent(MAIN_NS, AgentRole::M, "pay").unwrap();
    let id = ledger
        .ask(QuestionDraft::ask(Asker::M { id: m }, None, "拆吗？"), 1)
        .unwrap();
    ledger.focus(&id).unwrap();
    assert_eq!(
        ledger.confirm(MAIN_NS, &id, 2),
        Err(LedgerError::NotProposal(id.clone()))
    );
    assert_eq!(
        ledger.reject(MAIN_NS, &id, "no", 2),
        Err(LedgerError::NotProposal(id))
    );
}
