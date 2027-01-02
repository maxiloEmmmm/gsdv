//! `change C`: everything about one change — node and document, M and declared K, branch and
//! worktree, request text and amendments, plan spec snapshots, delivery with its proofs
//! and where it stands, review rounds, verification, holds and who waits on it, its questions
//! and its mail. Mail bodies only for its M and its declared K; others see the headers.
use super::super::{Handled, Out, refuse};
use super::fmt;
use super::view::View;
use crate::nmk_block::{BlockedAction, WaitTarget};
use crate::nmk_ledger::{Change, MergeStatus, ReviewStatus};
use crate::nmk_read::flight;
use crate::nmk_verify::CaseResult;
use serde::Serialize;
use serde_json::json;

/// Run `change C`. Example: k13 (`--as k13` in m1) on c34 -> "c34 · NS Main · m1「billing」
/// · K k13 · 开发中\n节点 …\n信件 2（k13 未读 1）\n  #7 doc_change 未读：n1 changed …".
pub(super) fn run(view: &View, id: &str) -> Handled {
    let ledger = view.ledger;
    let change = ledger.changes.get(id).ok_or_else(|| {
        refuse(format!(
            "no change {id:?}; `changes --state all` lists them"
        ))
    })?;
    let row = flight(ledger, id, change);
    let k = row.k.clone();
    let mut text = format!(
        "{id} · NS {} · {}「{}」· K {} · {}",
        view.ns_label(&change.ns),
        change.m,
        view.label(&change.m),
        k.as_deref().unwrap_or("未声明"),
        fmt::state(&row.state)
    );
    if let Some(since) = row.since {
        text.push_str(&format!(
            "（{}）",
            fmt::span(view.now.saturating_sub(since))
        ));
    }
    if row.unclaimed {
        text.push_str(" · ⚠无人认领");
    }
    let node = view.node(&change.node);
    text.push_str(&format!("\n节点 {}", change.node));
    if let Some(node) = node {
        text.push_str(&format!("「{}」· {}", node.label, node.path));
        text.push_str(&format!("\n文档 {}", node.document.display()));
    } else if view.loaded {
        text.push_str("（文档树里已没有这个节点）");
    }
    if let Some(owner) = ledger.owner_entry(&change.node) {
        text.push_str(&format!("\n文档归属 {}（指定在 {}）", owner.1, owner.0));
    }
    let joint = view.joint(&change.node).filter(|_| change.is_open());
    if let Some(joint) = &joint {
        text.push_str(&format!("\n{}", joint.words()));
    }
    text.push_str(&format!("\n开于 {}", fmt::ago(view.now, change.at)));
    text.push_str(&format!("\n内容：{}", change.text));
    for (at, amendment) in change.amendments.iter().enumerate() {
        text.push_str(&format!("\n补充 {}：{amendment}", at + 1));
    }
    text.push_str(&format!("\n分支 {}", change.branch));
    if let Some(base) = &change.base {
        text.push_str(&format!("（自 {base}）"));
    }
    match ledger.worktrees.get(id) {
        Some(tree) => text.push_str(&format!("\nworktree {}", tree.cwd.display())),
        None => text.push_str("\nworktree 还没建（M `declare` 或 K `worktree` 时建）"),
    }
    spec(&mut text, view, change);
    delivery(&mut text, change);
    reviews(&mut text, view, change);
    verify(&mut text, change, view.marks.verifying.get(id));
    if let (None, Some(at)) = (&change.verify, view.marks.verifying.get(id)) {
        text.push_str(&format!("\n测试机 {at}"));
    }
    holds(&mut text, view, id, change);
    let waited_by = waited_by(view, id);
    if !waited_by.is_empty() {
        text.push_str(&format!("\n被等：{}", waited_by.join("、")));
    }
    let questions = questions(&mut text, view, id);
    let bodies = mail_readable(view, change, k.as_deref());
    mail(&mut text, view, id, bodies, k.as_deref());
    if let Some(cancel) = &change.cancelled {
        text.push_str(&format!(
            "\n已取消：{}（{}，{}）",
            cancel.reason,
            cancel.by,
            fmt::ago(view.now, cancel.at)
        ));
    }
    if let Some(at) = change.landed_at {
        text.push_str(&format!("\n已合入（{}）", fmt::ago(view.now, at)));
        if change.tick_pending {
            text.push_str("，step 勾选提交还欠着");
        }
    }
    let mail: Vec<_> = ledger
        .mail
        .iter()
        .filter(|mail| mail.change.as_deref() == Some(id))
        .map(|mail| {
            let mut value = json!(mail);
            if !bodies {
                value["text"] = json!(null);
            }
            value
        })
        .collect();
    Ok(Out {
        text,
        json: json!({
            "id": id,
            "flight": row,
            "node": node.map(|node| json!({"title": node.label, "path": node.path, "document": node.document})),
            "owner": ledger.owner_entry(&change.node).map(|(at, m)| json!({"m": m, "at": at})),
            "worktree": ledger.worktrees.get(id),
            "change": change,
            "joint": joint,
            "waited_by": waited_by,
            "questions": questions,
            "mail": mail,
            "mail_bodies": bodies,
        }),
    })
}

/// The plan spec snapshots with the coordination nodes whose References reach the step, each
/// with its document and commit so the K reads it with `git show`, e.g. "\n快照 plan 0：
/// libs/common/gsdv-spec/ps/p1/t1.md @ 3f2a9c1（引用 orbit-api#cmyr/bftc：core/orbit-api/
/// gsdv-spec/ps/cmyr.api/bftc.task-due.md @ 4034262）", then what stands above the step in the same
/// commit, from the top: "\n  先读上面的：libs/common/gsdv-spec/a1b2.root.md @ 3f2a9c1 →
/// libs/common/gsdv-spec/ps/p1/root.md @ 3f2a9c1".
fn spec(text: &mut String, view: &View, change: &Change) {
    // The step's task is the snapshot's own document.
    let node = view
        .requirements
        .iter()
        .find(|row| row.spec_id == change.node);
    let above: Vec<_> = node
        .map(|node| crate::nmk_model::above(node, view.requirements))
        .unwrap_or_default()
        .into_iter()
        .filter(|row| node.is_some_and(|node| row.repo_document != node.repo_document))
        .collect();
    for (plan, snapshot) in &change.plan_specs {
        text.push_str(&format!(
            "\n快照 plan {plan}：{} @ {}",
            joined(&snapshot.repo, &snapshot.document),
            short(&snapshot.commit)
        ));
        let references: Vec<String> = snapshot
            .references
            .iter()
            .map(|reference| {
                format!(
                    "{}：{} @ {}",
                    reference.node,
                    joined(&reference.repo, &reference.document),
                    short(&reference.commit)
                )
            })
            .collect();
        if !references.is_empty() {
            text.push_str(&format!("（引用 {}）", references.join("、")));
        }
        let above: Vec<String> = above
            .iter()
            .map(|row| {
                let document = joined(&snapshot.repo, &row.repo_document);
                format!("{document} @ {}", short(&snapshot.commit))
            })
            .collect();
        if !above.is_empty() {
            text.push_str(&format!("\n  先读上面的：{}", above.join(" → ")));
        }
    }
}

/// The delivery with its proofs and where it stands. Example: "\n交付 plan 1 @ 3f2a9c1 · 已进试
/// 合并（2 个文件）\n  case a1 --run tasks：通过\n结果：导出完成".
fn delivery(text: &mut String, change: &Change) {
    if let Some(delivery) = &change.delivery {
        text.push_str(&format!(
            "\n交付 plan {} @ {} · {}",
            delivery.plan,
            short(&delivery.head),
            merge_text(&delivery.merge)
        ));
        for (case, proof) in &delivery.verified.cases {
            text.push_str(&format!("\n  case {case} {}", proof.words()));
        }
        for ran in &delivery.verified.asked {
            let words = ran.result.as_ref().map(CaseResult::words);
            let words = words.unwrap_or_else(|| "在跑".to_owned());
            text.push_str(&format!("\n  合入前 {}：{words}", ran.name()));
        }
        if let Some(review) = &delivery.verified.review {
            text.push_str(&format!("\n  M 要注意：{review}"));
        }
        text.push_str(&format!("\n结果：{}", delivery.text));
    }
}

/// A merge state in words, e.g. Waiting {behind: [c71]} -> "等 c71 的裁决".
fn merge_text(merge: &MergeStatus) -> String {
    match merge {
        MergeStatus::Queued => "排队".to_owned(),
        MergeStatus::Integrated { files } => format!("已进试合并（{} 个文件）", files.len()),
        MergeStatus::Landed { files } => format!("已合入（{} 个文件）", files.len()),
        MergeStatus::Empty => "无改动".to_owned(),
        MergeStatus::Conflict { detail } => format!("已退回解决冲突：{detail}"),
        MergeStatus::Withdrawn => "不再算数（退回、作废或有新的交付）".to_owned(),
        MergeStatus::Waiting { behind } => format!("等 {} 的裁决", behind.join("、")),
    }
}

/// Review rounds, e.g. "\n验收 #2 待裁决 @ 3f2a9c1 · 导出按钮完成（3 分钟前）".
fn reviews(text: &mut String, view: &View, change: &Change) {
    for review in &change.reviews {
        let status = match &review.status {
            ReviewStatus::Pending => "待裁决".to_owned(),
            ReviewStatus::Accepted => "已通过".to_owned(),
            ReviewStatus::Superseded => "作废（又交付了，或需求变了）".to_owned(),
            ReviewStatus::Returned { feedback } => format!("已退回：{feedback}"),
        };
        text.push_str(&format!(
            "\n验收 #{} {status} @ {} · {}（{}）",
            review.round,
            short(&review.head),
            review.summary,
            fmt::ago(view.now, review.at)
        ));
        if let Some(reason) = review.manager_review.as_ref().filter(|why| !why.is_empty()) {
            text.push_str(&format!(" · M 要注意：{reason}"));
        }
    }
}

/// The run of tests in flight with what it is at, and the failed ones, e.g. "\n验证 gate running
/// （plan 1 @ 3f2a9c1）：lab1 · 1/3 · 重启后还在：重启".
fn verify(text: &mut String, change: &Change, at: Option<&String>) {
    if let Some(run) = &change.verify {
        text.push_str(&format!(
            "\n验证 {} {}（plan {} @ {}）{}",
            run.purpose.name(),
            serde_tag(&run.state),
            run.plan,
            short(&run.head),
            at.map_or(String::new(), |at| format!("：{at}"))
        ));
        for case in run.verified.runs() {
            text.push_str(&format!("\n  case {} --run {}", case.id, case.test));
        }
    }
    for failure in &change.verify_failures {
        let first = failure.lines().next().unwrap_or_default();
        text.push_str(&format!("\n验证失败：{first}"));
    }
}

/// The holds on the change with each target's state, e.g. "\n阻塞 k13 的工作：等 c7（✓）、
/// d24 · 原因 …".
fn holds(text: &mut String, view: &View, id: &str, change: &Change) {
    for block in &change.blocks {
        let what = match &block.action {
            BlockedAction::Land => "合入".to_owned(),
            BlockedAction::Work => format!("{} 的工作", view.ledger.worker(id)),
            BlockedAction::Worktree => "worktree".to_owned(),
        };
        text.push_str(&format!(
            "\n阻塞 {what}（{}）",
            fmt::ago(view.now, block.since)
        ));
        if !block.waits_for.is_empty() {
            let targets: Vec<String> = block
                .waits_for
                .iter()
                .map(|target| {
                    let done = if view.ledger.wait_done(target) {
                        "✓"
                    } else {
                        "等"
                    };
                    format!("{} {done}", target.id())
                })
                .collect();
            text.push_str(&format!("：{}", targets.join("、")));
        }
        if !block.reason.is_empty() {
            text.push_str(&format!(" · 原因 {}", block.reason));
        }
    }
}

/// Open changes holding for this one, e.g. "c34" -> ["c40"].
fn waited_by<'a>(view: &View<'a>, id: &str) -> Vec<&'a str> {
    view.ledger
        .changes
        .iter()
        .filter(|(_, other)| other.is_open())
        .filter(|(_, other)| {
            other
                .blocks
                .iter()
                .flat_map(|block| &block.waits_for)
                .any(|target| matches!(target, WaitTarget::Change(c) if c == id))
        })
        .map(|(other, _)| other.as_str())
        .collect()
}

/// The questions on the change, pending first, e.g. "\n问题 d155 待确认（m1:k13）：只要 CSV？";
/// returns their IDs.
fn questions(text: &mut String, view: &View, id: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for (qid, question) in view
        .ledger
        .questions
        .iter()
        .filter(|(_, question)| question.change.as_deref() == Some(id))
    {
        text.push_str(&format!(
            "\n问题 {qid}（{}）{} · {}",
            question.asker.id(),
            question.text,
            fmt::question_state(&question.state)
        ));
        ids.push(qid.clone());
    }
    ids
}

/// Whether the caller may read the change's mail bodies: its M, or the K declared on it
/// (`--as`). Example: m1 on its c34 -> true; m1 `--as k14` while k13 has c34 -> false.
fn mail_readable(view: &View, change: &Change, k: Option<&str>) -> bool {
    view.caller.agent == change.m && (view.caller.k.is_none() || view.caller.k.as_deref() == k)
}

/// The mail on the change, oldest first: header lines, and bodies only when `bodies`.
/// Example: "\n信件 2（k13 未读 1）\n  #7 doc_change 未读 · 3 分钟前：n1 changed …".
fn mail(text: &mut String, view: &View, id: &str, bodies: bool, k: Option<&str>) {
    let on: Vec<_> = view
        .ledger
        .mail
        .iter()
        .filter(|mail| mail.change.as_deref() == Some(id))
        .collect();
    if !view.ledger.changes[id].is_open() {
        text.push_str(&format!("\n读过的信已移到日志：`log {id}`"));
    }
    if on.is_empty() {
        return;
    }
    let unread = on.iter().filter(|mail| !mail.read_k).count();
    text.push_str(&format!(
        "\n信件 {}（{} 未读 {unread}）",
        on.len(),
        k.unwrap_or("K")
    ));
    for mail in on {
        text.push_str(&format!(
            "\n  #{} {}{} · {}",
            mail.seq,
            serde_tag(&mail.kind),
            if mail.read_k { "" } else { " 未读" },
            fmt::ago(view.now, mail.at)
        ));
        if bodies {
            text.push_str(&format!("：{}", mail.text));
        }
    }
    if !bodies {
        let k = k.map_or(String::new(), |k| {
            format!(" 和 {}:{k}", view.ledger.changes[id].m)
        });
        text.push_str(&format!(
            "\n  （正文只给 {}{k}）",
            view.ledger.changes[id].m
        ));
    }
}

/// A unit enum's serde name, e.g. MailKind::DocChange -> "doc_change".
fn serde_tag(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(tag)) => tag,
        _ => String::new(),
    }
}

/// A commit shortened for reading, e.g. "3f2a9c1e…" -> "3f2a9c1".
fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// A repository-relative document joined to its repository, e.g. ("svc/a", "gsdv-spec/x.md")
/// -> "svc/a/gsdv-spec/x.md"; the workspace's own repository -> the document.
fn joined(repo: &std::path::Path, document: &std::path::Path) -> String {
    repo.join(document).display().to_string()
}
