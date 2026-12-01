//! Exclusive resource scheduling for work dispatched through NMK.

use super::*;
use crate::gui::nmk_model::{NmkResourceAssignment, NmkState};

/// Check that a waiting entry still corresponds to executable work, e.g. skip an amended plan.
fn current_reservation(state: &NmkState, entry: &NmkResourceAssignment) -> bool {
    state.changes.get(&entry.change_id).is_some_and(|change| {
        change.plan_round() == entry.plan
            && change.worker_has_open_assignment(&entry.worker)
            && state.blocking_change(change, &entry.worker).is_none()
    })
}

impl GsdvGuiApp {
    /// Schedule one assigned worker, e.g. reserve desktop for c1/K2 after the current holder.
    pub(super) fn reserve_nmk_resource(
        &mut self,
        index: usize,
        actor: &str,
        resource: &str,
        change_id: &str,
        worker: &str,
    ) -> Reply {
        let resource = resource.trim();
        if resource.is_empty() || resource.contains(['\n', '\r']) {
            return Err("A resource needs a nonempty single-line name".into());
        }
        let state = &mut self.workspaces[index].nmk;
        let change = state.changes.get(change_id).ok_or("Unknown change")?;
        if change.manager != actor || state.workers.get(worker).is_none_or(|k| k.manager != actor) {
            return Err("Only the assigned worker's manager may reserve a resource".into());
        }
        let mut entry = NmkResourceAssignment {
            id: format!("{:032x}", rand::random::<u128>()),
            change_id: change_id.to_owned(),
            worker: worker.to_owned(),
            plan: change.plan_round(),
        };
        if !current_reservation(state, &entry) {
            return Err("This worker needs a current, unblocked assignment".into());
        }
        let queue = state.resources.entry(resource.to_owned()).or_default();
        let position = if let Some(position) = queue.iter().position(|item| {
            item.change_id == entry.change_id
                && item.plan == entry.plan
                && item.worker == entry.worker
        }) {
            entry.id.clone_from(&queue[position].id);
            position
        } else {
            let position = queue.len();
            queue.push_back(entry.clone());
            self.mark_workspace_store_dirty();
            position
        };
        if position == 0 {
            return Ok(self.notify_nmk_resource_grant(index, resource, &entry));
        }
        Ok(json!({"resource":resource, "granted":false, "position":position, "assignment":entry}))
    }

    /// Advance the queue after an explicit handoff, e.g. releasing desktop wakes the next valid K.
    pub(super) fn release_nmk_resource(
        &mut self,
        index: usize,
        actor: &str,
        resource: &str,
        grant: &str,
    ) -> Reply {
        let resource = resource.trim();
        let state = &mut self.workspaces[index].nmk;
        let holder = state
            .resources
            .get(resource)
            .and_then(|queue| queue.front())
            .ok_or("Resource has no holder")?;
        let owns_holder = state
            .workers
            .get(&holder.worker)
            .is_some_and(|worker| worker.manager == actor);
        if holder.id != grant || !(holder.worker == actor || owns_holder) {
            return Err("Release must match the resource holder and grant".into());
        }

        // Keep a running holder until explicit release even if the plan changed. A newer
        // plan can invalidate a waiting request, but it cannot undo an open window or DB handle.
        let mut queue = state.resources.remove(resource).unwrap();
        queue.pop_front();
        queue.retain(|entry| current_reservation(state, entry));
        let next = queue.front().cloned();
        if !queue.is_empty() {
            state.resources.insert(resource.to_owned(), queue);
        }
        self.mark_workspace_store_dirty();

        if let Some(entry) = next {
            let mut response = self.notify_nmk_resource_grant(index, resource, &entry);
            response["released"] = json!(true);
            Ok(response)
        } else {
            Ok(json!({"resource":resource, "released":true, "granted":false}))
        }
    }

    /// Notify a holder, e.g. K2 can resume work when desktop becomes available.
    fn notify_nmk_resource_grant(
        &mut self,
        index: usize,
        resource: &str,
        entry: &NmkResourceAssignment,
    ) -> Value {
        let message = format!(
            "[NMK resource {resource} granted for {}; plan={}; grant={}]\nVerify this grant in the registry before using the resource. After closing what your work opened, call release-resource with the resource name and grant ID.",
            entry.change_id, entry.plan, entry.id
        );
        let delivery = self.nmk_deliver(index, &entry.worker, &message);
        // The grant is durable. If delivery fails, the manager can repeat the same reservation
        // to notify its holder without changing the queue order or granting it twice.
        json!({"resource":resource, "granted":true, "assignment":entry, "delivered":delivery.is_ok(), "delivery_error":delivery.err()})
    }
}
