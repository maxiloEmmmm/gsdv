//! The documents as gsdv last saw them on the spec branches: one content digest per node, so a
//! load tells which nodes changed, were added or were removed since, whoever changed them (a
//! spec command or a direct commit) and also across restarts. Which repositories were seen is
//! recorded apart from their nodes ([`Ledger::doc_repos`]): the first sight of a repository, and
//! the first on another spec branch, is only its baseline (the branches differ, nobody edited
//! anything); one seen without a spec has every node it gets later on that branch as new.
use super::Ledger;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// One node as last seen, keyed by its graph ID in [`Ledger::doc_seen`], e.g.
/// "shop#p1/t1" -> {repo: "svc/shop", digest: 0x3f2a…}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocSeen {
    /// Its repository, workspace-relative ("" for the workspace's own), e.g. "svc/shop".
    #[serde(default)]
    pub repo: PathBuf,
    /// Digest of its own text (title and body, not its children, checkbox or case IDs), e.g.
    /// 0x3f2a….
    pub digest: u64,
    /// The NS whose main dialogue or N wrote this document last, kept only while no M owns it
    /// (then the M's NS is the document's), e.g. Some("search"); never on a step, which is part of
    /// its task's document. Read through [`Ledger::ns_home`]; cleared by `binding.rs` (`assign`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ns: Option<String>,
}

/// One node of a load, e.g. {id: "shop#p1/t1/a1b2c3", repo: "svc/shop", digest: 0x3f2a…,
/// digest_with_ids: 0x91c4…}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocRead {
    /// Graph ID, e.g. "shop#p1/t1/a1b2c3".
    pub id: String,
    /// Its repository, workspace-relative, e.g. "svc/shop".
    pub repo: PathBuf,
    /// Digest of its own text as [`DocSeen::digest`] records it.
    pub digest: u64,
    /// The same with case IDs counted, as an older gsdv recorded it: also the same text.
    pub digest_with_ids: u64,
}

/// What one load read from the spec branches, e.g. {read: {"svc/shop": "main"}, bare:
/// {"svc/new": "main"}, nodes: [shop#p1 of "svc/shop"], written: {}}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocsRead {
    /// Repositories whose spec it read, with the spec branch, e.g. {"svc/shop": "main"}.
    pub read: BTreeMap<PathBuf, String>,
    /// Repositories whose spec branch has no spec (yet), with that branch: a node read there
    /// later is new, e.g. {"svc/new": "main"}.
    pub bare: BTreeMap<PathBuf, String>,
    /// The nodes of `read`.
    pub nodes: Vec<DocRead>,
    /// Nodes gsdv wrote for an agent since the last load, by graph ID, with that agent's NS (None
    /// for a plain agent): edits also where the rest is a baseline, e.g. {"new": Some("main")}
    /// after c-main's `spec init new`.
    pub written: BTreeMap<String, Option<String>>,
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

/// Whether node `node` is `top` or below it, by graph ID, e.g. ("shop#p1/t1/a1", "shop#p1")
/// -> true; ("shop#p10", "shop#p1") -> false.
pub fn at_or_below(node: &str, top: &str) -> bool {
    node == top
        || node
            .strip_prefix(top)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#'))
}

/// The document a node is written in: a step's task, else the node itself. Example:
/// "shop#p1/t1/a1b2c3" -> "shop#p1/t1"; "shop#p1" -> "shop#p1"; "shop" -> "shop".
pub fn document_of(node: &str) -> &str {
    let step = node
        .rsplit_once('#')
        .is_some_and(|(_, path)| path.matches('/').count() == 2);
    if step {
        doc_parent(node).unwrap_or(node)
    } else {
        node
    }
}

impl Ledger {
    /// The branch a repository's documents were read from so far is its branch: an older gsdv took it
    /// by itself and did not say so. Example: documents of svc/a on "main", nothing set -> set to
    /// "main"; svc/b without documents -> still not set.
    pub(super) fn keep_branches(&mut self) {
        for seen in self.doc_seen.values() {
            if let Some(branch) = self.doc_repos.get(&seen.repo)
                && !self.branches.repos.contains_key(&seen.repo)
            {
                let branch = branch.clone();
                self.branches.repos.insert(seen.repo.clone(), branch);
            }
        }
    }

    /// Take the branch of a repository back, with what was seen there, and return it.
    /// Example: svc/a on "main" -> Some("main"), then nothing is written there until it has one again.
    pub fn unset_branch(&mut self, repo: &Path) -> Option<String> {
        self.doc_repos.remove(repo);
        self.doc_seen.retain(|_, seen| seen.repo != repo);
        self.branches.repos.remove(repo)
    }

    /// Whether a repository was never seen on this spec branch: what is there is a baseline.
    /// Example: "svc/new" unknown -> true; seen on "main", now read from "release/1.0" -> true;
    /// seen on "main" again -> false.
    fn unseen_repo(&self, repo: &PathBuf, branch: &str) -> bool {
        self.doc_repos
            .get(repo)
            .is_none_or(|before| before != branch)
    }

    /// Whether a load differs from the record ([`Ledger::see_docs`] would change it), so an
    /// unchanged load writes nothing. Example: the same digests -> false; a new node or a
    /// repository not seen before -> true.
    pub fn docs_differ(&self, load: &DocsRead) -> bool {
        let now: BTreeSet<&str> = load.nodes.iter().map(|node| node.id.as_str()).collect();
        let unseen = load
            .read
            .iter()
            .chain(&load.bare)
            .any(|(repo, branch)| self.unseen_repo(repo, branch));
        let gone = self
            .doc_seen
            .iter()
            .any(|(id, seen)| load.read.contains_key(&seen.repo) && !now.contains(id.as_str()));
        unseen
            || gone
            || load.nodes.iter().any(|node| {
                self.doc_seen
                    .get(&node.id)
                    .is_none_or(|seen| seen.digest != node.digest || seen.repo != node.repo)
            })
    }

    /// Record a load and return what changed since the last record. The first load that reads
    /// a repository on a spec branch only sets its baseline (nodes gsdv wrote there itself count
    /// as edits); nodes of repositories the load did not read keep their record.
    /// Example: baseline {s1: 1} and a load of the same repo with {s1: 2, s2: 5} -> {changed:
    /// [s1], added: [s2]}; a repository read for the first time, or from another branch that
    /// lacks s1 -> nothing of it; one recorded as bare on that branch before -> all its nodes
    /// added. A document written for an agent notes that agent's NS while no M owns it, and is listed
    /// again.
    pub fn see_docs(&mut self, load: DocsRead) -> DocDiff {
        let DocsRead {
            read,
            bare,
            nodes,
            written,
        } = load;
        // Another branch without a spec: what the old one had says nothing about this one.
        for (repo, branch) in &bare {
            if self.unseen_repo(repo, branch) {
                self.doc_repos.insert(repo.clone(), branch.clone());
                self.doc_seen.retain(|_, seen| seen.repo != *repo);
            }
        }
        let mut first: BTreeSet<PathBuf> = BTreeSet::new();
        for (repo, branch) in &read {
            if self.unseen_repo(repo, branch) {
                self.doc_repos.insert(repo.clone(), branch.clone());
                first.insert(repo.clone());
            }
        }
        let baseline = |repo: &PathBuf, id: &str| first.contains(repo) && !written.contains_key(id);
        let mut diff = DocDiff::default();
        let now: BTreeSet<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
        let gone: BTreeSet<String> = self
            .doc_seen
            .iter()
            .filter(|(id, seen)| read.contains_key(&seen.repo) && !now.contains(id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            let parent_gone = doc_parent(id).is_some_and(|parent| gone.contains(parent));
            let quiet = self
                .doc_seen
                .remove(id)
                .is_some_and(|s| baseline(&s.repo, id));
            if !parent_gone && !quiet {
                diff.removed.push(id.clone());
            }
        }
        for node in nodes {
            let DocRead {
                id,
                repo,
                digest,
                digest_with_ids,
            } = node;
            match self.doc_seen.get(&id) {
                Some(seen) if seen.digest == digest && seen.repo == repo => continue,
                _ if baseline(&repo, &id) => {}
                // The same text, recorded by an older gsdv: only the record changes.
                Some(seen) if seen.digest == digest_with_ids && seen.repo == repo => {}
                Some(_) => diff.changed.push(id.clone()),
                None => diff.added.push(id.clone()),
            }
            let ns = self.doc_seen.remove(&id).and_then(|seen| seen.ns);
            self.doc_seen.insert(id, DocSeen { repo, digest, ns });
        }
        for (node, ns) in written {
            let document = document_of(&node);
            if let Some(ns) = ns.filter(|_| self.owner_of(document).is_none()) {
                self.claim(document, &ns);
                if let Some(seen) = self.doc_seen.get_mut(document) {
                    seen.ns = Some(ns);
                }
            }
            self.list_again(&node, false, None);
        }
        diff
    }
}
