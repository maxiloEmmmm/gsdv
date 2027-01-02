//! Tests on code that is broken on purpose, to see that they notice. The K hands in the broken commit once; the
//! normal code it was made from follows on the same machine, so that no broken version stays there for who comes next.
//! Both are built before the machine is taken; each run is mailed.
use super::*;
use crate::nmk_ledger::JobTests;

/// A commit as it is shown, e.g. "3f2a9c1…" -> "3f2a9c1".
fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// What the K that hands `tests` in hears of their code. Example: -> "跑的是提交 3f2a9c1，你可以继续改代码。"
pub(super) fn handed_in(tests: &JobTests) -> String {
    let commit = short(&tests.commit);
    match &tests.normal {
        None => format!("跑的是提交 {commit}，你可以继续改代码。"),
        Some(normal) => format!(
            "先跑改坏的提交 {commit}，接着在同一台上跑正常的 {}，机器上留下的是正常的，两次各来一封信。现在就把改坏的提交退掉：`git reset --hard HEAD~1`。",
            short(&normal.commit)
        ),
    }
}

/// What came of the broken code, whose logs are in `out`. Example: -> "t12 改坏的提交 3f2a9c1 在 lab1 上跑完了：\n
/// small：没有通过：…（看出来了）\n…".
fn told(id: &str, tests: &JobTests, place: &str, results: &[(String, CaseResult)]) -> String {
    let commit = short(&tests.commit);
    let mut text = format!("{id} 改坏的提交 {commit} 在 {} 上跑完了：", shown(place));
    for (test, result) in results {
        let noticed = match result.verdict {
            Verdict::Fail => "看出来了",
            Verdict::Broken => "没测成，不算看出来",
            Verdict::Pass | Verdict::Suspect => "没看出来",
        };
        text.push_str(&format!("\n  {test}：{}（{noticed}）", result.words()));
    }
    let normal = tests.normal.as_ref().map(|normal| short(&normal.commit));
    text.push_str(&format!(
        "\n步骤、日志：`gsdv verify show {} '测试'`\n正常的提交 {} 接着在同一台上跑，跑完再来信，你不用管。",
        tests.out.display(),
        normal.unwrap_or_default()
    ));
    text
}

impl WorkspaceRuntime {
    /// The tests of `job` are done with its broken code on `place`: in one step of the ledger its K hears what came of it
    /// and the normal code is next there. Withdrawn meanwhile, nobody hears anything, the normal code still goes onto it.
    /// Example: t12 failed on 3f2a9c1 -> [测试结束] on c34, t12 runs 9f1e2a on lab1.
    pub(super) fn nmk_queue_broken_ended(
        &mut self,
        index: usize,
        mut job: Job,
        place: &str,
        report: &Report,
    ) {
        let Some(tests) = job.tests().cloned() else {
            return;
        };
        let withdrawn = job.stop == Some(Stop::Withdrawn);
        if withdrawn {
            job.stop = None;
        }
        let results = (!withdrawn)
            .then(|| self.nmk_queue_results(index, &job, &tests.tests, &tests.out, place, report));
        job.over |= withdrawn;
        job.back_to_normal();
        let (id, change) = (job.id.clone(), job.change.clone());
        self.nmk_queue_put(index, job);
        self.nmk_queue_logs(index, &id);
        if let Some(results) = results
            && let Ok(ledger) = self.nmk_queue_edit(index)
        {
            let text = told(&id, &tests, place, &results);
            let now = crate::file_sink::now_ms();
            ledger.mail_job(&change, MailKind::TestsDone, &text, now);
        }
    }
}
