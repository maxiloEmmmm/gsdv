//! Delivery rounds of a change: a K's result becomes the change's one delivery, the delivery
//! becomes a review round, the round is accepted (and lands exactly the commit it was opened
//! for) or returned (a new plan). The verification and landing line writes `delivery`,
//! `reviews`, `verify`, `lanes` and `land_queue` only through these methods.
use super::{Delivery, Lane, LaneKey, Ledger, MergeStatus, Review, ReviewStatus, SpecSnapshot};
use crate::nmk_block::{BlockedAction, Blocks};
use crate::nmk_verify::NmkVerifyRun;

impl super::Change {
    /// The current plan: every returned round and every amendment opens a new one.
    /// Example: one returned review and one amendment -> 2; a fresh change -> 0.
    pub fn plan_round(&self) -> u64 {
        let returns = self
            .reviews
            .iter()
            .filter(|review| matches!(review.status, ReviewStatus::Returned { .. }))
            .count();
        (returns as u64).saturating_add(self.amendments.len() as u64)
    }

    /// The spec its K works from: the last snapshot taken. A returned round opens a plan without
    /// one of its own; only `declare`, `amend` or an answer takes a new one. Example: plan 0 at
    /// 3f2a, round 1 returned -> plan 1 still works from 3f2a.
    pub fn snapshot(&self) -> Option<&SpecSnapshot> {
        self.plan_specs.values().next_back()
    }

    /// The round waiting for its verdict, e.g. round 2 pending -> Some; accepted -> None.
    pub fn pending_review(&self) -> Option<&Review> {
        self.reviews
            .last()
            .filter(|review| review.status == ReviewStatus::Pending)
    }

    /// Whether its last round was accepted (landing or landed), e.g. accepted c4 -> true.
    pub fn accepted(&self) -> bool {
        self.reviews
            .last()
            .is_some_and(|review| review.status == ReviewStatus::Accepted)
    }

    /// Whether the accepted change waits for its M's word on what it was told of (see
    /// [`crate::nmk_verify::NmkVerified::shown`]). Example: main moved under accepted c4 -> true.
    pub fn judged(&self) -> bool {
        self.accepted()
            && self
                .current()
                .is_some_and(|delivery| delivery.verified.shown.is_some())
    }

    /// The delivery in play: recorded and neither replaced, returned, voided nor in conflict.
    /// Example: c4 in the trial worktree -> Some; after `return c4 1` -> None.
    pub fn current(&self) -> Option<&Delivery> {
        self.delivery.as_ref().filter(|delivery| {
            !matches!(
                delivery.merge,
                MergeStatus::Withdrawn | MergeStatus::Conflict { .. }
            )
        })
    }

    /// The delivery the accepted round lands: the one whose commit was accepted. Err says why
    /// there is none, and then nothing may land or be checked off. Example: round 2 accepted at
    /// 3f2a, delivery at 3f2a integrated -> it; no delivery at 3f2a -> Err.
    pub fn landing(&self) -> Result<&Delivery, String> {
        let round = self
            .reviews
            .last()
            .filter(|review| review.status == ReviewStatus::Accepted)
            .ok_or("no round of it is accepted")?;
        self.current()
            .filter(|delivery| delivery.head == round.head)
            .filter(|delivery| {
                matches!(
                    delivery.merge,
                    MergeStatus::Integrated { .. } | MergeStatus::Empty
                )
            })
            .ok_or_else(|| {
                format!(
                    "round {} accepted commit {}, but the ledger holds no such delivery",
                    round.round, round.head
                )
            })
    }

    /// Take everything it delivered out of play: its run of tests, its pending round
    /// (superseded) and its delivery. A newer `result`, an amendment and a cancel do this.
    /// Example: c4 round 1 pending -> round 1 superseded, delivery withdrawn, no run.
    pub(super) fn withdraw(&mut self) {
        self.verify = None;
        if let Some(review) = self.reviews.last_mut()
            && review.status == ReviewStatus::Pending
        {
            review.status = ReviewStatus::Superseded;
        }
        if self.current().is_some()
            && let Some(delivery) = &mut self.delivery
        {
            delivery.merge = MergeStatus::Withdrawn;
        }
    }
}

impl Ledger {
    /// The ledger record of a lane, e.g. (svc/a, main) -> head 1b42…; None before its first job.
    pub fn lane(&self, key: &LaneKey) -> Option<&Lane> {
        self.lanes.iter().find(|lane| &lane.key == key)
    }

    /// The ledger record of a lane, created empty on first use. Example: a first landing on
    /// (svc/a, release/3.2) -> a new lane with no head yet.
    pub fn lane_mut(&mut self, key: &LaneKey) -> &mut Lane {
        let at = match self.lanes.iter().position(|lane| &lane.key == key) {
            Some(at) => at,
            None => {
                self.lanes.push(Lane {
                    key: key.clone(),
                    head: String::new(),
                    trial: None,
                });
                self.lanes.len() - 1
            }
        };
        &mut self.lanes[at]
    }

    /// Whether an accepted change still waits to land, e.g. c4 in the land queue -> true.
    pub fn landing(&self, change: &str) -> bool {
        self.land_queue.iter().any(|id| id == change)
    }

    /// Refuse more work (`result`, `depend`, `block`) on an accepted or closed change, whose
    /// delivery is settled, and on one whose document is inactive. Example: c4 accepted and landing -> Err("c4 已验收，正在合入：
    /// …"); c4 developing -> Ok.
    pub fn refuse_settled(&self, change: &str) -> Result<(), String> {
        let record = self
            .changes
            .get(change)
            .ok_or_else(|| format!("no change {change}"))?;
        if let Some(cancel) = &record.cancelled {
            return Err(format!(
                "{change} was cancelled by {}: {}. It takes no more work",
                cancel.by, cancel.reason
            ));
        }
        if record.landed_at.is_none() {
            self.refuse_inactive(&record.node)?;
        }
        if !record.accepted() && !self.landing(change) && record.landed_at.is_none() {
            return Ok(());
        }
        let stage = if record.landed_at.is_some() {
            "并已合入"
        } else {
            "，正在合入"
        };
        Err(format!(
            "{change} 已验收{stage}：交付已定，不再改变。还有要改的，告诉 M（它会开新的变更）；否则结束本轮"
        ))
    }

    /// Record the run of tests of a new `result`: what the change delivered before is out of play
    /// from here on, also when this run fails. Example: c4 round 1 pending, a new result ->
    /// round 1 superseded, its gate queued.
    pub fn queue_gate(&mut self, change: &str, run: NmkVerifyRun) {
        if let Some(record) = self.changes.get_mut(change) {
            record.withdraw();
            record.verify = Some(run);
        }
    }

    /// Record a verified delivery; it takes the place of the one before, whose pending round is
    /// superseded. Example: ("c4", delivery at 9c1d) with round 1 pending at 3f2a -> round 1
    /// superseded, c4's delivery at 9c1d.
    pub fn record_delivery(&mut self, change: &str, delivery: Delivery) {
        if let Some(record) = self.changes.get_mut(change) {
            record.withdraw();
            record.delivery = Some(delivery);
        }
    }

    /// Open the next review round of a change for the commit its delivery is at. Refused while
    /// a round is pending or accepted, or the delivery is not in the trial worktree yet.
    /// Example: c4 delivered at 3f2a and integrated -> Ok(1) for 3f2a; again -> Err(pending).
    pub fn open_review(&mut self, change: &str, at: u64) -> Result<u64, String> {
        let record = self
            .changes
            .get_mut(change)
            .ok_or_else(|| format!("no change {change}"))?;
        let delivery = record
            .current()
            .filter(|delivery| {
                matches!(
                    delivery.merge,
                    MergeStatus::Integrated { .. } | MergeStatus::Empty
                )
            })
            .ok_or_else(|| format!("{change} has no delivery in the trial worktree"))?;
        let (summary, head) = (delivery.text.clone(), delivery.head.clone());
        let round = match record.reviews.last() {
            None => 1,
            Some(review) => match review.status {
                ReviewStatus::Pending => {
                    return Err(format!(
                        "{change} round {} is still waiting for its verdict",
                        review.round
                    ));
                }
                ReviewStatus::Accepted => return Err(format!("{change} was already accepted")),
                ReviewStatus::Returned { .. } | ReviewStatus::Superseded => review.round + 1,
            },
        };
        record.reviews.push(Review {
            round,
            summary,
            head,
            status: ReviewStatus::Pending,
            at,
            manager_review: None,
        });
        Ok(round)
    }

    /// The M is told of `tree`, the candidate its change would land as now: until it says go, this
    /// is not yet what may land. Example: main got src/b.rs since c4's tests -> shown.
    pub fn show_candidate(&mut self, change: &str, tree: &str) {
        if let Some(record) = self.changes.get_mut(change)
            && let Some(delivery) = &mut record.delivery
        {
            delivery.verified.shown = Some(tree.to_owned());
        }
    }

    /// Why round `round` takes no verdict, None when it waits for one: only the last round,
    /// still pending, does. Example: round 1 superseded, round 2 pending -> Some("c4 第 1 轮已
    /// 作废…；现在等裁决的是第 2 轮（提交 9c1d…）").
    pub fn refuse_verdict(&self, change: &str, round: u64) -> Option<String> {
        let Some(record) = self.changes.get(change) else {
            return Some(format!("no change {change}"));
        };
        let pending = record.pending_review();
        if pending.is_some_and(|review| review.round == round) {
            return None;
        }
        let was = match record.reviews.iter().find(|review| review.round == round) {
            None => format!("{change} 没有第 {round} 轮"),
            Some(review) => {
                let end = match review.status {
                    ReviewStatus::Superseded => "已作废（K 又交付了，或需求变了）",
                    ReviewStatus::Accepted => "已验收",
                    ReviewStatus::Returned { .. } => "已退回",
                    ReviewStatus::Pending => "不是最后一轮",
                };
                format!("{change} 第 {round} 轮{end}")
            }
        };
        let now = pending.map_or_else(
            || "现在没有等裁决的轮次".to_owned(),
            |review| {
                format!(
                    "现在等裁决的是第 {} 轮（提交 {}）",
                    review.round,
                    review.short_head()
                )
            },
        );
        Some(format!("{was}；{now}"))
    }

    /// Decide pending round `round`: accept it (`feedback` None; holds of its work end) or
    /// return it with feedback. Example: ("c4", 1, None) -> accepted; ("c4", 1, Some("缺表头"))
    /// -> returned, plan + 1; a round no longer pending -> Err.
    pub fn decide_review(
        &mut self,
        change: &str,
        round: u64,
        feedback: Option<&str>,
    ) -> Result<(), String> {
        if let Some(refusal) = self.refuse_verdict(change, round) {
            return Err(refusal);
        }
        match feedback {
            Some(feedback) if feedback.trim().is_empty() => {
                return Err("a return needs feedback".into());
            }
            Some(feedback) => {
                self.return_round(change, feedback, MergeStatus::Withdrawn);
            }
            None => {
                if let Some(record) = self.changes.get_mut(change)
                    && let Some(review) = record.reviews.last_mut()
                {
                    review.status = ReviewStatus::Accepted;
                    record.blocks.release(&BlockedAction::Work);
                }
            }
        }
        Ok(())
    }

    /// Turn the open round (pending, or accepted and not landed) into a return: a new plan
    /// begins, the delivery is out of play as `merge` says, the landing, its hold and its run
    /// go. None when no round is open; the delivery is out of play all the same.
    /// Example: c4 round 2 accepted, its squash conflicts -> Some(2), returned with `feedback`.
    pub fn return_round(
        &mut self,
        change: &str,
        feedback: &str,
        merge: MergeStatus,
    ) -> Option<u64> {
        self.land_queue.retain(|id| id != change);
        let record = self.changes.get_mut(change)?;
        record.blocks.release(&BlockedAction::Land);
        record.verify = None;
        if let Some(delivery) = &mut record.delivery {
            delivery.merge = merge;
        }
        let review = record.reviews.last_mut()?;
        match review.status {
            // Its tests passed since they last failed.
            ReviewStatus::Pending => record.verify_failures.clear(),
            ReviewStatus::Accepted => {}
            ReviewStatus::Returned { .. } | ReviewStatus::Superseded => return None,
        }
        review.status = ReviewStatus::Returned {
            feedback: feedback.to_owned(),
        };
        Some(review.round)
    }
}
