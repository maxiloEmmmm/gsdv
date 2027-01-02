//! The workspace's own `verify-*` make targets.
use super::child::{Job, Room};
use super::{Ask, Heard, Line, Listed, Report, Verdict, line, saved};
use crate::nmk_verify::Kept;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Longest `verify-list` may take.
const LIST_LIMIT: Duration = Duration::from_secs(300);
/// Minutes of a test that does not say how long it takes.
const MINUTES: u64 = 30;
/// Minutes a run has besides its tests', e.g. to deploy.
const SPARE_MINUTES: u64 = 30;
/// Longest `verify-prepare` may take.
const PREPARE_LIMIT: Duration = Duration::from_secs(3600);
/// A test of a run that ended well without a word about it.
const SILENT: &str = "没有给出结果";

/// `make -s -C <workspace> TARGET NAME=value…`. Each value goes as a variable of the command line,
/// which beats the Makefile's own assignment and reaches recipes as `$$NAME`, with `$` doubled so
/// make leaves it alone; and in the environment for what make starts while reading the Makefile.
/// Example: ("verify-list", [("DIR", "/w/a$b")]) -> `make -s -C /w verify-list DIR=/w/a$$b`.
fn make(
    ask: &Ask,
    target: &str,
    values: Vec<(&'static str, String)>,
    log: Option<PathBuf>,
    limit: Duration,
) -> Job {
    let mut words: Vec<OsString> = vec!["make".into(), "-s".into(), "-C".into()];
    words.push(ask.workspace.clone().into());
    words.push(target.into());
    words.extend(
        values
            .iter()
            .map(|(name, value)| format!("{name}={}", value.replace('$', "$$")).into()),
    );
    let mut env: Vec<(&'static str, OsString)> = values
        .into_iter()
        .map(|(name, value)| (name, value.into()))
        .collect();
    // Of a make that started this process: its flags and variables are not for this one.
    env.extend(["MAKEFLAGS", "MFLAGS", "MAKEOVERRIDES"].map(|name| (name, OsString::new())));
    Job {
        words,
        env,
        log,
        limit,
    }
}

/// `make -s verify-list DIR=…` in the workspace. Example: one JSON object per line -> [重启后还在];
/// the target fails -> Err with what it printed last.
pub(super) async fn list(ask: &Ask) -> Result<Vec<Listed>, String> {
    let dir = ask.dir.to_string_lossy().into_owned();
    let job = make(ask, "verify-list", vec![("DIR", dir)], None, LIST_LIMIT);
    let mut listed: Vec<Listed> = Vec::new();
    // Nobody stops a listing; it ends by its limit.
    let (_keep, mut kept) = tokio::sync::watch::channel(());
    let mut room = Room::open(ask);
    let ended = room
        .run(
            job,
            &mut |text| listed.extend(serde_json::from_str::<Listed>(text.trim())),
            &mut kept,
        )
        .await;
    room.close().await;
    if let Some(why) = ended?.why() {
        return Err(format!("make verify-list: {why}"));
    }
    match listed.iter().find(|test| test.name.contains(',')) {
        Some(test) => Err(format!("测试名不能带逗号：{}", test.name)),
        None => Ok(listed),
    }
}

/// The folder with what was built before, as the targets get it; "" without one.
fn prepared(ask: &Ask) -> String {
    let folder = ask.prepared.as_deref().unwrap_or(std::path::Path::new(""));
    folder.to_string_lossy().into_owned()
}

/// `make -s verify-prepare …` in the workspace; its output goes to `<out>/prepare.log`.
/// Example: it exits 2 -> Err("exit status: 2：\n<its last lines>").
pub(super) async fn prepare(
    ask: &Ask,
    machines: &[String],
    heard: &mut (dyn FnMut(&Line) + Send),
    kept: &mut Kept,
) -> Result<(), String> {
    let job = make(
        ask,
        "verify-prepare",
        vec![
            ("DIR", ask.dir.to_string_lossy().into_owned()),
            ("TESTS", ask.tests.join(",")),
            ("MACHINES", machines.join(",")),
            ("PREPARED", prepared(ask)),
            ("OUT", ask.out.to_string_lossy().into_owned()),
        ],
        Some(ask.out.join("prepare.log")),
        PREPARE_LIMIT,
    );
    let mut room = Room::open(ask);
    let mut hear = |text: &str| {
        if let Some(line) = line::parse(text) {
            heard(&line);
        }
    };
    let ended = room.run(job, &mut hear, kept).await;
    room.close().await;
    ended?.why().map_or(Ok(()), Err)
}

/// `make -s verify-run …` in the workspace, read line by line; its output goes to
/// `<out>/verify.log`. Example: it exits 2 after 重启后还在 passed -> that Pass, the others Broken.
pub(super) async fn run(
    ask: &Ask,
    listed: &[Listed],
    heard: &mut (dyn FnMut(Heard<'_>) + Send),
    kept: &mut Kept,
) -> Result<Report, String> {
    let minutes: u64 = ask
        .tests
        .iter()
        .map(|test| {
            let entry = listed.iter().find(|entry| entry.name == *test);
            entry.and_then(|entry| entry.minutes).unwrap_or(MINUTES)
        })
        .sum();
    let (machine, peers) = ask.machines();
    let job = make(
        ask,
        "verify-run",
        vec![
            ("DIR", ask.dir.to_string_lossy().into_owned()),
            ("TESTS", ask.tests.join(",")),
            ("MACHINE", machine),
            ("PEERS", peers),
            ("HOLDER", ask.holder.clone()),
            ("OUT", ask.out.to_string_lossy().into_owned()),
            ("PREPARED", prepared(ask)),
        ],
        Some(ask.out.join("verify.log")),
        Duration::from_secs((minutes + SPARE_MINUTES) * 60),
    );
    let started = Instant::now();
    let now = || started.elapsed().as_millis() as u64;
    let mut collector = line::Collector::default();
    let mut room = Room::open(ask);
    let ended = room
        .run(
            job,
            &mut |text| {
                if let Some(line) = line::parse(text) {
                    collector.add(&line, now());
                    heard(Heard::Line(&line));
                    // (Its result is the last it prints of a test.)
                    if let Line::Result { test, .. } = &line
                        && ask.tests.contains(test)
                    {
                        heard(Heard::Over(test));
                    }
                }
            },
            kept,
        )
        .await;
    let at = now();
    room.close().await;
    let why = ended?.why();
    let silent = match &why {
        Some(why) => (Verdict::Broken, why.as_str()),
        None => (Verdict::Fail, SILENT),
    };
    let mut report = collector.finish(&ask.tests, silent, at);
    report.tests.retain(|name, _| ask.tests.contains(name));
    saved::save(&ask.out, &report).await;
    Ok(report)
}
