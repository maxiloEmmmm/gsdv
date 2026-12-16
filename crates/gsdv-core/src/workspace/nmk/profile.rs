//! K 画像接入：development 提交时给 M 的 digest 附画像，`show --workers` 随时重取。
//! drain 只拷台账，git 与文件读取在后台完成后经 `AppEvent::NmkProfiled` 回来拼文本。
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkChange, NmkMergeStatus, NmkReviewStatus, NmkState};
use crate::nmk_profile::{
    self, FileSource, Input, Phase, Profiles, RECENT_CHANGES, Verdict, Work, WorkerInput,
    WorkerStatus,
};
use crate::nmk_scheduler::{self, Pick, serial};
use crate::nmk_socket::{Reply, Request};
use serde_json::json;

/// 画像后台任务的上限；超时则 M 照常收到提交，只是画像显示不可用。
const PROFILE_TIMEOUT: Duration = Duration::from_secs(20);

/// 画像算好后交给谁。Example: submit -> 并进 M 的 digest；show -> 回给调用者。
pub enum ProfileFor {
    /// N 提交了 development：画像随提交消息一起进 M 的信箱。
    Submit {
        /// 变更的 M。
        manager: String,
        /// 提交消息所在的 plan（等意图期间有 amend 时大于 0），过期的提交不再投递。例：1。
        plan: u64,
        /// 原本立即发给 M 的提交消息。
        text: String,
    },
    /// M 运行了 `show --workers CHANGE`。
    Show(tokio::sync::oneshot::Sender<Reply>),
}

/// 后台画像结果。Example: Ok(Profiles{rows: [k3, k5], ..})。
pub(super) type ProfileDone = Result<Profiles, String>;

/// K 在一个变更上的结论，从台账推出。Example: k3 交付的 round 被退回 -> Returned。
fn verdict(change: &NmkChange, worker: &str) -> Verdict {
    if let Some(review) = change
        .reviews
        .iter()
        .rev()
        .find(|review| review.results.contains_key(worker))
    {
        return match review.status {
            NmkReviewStatus::Pending => Verdict::Pending,
            NmkReviewStatus::Accepted => Verdict::Accepted,
            NmkReviewStatus::Returned { .. } => Verdict::Returned,
            NmkReviewStatus::Superseded => Verdict::Superseded,
        };
    }
    if change.results.contains_key(worker) {
        Verdict::Delivered
    } else if change.worker_has_open_assignment(worker) {
        Verdict::Open
    } else {
        Verdict::Superseded
    }
}

/// 一份（变更, K）工作改过哪些文件的来源，按当前台账模型取：已集成或已合入的文件清单，
/// 否则已交付的提交区间，否则 K 的 worktree 里未交付的改动。
/// Example: c80/k3 已合入 -> Listed；c84/k3 开发中 -> Tree{path}。
fn work_source(state: &NmkState, id: &str, change: &NmkChange, worker: &str) -> Option<FileSource> {
    if let Some(NmkMergeStatus::Landed { files } | NmkMergeStatus::Integrated { files }) =
        change.merges.get(worker)
    {
        return Some(FileSource::Listed(files.clone()));
    }
    if let Some(delivery) = change.deliveries.get(worker) {
        return Some(FileSource::Commits {
            head: delivery.head.clone(),
        });
    }
    let tree = state
        .worktrees
        .get(worker)
        .filter(|tree| tree.change.as_deref() == Some(id))?;
    Some(FileSource::Tree {
        path: tree.path.clone(),
    })
}

/// K 当前手上的活：开发中的活动变更，否则已交付、等集成或裁定的那个。
/// Example: k3 的 c84 结果在集成队列 -> Some(("c84", Integrating))。
fn worker_work(state: &NmkState, worker: &str) -> Option<(String, Phase)> {
    if let Some(active) = state.active_assignment(worker) {
        return Some((active.to_owned(), Phase::Developing));
    }
    state
        .changes
        .iter()
        .filter(|(_, change)| {
            change.open()
                && change.results.contains_key(worker)
                && change.current_workers().contains(&worker)
        })
        .max_by_key(|(id, _)| serial(id))
        .map(|(id, change)| {
            let phase = match change.merges.get(worker) {
                Some(NmkMergeStatus::Queued) => Phase::Integrating,
                _ => Phase::AwaitingVerdict,
            };
            (id.clone(), phase)
        })
}
impl WorkspaceRuntime {
    /// 变更的车道：切出时记下的，否则按它的 step 现在解析。Example: c88 -> svc/a · release/3.2。
    pub(super) fn nmk_change_lane(
        &self,
        index: usize,
        change: &NmkChange,
    ) -> Option<crate::nmk_model::LaneKey> {
        change.base.clone().or_else(|| {
            let node = self.nmk_requirement(index, change.target())?;
            self.nmk_node_lane(index, node).ok()
        })
    }

    /// 从台账拷出画像输入（只拷需要的字段），e.g. c84 on step marjie -> m1 的 K、同 step 历史。
    fn nmk_profile_input(&self, index: usize, change_id: &str) -> Option<Input> {
        let workspace = &self.slots[index].data;
        let state = &workspace.nmk;
        let change = state.changes.get(change_id)?;
        let requirements = self.nmk_requirements(index);
        let step = requirements.iter().find(|n| n.id == change.target());
        let task = step.and_then(|n| n.parent.clone());
        // 同 task 的 step：父节点相同的需求节点。
        let siblings: BTreeSet<&str> = requirements
            .iter()
            .filter(|n| task.is_some() && n.parent == task)
            .map(|n| n.id.as_str())
            .collect();
        let target = change.target();
        let mut ordered: Vec<(&String, &NmkChange)> = state.changes.iter().collect();
        ordered.sort_by_key(|(id, _)| std::cmp::Reverse(serial(id)));
        let history: Vec<String> = ordered
            .iter()
            .filter(|(id, other)| {
                *id != change_id && (other.target() == target || siblings.contains(other.target()))
            })
            .map(|(id, _)| (*id).clone())
            .collect();
        // 在途冲突看全部在途变更（不论目标分支、不论哪个 M）；文件按（仓库, 路径）计，别的仓库
        // 自然不重合。别的 M 的变更标出它的 M：它的 K 不能派，合入按集成顺序等待。
        let open: Vec<nmk_profile::OpenChange> = ordered
            .iter()
            .filter(|(id, other)| *id != change_id && other.open() && !other.workers.is_empty())
            .map(|(id, other)| nmk_profile::OpenChange {
                change: (*id).clone(),
                lane: self
                    .nmk_change_lane(index, other)
                    .map(|lane| lane.to_string())
                    .unwrap_or_default(),
                workers: other.workers.iter().cloned().collect(),
                other_manager: (other.manager != change.manager).then(|| other.manager.clone()),
            })
            .collect();
        let path = &workspace.path;
        let mut needed: BTreeSet<String> = history.iter().cloned().collect();
        needed.extend(open.iter().map(|open| open.change.clone()));
        let workers: Vec<WorkerInput> = state
            .workers
            .iter()
            .filter(|(_, k)| k.manager == change.manager)
            .map(|(id, k)| {
                let status = if state.unhealthy.contains_key(id) {
                    WorkerStatus::Tripped
                } else if state.agent_config(id).stopped {
                    WorkerStatus::Stopped
                } else if k.parked {
                    WorkerStatus::Parked
                } else if self.nmk_node_stalled(path, id) {
                    WorkerStatus::NotReady
                } else if self.nmk_provider_retry(path, id).is_some() {
                    WorkerStatus::ProviderRetry
                } else if self.nmk_node_busy(path, id) {
                    WorkerStatus::Busy
                } else {
                    WorkerStatus::Idle
                };
                let kind = self.nmk_agent_kind(workspace, id);
                let mine: Vec<(&String, &NmkChange)> = ordered
                    .iter()
                    .filter(|(cid, c)| *cid != change_id && c.workers.contains(id))
                    .copied()
                    .collect();
                let recent: Vec<String> = mine
                    .iter()
                    .take(RECENT_CHANGES)
                    .map(|(cid, _)| (*cid).clone())
                    .collect();
                needed.extend(recent.iter().cloned());
                WorkerInput {
                    id: id.clone(),
                    label: k.label.clone(),
                    agent: format!("{kind}/{}", self.nmk_model_effort(workspace, id, kind).0),
                    status,
                    free: nmk_scheduler::worker_free(state, id),
                    active: worker_work(state, id),
                    queued: state
                        .queued_assignments(id)
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    same_step: mine
                        .iter()
                        .filter(|(_, c)| c.target() == target)
                        .map(|(cid, c)| ((*cid).clone(), verdict(c, id)))
                        .collect(),
                    same_task: mine
                        .iter()
                        .filter(|(_, c)| c.target() != target && siblings.contains(c.target()))
                        .map(|(cid, _)| (*cid).clone())
                        .collect(),
                    recent,
                    tree: state.worktrees.get(id).map(|tree| {
                        let trunk = tree
                            .change
                            .as_ref()
                            .and_then(|change| state.changes.get(change))
                            .and_then(|change| change.base.as_ref())
                            .map_or_else(
                                || "HEAD".to_owned(),
                                |base| format!("refs/heads/{}", base.branch),
                            );
                        (tree.path.clone(), trunk)
                    }),
                    repo: state.worktrees.get(id).map(|tree| tree.repo.clone()),
                }
            })
            .collect();
        let works: Vec<Work> = needed
            .iter()
            .filter_map(|cid| state.changes.get(cid).map(|c| (cid, c)))
            .flat_map(|(cid, c)| {
                let lane = self.nmk_change_lane(index, c).unwrap_or_default();
                let repo = self.nmk_repo_path(index, &lane.repo);
                c.workers.iter().map(move |worker| Work {
                    change: cid.clone(),
                    worker: worker.clone(),
                    repo: repo.clone(),
                    prefix: lane.repo.clone(),
                    trunk: format!("refs/heads/{}", lane.branch),
                    source: work_source(state, cid, c, worker),
                })
            })
            .collect();
        let lane = self.nmk_change_lane(index, change);
        let hint = match nmk_scheduler::pick_worker(state, &change.manager, change_id) {
            Pick::Existing(worker) => Some(worker),
            Pick::New => None,
        };
        Some(Input {
            change: change_id.to_owned(),
            step: step.map_or_else(|| target.to_owned(), |n| n.label.clone()),
            workspace: path.clone(),
            repo: step.map(|n| self.nmk_repo_path(index, &n.repo)),
            prefix: step.map(|n| n.repo.clone()).unwrap_or_default(),
            trunk: lane.as_ref().map_or_else(
                || "HEAD".to_owned(),
                |lane| format!("refs/heads/{}", lane.branch),
            ),
            spec_branch: step
                .and_then(|n| self.nmk_spec_branch(index, &n.repo).ok())
                .unwrap_or_default(),
            step_doc: step.map(|n| {
                let id = n.id.rsplit('-').next().unwrap_or_default().to_owned();
                (n.repo_document.clone(), id)
            }),
            history,
            open,
            works,
            workers,
            // 后台读取上下文和 Catalog 后再组装画像。
            usage: BTreeMap::new(),
            cases: None,
            hint,
        })
    }

    /// 在后台算画像，算好投 `NmkProfiled`。提交时先挡住 M 的 flush，让同一窗口里的事件
    /// 仍合成一条 digest。Example: c84 submit -> m1 的 digest 等画像一起到。
    pub(super) fn nmk_profile_request(
        &mut self,
        index: usize,
        change_id: &str,
        purpose: ProfileFor,
    ) {
        let path = self.slots[index].data.path.clone();
        let Some(mut input) = self.nmk_profile_input(index, change_id) else {
            match purpose {
                ProfileFor::Show(reply) => {
                    let _ = reply.send(Err("Unknown change".into()));
                }
                ProfileFor::Submit { .. } => {}
            }
            return;
        };
        if let ProfileFor::Submit { manager, .. } = &purpose {
            self.slots[index]
                .nmk
                .get_or_insert_default()
                .profiling
                .insert((manager.clone(), change_id.to_owned()));
        }
        let workspace = &self.slots[index].data;
        let sessions: Vec<_> = input
            .workers
            .iter()
            .filter_map(|worker| {
                let kind = self.nmk_agent_kind(workspace, &worker.id);
                workspace
                    .nmk
                    .session(&worker.id, kind)
                    .map(|session| (worker.id.clone(), kind, session.to_owned()))
            })
            .collect();
        let tx = self.app_event_tx.clone();
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            let started = Instant::now();
            let result = tokio::time::timeout(PROFILE_TIMEOUT, async {
                let usage = futures::future::join_all(sessions.into_iter().map(
                    |(worker, kind, session)| async move {
                        crate::nmk_usage::latest(kind, &session)
                            .await
                            .map(|usage| (worker, usage))
                    },
                ))
                .await;
                input.usage.extend(usage.into_iter().flatten());
                input.cases = crate::nmk_profile_facts::case_status(&input).await;
                let facts = crate::nmk_profile_facts::collect(&input).await;
                nmk_profile::assemble(&input, &facts)
            })
            .await
            .map_err(|_| format!("超过 {} 秒未算完", PROFILE_TIMEOUT.as_secs()));
            (tx)(RuntimeEvent::Profiled(
                path,
                change,
                purpose,
                started.elapsed(),
                result,
            ));
        });
    }

    /// 画像回来：提交消息带画像进 M 的信箱，或把画像回给 `show --workers`。
    /// Example: c84 -> "submit c84 development …\nK 画像（c84 …）"。
    pub(super) fn nmk_profiled(
        &mut self,
        path: &Path,
        change_id: &str,
        purpose: ProfileFor,
        took: Duration,
        result: ProfileDone,
    ) {
        nmk_journal::record(
            path,
            NmkEvent::Profile,
            json!({"change": change_id, "ms": took.as_millis() as u64,
                "rows": result.as_ref().map(|p| p.rows.len()).ok(),
                "error": result.as_ref().err()}),
        );
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            if let ProfileFor::Show(reply) = purpose {
                let _ = reply.send(Err("workspace closed before completion".into()));
            }
            return;
        };
        let rendered = match &result {
            Ok(profiles) => nmk_profile::render(profiles),
            Err(error) => {
                format!("K 画像不可用：{error}。可用 `gsdv nmk show --workers {change_id}` 重取。")
            }
        };
        match purpose {
            ProfileFor::Submit {
                manager,
                plan,
                text,
            } => {
                if let Some(view) = self.nmk_view_mut(path) {
                    view.profiling
                        .remove(&(manager.clone(), change_id.to_owned()));
                }
                self.nmk_notify(
                    index,
                    &manager,
                    None,
                    MailEntry::new(Some((change_id, plan)), format!("{text}\n{rendered}")),
                );
            }
            ProfileFor::Show(reply) => {
                let reply_value = result.map(|profiles| {
                    json!({"change_id": change_id, "text": rendered, "profile": profiles})
                });
                let _ = reply.send(reply_value);
            }
        }
    }

    /// `show --workers CHANGE`：只给该变更的 M，计入每轮 3 次 show；画像算好后才回复。
    /// Example: m1 show --workers c84 -> {"text":"K 画像（c84 …）", "profile":{…}}。
    pub(super) fn nmk_show_workers(
        &mut self,
        request: &Request,
        change_id: &str,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        match self.nmk_check_show_workers(request, change_id) {
            Ok(index) => self.nmk_profile_request(index, change_id, ProfileFor::Show(reply)),
            Err(error) => {
                let _ = reply.send(Err(error));
            }
        }
    }

    /// 校验 `show --workers` 的调用者，e.g. 别的 M 或 K 调用 -> 拒绝；第 4 次 show -> 拒绝。
    fn nmk_check_show_workers(
        &mut self,
        request: &Request,
        change_id: &str,
    ) -> Result<usize, String> {
        let actor = request.agent_id.as_str();
        let index = self.nmk_validate_caller(&request.workspace, actor, &request.token)?;
        if !self.nmk_node_exists(index, actor) {
            return Err("The calling agent is no longer registered in this workspace".into());
        }
        self.slots[index]
            .data
            .nmk
            .change_of_manager(actor, change_id)?;
        self.nmk_count_show(index, actor)?;
        Ok(index)
    }
}
