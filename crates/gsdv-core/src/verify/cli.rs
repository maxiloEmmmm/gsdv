//! `gsdv verify list|run|show|setup`: the tests gsdv would run, run by whoever wrote them, in this
//! process, which takes no lease. A K's tests on a machine are handed to the running gsdv instead
//! ([`super::client`]), unless it has borrowed that machine.
use super::parent::Parent;
use super::{Ask, By, Listed, Report, Step, TestReport, Verdict, client, line, saved, scripts};
use crate::nmk_cli::Command;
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
  gsdv verify run TEST… [--machine M] [--dir D] [--out O] [--again]
  gsdv verify show DIR [TEST]
  gsdv verify setup gsdv
A K inside its M, for tests on a test machine:
  gsdv verify --as kNN run TEST… --machine any [--dir D] [--again] [--keep MINUTES]
      any+any: two at once; M[,M2][,M3+M4] --why REASON: only these
  gsdv verify --as kNN borrow any --minutes N [--needs x86] [--resources R] [--change C] WHAT FOR
      M[,M2] instead of any: only these
  gsdv verify --as kNN extend T --minutes N
  gsdv verify --as kNN return T

The tests gsdv runs for NMK deliveries (`--run TEST`), e.g. to try your own before you deliver.
They come from the workspace's `verify-list` / `verify-run` make targets, else from gsdv's own
way: TEST is a script of D/tests/e2e without its extension (`tasks`), one test it prints
(`tasks/重启后还在`), or any command (`\"make unit\"`, exit 0 = pass). D defaults to the git top
level of the current directory; the workspace is $GSDV_WORKSPACE_DIR, else the same.

A script prints one JSON object per line, everything else is its log:
  {\"test\": \"重启后还在\", \"step\": \"重启\"}                       before each action and each wait
  {\"test\": \"重启后还在\", \"metric\": \"启动用时\", \"value\": 1.2, \"unit\": \"s\", \"better\": \"lower\"}
  {\"test\": \"重启后还在\", \"result\": \"fail\", \"reason\": \"任务少了 3 个\"}   or pass, suspect, broken
It gets MACHINE (empty: this computer), PEERS (the other machines of --machine any+any or M3+M4:
MACHINE is the one under test, M3, PEERS is M4, several with commas; else empty), HOLDER, WORKSPACE (its root), OUT (a directory for
files) and a TMPDIR of its own, and starts in D. Its first 20 lines may say
`# resources: svc-a:shared,svc-b` (taken on each machine), `# needs: x86,ui` (what the machine has to
be, in the words of the machines' tags) and `# minutes: 10` (default: the whole machine, any machine,
30 minutes). tests/e2e/deploy.* runs once before the scripts; its resources and needs count for every
script, so without a resources line they all need the whole machine.

Inside an agent, run also keeps the results for the exact commit it ran on: a delivery of that code
takes them and gsdv does not run the tests again. So commit first; uncommitted work does not count.
Tests that passed on this code and machine before do not run again either, unless --again.

A K's tests on a machine are handed in, not run here: gsdv queues them, takes the first free machine
whose tags (see `lease-list`) have all that the tests need, runs the committed code there, gives the
machine back and mails the K what came of it. A test that can run on a few machines only says so in
its needs; naming machines instead takes --why and waits for these alone. --keep: when a test does not pass, the K has
the machine for that long.
borrow queues for a machine the K changes itself; run --machine M runs there at once then, also code
that is not committed. To look at a machine, or to clean up what the K's own tests left, takes
no borrow. extend makes a borrow longer, once. return ends either kind.

list prints one JSON object per test. run prints the lines as they come, then a summary; it exits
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

/// What `list` and `run` are told, resolved.
struct Given {
    /// Who runs the workspace's tests.
    by: By,
    /// The run as asked for; `out` may not exist yet.
    ask: Ask,
    /// `--out` named the place of the logs.
    named: bool,
}

/// Read the arguments of `list` and `run` by `k` of this M, if any; `allowed` are the flags that may
/// be there.
/// Example: ["tasks", "--machine", "lab1"] in /w/svc/src -> tests [tasks], machine lab1, dir
/// /w/svc; ["--nope", "x"] -> Err.
fn given(k: Option<&str>, words: &[&str], allowed: &[&str]) -> Result<Given, Wrong> {
    let mut flags: BTreeMap<&str, &str> = BTreeMap::new();
    let mut tests: Vec<String> = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if !word.starts_with("--") {
            if !tests.iter().any(|test| test == word) {
                tests.push((*word).to_owned());
            }
            continue;
        }
        let value = words.next().filter(|value| !value.is_empty());
        match value {
            Some(value) if allowed.contains(word) => flags.insert(word, value),
            Some(_) => return Err(Wrong::Usage(format!("unexpected {word}"))),
            None => return Err(Wrong::Usage(format!("{word} needs a value"))),
        };
    }
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    // The nearest directory with a `.git` (a file in a worktree), else the current one.
    let top = cwd
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(&cwd);
    let dir = match flags.get("--dir") {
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
    let out = match flags.get("--out") {
        Some(out) => cwd.join(out),
        None => std::env::temp_dir().join(format!("gsdv-verify-out-{:08x}", rand::random::<u32>())),
    };
    let ask = Ask {
        dir,
        tests,
        machine: flags.get("--machine").map(|name| (*name).to_owned()),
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
        named: flags.contains_key("--out"),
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
    let Given { by, ask, .. } = given(k, words, &["--dir"])?;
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

/// `gsdv verify --as kNN borrow any --needs x86 --minutes 30 试没提交的改动`.
fn borrow(k: Option<&str>, words: &[&str]) -> Result<bool, Wrong> {
    let flags = ["--minutes", "--needs", "--resources", "--change"];
    let mut given: BTreeMap<&str, &str> = BTreeMap::new();
    let mut plain = Vec::new();
    let mut words = words.iter().copied();
    while let Some(word) = words.next() {
        match flags.contains(&word) {
            true => {
                let value = words.next();
                let value = value.ok_or_else(|| Wrong::Usage(format!("{word} needs a value")))?;
                given.insert(word, value);
            }
            false if word.starts_with("--") => {
                return Err(Wrong::Usage(format!("unexpected {word}")));
            }
            false => plain.push(word),
        }
    }
    let Some((machine, why)) = plain.split_first().filter(|(_, why)| !why.is_empty()) else {
        return Err(Wrong::Usage("borrow needs a machine and what for".into()));
    };
    let minutes = minutes_of(given.get("--minutes").copied().unwrap_or_default())?;
    let claims = match given.get("--resources") {
        Some(text) => crate::lease::parse_resources(text)?,
        None => crate::lease::whole_machine(),
    };
    if let Some(workspace) = std::env::var_os("GSDV_WORKSPACE_DIR") {
        client::has_machines(Path::new(&workspace))?;
    }
    let command = Command::Borrow {
        places: client::places(machine)?,
        needs: super::found::words(given.get("--needs").copied().unwrap_or_default()),
        claims,
        minutes,
        why: why.join(" "),
        change: given.get("--change").map(|change| (*change).to_owned()),
    };
    tell(k, command)
}

/// Hand the tests of K `k` in, for a machine it does not have. They run on what is committed, so
/// anything else is refused; those that passed on this code there do not run again.
/// Example: clean at 3f2a -> prints "t12 排上了：…", Ok(true).
fn hand_in(
    k: &str,
    given: &Given,
    keep: u64,
    only: Option<String>,
    again: bool,
) -> Result<bool, Wrong> {
    let ask = &given.ask;
    if given.named {
        return Err(Wrong::Usage(
            "--out 只用于在借来的机器上跑；排队的测试，日志在来信里写明".into(),
        ));
    }
    let runtime = runtime()?;
    let code = runtime.block_on(ran::committed(&ask.dir, true));
    let tree = code.map_err(|why| {
        format!("{why}。测试机上跑的是提交：先提交；要跑没提交的代码，先 `borrow` 一台")
    })?;
    if !again && let Some(passed) = runtime.block_on(before(ask, &tree)) {
        return Ok(passed);
    }
    client::has_machines(&ask.workspace)?;
    let command = runtime.block_on(client::tests(given.by, ask, tree, keep, only))?;
    println!("{}", client::say(k, command)?);
    Ok(true)
}

/// When `ask`'s tests all ran on this `tree` before: print the results, and whether all passed.
async fn before(ask: &Ask, tree: &str) -> Option<bool> {
    let machine = ask.machine.as_deref();
    let before = ran::before(&ask.workspace, tree, &ask.tests, machine).await?;
    println!("这份代码上都跑过了，没有再跑；交付时用的就是这些结果（一定要再跑加 --again）：");
    for (test, result) in &before {
        println!("{test}：{}", result.words());
    }
    let pass = |(_, result): &(_, CaseResult)| result.verdict == Verdict::Pass;
    Some(before.iter().all(pass))
}

/// `gsdv verify run`: Ok(true) when every test passed.
fn run_tests(k: Option<&str>, words: &[&str]) -> Result<bool, Wrong> {
    let again = words.contains(&"--again");
    let words: Vec<&str> = words
        .iter()
        .copied()
        .filter(|word| *word != "--again")
        .collect();
    let words = words.as_slice();
    let mut words = words.to_vec();
    // These are about the queue, not about the run.
    let mut take = |flag: &str| {
        let at = words.iter().position(|word| *word == flag)?;
        let value = words.get(at + 1).copied().unwrap_or_default();
        words.drain(at..words.len().min(at + 2));
        Some(value)
    };
    let keep = take("--keep").map_or(Ok(0), minutes_of)?;
    let only = match take("--why").map(str::trim) {
        Some("") => return Err(Wrong::Usage("--why needs a value".into())),
        why => why.map(str::to_owned),
    };
    let given = given(k, &words, &["--machine", "--dir", "--out"])?;
    if given.ask.tests.is_empty() {
        return Err(Wrong::Usage("run needs a TEST".into()));
    }
    // A K's tests on a machine go into the queue, unless it has borrowed the machine.
    let (given, _used) = match (k, given.ask.machine.clone()) {
        (Some(k), Some(machine)) => match client::lent(k, client::places(&machine)?)? {
            Some(lent) => {
                let used = client::in_use(&given.ask.workspace, &lent)?;
                let mut given = given;
                given.ask.machine = Some(lent.place);
                given.ask.holder = lent.holder;
                (given, Some(used))
            }
            None => return hand_in(k, &given, keep, only, again),
        },
        _ => (given, None),
    };
    let Given { by, mut ask, named } = given;
    let parent = Parent::take_over();
    let runtime = runtime()?;
    // Outside an agent nobody delivers it.
    let agent = std::env::var_os("GSDV_AGENT_ID").is_some_and(|agent| !agent.is_empty());
    let code = agent.then(|| runtime.block_on(ran::committed(&ask.dir, true)));
    if let (false, Some(Ok(tree))) = (again, &code)
        && let Some(passed) = runtime.block_on(before(&ask, tree))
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
        let listed = super::list(by, &ask).await?;
        known(by, &listed, &ask.tests)?;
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
        let run = super::run(by, &ask, &listed, &mut heard, &mut kept);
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
        println!("{}", runtime.block_on(counts(&ask, code, &report)));
    }
    let passed = |test: &String| {
        let report = report.tests.get(test);
        report.is_some_and(|report| report.result == Verdict::Pass)
    };
    Ok(ask.tests.iter().all(passed))
}

/// Keep what came of a run for the delivery of its `code`, and say whether it counts for it.
/// Example: all committed -> "交付这份代码时…"; src/a.rs edited -> "这次不算交付用的：有没提交的改动：…".
async fn counts(ask: &Ask, code: Result<String, String>, report: &Report) -> String {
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
            ran::keep(&ask.workspace, &tree, machine, &ask.out, report).await
        }
        Err(why) => Err(why),
    };
    match kept {
        Ok(()) => "已记下：交付的就是这份代码时，gsdv 用这次的结果，不再跑。".to_owned(),
        Err(why) => format!("这次不算交付用的：{why}。提交后再跑一次，交付时 gsdv 就不用再跑。"),
    }
}

/// Err naming the first test that does not exist and those that do.
/// Example: (Own, [重启后还在], [重名]) -> Err("没有测试「重名」；有：重启后还在").
pub(super) fn known(by: By, listed: &[Listed], tests: &[String]) -> Result<(), String> {
    match tests
        .iter()
        .find(|test| super::find(by, listed, test).is_none())
    {
        Some(test) => {
            let names: Vec<&str> = listed.iter().map(|entry| entry.name.as_str()).collect();
            Err(format!("没有测试「{test}」；有：{}", names.join("、")))
        }
        None => Ok(()),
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
