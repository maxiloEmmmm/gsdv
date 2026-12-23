//! A click on a 待确认 item (docs/nmk-v2.md §6): the item becomes its NS's focus (the last
//! click wins; earlier items stay pending), the NS's main dialogue runs (resumed in its
//! session), gets one line naming the file with the item and what to do, pasted once through the single input route; a
//! desktop click also shows it in the center beside the item's detail panel (the Web page opens
//! its own). The one writer of [`WorkspaceNodes::detail`] and of a process's `pending` mark.
use super::action::Origin;
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{QKind, QState, Question, main_agent_id};
use crate::nmk_view::Center;

impl WorkspaceRuntime {
    /// Run the click on item `id` of the workspace at `index`. The text is pasted and submitted
    /// once the main dialogue reads keys itself (the held input of `nodes/input.rs`, where a
    /// later click replaces an item not written yet); clicking
    /// the item its process already got only shows it again. Example: (0, "d155", Desktop) of
    /// Main with c-main parked -> c-main resumes, focus d155, the text pasted + Enter, c-main
    /// shown, detail d155 open; then (0, "d156", Web) -> focus d156, d156's text pasted, the
    /// desktop still shows c-main with d155's detail, d155 still pending.
    pub(super) fn nmk_pending_click(
        &mut self,
        index: usize,
        id: &str,
        origin: Origin,
    ) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let ledger = self.nmk_ledger(index)?;
        let question = ledger
            .questions
            .get(id)
            .ok_or_else(|| format!("no question {id}"))?;
        if question.state != QState::Pending {
            return Err(format!("{id} is no longer pending"));
        }
        let ns = question.ns.clone();
        let main = main_agent_id(&ns);
        let node = match &question.kind {
            QKind::Route { node } => Some(node.clone()),
            _ => question
                .change
                .as_ref()
                .and_then(|change| ledger.changes.get(change))
                .map(|change| change.node.clone()),
        };
        let node_path = node.as_deref().and_then(|node| {
            self.slots[index].nmk.as_ref().and_then(|view| {
                view.requirements
                    .iter()
                    .find(|requirement| requirement.spec_id == node)
                    .map(|requirement| requirement.path.clone())
            })
        });
        let text = prompt(id, question, node.as_deref(), node_path.as_deref());
        self.nmk_ensure_running(index, &main)?;
        self.nmk_ledger_mut(index)?
            .focus(id)
            .map_err(|error| error.to_string())?;
        if origin == Origin::Desktop {
            self.nmk_show(index, Center::Agent(main.clone()));
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        if origin == Origin::Desktop {
            view.detail = Some(id.to_owned());
        }
        let Some(live) = view.live.get_mut(&main) else {
            return Err(format!("{main} is not running"));
        };
        let sent = live.pending.as_deref() != Some(id);
        let kind = live.kind;
        if sent {
            live.pending = Some(id.to_owned());
            self.nmk_say_pending(&path, &main, kind, id, text);
        }
        crate::nmk_journal::record(
            &path,
            NmkEvent::Pending,
            serde_json::json!({
                "question": id, "ns": ns, "agent": main, "sent": sent, "origin": origin.as_str(),
            }),
        );
        self.mark_render_dirty();
        Ok(())
    }

    /// Put the item's text in its file and then the line naming it into the main dialogue.
    /// Example: d155 -> "Read this first: /…/say/d155.md" + Enter.
    fn nmk_say_pending(&self, path: &Path, main: &str, kind: AgentKind, id: &str, text: String) {
        let Some(dir) = crate::nmk_worktree::workspace_dir(path) else {
            return;
        };
        let tx = self.app_event_tx.clone();
        let (path, main, id) = (path.to_owned(), main.to_owned(), id.to_owned());
        crate::task::spawn_on(&self.background_runtime, async move {
            let line = crate::nmk_say::say(&dir, &id, &text).await;
            (tx)(RuntimeEvent::PendingSaid(
                path,
                main,
                kind,
                id,
                line.map_err(|error| error.to_string()),
            ));
        });
    }

    /// The item's file is written: its line goes to the dialogue unless the user clicked another
    /// item meanwhile. Example: d155 written, d156 clicked since -> nothing; a write error -> a
    /// toast, and the next click tries again.
    pub(super) fn nmk_pending_said(
        &mut self,
        path: &Path,
        main: &str,
        kind: AgentKind,
        id: &str,
        line: Result<String, String>,
    ) {
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(main))
            .filter(|live| live.pending.as_deref() == Some(id))
        else {
            return;
        };
        match line {
            Ok(line) => self.nmk_input(path, main, kind, NmkInput::Pending(line)),
            Err(error) => {
                live.pending = None;
                self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
            }
        }
    }

    /// Close the detail panel of the workspace at `index`. Example: d155 open -> none.
    pub(super) fn nmk_close_detail(&mut self, index: usize) {
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.detail = None;
        }
        self.mark_render_dirty();
    }
}

/// The text a click puts before the main dialogue (in a file, `nmk_say.rs`): the item with its context and how to close
/// it. Example: ("d155", k13's "只导出 CSV 吗？" on c34, …) -> "这是待确认 d155：只导出 CSV 吗？\n
/// 提问者：m1:k13；变更 c34；文档 shop / 导出 CSV\n…和用户讨论这一项；…；用户回复 done 时执行 `gsdv
/// nmk answer d155 <结论>`，只处理这一项。".
fn prompt(id: &str, question: &Question, node: Option<&str>, node_path: Option<&str>) -> String {
    let mut lines = vec![format!("这是待确认 {id}：{}", question.text.trim())];
    let mut about = format!("提问者：{}", question.asker.id());
    if let Some(change) = &question.change {
        about.push_str(&format!("；变更 {change}"));
    }
    if let Some(node) = node {
        about.push_str(&format!("；文档 {}", node_path.unwrap_or(node)));
    }
    lines.push(about);
    if !question.options.is_empty() {
        lines.push(format!("选项：{}", question.options.join(" / ")));
    }
    if let Some(recommend) = &question.recommend {
        lines.push(format!("推荐：{recommend}"));
    }
    if let Some(detail) = question.detail.as_deref().map(str::trim)
        && !detail.is_empty()
    {
        lines.push(format!("说明：{detail}"));
    }
    let how = match &question.kind {
        QKind::Route { .. } => {
            let done = match &question.recommend {
                Some(m) => format!("`gsdv nmk answer {id} --yes`（交给 {m}；换一个就 `gsdv nmk answer {id} <M 的 ID>`，新建一个就 `gsdv nmk answer {id} --yes <名字>`）"),
                None if question.options.is_empty() => {
                    format!("`gsdv nmk answer {id} --yes [名字]`（新建一个 M，把它交过去）")
                }
                None => format!("`gsdv nmk answer {id} <接手的 M 的 ID>`（新建一个就 `gsdv nmk answer {id} --yes <名字>`）"),
            };
            format!("用户回复 done 时执行 {done}，用户说先不做时执行 `gsdv nmk answer {id} --no <原因>`")
        }
        QKind::Ask => format!(
            "结论定下或改变了需求文档写的内容时，先用 `spec` 改文档（只是操作上的答复不用改）；用户回复 done 时执行 `gsdv nmk answer {id} <结论>`"
        ),
        // Settling the lease closes it (`workspace_env`); `answer` is refused.
        QKind::Gate => "用户定下来后按结论做一种：只在本机测试就执行 `gsdv lease setup local`；用 gsdv 的租约就执行 `gsdv lease setup gsdv`；工作区自己提供就和用户把工作区 Makefile 的 lease-acquire、lease-release、lease-take、lease-list 四个目标写好。定好后 gsdv 自动移除这一项，不用 `answer`".to_owned(),
    };
    lines.push(format!("和用户讨论这一项；{how}，只处理这一项。"));
    lines.join("\n")
}
