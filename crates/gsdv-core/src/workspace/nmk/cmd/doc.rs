//! The document commands the main dialogue and N share: spec writes (`edit`, `add-step`,
//! `add-task`, `add-project`, `init`, `drop`, `docs`), `fact`, `branch`, `amend` and `cancel`. A spec
//! write answers once the load that has its commit is in, and its changed nodes go to their M
//! then (the work trigger).
use super::{Caller, Later, refuse};
use crate::nmk_cli::Command;
use crate::nmk_spec::Edit;
use crate::workspace::nmk::WorkspaceRuntime;

/// Whether the command is one of these, e.g. SpecDrop -> true, Propose -> false.
pub(super) fn owns(command: &Command) -> bool {
    matches!(
        command,
        Command::SpecEdit { .. }
            | Command::SpecAddStep { .. }
            | Command::SpecAddTask { .. }
            | Command::SpecAddProject { .. }
            | Command::SpecInit { .. }
            | Command::SpecDrop { .. }
            | Command::SpecDocs { .. }
            | Command::Fact { .. }
            | Command::DropFacts { .. }
            | Command::Branch { .. }
            | Command::Amend { .. }
            | Command::Cancel { .. }
    )
}

/// Run a document command of a main dialogue or an N; the reply goes to `later` now or
/// once the command finished off the drain. Example: n1's `spec add-step shop#p1/t1 …` ->
/// "已写入 shop#p1/t1/a1b2c3 …\n文档变更 shop#p1/t1/a1b2c3 → m1".
pub(super) fn handle(rt: &mut WorkspaceRuntime, caller: &Caller, command: Command, later: Later) {
    let spec = |target: String, edit: Edit, why: Option<String>| (target, edit, why);
    let write = match command {
        Command::SpecEdit {
            node,
            old,
            new,
            why,
        } => spec(node, Edit::Replace { old, new }, why),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: None,
        } => spec(task, Edit::AddStep { title, body }, why),
        Command::SpecAddStep {
            task,
            title,
            body,
            why,
            coord: Some(see),
        } => {
            let edit = Edit::Scaffold {
                title,
                body,
                see,
                cite: String::new(),
                name: String::new(),
            };
            spec(task, edit, why)
        }
        Command::SpecAddTask {
            project,
            name,
            body,
            why,
        } => spec(project, Edit::AddTask { name, body }, why),
        Command::SpecAddProject {
            repo,
            name,
            body,
            why,
        } => spec(repo, Edit::AddProject { name, body }, why),
        Command::SpecInit { repo, body, why } => spec(repo, Edit::Init { body }, why),
        Command::SpecDrop { node, why } => spec(node, Edit::Drop, why),
        Command::SpecDocs { node, why } => spec(node, Edit::Docs, why),
        Command::Fact { text, scope } => {
            // The fact itself is the feed's reason, cut to a `--why`'s length.
            let why: String = format!("常设事实：{}", text.trim())
                .chars()
                .take(crate::nmk_doc_change::WHY_CHARS)
                .collect();
            spec(scope, Edit::Fact { line: text }, Some(why))
        }
        Command::DropFacts { keys, scope, why } => spec(scope, Edit::DropFacts { keys }, why),
        Command::Branch {
            node,
            branch,
            unset,
            from,
        } => {
            return rt.nmk_branch(
                caller,
                node.as_deref(),
                branch.as_deref(),
                unset,
                from.as_deref(),
                later,
            );
        }
        Command::Amend {
            change,
            text,
            invalidates,
        } => return rt.nmk_amend(caller, &change, &text, &invalidates, later),
        Command::Cancel { change, reason } => {
            let handled = rt.nmk_cancel(caller, &change, &reason);
            return rt.nmk_finish(later, handled);
        }
        other => {
            let out = refuse(format!("`{}` is not a document command", other.verb()));
            return rt.nmk_finish(later, Err(out));
        }
    };
    let (target, edit, why) = write;
    match rt.nmk_spec_job(
        caller.index,
        &caller.agent,
        false,
        &target,
        edit,
        why.as_deref(),
    ) {
        Ok((job, meta)) => rt.nmk_spec_run(job, meta, later),
        Err(error) => rt.nmk_finish(later, Err(refuse(error))),
    }
}
