//! Has the installed workflow load read a spec commit? The held reply of a spec command waits
//! for it (O-56: the next command finds the node it created, and an `amend` right after a
//! `spec edit` snapshots the new text): the repository's loaded spec head decides, never a
//! count of loads. The commit's own refresh always starts or queues a load after it, so a
//! reply that sees an older head only waits for that load; a load that could not read the
//! repository answers with its reason.
use super::*;

/// What the installed load says about one spec commit, before any git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Loaded {
    /// The load does not list the repository at all.
    Missing,
    /// The load could not read the repository's spec branch (`SpecFacts::unread`), e.g.
    /// "规格检出同步失败：…": waiting longer does not help.
    Unread(String),
    /// The load has no spec of the repository yet (a load from before its `spec init`).
    NotYet,
    /// The load has the commit: its head is the commit, or the repository is read from its
    /// directory (no spec checkout, so no head to compare and no plan snapshot from it).
    Has,
    /// The loaded head differs from the commit: git tells older from newer ([`load_verdict`]).
    Compare(String),
}

/// Where the installed load (`facts`) stands to `commit` of repository `repo`.
/// Example: head 3f2a, commit 3f2a -> Has; head 1b0c -> Compare("1b0c"); kilo unread ->
/// Unread("规格检出同步失败：…"); no source for a repository being initialised -> NotYet.
pub(super) fn loaded(facts: &SpecFacts, repo: &Path, commit: &str) -> Loaded {
    if facts.repos.by_rel(repo).is_none() {
        return Loaded::Missing;
    }
    if let Some(reason) = facts.unread.get(repo) {
        return Loaded::Unread(reason.clone());
    }
    match (facts.sources.get(repo), facts.spec_heads.get(repo)) {
        (None, _) => Loaded::NotYet,
        (Some(_), Some(head)) if head != commit => Loaded::Compare(head.clone()),
        (Some(_), _) => Loaded::Has,
    }
}

/// How a loaded head of a repository stands to a spec commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadVerdict {
    /// The head is the commit or comes after it: the load has it.
    Has,
    /// The head is older (the load read the branch before the commit): wait for the next one.
    Older,
    /// The head is neither: the branch was rewritten after the commit.
    Rewritten,
}

/// Where loaded head `head` of `repo` stands to `commit`: one git ancestry check each way.
/// Example: (repo, c2, c3 child of c2) -> Has; (repo, c2, c1 parent of c2) -> Older.
async fn load_verdict(repo: &Path, commit: &str, head: &str) -> Result<LoadVerdict, String> {
    let is_ancestor = |old: String, new: String| {
        let repo = repo.to_path_buf();
        async move {
            let args = ["merge-base", "--is-ancestor", old.as_str(), new.as_str()];
            match crate::nmk_git::git_exit(&repo, &args, &[]).await {
                Ok((true, _, _)) => Ok(true),
                // Exit 1 with nothing printed: not an ancestor.
                Ok((false, _, err)) if err.trim().is_empty() => Ok(false),
                Ok((false, _, err)) => Err(err.trim().to_owned()),
                Err(error) => Err(format!("{error:#}")),
            }
        }
    };
    if is_ancestor(commit.to_owned(), head.to_owned()).await? {
        return Ok(LoadVerdict::Has);
    }
    if is_ancestor(head.to_owned(), commit.to_owned()).await? {
        return Ok(LoadVerdict::Older);
    }
    Ok(LoadVerdict::Rewritten)
}

/// The git check of a loaded head against a waited-for commit finished.
pub struct LoadChecked {
    /// Workspace of the held reply.
    pub(super) workspace: PathBuf,
    /// The spec commit the reply waits for.
    pub(super) commit: String,
    /// The loaded head it was compared with.
    pub(super) head: String,
    /// The outcome, or why git could not tell.
    pub(super) verdict: Result<LoadVerdict, String>,
}

impl WorkspaceRuntime {
    /// Compare loaded head `head` of `repo` (workspace-relative) with `commit` in the
    /// background; the answer comes back as [`super::spec_event::SpecEvent::LoadChecked`].
    /// Example: ("svc/a", c2, c1) -> later LoadChecked{verdict: Older}.
    pub(super) fn nmk_check_load(&self, index: usize, repo: &Path, commit: String, head: String) {
        let tx = self.app_event_tx.clone();
        let workspace = self.slots[index].data.path.clone();
        let absolute = self.nmk_repo_path(index, repo);
        crate::task::spawn_on(&self.background_runtime, async move {
            let verdict = load_verdict(&absolute, &commit, &head).await;
            (tx)(RuntimeEvent::Spec(
                super::spec_event::SpecEvent::LoadChecked(LoadChecked {
                    workspace,
                    commit,
                    head,
                    verdict,
                }),
            ));
        });
    }
}
