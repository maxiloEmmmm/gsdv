//! What the tests of waiting jobs need is built before they get a machine, where the workspace can do that
//! ([`crate::workspace_env::prepares`]). One build goes on at a time for the same code, for the tests of
//! every job that waits for it and may get the same machines; those of the others and of a job handed in meanwhile are
//! built after it, into the same folder. The workspace may choose some of these machines; the job then gets one of
//! them ([`Job::built_for`]). Builds go by the tree of the code. A job is in the queue for a machine once [`Job::prepared`] names that folder.
//!
//! A build runs in a process of its own that goes on when gsdv ends, and is found again like a run of tests
//! ([`crate::verify::scene`]). Nothing of it is in the ledger before it is done: what has to be built follows from the jobs.
//! [`super::look`] says it, and clears away what no job needs.
use super::*;
use crate::nmk_procs;
use crate::nmk_verify::Kept;
use crate::verify::scene::{Look, built_files};

/// Between two looks at a build.
const EVERY: Duration = Duration::from_millis(500);
/// The only run of a build; one that died is cleared away and begins anew.
const RUN: u32 = 1;

/// A job whose tests need something built first.
pub(super) struct Unbuilt {
    /// The build: the tree of the code, e.g. "4be1…".
    pub(super) key: String,
    /// The machines under test it may get, sorted, e.g. ["lab1", "lab2"].
    pub(super) machines: Vec<String>,
    /// It is not to begin now, e.g. while the queue is stopped.
    pub(super) not_now: bool,
}

/// A build followed here.
pub(super) struct Building {
    /// What it is at in the project's words, e.g. "compile"; "" before it said something.
    at: String,
    /// Since when.
    since: Instant,
    /// Dropped with this entry, which ends the following, not the build.
    _keep: Keep,
}

/// What a build came to.
pub struct Built {
    /// The tests it was for, e.g. ["tasks"].
    tests: Vec<String>,
    /// The machines it was for, e.g. ["lab1", "lab2"].
    machines: Vec<String>,
    /// The directory of its log.
    out: PathBuf,
    /// The machines it runs on, e.g. ["lab2"], or why it is not built.
    done: Result<Vec<String>, String>,
}

/// The marker of the processes of build `key`.
pub(super) fn marker(workspace: &Path, key: &str) -> String {
    nmk_procs::marker(workspace, &format!("build-{key}"), RUN.into())
}

/// End what a build that is gone left running.
async fn stop_rest(workspace: &Path, key: &str) {
    nmk_procs::stop_marked(vec![marker(workspace, key)], Vec::new()).await;
    crate::nmk_runs::stop_orphans(workspace).await;
    crate::nmk_runs::remove_orphans(workspace).await;
}

/// Follow build `key`, which goes on already or is begun as `job`, until it is over or `kept` ends; its
/// folder is gone before that is told, what it built stays. One that dies begins once more.
/// Example: nothing there -> begun, At…, Built; gsdv was restarted meanwhile -> the same one, for its tests.
async fn follow(key: String, scene: Scene, mut job: RunnerJob, tell: QueueTell, kept: Kept) {
    let mut told = String::new();
    let mut died = 0;
    while kept.has_changed().is_ok() {
        let at = scene.clone();
        let looked = crate::task::spawn_blocking(move || (at.look(RUN), at.job()));
        let Ok((look, there)) = looked.await else {
            return;
        };
        let done = match look {
            Look::Fresh => {
                let (scene, job) = (scene.clone(), job.clone());
                let marker = marker(&job.workspace, &key);
                let started = crate::task::spawn_blocking(move || scene.start(&job, &marker)).await;
                let started = started.map_err(|error| error.to_string());
                match started.and_then(|one| one.map_err(|error| error.to_string())) {
                    Ok(()) => None,
                    Err(why) => Some(Err(format!("起不来：{why}"))),
                }
            }
            Look::Running(at) => {
                if told != at {
                    told.clone_from(&at);
                    tell.send(QueueEvent::BuildAt(key.clone(), at));
                }
                None
            }
            // (Of one that nobody wanted for a moment: it is wanted again.)
            Look::Ended(ended) if ended.stopped => {
                clear(&scene).await;
                None
            }
            Look::Ended(ended) => Some(
                ended
                    .built
                    .unwrap_or_else(|| Err("编译没有给出结果".to_owned())),
            ),
            Look::Died(why) => {
                stop_rest(&job.workspace, &key).await;
                died += 1;
                if died < DEATHS {
                    clear(&scene).await;
                    None
                } else {
                    Some(Err(format!("编译的进程没了 {died} 次（{why}）")))
                }
            }
        };
        if let Some(done) = done {
            if let Ok(there) = there {
                job = there;
            }
            clear(&scene).await;
            let built = Built {
                tests: job.tests,
                machines: job.build_for,
                out: job.out,
                done,
            };
            return tell.send(QueueEvent::Built(key, Box::new(built)));
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// What is built for several jobs: the tests of each, once. Example: [a, b] and [b, c] -> [a, b, c].
fn codes_of(jobs: &[&Job]) -> Vec<String> {
    let tests = jobs.iter().filter_map(|job| job.code());
    let mut all: Vec<String> = Vec::new();
    for test in tests.flat_map(|code| &code.tests) {
        if !all.contains(test) {
            all.push(test.clone());
        }
    }
    all
}

/// Delete the folder of a build that is over.
async fn clear(scene: &Scene) {
    let scene = scene.clone();
    let _ = crate::task::spawn_blocking(move || scene.remove()).await;
}

impl WorkspaceRuntime {
    /// A look found which jobs need something built: begin what is not going on, leave what no job waits for.
    /// Example: t12 and t14 of the same commit -> one build for the tests of both.
    pub(super) fn nmk_queue_builds(
        &mut self,
        index: usize,
        mut unbuilt: BTreeMap<String, Unbuilt>,
    ) {
        let path = self.slots[index].data.path.clone();
        let Some(nmk) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        // A build may have ended since the look began.
        let waits = |id: &String, key: &str| {
            let job = self.nmk_ledger(index).ok().and_then(|one| one.job(id));
            let job = job.filter(|job| job.state == JobState::Waiting);
            job.and_then(Job::unbuilt)
                .is_some_and(|(_, tree)| tree == key)
        };
        let over = unbuilt.iter().filter(|(id, one)| !waits(id, &one.key));
        let over: Vec<String> = over.map(|(id, _)| id.clone()).collect();
        unbuilt.retain(|id, _| !over.contains(id));
        let queue = self.nmk_queue(index);
        queue.why.retain(|id, _| !over.contains(id));
        queue
            .builds
            .retain(|key, _| unbuilt.values().any(|one| one.key == *key));
        let begun: BTreeSet<String> = queue.builds.keys().cloned().collect();
        queue.unbuilt = unbuilt;
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let Some(queue) = self.slots[index].nmk.as_ref().map(|view| &view.line.queue) else {
            return;
        };
        let mut begin: BTreeMap<&str, (&Vec<String>, Vec<&Job>)> = BTreeMap::new();
        for (id, one) in &queue.unbuilt {
            let job = ledger.job(id).filter(|_| !one.not_now);
            if let Some(job) = job.filter(|_| !begun.contains(&one.key)) {
                let (machines, jobs) = begin.entry(&one.key).or_insert((&one.machines, Vec::new()));
                if **machines == one.machines {
                    jobs.push(job);
                }
            }
        }
        let mut runners = Vec::new();
        for (key, (machines, jobs)) in begin {
            let first = jobs.first().and_then(|job| job.code().zip(job.unbuilt()));
            let Some((tests, (commit, tree))) = first else {
                continue;
            };
            let Some(out) = crate::nmk_verify::ran::place_of(&path, tree, "build") else {
                continue;
            };
            let runner = RunnerJob {
                run: RUN,
                workspace: path.clone(),
                repo: self.nmk_repo_path(index, &tests.repo),
                repo_key: self.nmk_repo_key(index, &tests.repo),
                commit: commit.to_owned(),
                tree: tree.to_owned(),
                tests: codes_of(&jobs),
                minutes: 0,
                machine: String::new(),
                wanted: Vec::new(),
                takes: Default::default(),
                holder: String::new(),
                out: out.with_file_name(format!("build-{:08x}", rand::random::<u32>())),
                parts: Vec::new(),
                prepared: Some(built_files(&nmk, key)),
                build_for: machines.clone(),
            };
            runners.push((key.to_owned(), jobs[0].clone(), runner));
        }
        for (key, job, runner) in runners {
            self.nmk_queue_note(index, &job, "building", json!({"tests": runner.tests}));
            let (keep, kept) = tokio::sync::watch::channel(());
            let building = Building {
                at: String::new(),
                since: Instant::now(),
                _keep: keep,
            };
            self.nmk_queue(index).builds.insert(key.clone(), building);
            let scene = Scene::of_build(&nmk, &key);
            let follow = follow(key, scene, runner, self.nmk_queue_tell(index), kept);
            crate::task::spawn_on(&self.background_runtime, follow);
        }
    }

    /// Build `key` is at something else now, e.g. "compile".
    pub(super) fn nmk_queue_build_at(&mut self, index: usize, key: &str, at: String) {
        if let Some(building) = self.nmk_queue(index).builds.get_mut(key) {
            building.at = at;
        }
    }

    /// Build `key` is over: the jobs it was for wait for a machine now, or hear why they get none.
    /// Example: for [tasks] -> t12 (tasks) queues, t15 (names), handed in meanwhile, is built next.
    pub(super) fn nmk_queue_built(&mut self, index: usize, key: &str, built: Built) {
        let queue = self.nmk_queue(index);
        let Some(building) = queue.builds.remove(key) else {
            return;
        };
        queue.changed = true;
        let took = building.since.elapsed().as_millis() as u64;
        // (Those of a job handed in meanwhile are built next.)
        let covers = |one: &Unbuilt| one.key == key && one.machines == built.machines;
        let ids = queue.unbuilt.iter().filter(|(_, one)| covers(one));
        let ids: Vec<String> = ids.map(|(id, _)| id.clone()).collect();
        for id in ids {
            let job = self.nmk_ledger(index).ok().and_then(|one| one.job(&id));
            let waits = |job: &&Job| {
                let tests = job.code().map(|tests| &tests.tests);
                job.state == JobState::Waiting
                    && job.unbuilt().is_some_and(|(_, tree)| tree == key)
                    && tests.is_some_and(|tests| tests.iter().all(|one| built.tests.contains(one)))
            };
            let Some(mut job) = job.filter(waits).cloned() else {
                continue;
            };
            self.nmk_queue(index).unbuilt.remove(&id);
            let why = match &built.done {
                Ok(machines) => {
                    let note = json!({"ms": took, "for": machines});
                    self.nmk_queue_note(index, &job, "built", note);
                    job.built(key, machines);
                    self.nmk_queue_put(index, job);
                    continue;
                }
                Err(why) => why,
            };
            let log = built.out.join("prepare.log");
            let why = format!("没有编译过，没有占机器：{why}\n日志：{}", log.display());
            let text = format!("{id}（{}）{why}", job.purpose());
            self.nmk_queue_drop(index, &job, "unbuilt", &why, MailKind::TestsDone, &text);
        }
    }

    /// What the build of waiting job `id` is at; None: it has none to wait for.
    /// Example: -> Some("编译中：compile").
    pub(in crate::workspace::nmk) fn nmk_queue_building(
        &self,
        index: usize,
        id: &str,
    ) -> Option<String> {
        let queue = &self.slots[index].nmk.as_ref()?.line.queue;
        let one = queue.unbuilt.get(id)?;
        Some(match queue.builds.get(&one.key) {
            Some(building) if !building.at.is_empty() => format!("编译中：{}", building.at),
            Some(_) => "编译中".to_owned(),
            None => "还没编译".to_owned(),
        })
    }
}
