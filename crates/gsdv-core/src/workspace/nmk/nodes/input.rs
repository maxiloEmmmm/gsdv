//! The single entry for user input to NMK terminals: both frontends queue
//! `RuntimeEvent::Input`; the agent's [`Dialogue`](super::dialogue::Dialogue) holds it until its CLI
//! takes it.
use super::*;
use std::time::Duration;

/// How often a dialogue with input on its way is looked at beside the agent's own reports.
const LOOK: Duration = Duration::from_millis(100);

/// User input addressed to one NMK agent's terminal.
#[derive(Debug, Clone)]
pub enum NmkInput {
    /// Bytes produced by the frontend's native key encoder, e.g. `b"done\r"`.
    Keys(Vec<u8>),
    /// Literal paste text, encoded later with the child's terminal mode.
    Paste(String),
    /// A quick reply: paste the text, then submit it, e.g. "继续"; "" is the submit key alone.
    Reply(String),
    /// gsdv's line naming the file with the agent's 待确认 items: pasted and submitted like a reply.
    Pending {
        /// E.g. "Read this first: /…/say/n3-d1-d4.md".
        line: String,
        /// The items in it, e.g. ["d1", "d4"].
        ids: Vec<String>,
    },
}

impl WorkspaceRuntime {
    /// Deliver user input in arrival order, e.g. a paste followed by Enter reaches the same
    /// process. Example: "hi" while the CLI starts, then Enter -> both written once it reads keys;
    /// a quick reply -> typed once it is at its prompt.
    pub(in crate::workspace::nmk) fn nmk_input(
        &mut self,
        path: &Path,
        id: &str,
        kind: AgentKind,
        input: NmkInput,
    ) {
        // gsdv's record of what the user said to an N or a main dialogue (the feed's 原话).
        if let Some(role) = self
            .nmk_view(path)
            .and_then(|view| view.live.get(id))
            .filter(|live| live.kind == kind)
            .map(|live| live.role)
        {
            self.nmk_note_said(path, id, role, &input);
        }
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.kind == kind)
        else {
            return;
        };
        // Typing counts as use: an N or main dialogue being typed into is not idle.
        live.active_at = std::time::Instant::now();
        live.dialogue.push(input);
        self.nmk_move_dialogue(path, id);
    }

    /// Move agent `id`'s input on and look again shortly while some is on its way. Example: a reply
    /// to an N that resumes -> a look every 100 ms until its turn began; nothing held -> nothing.
    pub(super) fn nmk_move_dialogue(&mut self, path: &Path, id: &str) {
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        let Some(host) = live.host.as_mut() else {
            return;
        };
        let progress = live.dialogue.advance(host);
        if progress.wrote {
            // The input feeds the next turn: that turn is not a spin.
            live.turns.input();
        }
        let look = !live.dialogue.idle() && !live.dialogue.looking;
        live.dialogue.looking |= look;
        let generation = live.generation;
        self.nmk_note_told(path, id, progress.told);
        if let Some(line) = progress.stuck {
            self.push_toast(
                format!(
                    "{id}：发给它的「…{line}」没有开始一轮，可能还停在输入框里，打开它按 Enter"
                ),
                ToastLevel::Error,
            );
        }
        if look {
            let tx = self.app_event_tx.clone();
            let (path, id) = (path.to_owned(), id.to_owned());
            crate::task::spawn_on(&self.background_runtime, async move {
                tokio::time::sleep(LOOK).await;
                (tx)(RuntimeEvent::DialogueDue(path, id, generation));
            });
        }
    }

    /// A look [`nmk_move_dialogue`](Self::nmk_move_dialogue) asked for; one for an earlier process of
    /// the agent does nothing. Example: (/w, "n9", g) -> its reply goes a step on.
    pub(in crate::workspace::nmk) fn nmk_dialogue_due(
        &mut self,
        path: &Path,
        id: &str,
        generation: u128,
    ) {
        let Some(live) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.generation == generation)
        else {
            return;
        };
        live.dialogue.looking = false;
        self.nmk_move_dialogue(path, id);
    }

    /// Agent `id`'s dialogue was given these 待确认 items: its session has them from now on.
    /// Example: ("n3", ["d1", "d4"]) -> opening n3 again brings neither.
    pub(super) fn nmk_note_told(&mut self, path: &Path, id: &str, told: Vec<String>) {
        if told.is_empty() {
            return;
        }
        if let Some(index) = self.slot_index_by_path(path)
            && let Ok(ledger) = self.nmk_ledger_mut(index)
        {
            ledger.note_told(id, told);
        }
    }
}
