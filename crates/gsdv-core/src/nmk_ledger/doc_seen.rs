//! The documents as gsdv last saw them on the spec branches: one content digest per node, so a
//! load tells which nodes changed, were added or were removed since, whoever changed them (a
//! spec command or a direct commit) and also across restarts. Which repositories were seen is
//! recorded apart from their nodes ([`Ledger::doc_repos`]): the first sight of a repository is
//! only its baseline, and one seen without a spec has every node it gets later as new.
use super::Ledger;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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

/// What one load read from the spec branches, e.g. {read: {"svc/shop": "main"}, bare:
/// {"svc/new": "main"}, nodes: [("shop#p1", "svc/shop", 0x3f2a…)]}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocsRead {
    /// Repositories whose spec it read, with the spec branch, e.g. {"svc/shop": "main"}.
    pub read: BTreeMap<PathBuf, String>,
    /// Repositories whose spec branch has no spec (yet), with that branch: a node read there
    /// later is new, e.g. {"svc/new": "main"}.
    pub bare: BTreeMap<PathBuf, String>,
    /// The nodes of `read`: (graph ID, repository, digest).
    pub nodes: Vec<(String, PathBuf, u64)>,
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
    /// The spec branch to record a repository under, or None when its record stands: it was
    /// never seen, or it was seen without a spec on another branch. Example: "svc/new" unknown
    /// -> its branch; seen with nodes -> None, whatever its branch is now.
    fn unseen_repo<'a>(&self, repo: &PathBuf, branch: &'a str) -> Option<&'a str> {
        let seen = match self.doc_repos.get(repo) {
            None => false,
            Some(before) if before == branch => true,
            Some(_) => self.doc_seen.values().any(|node| node.repo == *repo),
        };
        (!seen).then_some(branch)
    }

    /// Whether a load differs from the record ([`Ledger::see_docs`] would change it), so an
    /// unchanged load writes nothing. Example: the same digests -> false; a new node or a
    /// repository not seen before -> true.
    pub fn docs_differ(&self, load: &DocsRead) -> bool {
        let now: BTreeSet<&str> = load.nodes.iter().map(|(id, _, _)| id.as_str()).collect();
        let unseen = load
            .read
            .iter()
            .chain(&load.bare)
            .any(|(repo, branch)| self.unseen_repo(repo, branch).is_some());
        let gone = self
            .doc_seen
            .iter()
            .any(|(id, seen)| load.read.contains_key(&seen.repo) && !now.contains(id.as_str()));
        unseen
            || gone
            || load.nodes.iter().any(|(id, repo, digest)| {
                self.doc_seen
                    .get(id)
                    .is_none_or(|seen| seen.digest != *digest || &seen.repo != repo)
            })
    }

    /// Record a load and return what changed since the last record. The first load that reads
    /// a repository only sets its baseline; nodes of repositories the load did not read keep
    /// their record.
    /// Example: baseline {s1: 1} and a load of the same repo with {s1: 2, s2: 5} -> {changed:
    /// [s1], added: [s2]}; a second repository read for the first time -> nothing of it; one
    /// recorded as bare before -> all its nodes added.
    pub fn see_docs(&mut self, load: DocsRead) -> DocDiff {
        let DocsRead { read, bare, nodes } = load;
        // A repository both bare before this load and read by it is new content, not a baseline.
        for (repo, branch) in &bare {
            if let Some(branch) = self.unseen_repo(repo, branch) {
                self.doc_repos.insert(repo.clone(), branch.to_owned());
            }
        }
        let mut first: BTreeSet<PathBuf> = BTreeSet::new();
        for (repo, branch) in &read {
            if let Some(branch) = self.unseen_repo(repo, branch) {
                self.doc_repos.insert(repo.clone(), branch.to_owned());
                first.insert(repo.clone());
            }
        }
        let mut diff = DocDiff::default();
        let now: BTreeSet<&str> = nodes.iter().map(|(id, _, _)| id.as_str()).collect();
        let gone: BTreeSet<String> = self
            .doc_seen
            .iter()
            .filter(|(id, seen)| read.contains_key(&seen.repo) && !now.contains(id.as_str()))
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
            let baseline = first.contains(&repo);
            match self.doc_seen.get(&id) {
                Some(seen) if seen.digest == digest && seen.repo == repo => continue,
                _ if baseline => {}
                Some(_) => diff.changed.push(id.clone()),
                None => diff.added.push(id.clone()),
            }
            self.doc_seen.insert(id, DocSeen { repo, digest });
        }
        diff
    }
}
