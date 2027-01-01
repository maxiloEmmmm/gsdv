//! 待确认 items go to the agent that talks them over with the user (docs/nmk-v2.md §6): the
//! one that dispatched the work, else an N of its documents or the NS's main dialogue ([`crate::nmk_ledger::Ledger::answerer`]). Opening that agent, by its own row or by a click on
//! one of its items, gives it every item of its own that its session was not given yet, in one
//! file named by one line: in the first prompt of a process that starts for it (`nodes.rs`), typed into
//! one that runs (`nodes/dialogue.rs`). The one writer of a process's `telling` mark after its launch.
use super::action::Origin;
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{Answerer, Ledger, QKind, Question};
use crate::nmk_model::NmkRequirement;

/// How an agent works through the items, below them in the file.
const HOW: &str = include_str!("../../../../../assets/nmk-rules/questions.md");

/// The 待确认 items one opening gives an agent, e.g. {ids: ["d1", "d4"], text: "用户点开了你。…"}.
pub(super) struct Items {
    /// Oldest first.
    pub(super) ids: Vec<String>,
    /// What the agent reads.
    pub(super) text: String,
}

impl Items {
    /// The name of their file for `agent`. Example: (n3, [d1, d2, d4]) -> "n3-d1-d4"; [d1] -> "n3-d1".
    pub(super) fn file_name(&self, agent: &str) -> String {
        match self.ids.as_slice() {
            [first, .., last] => format!("{agent}-{first}-{last}"),
            ids => format!("{agent}-{}", ids.concat()),
        }
    }

    /// Journal that they go to `agent`. Example: (/w, "n3", Desktop) -> a `pending` row.
    pub(super) fn record(&self, path: &Path, agent: &str, origin: Origin) {
        crate::nmk_journal::record(
            path,
            NmkEvent::Pending,
            serde_json::json!({"agent": agent, "questions": self.ids, "origin": origin.as_str()}),
        );
    }
}

impl WorkspaceRuntime {
    /// The agent a click on item `id` opens, its N created when there is none. Example: d155
    /// on shop#p1/t1/a1, dispatched by n9 -> "n9"; begun in the menu without any N -> "n3" of
    /// shop#p1/t1, new; "d9" answered -> Err("d9 is no
    /// longer pending").
    pub(super) fn nmk_pending_agent(&mut self, index: usize, id: &str) -> Result<String, String> {
        let question = self
            .nmk_ledger(index)?
            .pending_question(id)
            .map_err(|error| error.to_string())?
            .clone();
        let (ledger, docs) = self.nmk_ledger_and_loaded(index)?;
        match ledger.answerer(id, &question, docs) {
            Answerer::Agent(id) => Ok(id),
            Answerer::NewN(_) if docs.is_none() => {
                Err("gsdv is still reading the documents; click again in a moment".to_owned())
            }
            Answerer::NewN(document) => self.nmk_n_of(index, &question.ns, &document),
        }
    }

    /// The pending items of agent `id`'s own that its session was not given yet, oldest first, also
    /// those another agent was talking over; None without any. Example: n3 with d1 and d4 on two
    /// steps of its task -> both; asked again while they are on their way -> None.
    pub(super) fn nmk_items_to_bring(&self, index: usize, id: &str) -> Option<Items> {
        let (ledger, docs) = self.nmk_ledger_and_loaded(index).ok()?;
        let mine = Answerer::Agent(id.to_owned());
        let agent = ledger.agents.get(id)?;
        // One that ended has none on their way.
        let live = self.slots[index]
            .nmk
            .as_ref()
            .filter(|view| view.running(id))
            .and_then(|view| view.live.get(id));
        let telling = |item: &str| live.is_some_and(|live| live.telling.contains(item));
        let items: Vec<(&str, &Question)> = ledger
            .pending(None)
            .into_iter()
            .filter(|(item, _)| !agent.told.contains(*item) && !telling(item))
            .filter(|(item, question)| ledger.answerer(item, question, docs) == mine)
            .collect();
        if items.is_empty() {
            return None;
        }
        let blocks: Vec<String> = items
            .iter()
            .map(|(item, question)| self.nmk_pending_text(index, item, question))
            .collect();
        let steps: std::collections::BTreeSet<_> = items
            .iter()
            .filter_map(|(_, question)| ledger.question_node(question))
            .collect();
        let several = match steps.len() {
            0 | 1 => "",
            _ => "它们是几个 step 的，合在一起由你谈，每项写着是哪份文档。",
        };
        let text = format!(
            "用户点开了你。待确认里有 {} 项归你和用户谈。{several}\n\n{}\n\n{HOW}",
            blocks.len(),
            blocks.join("\n\n")
        );
        let ids = items.iter().map(|(item, _)| (*item).to_owned()).collect();
        Some(Items { ids, text })
    }

    /// The user opened agent `id`, which runs: give it its items ([`Self::nmk_items_to_bring`]); one
    /// that was started for this has them in its first prompt. Example: n3 with d1 and d4 ->
    /// "Read this first: /…/say/n3-d1-d4.md" in its dialogue; opened again -> nothing.
    pub(super) fn nmk_bring_pending(&mut self, index: usize, id: &str, origin: Origin) {
        let path = self.slots[index].data.path.clone();
        let Some(items) = self.nmk_items_to_bring(index, id) else {
            return;
        };
        let Some(live) = self
            .nmk_view_mut(&path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        live.telling.extend(items.ids.iter().cloned());
        let kind = live.kind;
        items.record(&path, id, origin);
        self.nmk_say_pending(&path, id, kind, items);
    }

    /// Put the items' text in its file and then the line naming it into the dialogue. Example:
    /// (n3, [d1, d4]) -> "Read this first: /…/say/n3-d1-d4.md" + Enter.
    fn nmk_say_pending(&self, path: &Path, agent: &str, kind: AgentKind, items: Items) {
        let Some(dir) = crate::nmk_worktree::workspace_dir(path) else {
            return;
        };
        let tx = self.app_event_tx.clone();
        let (path, agent) = (path.to_owned(), agent.to_owned());
        crate::task::spawn_on(&self.background_runtime, async move {
            let name = items.file_name(&agent);
            let file = crate::nmk_say::write(&dir, &name, &items.text).await;
            (tx)(RuntimeEvent::PendingSaid(
                path,
                agent,
                kind,
                items.ids,
                file.map(|file| crate::nmk_say::line(&[file]))
                    .map_err(|error| error.to_string()),
            ));
        });
    }

    /// The items' file is written: its line goes to the dialogue. Example: Ok -> pasted + Enter
    /// once the CLI is at its prompt; a write error -> a toast, and the next opening tries again.
    pub(super) fn nmk_pending_said(
        &mut self,
        path: &Path,
        agent: &str,
        kind: AgentKind,
        ids: Vec<String>,
        line: Result<String, String>,
    ) {
        match line {
            Ok(line) => self.nmk_input(path, agent, kind, NmkInput::Pending { line, ids }),
            Err(error) => {
                if let Some(live) = self
                    .nmk_view_mut(path)
                    .and_then(|view| view.live.get_mut(agent))
                {
                    live.telling.retain(|id| !ids.contains(id));
                }
                self.push_toast(format!("{}: {error}", ids.join(", ")), ToastLevel::Error);
            }
        }
    }

    /// The ledger with the loaded documents, None before the first load. Example: right after start ->
    /// (ledger, None).
    pub(super) fn nmk_ledger_and_loaded(
        &self,
        index: usize,
    ) -> Result<(&Ledger, Option<&[NmkRequirement]>), String> {
        let docs = self.slots[index]
            .nmk
            .as_ref()
            .filter(|view| view.facts.loaded)
            .map(|view| view.requirements.as_slice());
        Ok((self.nmk_ledger(index)?, docs))
    }

    /// One item as its agent reads it: who asks, about what, and the command that closes it.
    /// Example: ("d155", k13's "只导出 CSV 吗？" on c34) -> "### d155 只导出 CSV 吗？\n提问者：m1:k13；
    /// 变更 c34；文档 shop#p1/t1/a1（shop / 导出）\n…\n提交：`gsdv nmk answer d155 <结论>`".
    fn nmk_pending_text(&self, index: usize, id: &str, question: &Question) -> String {
        let node = self
            .nmk_ledger(index)
            .ok()
            .and_then(|ledger| ledger.question_node(question));
        let mut lines = vec![format!("### {id} {}", question.text.trim())];
        let mut about = format!("提问者：{}", question.asker.id());
        if let Some(change) = &question.change {
            about.push_str(&format!("；变更 {change}"));
        }
        if let Some(node) = node {
            about.push_str(&format!("；文档 {node}"));
            if let Some(doc) = self.nmk_spec_node(index, node) {
                about.push_str(&format!("（{}）", doc.path));
            }
        }
        lines.push(about);
        let ledger = self.nmk_ledger(index).ok();
        if let Some(talker) = ledger.and_then(|ledger| ledger.talker(id)) {
            lines.push(format!(
                "这一项刚才在 {talker} 那里谈，现在归你：用户可能已经定了一部分，先读它的文档，定了的不再问。"
            ));
        }
        if !question.options.is_empty() {
            lines.push(format!("选项：{}", question.options.join(" / ")));
        }
        if let Some(recommend) = &question.recommend {
            lines.push(format!("提问者的推荐：{recommend}"));
        }
        if let Some(detail) = question.detail.as_deref().map(str::trim)
            && !detail.is_empty()
        {
            lines.push(format!("说明：{detail}"));
        }
        lines.push(format!("提交：{}", closing(id, question)));
        lines.join("\n")
    }
}

/// How an item is closed. Example: ("d155", a plain question) -> "`gsdv nmk answer d155 <结论>`".
fn closing(id: &str, question: &Question) -> String {
    match &question.kind {
        QKind::Ask => format!("`gsdv nmk answer {id} <结论>`"),
        QKind::Route { .. } => {
            let give = match &question.recommend {
                Some(m) => format!("交给 {m} 用 `gsdv nmk answer {id} --yes`，换一个用 `gsdv nmk answer {id} <M 的 ID>`，新建一个用 `gsdv nmk answer {id} --yes <名字>`"),
                None if question.options.is_empty() => {
                    format!("新建一个 M 交过去用 `gsdv nmk answer {id} --yes [名字]`")
                }
                None => format!("交给一个 M 用 `gsdv nmk answer {id} <M 的 ID>`，新建一个用 `gsdv nmk answer {id} --yes <名字>`"),
            };
            format!("{give}，用户说不做用 `gsdv nmk answer {id} --no <原因>`")
        }
        // Settling what it asks closes it (`workspace_env`); `answer` is refused.
        QKind::Gate => "先问用户，他答了再做，文档里写着测试机也不算他答了。说明里还没定的逐项定下来。测试机租约：只在本机测试 `gsdv lease setup local`；用 gsdv 的租约 `gsdv lease setup gsdv`；工作区自己提供就和用户把工作区 Makefile 的 lease-acquire、lease-release、lease-take、lease-list 四个目标写好。反复验证：gsdv 自带的 `gsdv verify setup gsdv`；工作区自己提供就写好三个 verify-* 目标。定好后 gsdv 自动移除这一项，不用 `answer`".to_owned(),
    }
}
