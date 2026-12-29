//! What the user took off the lists of an NS: a document of tab N with everything under it, or an N
//! without a document. Only the lists forget it; its files, owner, conversation and changes stay.
//! It is back as soon as work on it goes out again: begun, given to an M, written by an agent, or a
//! change opened ([`Ledger::list_again`]). A direct commit does not bring it back.
use super::{AgentRole, Ledger, QState, at_or_below};
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;

impl Ledger {
    /// What hides `node` in the lists of NS `ns`: itself or a document above it. Example: {main:
    /// ["shop"]} and ("shop#p1/t1", "main") -> Some("shop"); (…, "search") -> None.
    pub fn unlisted_by(&self, node: &str, ns: &str) -> Option<&str> {
        let tops = self.unlisted.get(ns)?;
        let mut tops = tops.iter().filter(|top| at_or_below(node, top));
        tops.next().map(String::as_str)
    }

    /// The NS whose lists leave `node` out. Example: {main: ["shop"]} and "shop#p1" -> ["main"].
    pub fn unlisted_in(&self, node: &str) -> Vec<String> {
        let ns = self.unlisted.keys();
        ns.filter(|ns| self.ns.contains_key(*ns))
            .filter(|ns| self.unlisted_by(node, ns).is_some())
            .cloned()
            .collect()
    }

    /// Take `key` (a node of `docs`, or the ID of an N without one) off the lists of NS `ns`; what
    /// was taken off under it goes along with it. Err says why not, and nothing changes. Example:
    /// ("shop#p1/t1", "main") -> {main: ["shop#p1/t1"]}; with c3 open on its step -> Err("还有在途变更
    /// c3：先说不做，再移除"); ("c-main", …) -> Err.
    pub fn unlist(&mut self, key: &str, ns: &str, docs: &[NmkRequirement]) -> Result<(), String> {
        if let Some(top) = self.unlisted_by(key, ns) {
            return Err(match top == key {
                true => "已经移除了".to_owned(),
                false => format!("已经随 {top} 一起移除了"),
            });
        }
        match self.agents.get(key).map(|agent| (agent.role, &agent.ns)) {
            Some((AgentRole::Main, _)) => return Err("NS 的主对话不能移除".to_owned()),
            Some((AgentRole::M, _)) => return Err("它是 M，不在 N 列表里".to_owned()),
            Some((AgentRole::N, home)) if home != ns => {
                return Err(format!("它在 NS {} 里", self.ns_label(home)));
            }
            Some((AgentRole::N, _)) => self.settled_agent(key, ns)?,
            None => self.settled_document(key, ns, docs)?,
        }
        let tops = self.unlisted.entry(ns.to_owned()).or_default();
        tops.retain(|top| !at_or_below(top, key));
        tops.insert(key.to_owned());
        Ok(())
    }

    /// Err while a question the user has not answered goes to N `id` of NS `ns`. Example: d4
    /// dispatched by n4 -> Err("还有没答的待确认 d4：先答复，再移除").
    fn settled_agent(&self, id: &str, ns: &str) -> Result<(), String> {
        let mut asked = self.pending(Some(ns)).into_iter();
        let asked = asked.find(|(question, one)| {
            one.dispatcher.as_deref() == Some(id) || self.talker(question) == Some(id)
        });
        match asked {
            Some((question, _)) => Err(format!("还有没答的待确认 {question}：先答复，再移除")),
            None => Ok(()),
        }
    }

    /// Err while `node`, or anything under it that NS `ns` lists, is being worked on: a change that
    /// goes on, a pending question, a step begun and not finished; or when `ns` lists none of it.
    /// (A change that stopped with its inactive document does not count: the user said not now.)
    fn settled_document(
        &self,
        node: &str,
        ns: &str,
        docs: &[NmkRequirement],
    ) -> Result<(), String> {
        let here = |id: &str| at_or_below(id, node) && self.ns_of(id) == Some(ns);
        let changes = self.changes.iter().filter(|(_, one)| one.is_open());
        let mut changes = changes.filter(|(_, one)| {
            at_or_below(&one.node, node) && (one.ns == ns || self.ns_of(&one.node) == Some(ns))
        });
        if !docs.iter().any(|doc| here(&doc.spec_id)) && changes.clone().next().is_none() {
            return Err(match self.ns_of(node) {
                Some(home) => format!("它在 NS {} 里", self.ns_label(home)),
                None => "没有 NS 认领它，本来就不在列表里".to_owned(),
            });
        }
        if let Some((id, _)) = changes.find(|(_, one)| one.paused_at.is_none()) {
            return Err(format!("还有在途变更 {id}：先说不做，再移除"));
        }
        let mut asked = self.questions.iter().filter(|(_, one)| {
            one.state == QState::Pending
                && one.ns == ns
                && self
                    .question_node(one)
                    .is_some_and(|about| at_or_below(about, node))
        });
        if let Some((id, _)) = asked.next() {
            return Err(format!("还有没答的待确认 {id}：先答复，再移除"));
        }
        let begun = docs.iter().filter(|doc| {
            doc.kind == Kind::Step
                && !doc.completed
                && here(&doc.spec_id)
                && self.active(&doc.spec_id)
        });
        match begun.count() {
            0 => Ok(()),
            count => Err(format!(
                "还有 {count} 个开始了、没做完的 step：先说不做，再移除"
            )),
        }
    }

    /// Put `key` back on the lists of NS `ns`. Example: "shop" taken off -> listed with everything
    /// under it, and that NS's if it was nobody's; "shop#p1/t1", gone with it -> Err("它随 shop
    /// 一起移除的：放回 shop").
    pub fn relist(&mut self, key: &str, ns: &str) -> Result<(), String> {
        match self.unlisted_by(key, ns).map(str::to_owned) {
            None => Err("没有移除过".to_owned()),
            Some(top) if top != key => Err(format!("它随 {top} 一起移除的：放回 {top}")),
            Some(_) => {
                self.drop_unlisted(|list, top| list == ns && top == key);
                self.claim(key, ns);
                Ok(())
            }
        }
    }

    /// Work on `node` went out (with everything under it: `below`), or a change of NS `ns` opened on
    /// it: what hid it is listed again in the NS it belongs to and in `ns`, and what was taken off
    /// under it in every NS. Example: {main: ["shop"]}, ("shop#p1/t1", false, None) -> {}; the same
    /// node of NS "search" -> {main: ["shop"]} stays.
    pub(super) fn list_again(&mut self, node: &str, below: bool, ns: Option<&str>) {
        if self.unlisted.is_empty() {
            return;
        }
        let home = self.ns_of(node).map(str::to_owned);
        self.drop_unlisted(|list, top| {
            let own = home.as_deref() == Some(list) || ns == Some(list);
            own && at_or_below(node, top) || below && at_or_below(top, node)
        });
    }

    /// Forget the entries `gone` picks by NS and node. Example: |ns, _| ns == "main" -> Main lists
    /// everything again.
    fn drop_unlisted(&mut self, gone: impl Fn(&str, &str) -> bool) {
        for (ns, tops) in &mut self.unlisted {
            tops.retain(|top| !gone(ns, top));
        }
        self.unlisted.retain(|_, tops| !tops.is_empty());
    }
}
