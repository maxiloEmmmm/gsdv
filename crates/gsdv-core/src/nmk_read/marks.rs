//! What the runtime knows about a workspace beside its ledger and processes, read into the M
//! rows: a missing git identity and target branches behind their remote.
use serde::Serialize;
use std::collections::BTreeMap;

/// The runtime's findings for one read, e.g. {no_identity: {m1: "/w 没有设置 git 的 user.name…"},
/// behind: {c34: "本地 main 落后 origin/main 3 个提交…"}}.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// By M: why its commits would fail and the fix, e.g. m1 -> "/w 没有设置 git 的 user.name…".
    pub no_identity: BTreeMap<String, String>,
    /// By open change: its target branch is behind the remote, e.g. c34 -> "本地 main 落后
    /// origin/main 3 个提交，请先 pull（…）".
    pub behind: BTreeMap<String, String>,
}

/// A target branch behind its remote and the open changes of one M on it, e.g. {hint: "本地 main
/// 落后 origin/main 3 个提交…", changes: ["c34", "c35"]}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Behind {
    /// What is behind what and that the user should pull.
    pub hint: String,
    /// The M's open changes that land there, in ID order.
    pub changes: Vec<String>,
}

impl Marks {
    /// The branches behind their remote among `changes`, one entry per branch. Example: c34 and
    /// c35 on main (3 behind), c36 on a current branch -> [{main…, [c34, c35]}].
    pub fn behind_of<'a>(&self, changes: impl Iterator<Item = &'a str>) -> Vec<Behind> {
        let mut found: Vec<Behind> = Vec::new();
        for id in changes {
            let Some(hint) = self.behind.get(id) else {
                continue;
            };
            match found.iter_mut().find(|one| one.hint == *hint) {
                Some(one) => one.changes.push(id.to_owned()),
                None => found.push(Behind {
                    hint: hint.clone(),
                    changes: vec![id.to_owned()],
                }),
            }
        }
        found
    }
}
