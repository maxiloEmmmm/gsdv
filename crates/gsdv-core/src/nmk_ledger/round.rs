//! Delivery rounds of a change: a K's result becomes a delivery, the deliveries of the current
//! plan become a review round, the round is accepted (and lands) or returned (a new plan). The
//! verification and landing line writes `results`, `deliveries`, `merges`, `reviews`, `verify`,
//! `lanes` and `land_queue` only through these methods.
use super::{Delivery, Lane, LaneKey, Ledger, MergeStatus, Review, ReviewStatus};
use crate::nmk_block::{BlockedAction, Blocks};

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

    /// The round waiting for its verdict, e.g. round 2 pending -> Some; accepted -> None.
    pub fn pending_review(&self) -> Option<&Review> {
        self.reviews
            .last()
            .filter(|review| review.status == ReviewStatus::Pending)
    }

    /// Whether its last round was accepted (landing or landed), e.g. auto-accepted c4 -> true.
    pub fn accepted(&self) -> bool {
        self.reviews
            .last()
            .is_some_and(|review| review.status == ReviewStatus::Accepted)
    }

    /// The K whose deliveries answer the current plan, e.g. ["k13"]; empty before any delivery.
    pub fn round_ks(&self) -> Vec<&str> {
        let plan = self.plan_round();
        self.deliveries
            .iter()
            .filter(|(_, delivery)| delivery.plan == plan)
            .map(|(k, _)| k.as_str())
            .collect()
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

    /// Refuse a `result` on an accepted or closed change: its delivery is settled.
    /// Example: c4 auto-accepted and landing -> Err("c4 已验收，正在合入：…"); c4 developing -> Ok.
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
        if !record.accepted() && !self.landing(change) && record.landed_at.is_none() {
            return Ok(());
        }
        let stage = if record.landed_at.is_some() {
            "并已合入"
        } else {
            "，正在合入"
        };
        Err(format!(
            "{change} 已验收{stage}：交付已定，result 不再改变它。还有要改的，告诉 M（它会开新的变更）；否则结束本轮"
        ))
    }

    /// Record K `k`'s delivery of the current plan: its result text, its branch head and how it
    /// merges (Empty when it changes nothing, else Queued for the trial worktree).
    /// Example: ("c4", "k13", "done", delivery at 3f2a, false) -> results/deliveries/merges of k13.
    pub fn record_delivery(
        &mut self,
        change: &str,
        k: &str,
        text: &str,
        delivery: Delivery,
        empty: bool,
    ) {
        let Some(record) = self.changes.get_mut(change) else {
            return;
        };
        record.results.insert(k.to_owned(), text.to_owned());
        record.deliveries.insert(k.to_owned(), delivery);
        let status = if empty {
            MergeStatus::Empty
        } else {
            MergeStatus::Queued
        };
        record.merges.insert(k.to_owned(), status);
    }

    /// Open the next review round of a change from the deliveries of its current plan.
    /// Refused while a round is pending or accepted, or a delivery is not in the trial worktree
    /// yet. Example: c4 with k13's delivery integrated -> Ok(1); again -> Err(pending).
    pub fn open_review(&mut self, change: &str, summary: &str, at: u64) -> Result<u64, String> {
        if summary.trim().is_empty() {
            return Err("a nonempty summary is required".into());
        }
        let record = self
            .changes
            .get_mut(change)
            .ok_or_else(|| format!("no change {change}"))?;
        if let Some(cancel) = &record.cancelled {
            return Err(format!("{change} was cancelled: {}", cancel.reason));
        }
        let plan = record.plan_round();
        if let Some((k, _)) = record.merges.iter().find(|(k, status)| {
            record
                .deliveries
                .get(*k)
                .is_some_and(|delivery| delivery.plan == plan)
                && matches!(status, MergeStatus::Queued | MergeStatus::Waiting { .. })
        }) {
            return Err(format!(
                "the delivery of {k} is not in the trial worktree yet; gsdv opens the round when it is"
            ));
        }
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
        let results = record
            .results
            .iter()
            .filter(|(k, _)| {
                record
                    .deliveries
                    .get(*k)
                    .is_some_and(|delivery| delivery.plan == plan)
            })
            .map(|(k, text)| (k.clone(), text.clone()))
            .collect();
        record.reviews.push(Review {
            round,
            summary: summary.to_owned(),
            results,
            status: ReviewStatus::Pending,
            at,
            manager_review: None,
        });
        Ok(round)
    }

    /// Decide pending round `round`: accept it (`feedback` None) or return it with feedback.
    /// Example: ("c4", 1, None) -> accepted; ("c4", 1, Some("缺表头")) -> returned, plan + 1;
    /// a round no longer pending -> Err.
    pub fn decide_review(
        &mut self,
        change: &str,
        round: u64,
        feedback: Option<&str>,
    ) -> Result<(), String> {
        let record = self
            .changes
            .get_mut(change)
            .ok_or_else(|| format!("no change {change}"))?;
        let review = record
            .reviews
            .last_mut()
            .ok_or_else(|| format!("{change} has no delivery round"))?;
        if review.round != round || review.status != ReviewStatus::Pending {
            return Err(format!("{change} round {round} is no longer pending"));
        }
        review.status = match feedback {
            Some(feedback) if feedback.trim().is_empty() => {
                return Err("a return needs feedback".into());
            }
            Some(feedback) => ReviewStatus::Returned {
                feedback: feedback.to_owned(),
            },
            None => ReviewStatus::Accepted,
        };
        Ok(())
    }

    /// Turn an accepted round that could not land into a return; its landing hold and run go.
    /// Example: c4 round 2 accepted, squash conflicts -> Some(2), returned with `feedback`.
    pub fn fail_landing(&mut self, change: &str, feedback: &str) -> Option<u64> {
        self.land_queue.retain(|id| id != change);
        let record = self.changes.get_mut(change)?;
        record.blocks.release(&BlockedAction::Land);
        record.verify = None;
        let review = record.reviews.last_mut()?;
        if review.status != ReviewStatus::Accepted {
            return None;
        }
        review.status = ReviewStatus::Returned {
            feedback: feedback.to_owned(),
        };
        let round = review.round;
        let ks: Vec<String> = review.results.keys().cloned().collect();
        for k in ks {
            if let Some(delivery) = record.deliveries.get_mut(&k) {
                delivery.conflict = true;
            }
        }
        Some(round)
    }

    /// Withdraw a pending round whose delivery stopped merging, e.g. c4 round 1 -> Some(1),
    /// returned with `feedback`; None when no round is pending.
    pub fn withdraw_review(&mut self, change: &str, feedback: &str) -> Option<u64> {
        let record = self.changes.get_mut(change)?;
        let review = record.reviews.last_mut()?;
        if review.status != ReviewStatus::Pending {
            return None;
        }
        review.status = ReviewStatus::Returned {
            feedback: feedback.to_owned(),
        };
        let round = review.round;
        let ks: Vec<String> = review.results.keys().cloned().collect();
        record.verify_failures.clear();
        for k in ks {
            if let Some(delivery) = record.deliveries.get_mut(&k) {
                delivery.conflict = true;
            }
        }
        Some(round)
    }

    /// A delivery stopped merging before any round took it: its result is cleared and it is
    /// marked in conflict, so its K resolves and delivers again.
    /// Example: ("c4", "k13", "conflicts in src/a.rs") -> k13's result gone, merge Conflict.
    pub fn reopen_conflict(&mut self, change: &str, k: &str, detail: &str) {
        let Some(record) = self.changes.get_mut(change) else {
            return;
        };
        record.results.remove(k);
        record.merges.insert(
            k.to_owned(),
            MergeStatus::Conflict {
                detail: detail.to_owned(),
            },
        );
        if let Some(delivery) = record.deliveries.get_mut(k) {
            delivery.conflict = true;
        }
    }

    /// The change moved from K `from` to K `to` (a new declaration): what `from` delivered on
    /// it goes with it, and a gate of `from` no longer counts.
    /// Example: ("c34", "k13", "k14") -> results / deliveries / merges / holds keyed k14.
    pub fn reassign_k(&mut self, change: &str, from: &str, to: &str) {
        let Some(record) = self.changes.get_mut(change) else {
            return;
        };
        if let Some(text) = record.results.remove(from) {
            record.results.insert(to.to_owned(), text);
        }
        if let Some(delivery) = record.deliveries.remove(from) {
            record.deliveries.insert(to.to_owned(), delivery);
        }
        if let Some(status) = record.merges.remove(from) {
            record.merges.insert(to.to_owned(), status);
        }
        for block in &mut record.blocks {
            if block.action
                == (BlockedAction::Work {
                    agent: from.to_owned(),
                })
            {
                block.action = BlockedAction::Work {
                    agent: to.to_owned(),
                };
            }
        }
        if record.verify.as_ref().is_some_and(|run| run.worker == from) {
            record.verify = None;
        }
    }
}
