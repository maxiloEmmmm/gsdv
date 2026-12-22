//! Whether the user's git can commit in a repository: K commit in their worktrees and gsdv
//! commits landings as the user, so both `user.name` and `user.email` must resolve there.
use crate::nmk_git::missing_identity;
use std::path::Path;

/// What is missing for commits in `repo` and the commands that set it; None when both resolve,
/// or when git could not be asked (logged: a check that cannot run stops no work). Example:
/// /w/svc without user.email -> "/w/svc 没有设置 git 的 user.email，提交会失败：运行 `git config
/// --global user.email \"你的邮箱\"`…".
pub async fn problem(repo: &Path) -> Option<String> {
    let missing = match missing_identity(repo).await {
        Ok(missing) => missing,
        Err(error) => {
            log::warn!(
                "NMK could not check git identity in {}: {error:?}",
                repo.display()
            );
            return None;
        }
    };
    if missing.is_empty() {
        return None;
    }
    let commands: Vec<String> = missing
        .iter()
        .map(|key| {
            let value = if key.ends_with("name") {
                "你的名字"
            } else {
                "你的邮箱"
            };
            format!("`git config --global {key} \"{value}\"`")
        })
        .collect();
    Some(format!(
        "{} 没有设置 git 的 {}，提交会失败：运行 {}（只给这个仓库设：在它里面运行，去掉 --global）；gsdv 会自己再查，不用重启",
        repo.display(),
        missing.join("、"),
        commands.join(" 和 "),
    ))
}
