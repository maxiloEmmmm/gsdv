//! What NMK is busy with while agents wait after a start (the git check, the one-time
//! migration to branches, the first landing and trial rebuild), shown in the TUI and GUI
//! status area until it is done.
use super::data::AppLanguage;

/// Kind of startup work, e.g. the one-time migration to branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartupStep {
    /// The shared checkout is a git repository on its trunk, every start.
    GitCheck,
    /// Open v1 deliveries and trees become branches, once.
    Migration,
    /// Squashing a change accepted before the restart into the trunk.
    Landing,
    /// Rebuilding the trial worktree after the restart.
    Integration,
}

impl StartupStep {
    /// Caption in the app language, e.g. (Migration, Chinese) -> "把未验收的变更转成分支".
    fn caption(self, language: AppLanguage) -> &'static str {
        match (self, language) {
            (Self::GitCheck, AppLanguage::English) => "Checking the git trunk",
            (Self::GitCheck, AppLanguage::Chinese) => "检查 git 主干",
            (Self::GitCheck, AppLanguage::Japanese) => "git の主幹を確認中",
            (Self::Migration, AppLanguage::English) => "Moving open changes to branches",
            (Self::Migration, AppLanguage::Chinese) => "把未验收的变更转成分支",
            (Self::Migration, AppLanguage::Japanese) => "未承認の変更をブランチへ移行中",
            (Self::Landing, AppLanguage::English) => "Landing accepted changes",
            (Self::Landing, AppLanguage::Chinese) => "把已验收的变更合入主干",
            (Self::Landing, AppLanguage::Japanese) => "承認済みの変更を主幹へ反映中",
            (Self::Integration, AppLanguage::English) => "Rebuilding the trial worktree",
            (Self::Integration, AppLanguage::Chinese) => "重建试用目录",
            (Self::Integration, AppLanguage::Japanese) => "試用ワークツリーを再構築中",
        }
    }
}

/// Startup work in progress, e.g. checking k8 c70, 3 of 7 done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartupTask {
    /// What kind of work.
    pub step: StartupStep,
    /// Current item, e.g. "k8 c70"; empty between items.
    pub item: String,
    /// Items finished.
    pub done: usize,
    /// Items in all; 0 when unknown.
    pub total: usize,
}

impl StartupTask {
    /// One status line, e.g. "NMK startup · Moving open changes to branches · c70/k8 (3/7) · agents wait".
    pub(crate) fn text(&self, language: AppLanguage) -> String {
        let (prefix, wait) = match language {
            AppLanguage::English => ("NMK startup", "agents wait"),
            AppLanguage::Chinese => ("NMK 启动", "agent 稍后接续"),
            AppLanguage::Japanese => ("NMK 起動", "エージェントは待機中"),
        };
        let mut line = format!("{prefix} · {}", self.step.caption(language));
        if !self.item.is_empty() {
            line.push_str(" · ");
            line.push_str(&self.item);
        }
        if self.total > 0 {
            line.push_str(&format!(" ({}/{})", self.done.min(self.total), self.total));
        }
        line.push_str(" · ");
        line.push_str(wait);
        line
    }
}
