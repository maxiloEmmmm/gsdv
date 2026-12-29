//! Names the user gives an NS, an M and an N without a document. A name is only shown: agents,
//! branches, files and sessions go by the ID, so renaming touches nothing else. Each is kept once: the
//! Main conversation is called as its NS, the N of a document as the document
//! ([`Ledger::follow_titles`]).
use super::{AgentRole, Ledger, LedgerError};

/// Longest name in characters.
const NAME_CHARS: usize = 40;

/// A name as it is kept: trimmed, one line, not empty, at most [`NAME_CHARS`] long. Example: "
/// billing " -> "billing"; "" -> Err(EmptyText); 41 characters -> Err(BadName).
pub(super) fn clean(name: &str) -> Result<String, LedgerError> {
    super::require_text(name)?;
    let name = name.trim();
    if name.chars().count() > NAME_CHARS || name.chars().any(char::is_control) {
        return Err(LedgerError::BadName(NAME_CHARS));
    }
    Ok(name.to_owned())
}

/// Whether two names are the same to the user, e.g. ("Main", "main") -> true.
pub(super) fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

impl Ledger {
    /// The name of agent `id`: its NS's for a Main conversation, else its own; an unknown agent -> its ID.
    /// Example: "m1" -> "billing"; "c-main" -> "Main".
    pub fn label_of<'a>(&'a self, id: &'a str) -> &'a str {
        match self.agents.get(id) {
            Some(agent) if agent.role == AgentRole::Main => self.ns_label(&agent.ns),
            Some(agent) => &agent.label,
            None => id,
        }
    }

    /// The name of NS `ns`, a removed one too; an unknown one -> its ID. Example: "main" -> "Main".
    pub fn ns_label<'a>(&'a self, ns: &'a str) -> &'a str {
        let removed = || self.removed_ns.get(ns).map(|removed| &removed.ns);
        self.ns.get(ns).or_else(removed).map_or(ns, |ns| &ns.label)
    }

    /// The ID of the NS the user means by `named`: an ID, else a name. Example: "main" and "Main"
    /// -> "main"; one NS called "ops" and another with that ID -> the one with the ID.
    pub fn find_ns(&self, named: &str) -> Result<&str, LedgerError> {
        let named = named.trim();
        let id = self.ns.get_key_value(named).map(|(id, _)| id);
        let mut all = self.ns.iter();
        let called = || all.find(|(_, ns)| same(&ns.label, named)).map(|(id, _)| id);
        id.or_else(called)
            .map(String::as_str)
            .ok_or_else(|| LedgerError::UnknownNs(named.to_owned()))
    }

    /// Call NS `ns` (and so its Main conversation) `name`; returns the name as kept. Example: ("main",
    /// " shop ") -> "shop", still NS "main" with c-main and branches nmk/main/…; the name of another
    /// NS -> Err(NsExists); that of a removed one, which can come back -> Err(NsRemoved).
    pub fn rename_ns(&mut self, ns: &str, name: &str) -> Result<String, LedgerError> {
        let name = clean(name)?;
        if !self.ns.contains_key(ns) {
            return Err(LedgerError::UnknownNs(ns.to_owned()));
        }
        let mut others = self.ns.iter().filter(|(id, _)| *id != ns);
        if others.any(|(_, other)| same(&other.label, &name)) {
            return Err(LedgerError::NsExists(name));
        }
        if self
            .removed_ns
            .values()
            .any(|one| same(&one.ns.label, &name))
        {
            return Err(LedgerError::NsRemoved(name));
        }
        if let Some(ns) = self.ns.get_mut(ns) {
            ns.label.clone_from(&name);
        }
        Ok(name)
    }

    /// Call M `id`, or an N without a document, `name`; returns the name as kept. Example: ("m1",
    /// "billing") -> "billing"; n3 of a task -> Err(NamedAfter), it is called as the task; c-main ->
    /// Err(NamedAfter), it is called as its NS.
    pub fn rename_agent(&mut self, id: &str, name: &str) -> Result<String, LedgerError> {
        let name = clean(name)?;
        let agent = self.agents.get_mut(id);
        let agent = agent.ok_or_else(|| LedgerError::UnknownAgent(id.to_owned()))?;
        if agent.role == AgentRole::Main || agent.node.is_some() {
            return Err(LedgerError::NamedAfter(id.to_owned()));
        }
        agent.label.clone_from(&name);
        Ok(name)
    }
}
