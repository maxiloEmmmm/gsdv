//! `gsdv verify list|run|show|setup`: the tests gsdv would run, run by whoever wrote them, in this
//! process, which takes no lease. A K's tests on a machine are handed to the running gsdv instead
//! ([`super::client`]), unless they are to run on one it has borrowed.
use super::parent::Parent;
use super::{Ask, By, MINUTES, Report, Step, TestReport, Verdict, client, line, saved, scripts};
use crate::lease::Claims;
use crate::nmk_cli::Command;
use crate::nmk_ledger::{Asked, condition, words};
use crate::nmk_procs;
use crate::nmk_verify::{CaseResult, ran};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

/// Usage text.
const USAGE: &str = "\
usage:
  gsdv verify list [--dir D]
  gsdv verify run TEST… [--machine M]… [--takes R] [--minutes N] [--dir D] [--out O] [--again]
  gsdv verify show DIR [TEST]
  gsdv verify setup gsdv
A K inside its M, for tests on test machines:
  gsdv verify --as kNN run TEST… (--machine WHAT [--takes R])… [--minutes N]
                           [--keep MINUTES | --broken] [--again] [--why REASON] [--dir D]
  gsdv verify --as kNN borrow (--machine WHAT --takes R)… --minutes N [--test T]… [--change C] WHAT FOR
  gsdv verify --as kNN run TEST… --on T [--again] [--dir D] [--out O]
  gsdv verify --as kNN extend T --minutes N
  gsdv verify --as kNN return T

The tests gsdv runs for NMK deliveries (`--run TEST`), e.g. to try your own before you deliver.
They are run by the workspace's `verify-run` make target, else in gsdv's own way: TEST is a script of
D/tests/e2e without its extension (`tasks`), one test it prints (`tasks/重启后还在`), or any command
(`\"make unit\"`, exit 0 = pass). D defaults to the git top level of the current directory; the
workspace is $GSDV_WORKSPACE_DIR, else the same.

A script prints one JSON object per line, everything else is its log:
  {\"test\": \"重启后还在\", \"step\": \"重启\"}                       before each action and each wait
  {\"test\": \"重启后还在\", \"metric\": \"启动用时\", \"value\": 1.2, \"unit\": \"s\", \"better\": \"lower\"}
  {\"test\": \"重启后还在\", \"result\": \"fail\", \"reason\": \"任务少了 3 个\"}   or pass, suspect, broken
It gets MACHINE (the one under test; empty: this computer), PEERS (the other machines, with commas),
HOLDER, WORKSPACE (its root), OUT (a directory for files) and a TMPDIR of its own, and starts in D.
Its first 20 lines may say `# resources: svc-a:shared,svc-b` (taken on each machine), `# needs: x86,ui`
(what the machine has to be, in the words of the machines' tags) and `# minutes: 10` (default: the
whole machine, any machine, 30 minutes). tests/e2e/deploy.* runs once before the scripts; its resources
and needs count for every script, so without a resources line they all need the whole machine.

A K's tests on a machine are handed in, and the K says all they need:
  --machine WHAT   one machine, the first is the one under test. WHAT: words that all have to be among its tags
                   (`lease-list`), e.g. x86 or x86,ui; any: each does. Two machines: two --machine.
                   The name of a machine: only that one; takes --why REASON
  --takes R        what of it is taken: svc-a:shared,svc-b, or all. After its --machine; said once: of each
  --minutes N      longest one test may take
gsdv keeps --takes and --minutes of each test: the next time, and at the delivery, they need not be said
again. A script that says it in its first lines need not be told either.
What the tests need is built first, without a machine; what cannot be built gets none. Then they wait
for a machine, run on the commit that was handed in, the machine goes back, and the K gets mail with what came
of it. So commit first. Handed in again on newer code, the older ones that still wait are dropped.
--keep: when a test does not pass, the K has the machine for that long. --broken: the last commit breaks the product on
purpose, to see that the tests notice. They run on it, then on the commit before it on the same machine, where
that one stays; each time the K gets mail. The commit can be taken back as soon as this command returned.
Tests that passed on this code and such a machine before do not run again, unless --again; a delivery takes
those results too.

borrow is for a K that changes something on a machine by hand. With --test the K can run these there: they are
built before it gets the machine, out of what is committed. run --on T runs them at once on what was borrowed as T;
for other code return it and hand that in. To look at a machine, or to clean up what the K's own tests left, takes
no borrow. extend makes a borrow longer, once. return ends either kind.

list prints one JSON object per test of the workspace. run prints the lines as they come, then a summary; it exits
0 only when every TEST passed. Without --as, run takes NO machine lease: with --machine, acquire it
first (`gsdv lease acquire`) and release it afterwards. show reads what run left in its --out
directory: every test, or one test's steps, numbers and log. setup records that gsdv runs this
workspace's tests its own way (AGENTS.md `## gsdv`); run it inside a gsdv terminal.
";

/// The SIGINT, SIGTERM or SIGHUP that came, or [`ORPHANED`]: stop the run and let the tests clean
/// up. 0: none yet.
static STOP: AtomicI32 = AtomicI32::new(0);
/// The process that sent [`STOP`], e.g. 812; 0: the terminal or the kernel.
static STOPPER: AtomicI32 = AtomicI32::new(0);
/// [`STOP`] when the process that started the run ended and wanted the run to end with it.
const ORPHANED: i32 = -1;
/// How often [`STOP`] and the parent are looked at.
const STOP_POLL: Duration = Duration::from_millis(200);

/// Run `gsdv verify …` and return the exit code.
/// Example: ["list"] -> prints the tests, 0; ["run", "tasks"] with a failing test -> 1; ["x"] -> 2.
pub fn run(args: impl IntoIterator<Item = String>) -> i32 {
    let args: Vec<String> = args.into_iter().collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (k, words) = match words.as_slice() {
        ["--as", k, rest @ ..] if crate::nmk_ledger::is_k_label(k) => (Some(*k), rest.to_vec()),
        _ => (None, words),
    };
    let done = match words.as_slice() {
        [] => {
            eprint!("{USAGE}");
            return 2;
        }
        ["--help" | "-h" | "help", ..] | [_, "--help" | "-h"] => {
            print!("{USAGE}");
            return 0;
        }
        ["setup", "gsdv"] => return crate::lease_cli::verify_setup(),
        ["list", rest @ ..] => list(k, rest),
        ["runner", dir, lock] => return super::runner::main(dir, lock),
        ["run", rest @ ..] => run_tests(k, rest),
        ["borrow", rest @ ..] => borrow(k, rest),
        ["extend", job, "--minutes", minutes] => minutes_of(minutes).and_then(|minutes| {
            let job = (*job).to_owned();
            tell(k, Command::Extend { job, minutes })
        }),
        ["return", job] => tell(k, Command::GiveBack { job: (*job).into() }),
        ["show", dir] => show(Path::new(dir), None),
        ["show", dir, test] => show(Path::new(dir), Some(test)),
        _ => Err(Wrong::Usage("unexpected arguments".into())),
    };
    match done {
        Ok(passed) => i32::from(!passed),
        Err(Wrong::Usage(why)) => {
            eprintln!("gsdv verify: {why}\n{USAGE}");
            2
        }
        Err(Wrong::Failed(why)) => {
            eprintln!("gsdv verify: {why}");
            1
        }
    }
}

/// Why a command did nothing.
enum Wrong {
    /// It was called wrongly, e.g. "run needs a TEST".
    Usage(String),
    /// It could not do it, e.g. "make verify-list: exit status: 2".
    Failed(String),
}

impl From<String> for Wrong {
    /// Everything said by the modules that do the work. Example: "no such file" -> Failed.
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// The words after `list`, `run` or `borrow`, sorted.
#[derive(Default)]
struct Words<'a> {
    /// Those without a flag, e.g. ["tasks"].
    plain: Vec<&'a str>,
    /// `--machine WHAT [--takes R]`, in order.
    machines: Vec<Asked>,
    /// `--test T`, in order.
    tests: Vec<String>,
    /// The other flags with their values, e.g. {"--minutes": "20"}; "" for one that has none.
    flags: BTreeMap<&'a str, &'a str>,
}

/// The flags without a value.
const SWITCHES: [&str; 2] = ["--again", "--broken"];

impl<'a> Words<'a> {
    /// Sort `words`, of which only the flags in `allowed` may be there.
    /// Example: [tasks, --machine, x86, --takes, all, --again] -> tasks, an x86 machine as a whole, {--again}.
    fn of(words: &[&'a str], allowed: &[&str]) -> Result<Self, Wrong> {
        let mut all = Self::default();
        let mut words = words.iter().copied();
        while let Some(word) = words.next() {
            if !word.starts_with("--") {
                all.plain.push(word);
                continue;
            }
            if !allowed.contains(&word) {
                return Err(Wrong::Usage(format!("unexpected {word}")));
            }
            if SWITCHES.contains(&word) {
                all.flags.insert(word, "");
                continue;
            }
            let value = words
                .next()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let value = value.ok_or_else(|| Wrong::Usage(format!("{word} needs a value")))?;
            match word {
                "--machine" => all.machines.push(Asked {
                    is: condition(self::words(value)),
                    takes: None,
                }),
                "--takes" => match all.machines.last_mut() {
                    Some(one) if one.takes.is_none() => one.takes = Some(takes(value)?),
                    _ => return Err(Wrong::Usage("--takes goes once after its --machine".into())),
                },
                "--test" => all.tests.push(value.to_owned()),
                _ if all.flags.insert(word, value).is_some() => {
                    return Err(Wrong::Usage(format!("{word} goes once")));
                }
                _ => {}
            }
        }
        // Said once it is of each.
        let said: Vec<Claims> = all
            .machines
            .iter()
            .filter_map(|one| one.takes.clone())
            .collect();
        if let [claims] = said.as_slice() {
            for one in &mut all.machines {
                one.takes = Some(claims.clone());
            }
        }
        Ok(all)
    }

    /// `--minutes`. Example: "20" -> Some(20); not there -> None.
    fn minutes(&self) -> Result<Option<u64>, Wrong> {
        self.flags
            .get("--minutes")
            .map(|word| minutes_of(word))
            .transpose()
    }
}

/// What `--takes` says. Example: "svc-a:shared" -> {svc-a: Shared}; "all" -> the whole machine.
fn takes(text: &str) -> Result<Claims, Wrong> {
    match text {
        "all" => Ok(crate::lease::whole_machine()),
        _ => Ok(crate::lease::parse_resources(text)?),
    }
}

/// What `list` and `run` are told, resolved.
struct Given {
    /// Who runs the workspace's tests.
    by: By,
    /// The run as asked for; `out` may not exist yet.
    ask: Ask,
    /// `--out` named the place of the logs.
    named: bool,
}

/// What `list` and `run` by `k` of this M, if any, are told. Example: [tasks, --machine, lab1] in
/// /w/svc/src -> tests [tasks], machine lab1, dir /w/svc.
fn given(k: Option<&str>, words: &Words<'_>) -> Result<Given, Wrong> {
    let mut tests: Vec<String> = Vec::new();
    for word in &words.plain {
        if !tests.iter().any(|test| test == word) {
            tests.push((*word).to_owned());
        }
    }
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    // The nearest directory with a `.git` (a file in a worktree), else the current one.
    let top = cwd
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(&cwd);
    let dir = match words.flags.get("--dir") {
        Some(dir) => std::fs::canonicalize(dir).map_err(|error| format!("--dir {dir}: {error}"))?,
        None => top.to_owned(),
    };
    let workspace = std::env::var_os("GSDV_WORKSPACE_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| top.to_owned(), PathBuf::from);
    let by = crate::workspace_env::verify_by(&workspace)
        .map_err(|error| format!("{}: {error}", workspace.display()))?
        .unwrap_or(By::Gsdv);
    let agent = std::env::var("GSDV_AGENT_ID").unwrap_or_default();
    let name = workspace.file_name().unwrap_or_default().to_string_lossy();
    let out = match words.flags.get("--out") {
        Some(out) => cwd.join(out),
        None => std::env::temp_dir().join(format!("gsdv-verify-out-{:08x}", rand::random::<u32>())),
    };
    let names: Vec<&str> = words.machines.iter().map(|one| one.is.as_str()).collect();
    let takes = words.machines.first().and_then(|one| one.takes.clone());
    let ask = Ask {
        dir,
        minutes: words.minutes()?.unwrap_or(MINUTES) * tests.len() as u64,
        tests,
        machine: (!names.is_empty()).then(|| crate::nmk_ledger::place_of(&names)),
        takes: takes.unwrap_or_default(),
        // As `gsdv lease` names a holder, e.g. ws/m1/k13.
        holder: std::iter::once(&*name)
            .chain(Some(agent.as_str()).filter(|agent| !agent.is_empty()))
            .chain(k)
            .collect::<Vec<_>>()
            .join("/"),
        out,
        prepared: None,
        marker: marker(&workspace),
        workspace,
    };
    Ok(Given {
        by,
        ask,
        named: words.flags.contains_key("--out"),
    })
}

/// The marker of what this run starts. Inside an agent or another run it begins with that one's,
/// so whoever ends that ends this too, and ends with the same part, by which
/// [`crate::nmk_runs`] knows a live run.
/// Example: in "3f2a…/k2/9c1e…" -> "3f2a…/k2/9c1e…/5d07…/9c1e…"; outside -> "3f2a…/cli/5d07…".
fn marker(workspace: &Path) -> String {
    let own = rand::random::<u64>();
    match std::env::var(nmk_procs::MARKER_ENV).unwrap_or_default() {
        outer if outer.is_empty() => nmk_procs::marker(workspace, "cli", own.into()),
        outer => {
            let last = outer.rsplit('/').next().unwrap_or_default();
            format!("{outer}/{own:016x}/{last}")
        }
    }
}

/// A runtime of this process's own.
fn runtime() -> Result<tokio::runtime::Runtime, Wrong> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Wrong::Failed(error.to_string()))
}

/// `gsdv verify list`: one JSON object per test, as `verify-list` prints them.
fn list(k: Option<&str>, words: &[&str]) -> Result<bool, Wrong> {
    let Given { by, ask, .. } = given(k, &Words::of(words, &["--dir"])?)?;
    if let Some(extra) = ask.tests.first() {
        return Err(Wrong::Usage(format!("list takes no TEST: {extra}")));
    }
    let listed = runtime()?.block_on(super::list(by, &ask))?;
    for test in &listed {
        println!("{}", serde_json::to_string(test).unwrap_or_default());
    }
    if listed.is_empty() {
        eprintln!(
            "没有测试：{} 下没有脚本",
            ask.dir.join("tests/e2e").display()
        );
    }
    Ok(true)
}

/// A number of minutes. Example: "30" -> 30; "0" -> Err.
fn minutes_of(word: &str) -> Result<u64, Wrong> {
    let minutes = word.parse::<u64>().ok().filter(|minutes| *minutes > 0);
    minutes.ok_or_else(|| Wrong::Usage(format!("「{word}」不是分钟数")))
}

/// Send a K's command to gsdv and print the answer. Example: (k13, return t13) -> Ok(true).
fn tell(k: Option<&str>, command: Command) -> Result<bool, Wrong> {
    let k = k.ok_or_else(|| Wrong::Usage("这条命令要写明是哪个 K：--as kNN".into()))?;
    println!("{}", client::say(k, command)?);
    Ok(true)
}

/// `gsdv verify --as kNN borrow --machine x86 --takes all --minutes 30 改一下配置看看`.
fn borrow(k: Option<&str>, words: &[&str]) -> Result<bool, Wrong> {
    let allowed = [
        "--machine",
        "--takes",
        "--minutes",
        "--test",
        "--change",
        "--dir",
    ];
    let mut words = Words::of(words, &allowed)?;
    let why = std::mem::take(&mut words.plain).join(" ");
    if words.machines.is_empty() || why.is_empty() {
        return Err(Wrong::Usage("borrow needs a --machine and what for".into()));
    }
    let minutes = words.minutes()?;
    let minutes = minutes.ok_or_else(|| Wrong::Usage("borrow needs --minutes".into()))?;
    let Given { ask, .. } = given(k, &words)?;
    client::has_machines(&ask.workspace)?;
    let mut change = words
        .flags
        .get("--change")
        .map(|change| (*change).to_owned());
    let code = match words.tests.is_empty() {
        true => None,
        false => {
            let runtime = runtime()?;
            let tree = runtime.block_on(committed(&ask.dir))?;
            change = Some(client::change(&ask.workspace, &ask.dir)?);
            Some(runtime.block_on(client::code(&ask.dir, tree, words.tests))?)
        }
    };
    let command = Command::Borrow {
        machines: words.machines,
        minutes,
        why,
        code,
        change,
    };
    tell(k, command)
}

/// The tree of what is committed in `dir`; Err when something is not: machines run commits only.
/// Example: clean at 3f2a -> "4be1…"; src/a.rs edited -> Err("有没提交的改动：…").
async fn committed(dir: &Path) -> Result<String, Wrong> {
    let tree = ran::committed(dir, true).await;
    tree.map_err(|why| Wrong::Failed(format!("{why}。测试机上只跑提交：先提交，再来")))
}

/// Hand the tests of K `k` in for machines. Those that passed on this code on such machines do not run again.
/// Example: clean at 3f2a -> prints "t12 排上了：…", Ok(true).
fn hand_in(k: &str, given: Given, words: Words<'_>) -> Result<bool, Wrong> {
    let Given { by, ask, named } = given;
    if named {
        return Err(Wrong::Usage(
            "--out 只用于在借来的机器上跑（--on）；排队的测试，日志在来信里写明".into(),
        ));
    }
    let keep = words
        .flags
        .get("--keep")
        .map_or(Ok(0), |keep| minutes_of(keep))?;
    let broken = words.flags.contains_key("--broken");
    if broken && keep > 0 {
        return Err(Wrong::Usage(
            "--broken 和 --keep 只写一个：改坏的那份没过是对的，不留机器".into(),
        ));
    }
    let runtime = runtime()?;
    let tree = runtime.block_on(committed(&ask.dir))?;
    let wanted: Vec<String> = words.machines.iter().map(|one| one.is.clone()).collect();
    if !words.flags.contains_key("--again")
        && let Some(passed) = runtime.block_on(before(&ask, &tree, &wanted))
    {
        return Ok(passed);
    }
    client::has_machines(&ask.workspace)?;
    let normal = match broken {
        true => Some(runtime.block_on(client::normal(&ask.dir, &tree))?),
        false => None,
    };
    let command = Command::HandIn {
        written: runtime.block_on(client::written(by, &ask.dir, &ask.tests))?,
        code: runtime.block_on(client::code(&ask.dir, tree, ask.tests))?,
        minutes: words.minutes()?,
        only: words.flags.get("--why").map(|why| (*why).to_owned()),
        keep,
        normal,
        change: client::change(&ask.workspace, &ask.dir)?,
        machines: words.machines,
    };
    println!("{}", client::say(k, command)?);
    Ok(true)
}

/// Make `given` the run of K `k` on what it has borrowed as `job`. What was built for it counts only for the code and the
/// tests it was built from. Example: t13 with [tasks] of 3f2a9c1, now at 3f2a9c1 -> runs what was built; now at
/// 9f1e2a -> Err("… 先 return，再 `run --machine`").
fn on_lent(k: &str, job: &str, given: &mut Given, tree: &str) -> Result<client::Lent, Wrong> {
    let lent = client::lent(k, job)?;
    let prepares = crate::workspace_env::prepares(&given.ask.workspace);
    if given.by == By::Own && prepares.map_err(|error| error.to_string())? {
        let built = lent.code.as_ref().filter(|_| lent.prepared.is_some());
        let built = built.filter(|code| {
            code.tree == tree && given.ask.tests.iter().all(|test| code.tests.contains(test))
        });
        if built.is_none() {
            let what = match &lent.code {
                Some(code) => format!(
                    "编好的是提交 {} 的 {}",
                    code.commit.get(..7).unwrap_or(&code.commit),
                    code.tests.join("、")
                ),
                None => "借的时候没有写要跑什么（`--test`）".to_owned(),
            };
            return Err(Wrong::Failed(format!(
                "{job}：{what}，占着机器不编译。要跑别的：提交，`gsdv verify --as {k} return {job}`，再 `run … --machine` 交"
            )));
        }
    }
    let ask = &mut given.ask;
    ask.machine = Some(lent.place.clone());
    ask.takes.clone_from(&lent.takes);
    ask.holder.clone_from(&lent.holder);
    ask.minutes = lent.minutes;
    ask.prepared.clone_from(&lent.prepared);
    Ok(lent)
}

/// When `ask`'s tests all ran on this `tree` on machines that are `wanted` before: print the results, and whether all passed.
async fn before(ask: &Ask, tree: &str, wanted: &[String]) -> Option<bool> {
    let before = ran::before(&ask.workspace, tree, &ask.tests, wanted).await?;
    println!("这份代码上都跑过了，没有再跑；交付时用的就是这些结果（一定要再跑加 --again）：");
    for (test, result) in &before {
        println!("{test}：{}", result.words());
    }
    let pass = |(_, result): &(_, CaseResult)| result.verdict == Verdict::Pass;
    Some(before.iter().all(pass))
}

/// `gsdv verify run`: Ok(true) when every test passed.
fn run_tests(k: Option<&str>, words: &[&str]) -> Result<bool, Wrong> {
    let on_machines: &[&str] = match k {
        Some(_) => &["--on", "--takes", "--keep", "--broken", "--why"],
        None => &["--takes"],
    };
    let mut allowed = vec!["--machine", "--minutes", "--dir", "--out", "--again"];
    allowed.extend(on_machines);
    let words = Words::of(words, &allowed)?;
    let mut given = given(k, &words)?;
    if given.ask.tests.is_empty() {
        return Err(Wrong::Usage("run needs a TEST".into()));
    }
    let again = words.flags.contains_key("--again");
    if words.flags.contains_key("--broken") && words.machines.is_empty() {
        return Err(Wrong::Usage(
            "--broken 只用于交给 gsdv 跑的（--machine）：它接着在同一台上跑正常的那份".into(),
        ));
    }
    let runtime = runtime()?;
    let mut lent = None;
    match (k, words.flags.get("--on")) {
        (Some(_), Some(_)) if !words.machines.is_empty() => {
            return Err(Wrong::Usage(
                "--machine 是排队，--on 是在借来的机器上跑：只写一个".into(),
            ));
        }
        (Some(k), Some(job)) => {
            let tree = runtime.block_on(committed(&given.ask.dir))?;
            let on = on_lent(k, job, &mut given, &tree)?;
            let used = client::in_use(&given.ask.workspace, &on)?;
            lent = Some((on, used));
        }
        (Some(k), None) if !words.machines.is_empty() => return hand_in(k, given, words),
        _ => {}
    }
    // What its machines are known as, for who asks for results on such.
    let wanted: Vec<String> = match &lent {
        Some((lent, _)) => lent.wanted.clone(),
        None => words.machines.iter().map(|one| one.is.clone()).collect(),
    };
    let Given { by, mut ask, named } = given;
    let parent = Parent::take_over();
    // Outside an agent nobody delivers it.
    let agent = std::env::var_os("GSDV_AGENT_ID").is_some_and(|agent| !agent.is_empty());
    let code = agent.then(|| runtime.block_on(ran::committed(&ask.dir, true)));
    if let (false, Some(Ok(tree))) = (again, &code)
        && let Some(passed) = runtime.block_on(before(&ask, tree, &wanted))
    {
        return Ok(passed);
    }
    if let (false, Some(Ok(tree))) = (named, &code)
        && let Some(out) = ran::place(&ask.workspace, tree)
    {
        ask.out = out;
    }
    std::fs::create_dir_all(&ask.out)
        .and_then(|()| std::fs::canonicalize(&ask.out))
        .map(|out| ask.out = out)
        .map_err(|error| format!("{}: {error}", ask.out.display()))?;
    let report = runtime.block_on(async {
        catch_signals();
        let (keep, mut kept) = tokio::sync::watch::channel(());
        // What came so far, for a run that is stopped.
        let begun = std::time::Instant::now();
        let so_far = std::sync::Mutex::new(line::Collector::default());
        let mut heard = |one: super::Heard<'_>| {
            let super::Heard::Line(line) = one else {
                return;
            };
            println!("{}", serde_json::to_string(line).unwrap_or_default());
            // What a test says while it is being stopped is no result.
            if STOP.load(Ordering::Acquire) == 0
                && let Ok(mut so_far) = so_far.lock()
            {
                so_far.add(line, begun.elapsed().as_millis() as u64);
            }
        };
        let run = super::run(by, &ask, &mut heard, &mut kept);
        tokio::pin!(run);
        let stop = async {
            while STOP.load(Ordering::Acquire) == 0 {
                if let Some(parent) = parent.as_ref().filter(|parent| parent.gone()) {
                    STOP.store(ORPHANED, Ordering::Release);
                    return format!("启动它的进程 {} 已经退出", parent.pid);
                }
                tokio::time::sleep(STOP_POLL).await;
            }
            format!("收到 {}", stop_cause())
        };
        let cause = tokio::select! {
            report = &mut run => return report,
            cause = stop => cause,
        };
        eprintln!("{cause}，停止中：测试最多有 30 秒清理");
        drop(keep);
        let why = match run.await {
            Ok(report) => return Ok(report),
            Err(why) => why,
        };
        // The tests that had their result keep it, the others were not tested.
        let so_far = so_far.lock().map(|mut so_far| std::mem::take(&mut *so_far));
        let silent = (Verdict::Broken, why.as_str());
        let at = begun.elapsed().as_millis() as u64;
        let report = so_far.unwrap_or_default().finish(&ask.tests, silent, at);
        saved::save(&ask.out, &report).await;
        Ok(report)
    })?;
    println!();
    print_tests(&report);
    println!("输出：{}", ask.out.display());
    println!(
        "一个测试的步骤、指标和日志：gsdv verify show {} TEST",
        ask.out.display()
    );
    if let Some(code) = code {
        println!("{}", runtime.block_on(counts(&ask, &wanted, code, &report)));
    }
    let passed = |test: &String| {
        let report = report.tests.get(test);
        report.is_some_and(|report| report.result == Verdict::Pass)
    };
    Ok(ask.tests.iter().all(passed))
}

/// Keep what came of a run for the delivery of its `code`, and say whether it counts for it.
/// Example: all committed -> "交付这份代码时…"; src/a.rs edited -> "这次不算交付用的：有没提交的改动：…".
async fn counts(
    ask: &Ask,
    wanted: &[String],
    code: Result<String, String>,
    report: &Report,
) -> String {
    let same = match code {
        // It may have been edited while the tests ran.
        Ok(tree) => match ran::committed(&ask.dir, false).await {
            Ok(now) if now == tree => Ok(tree),
            Ok(_) => Err("跑的时候又提交了".to_owned()),
            Err(why) => Err(why),
        },
        Err(why) => Err(why),
    };
    let kept = match same {
        Ok(tree) => {
            let machine = ask.machine.as_deref();
            ran::keep(&ask.workspace, &tree, machine, wanted, &ask.out, report).await
        }
        Err(why) => Err(why),
    };
    match kept {
        Ok(()) => "已记下：交付的就是这份代码时，gsdv 用这次的结果，不再跑。".to_owned(),
        Err(why) => format!("这次不算交付用的：{why}。提交后再跑一次，交付时 gsdv 就不用再跑。"),
    }
}

/// The tests run in sessions of their own, so Ctrl-C reaches only this process: it has to stop
/// them. Example: Ctrl-C during tasks.sh -> tasks.sh gets SIGTERM and time to clean up.
#[cfg(unix)]
fn catch_signals() {
    /// Only atomic stores, which a signal handler may do.
    extern "C" fn stop(signal: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
        // SAFETY: with SA_SIGINFO the kernel passes a valid siginfo_t.
        STOPPER.store(unsafe { (*info).si_pid() }, Ordering::Relaxed);
        STOP.store(signal, Ordering::Release);
    }
    // SAFETY: sigaction is plain data; all-zero is an empty mask without flags.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = stop as *const () as libc::sighandler_t;
    action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler is async-signal-safe and lives as long as the process.
        unsafe {
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

/// Which signal stopped the run and who sent it, as far as that process still runs: whoever reads
/// the log later has no other way to find out. Example: `kill 4711` typed in a shell of pid 812 ->
/// "SIGTERM（来自进程 812：-zsh）"; Ctrl-C -> "SIGINT".
#[cfg(unix)]
fn stop_cause() -> String {
    let signal = match STOP.load(Ordering::Acquire) {
        libc::SIGINT => "SIGINT",
        libc::SIGHUP => "SIGHUP",
        _ => "SIGTERM",
    };
    let pid = STOPPER.load(Ordering::Relaxed);
    if pid <= 0 {
        return signal.to_owned();
    }
    let sender = std::process::Command::new("ps")
        .args(["-o", "args=", "-p", &pid.to_string()])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default();
    if sender.is_empty() {
        format!("{signal}（来自进程 {pid}，已经退出）")
    } else {
        let sender: String = sender.chars().take(200).collect();
        format!("{signal}（来自进程 {pid}：{sender}）")
    }
}

/// Off Unix nothing is caught. Example: never called.
#[cfg(not(unix))]
fn stop_cause() -> String {
    String::new()
}

/// Off Unix Ctrl-C ends the process as usual.
#[cfg(not(unix))]
fn catch_signals() {}

/// `gsdv verify show DIR [TEST]`: what a run left in its output directory.
fn show(out: &Path, test: Option<&str>) -> Result<bool, Wrong> {
    let report = saved::load(out)?;
    let Some(test) = test else {
        print_tests(&report);
        return Ok(true);
    };
    let Some(one) = report.tests.get(test) else {
        let names: Vec<&str> = report.tests.keys().map(String::as_str).collect();
        let names = names.join("、");
        return Err(Wrong::Failed(format!("没有测试「{test}」；有：{names}")));
    };
    println!("{}", headline(test, one));
    for step in &one.steps {
        println!("  {} {}", step.name, seconds(step.ms));
    }
    print_numbers(one);
    if let Some(log) = log(out, test) {
        println!("日志：{}", log.display());
    }
    Ok(true)
}

/// The log of `test` in `out`: its script's, its command's or that of the whole run.
/// Example: tasks.log, "tasks/重启后还在" -> tasks.log; verify.log only -> verify.log.
fn log(out: &Path, test: &str) -> Option<PathBuf> {
    let scripts = test
        .rmatch_indices('/')
        .map(|(at, _)| &test[..at])
        .map(|script| scripts::log_name(script, true));
    std::iter::once(scripts::log_name(test, true))
        .chain(scripts)
        .chain([scripts::log_name(test, false), "verify.log".into()])
        .map(|name| out.join(name))
        .find(|path| path.is_file())
}

/// Print the stages, then each test with its steps and numbers.
/// Example: "通过 tasks/重启后还在 0.9 秒：重启 0.3 秒，检查 0.6 秒".
fn print_tests(report: &Report) {
    if !report.stages.is_empty() {
        println!("阶段：{}", steps(&report.stages));
    }
    for (name, test) in &report.tests {
        println!("{}", headline(name, test));
        if !test.steps.is_empty() {
            println!("  步骤：{}", steps(&test.steps));
        }
        print_numbers(test);
    }
}

/// A test's result, name, time and reason.
/// Example: "失败 tasks/重名被拒绝 0.2 秒\n  任务少了 3 个".
fn headline(name: &str, test: &TestReport) -> String {
    let word = match test.result {
        Verdict::Pass => "通过",
        Verdict::Suspect => "可疑",
        Verdict::Fail => "失败",
        Verdict::Broken => "没测成",
    };
    let mut text = format!("{word} {name}");
    if !test.steps.is_empty() {
        let ms = test.steps.iter().map(|step| step.ms).sum();
        text.push_str(&format!(" {}", seconds(ms)));
    }
    for line in test.reason.iter().flat_map(|reason| reason.lines()) {
        text.push_str("\n  ");
        text.push_str(line);
    }
    text
}

/// Print what a test measured, a line each. Example: "  启动用时 1.2 s".
fn print_numbers(test: &TestReport) {
    for metric in &test.metrics {
        println!("  {} {} {}", metric.name, metric.value, metric.unit);
    }
}

/// Steps in one line. Example: [重启 300 ms, 检查 600 ms] -> "重启 0.3 秒，检查 0.6 秒".
fn steps(steps: &[Step]) -> String {
    let steps = steps.iter();
    let each = steps.map(|step| format!("{} {}", step.name, seconds(step.ms)));
    each.collect::<Vec<_>>().join("，")
}

/// Milliseconds as read by people. Example: 320 -> "0.3 秒"; 41200 -> "41.2 秒".
fn seconds(ms: u64) -> String {
    format!("{:.1} 秒", ms as f64 / 1000.0)
}
