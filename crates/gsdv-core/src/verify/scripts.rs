//! gsdv's own way to run a repository's tests: the scripts of `tests/e2e/`, or any command.
//!
//! A run deploys once (`tests/e2e/deploy.*`), then runs each script and each command once, one
//! after the other; a failure never stops the next. gsdv tells the result of everything asked for
//! as a [`Line::Result`] of its own where the script did not, so whoever listens hears the same
//! as the report says.
use super::child::{Ended, Job, Room};
use super::found::{self, Found, Script};
use super::{Ask, Heard, Line, Listed, Report, Verdict, line, saved};
use crate::nmk_verify::Kept;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Minutes a script or command may take that does not say.
const MINUTES: u64 = 30;
/// Why a test that was asked for fails though its script ran.
const SILENT: &str = "没有给出结果";

/// Takes every line of a run that counts, and which test is over.
type Tell<'a> = dyn FnMut(Heard<'_>) + Send + 'a;

/// The scripts of `<dir>/tests/e2e`. Example: deploy.sh and tasks.sh -> [tasks]; no such
/// directory -> [].
pub(super) async fn list(dir: &Path) -> Result<Vec<Listed>, String> {
    Ok(scan(dir).await?.listed())
}

/// [`found::scan`] off the async threads.
async fn scan(dir: &Path) -> Result<Found, String> {
    let dir = dir.to_owned();
    crate::task::spawn_blocking(move || found::scan(&dir))
        .await
        .map_err(|error| error.to_string())?
}

/// The entry `test` is run by: its script, the longest name that fits, else the command itself.
/// Example: [tasks, tasks/big], "tasks/big/重名" -> tasks/big; "make unit" -> "make unit".
pub(super) fn find(listed: &[Listed], test: &str) -> Listed {
    listed
        .iter()
        .filter(|entry| {
            test.strip_prefix(&entry.name)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .max_by_key(|entry| entry.name.len())
        .cloned()
        .unwrap_or_else(|| Listed {
            name: test.to_owned(),
            ..Listed::default()
        })
}

/// The log of a script or command in `<out>`. Example: script "ui/list" -> "ui-list.log"; command
/// "make unit" -> "make-unit-5c1e07a2.log", the digits tell alike commands apart.
pub(super) fn log_name(name: &str, is_script: bool) -> String {
    if is_script {
        return format!("{}.log", name.replace('/', "-"));
    }
    let words: String = name
        .chars()
        .take(40)
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let hash = xxhash_rust::xxh3::xxh3_64(name.as_bytes()) as u32;
    format!("{words}-{hash:08x}.log")
}

/// Deploy once, run every script and command once, report each test that was asked for (of a
/// script asked for as a whole also each test it printed).
/// Example: [tasks/重启后还在, make unit] -> deploy.sh, tasks.sh, `sh -c "make unit"`.
pub(super) async fn run(
    ask: &Ask,
    listed: &[Listed],
    heard: &mut (dyn FnMut(Heard<'_>) + Send),
    kept: &mut Kept,
) -> Result<Report, String> {
    let found = scan(&ask.dir).await?;
    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u64;
    let mut collector = line::Collector::default();
    let mut tell = |one: Heard<'_>| {
        if let Heard::Line(line) = &one {
            collector.add(line, now());
        }
        heard(one);
    };
    let mut room = Room::open(ask);
    let ran = run_all(&mut room, ask, listed, &found, &mut tell, kept).await;
    let at = now();
    room.close().await;
    ran?;
    // Left for tests a script began without an end when it was asked for as a whole.
    let report = collector.finish(&ask.tests, (Verdict::Fail, SILENT), at);
    saved::save(&ask.out, &report).await;
    Ok(report)
}

/// The run itself, in `room`. Err: `kept` ended, or a process could not be started.
async fn run_all(
    room: &mut Room<'_>,
    ask: &Ask,
    listed: &[Listed],
    found: &Found,
    tell: &mut Tell<'_>,
    kept: &mut Kept,
) -> Result<(), String> {
    // What to run, in the order asked for, each with the tests it is asked for.
    let mut groups: Vec<(Option<&Script>, String, Vec<&str>)> = Vec::new();
    for test in &ask.tests {
        let name = find(listed, test).name;
        match groups.iter_mut().find(|(_, known, _)| *known == name) {
            Some((.., asked)) => asked.push(test),
            None => {
                let script = found.scripts.iter().find(|script| script.name == name);
                groups.push((script, name, vec![test]));
            }
        }
    }
    let mut undeployed = None;
    if let Some(script) = &found.deploy
        && groups.iter().any(|(script, ..)| script.is_some())
    {
        undeployed = deploy(room, ask, script, tell, kept).await?;
        let stage = "test".to_owned();
        tell(Heard::Line(&Line::Stage { stage }));
    }
    for (script, name, asked) in groups {
        match (script, &undeployed) {
            (Some(_), Some(why)) => {
                for test in asked {
                    let broken = result(test, Verdict::Broken, Some(why.clone()));
                    tell(Heard::Line(&broken));
                    tell(Heard::Over(test));
                }
            }
            (Some(script), None) => run_script(room, ask, script, &asked, tell, kept).await?,
            (None, _) => {
                let job = Job {
                    words: ["sh", "-c", &name].map(OsString::from).into(),
                    env: Vec::new(),
                    log: Some(ask.out.join(log_name(&name, false))),
                    limit: minutes(None),
                };
                let ended = room.run(job, &mut |_| {}, kept).await?;
                let missing = ended
                    .status
                    .is_some_and(|status| status.code() == Some(NOT_FOUND));
                let (verdict, why) = if missing {
                    let scripts = found.scripts.iter().map(|script| script.name.as_str());
                    let scripts = scripts.collect::<Vec<_>>().join("、");
                    let why = format!(
                        "没有叫 {name} 的脚本，也没有这条命令；这份代码里的脚本：{scripts}"
                    );
                    (Verdict::Broken, Some(why))
                } else {
                    (bad(&ended).unwrap_or(Verdict::Pass), ended.why())
                };
                tell(Heard::Line(&result(&name, verdict, why)));
                tell(Heard::Over(&name));
            }
        }
    }
    Ok(())
}

/// Run the deployment as the stage "deploy"; only the stages it prints count. Ok(Some): why it
/// failed. Example: deploy.sh exits 1 -> "部署失败：exit status: 1：\n<last lines>".
async fn deploy(
    room: &mut Room<'_>,
    ask: &Ask,
    script: &Script,
    tell: &mut Tell<'_>,
    kept: &mut Kept,
) -> Result<Option<String>, String> {
    let stage = script.name.clone();
    tell(Heard::Line(&Line::Stage { stage }));
    let mut stages = |text: &str| {
        if let Some(line @ Line::Stage { .. }) = line::parse(text) {
            tell(Heard::Line(&line));
        }
    };
    let ended = room.run(job(ask, script), &mut stages, kept).await?;
    Ok(ended.why().map(|why| format!("部署失败：{why}")))
}

/// How to run a script. Example: tasks.sh, not executable -> `sh …/tasks.sh`, log tasks.log.
fn job(ask: &Ask, script: &Script) -> Job {
    let mut words: Vec<OsString> = Vec::new();
    if !script.executable {
        words.push("sh".into());
    }
    words.push(PathBuf::clone(&script.path).into());
    Job {
        words,
        env: Vec::new(),
        log: Some(ask.out.join(log_name(&script.name, true))),
        limit: minutes(script.minutes),
    }
}

/// What a shell exits with when there is no such command.
const NOT_FOUND: i32 = 127;

/// A time limit in minutes. Example: Some(10) -> 600 s; None -> 30 minutes.
fn minutes(says: Option<u64>) -> Duration {
    Duration::from_secs(says.unwrap_or(MINUTES) * 60)
}

/// gsdv's own word on a test.
fn result(test: &str, result: Verdict, reason: Option<String>) -> Line {
    Line::Result {
        test: test.to_owned(),
        result,
        reason,
    }
}

/// What the end of a process says about what it tested; None when it ended well.
/// Example: exit 1 -> Fail; stopped at its time limit -> Broken.
fn bad(ended: &Ended) -> Option<Verdict> {
    match ended.status {
        None => Some(Verdict::Broken),
        Some(status) => (!status.success()).then_some(Verdict::Fail),
    }
}

/// What a script printed about one of its tests.
#[derive(Debug, Default)]
struct Printed {
    /// Whether it printed a step of it.
    step: bool,
    /// Its worst result and why, once printed.
    end: Option<(Verdict, Option<String>)>,
}

/// Run one script once and tell the result of each test of it that was asked for.
/// Example: tasks.sh asked for tasks/重启后还在 prints nothing about it -> Fail, 没有给出结果.
async fn run_script(
    room: &mut Room<'_>,
    ask: &Ask,
    script: &Script,
    asked: &[&str],
    tell: &mut Tell<'_>,
    kept: &mut Kept,
) -> Result<(), String> {
    let whole = asked.contains(&script.name.as_str());
    let mut printed: BTreeMap<String, Printed> = BTreeMap::new();
    let mut hear = |text: &str| {
        let Some(mut line) = line::parse(text) else {
            return;
        };
        match &mut line {
            Line::Stage { .. } => {}
            Line::End { .. } => return,
            Line::Step { test, .. } | Line::Metric { test, .. } | Line::Result { test, .. } => {
                *test = format!("{}/{test}", script.name);
                let seen = printed.entry(test.clone()).or_default();
                // Nobody asked for this one: the script just runs all it has.
                if !whole && !asked.contains(&test.as_str()) {
                    return;
                }
                match &line {
                    Line::Step { .. } => seen.step = true,
                    Line::Result { result, reason, .. }
                        if seen.end.as_ref().is_none_or(|(worst, _)| result > worst) =>
                    {
                        seen.end = Some((*result, reason.clone()));
                    }
                    _ => {}
                }
            }
        }
        tell(Heard::Line(&line));
    };
    let ended = room.run(job(ask, script), &mut hear, kept).await?;
    for test in asked {
        let said = match *test == script.name {
            true => Some(judge_whole(&printed, &ended)),
            false => judge(&script.name, test, &printed, &ended),
        };
        if let Some((verdict, reason)) = said {
            tell(Heard::Line(&result(test, verdict, reason)));
        }
        tell(Heard::Over(test));
    }
    Ok(())
}

/// What gsdv has to say about one test of a script besides what the script printed; None: that
/// stands. Example: a pass without a step -> Fail, 没有打步骤; a script stopped at its limit before
/// the test's result, or ending well without ever naming it among others -> Broken.
fn judge(
    script: &str,
    test: &str,
    printed: &BTreeMap<String, Printed>,
    ended: &Ended,
) -> Option<(Verdict, Option<String>)> {
    let seen = printed.get(test);
    if seen.is_none_or(|seen| seen.end.is_none()) {
        let unknown = seen.is_none() && !printed.is_empty();
        let verdict = match bad(ended) {
            None => unknown.then_some(Verdict::Broken),
            bad => bad.filter(|verdict| *verdict == Verdict::Broken),
        };
        let mut why = match ended.why() {
            Some(why) if verdict.is_some() => why,
            Some(why) => format!("{SILENT}；{why}"),
            None => SILENT.to_owned(),
        };
        if unknown {
            let names: Vec<&str> = printed.keys().map(String::as_str).collect();
            why = format!("{why}\n脚本打出的测试：{}", names.join("、"));
        }
        return Some((verdict.unwrap_or(Verdict::Fail), Some(why)));
    }
    if seen.is_some_and(|seen| seen.step) {
        return None;
    }
    let short = test.strip_prefix(script).unwrap_or(test);
    let example = Line::Step {
        test: short.trim_start_matches('/').to_owned(),
        step: "…".to_owned(),
    };
    let example = serde_json::to_string(&example).unwrap_or_default();
    let why = format!("没有打步骤：每个动作和每次等待之前打印一行 {example}");
    Some((Verdict::Fail, Some(why)))
}

/// The result of a script as a whole: the worst of its exit and of everything it printed.
/// Example: exit 0, tasks/重名被拒绝 failed -> Fail "tasks/重名被拒绝：任务少了 3 个".
fn judge_whole(printed: &BTreeMap<String, Printed>, ended: &Ended) -> (Verdict, Option<String>) {
    let exit = bad(ended).map(|verdict| (verdict, ended.why()));
    let tests = printed.iter().filter_map(|(test, seen)| {
        let (verdict, reason) = seen.end.as_ref()?;
        let why = match reason {
            Some(reason) => format!("{test}：{reason}"),
            None => test.clone(),
        };
        (*verdict > Verdict::Pass).then_some((*verdict, Some(why)))
    });
    // Of equals the last: a printed reason says more than the exit status.
    exit.into_iter()
        .chain(tests)
        .max_by_key(|(verdict, _)| *verdict)
        .unwrap_or((Verdict::Pass, None))
}
