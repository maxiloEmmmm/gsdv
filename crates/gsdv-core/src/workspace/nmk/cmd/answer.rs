//! `answer`: a main dialogue or an N closes a 待确认 item it talked over with the user
//! ([`crate::nmk_ledger::Ledger::answerer`] says whose it is).
use super::{Caller, Handled, Later, Out, hand, ledger_error, refuse};
use crate::nmk_cli::AnswerBody;
use crate::nmk_ledger::{Pick, QKind};
use crate::workspace::nmk::WorkspaceRuntime;
use crate::workspace::nmk::case_ids::Numbered;
use crate::workspace::nmk::plan_spec::snapshot_outdated;
use serde_json::json;

/// `answer D TEXT|--yes|--no REASON` ([`conclude`]). When the step was edited
/// since the question was asked, the conclusion was written into its document first: the K gets
/// both as one instruction, by a renewed snapshot, once every case has its ID.
/// Example: ("d8", Text) after a `spec edit` of c1's step -> c1's snapshot renewed, then answered.
pub(super) fn run(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: String,
    body: AnswerBody,
    later: &mut Option<Later>,
) -> Handled {
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let written = ledger
        .questions
        .get(&id)
        .filter(|question| question.kind == QKind::Ask && matches!(body, AnswerBody::Text(_)))
        .and_then(|question| {
            let change = question.change.clone()?;
            snapshot_outdated(ledger, &change, question.at).then_some(change)
        });
    let Some(change) = written else {
        return conclude(rt, caller, &id, body, None);
    };
    let nodes = vec![ledger.changes[&change].node.clone()];
    let then = move |rt: &mut WorkspaceRuntime, caller: &Caller, numbered: &Numbered, _: &mut _| {
        conclude(rt, caller, &id, body, Some((&change, numbered)))
    };
    rt.nmk_number_cases(caller, nodes, later, Box::new(then))
}

/// Close a question: its asker is mailed, after the snapshot of `written` (its change, the
/// numbered step) is renewed; a "which M" item gives its node to an M or leaves it without.
/// Example: ("d8", Text("只要 CSV")) asked by k13 -> "d8 已答复，m1:k13 会在信箱里读到"; an item
/// of another agent -> refused.
fn conclude(
    rt: &mut WorkspaceRuntime,
    caller: &Caller,
    id: &str,
    body: AnswerBody,
    written: Option<(&str, &Numbered)>,
) -> Handled {
    let at = crate::file_sink::now_ms();
    let ledger = rt.nmk_ledger(caller.index).map_err(refuse)?;
    let question = ledger
        .questions
        .get(id)
        .ok_or_else(|| refuse(format!("no question {id}")))?;
    let route = matches!(question.kind, QKind::Route { .. });
    let asker = question.asker.id();
    let text = match body {
        AnswerBody::Text(text) if !route => text,
        AnswerBody::Text(m) => {
            return hand::answer(rt, caller, id, Pick::M(m.trim().to_owned()), at);
        }
        AnswerBody::Yes(name) => {
            return hand::answer(rt, caller, id, name.map_or(Pick::Proposed, Pick::New), at);
        }
        AnswerBody::No(reason) => {
            rt.nmk_ledger_mut(caller.index)
                .map_err(refuse)?
                .leave_without_m(&caller.agent, id, &reason, at)
                .map_err(ledger_error)?;
            return Ok(Out {
                text: format!("{id} 已否决：先不指定 M"),
                json: json!({"question": id, "rejected": true}),
            });
        }
    };
    let seq = rt
        .nmk_ledger_mut(caller.index)
        .map_err(refuse)?
        .answer(&caller.agent, id, &text, at)
        .map_err(ledger_error)?;
    if let (Some((change, numbered)), Some(seq)) = (written, seq) {
        rt.nmk_record_plan_spec(caller.index, change, numbered);
        let ledger = rt.nmk_ledger_mut(caller.index).map_err(refuse)?;
        ledger.add_to_mail(
            seq,
            "结论已写进文档，快照已换成最新：按 `change C` 里的快照做，和这封信有出入时以文档为准。",
        );
    }
    Ok(Out {
        text: match seq {
            Some(_) => format!("{id} 已答复，{asker} 会在信箱里读到"),
            None => format!("{id} 已答复"),
        },
        json: json!({"question": id, "answered": true, "mail": seq}),
    })
}
