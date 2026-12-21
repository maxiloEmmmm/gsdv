//! The documents as gsdv last saw them on the spec branches: one content digest per node, so a
//! load tells which nodes changed, were added or were removed since, whoever changed them (a
//! spec command or a direct commit) and also across restarts.
use super::Ledger;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// One node as last seen, keyed by its graph ID in [`Ledger::doc_seen`], e.g.
/// "shop#p1/t1" -> {repo: "svc/shop", digest: 0x3f2a…}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocSeen {
    /// Its repository, workspace-relative ("" for the workspace's own), e.g. "svc/shop".
    #[serde(default)]
    pub repo: PathBuf,
    /// Digest of its own text (title and body, not its children or checkbox), e.g. 0x3f2a….
    pub digest: u64,
}

/// What a load changed against the last one seen, as graph IDs in tree order.
/// Example: {changed: ["shop#p1/t1/a1b2c3"], added: ["shop#p1/t1/d4e5f6"], removed: []}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocDiff {
    /// Nodes whose own text changed.
    pub changed: Vec<String>,
    /// Nodes that are new.
    pub added: Vec<String>,
    /// Nodes that are gone, topmost only (a removed task stands for its steps).
    pub removed: Vec<String>,
}

/// The graph ID a node sits under, e.g. "shop#p1/t1/a1b2c3" -> "shop#p1/t1", "shop#p1" ->
/// "shop", "shop" -> None.
pub fn doc_parent(node: &str) -> Option<&str> {
    let at = node.rfind('/').or_else(|| node.rfind('#'))?;
    Some(&node[..at])
}

impl Ledger {
    /// Whether a load's nodes differ from the record ([`Ledger::see_docs`] would change it),
    /// so an unchanged load writes nothing. Example: the same digests -> false; a new node ->
    /// true.
    pub fn docs_differ(&self, read: &BTreeSet<PathBuf>, nodes: &[(String, PathBuf, u64)]) -> bool {
        let now: BTreeSet<&str> = nodes.iter().map(|(id, _, _)| id.as_str()).collect();
        let gone = self
            .doc_seen
            .iter()
            .any(|(id, seen)| read.contains(&seen.repo) && !now.contains(id.as_str()));
        gone || nodes.iter().any(|(id, repo, digest)| {
            self.doc_seen
                .get(id)
                .is_none_or(|seen| seen.digest != *digest || &seen.repo != repo)
        })
    }

    /// Record the nodes a load read from the spec branches of `read` (repositories whose
    /// spec it could read) and return what changed since the last record; the first record
    /// of a ledger only sets the baseline. Nodes of other repositories keep their record.
    /// Example: baseline {s1: 1} and a load of the same repo with {s1: 2, s2: 5} -> {changed:
    /// [s1], added: [s2]}; the first call ever -> empty diff.
    pub fn see_docs(
        &mut self,
        read: &BTreeSet<PathBuf>,
        nodes: Vec<(String, PathBuf, u64)>,
    ) -> DocDiff {
        let first = self.doc_seen.is_empty();
        let mut diff = DocDiff::default();
        let now: BTreeSet<&str> = nodes.iter().map(|(id, _, _)| id.as_str()).collect();
        let gone: BTreeSet<String> = self
            .doc_seen
            .iter()
            .filter(|(id, seen)| read.contains(&seen.repo) && !now.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            let parent_gone = doc_parent(id).is_some_and(|parent| gone.contains(parent));
            if !parent_gone {
                diff.removed.push(id.clone());
            }
            self.doc_seen.remove(id);
        }
        for (id, repo, digest) in nodes {
            match self.doc_seen.get(&id) {
                Some(seen) if seen.digest == digest && seen.repo == repo => continue,
                Some(_) => diff.changed.push(id.clone()),
                None => diff.added.push(id.clone()),
            }
            self.doc_seen.insert(id, DocSeen { repo, digest });
        }
        if first {
            return DocDiff::default();
        }
        diff
    }
}
