//! Follows the run of one job until it is over, in the background: starts it when it was not started
//! yet, tells what it is at, ends what does not end itself, clears up after one that died. A gsdv that
//! was restarted follows the same run on.
use super::{QueueEvent, QueueTell};
use crate::nmk_procs;
use crate::nmk_verify::Kept;
use crate::verify::scene::{Look, RunnerJob, Scene};
use std::time::Duration;

/// Between two looks at a run.
const EVERY: Duration = Duration::from_millis(500);
/// How long a run that was asked to end may take: the tests have 30 s to clean up.
const TO_END: Duration = Duration::from_secs(90);

/// Follow `job`, which belongs to job `id` of the queue, until it is over or `kept` ends.
/// Example: t12 not started -> started, At…, Ended; its process was killed -> Died.
pub(super) async fn follow(id: String, scene: Scene, job: RunnerJob, tell: QueueTell, kept: Kept) {
    let run = job.run;
    let marker = nmk_procs::marker(&job.workspace, &format!("queue-{id}"), run.into());
    let mut told = None;
    while kept.has_changed().is_ok() {
        let at = scene.clone();
        let look = crate::task::spawn_blocking(move || (at.look(run), at.stop_asked())).await;
        let Ok((look, stop)) = look else {
            return;
        };
        match look {
            Look::Fresh => {
                let (scene, job, marker) = (scene.clone(), job.clone(), marker.clone());
                let started = crate::task::spawn_blocking(move || scene.start(&job, &marker)).await;
                let started = started.map_err(|error| error.to_string());
                if let Err(why) = started.and_then(|one| one.map_err(|error| error.to_string())) {
                    return tell.send(QueueEvent::Died(id, run, format!("起不来：{why}")));
                }
            }
            Look::Running(at) => {
                if stop.is_some_and(|asked| asked > TO_END) {
                    nmk_procs::stop_marked(vec![marker.clone()], Vec::new()).await;
                }
                if told.as_ref() != Some(&at) {
                    told = Some(at.clone());
                    tell.send(QueueEvent::At(id.clone(), run, at));
                }
            }
            Look::Ended(ended) => return tell.send(QueueEvent::Ended(id, run, ended)),
            Look::Died(why) => {
                // Its tests may go on without it; they are known by the checkout they ran in.
                nmk_procs::stop_marked(vec![marker], Vec::new()).await;
                crate::nmk_runs::stop_orphans(&job.workspace).await;
                tell.send(QueueEvent::Died(id, run, why));
                return crate::nmk_runs::remove_orphans(&job.workspace).await;
            }
        }
        tokio::time::sleep(EVERY).await;
    }
}
