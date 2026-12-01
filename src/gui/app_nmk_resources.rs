//! Exclusive resource queues filled by `dispatch --needs` and drained by `release`.
//!
//! The desktop queue does not grant while the screen is locked: gsdv first tries to
//! wake the display (the lock needs no password) and only freezes if that fails.

use super::*;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{NmkResourceAssignment, NmkState};
use serde_json::{Value, json};

/// Check that a waiting entry still corresponds to executable work, e.g. skip an amended plan.
fn current_reservation(state: &NmkState, entry: &NmkResourceAssignment) -> bool {
    state.changes.get(&entry.change_id).is_some_and(|change| {
        change.plan_round() == entry.plan
            && change.worker_has_open_assignment(&entry.worker)
            && state.blocking_change(change, &entry.worker).is_none()
    })
}

impl GsdvGuiApp {
    /// Queue a freshly dispatched K, e.g. desktop for c1/K2 behind the current holder.
    pub(in crate::gui::app) fn reserve_nmk_resource(
        &mut self,
        index: usize,
        resource: &str,
        change_id: &str,
        worker: &str,
    ) -> Result<Value, String> {
        let resource = resource.trim();
        if resource.is_empty() || resource.contains(['\n', '\r']) {
            return Err("--needs takes a nonempty single-line resource name".into());
        }
        let state = &mut self.workspaces[index].nmk;
        let plan = state
            .changes
            .get(change_id)
            .ok_or("Unknown change")?
            .plan_round();
        let queue = state.resources.entry(resource.to_owned()).or_default();
        let position = match queue.iter().position(|item| {
            item.change_id == change_id && item.plan == plan && item.worker == worker
        }) {
            Some(position) => position,
            None => {
                queue.push_back(NmkResourceAssignment {
                    id: format!("{:032x}", rand::random::<u128>()),
                    change_id: change_id.to_owned(),
                    worker: worker.to_owned(),
                    plan,
                });
                queue.len() - 1
            }
        };
        self.mark_workspace_store_dirty();
        self.nmk_publish_tick_watch();
        if position == 0 {
            self.nmk_grant_front(index, resource);
        }
        Ok(json!({"resource":resource,"position":position,"granted":position == 0}))
    }

    /// Hand off a resource, e.g. K2 releases desktop -> the next current K gets the grant.
    pub(super) fn release_nmk_resource(
        &mut self,
        index: usize,
        actor: &str,
        resource: &str,
        holder: Option<&str>,
    ) -> Reply {
        let resource = resource.trim();
        let state = &mut self.workspaces[index].nmk;
        let front = state
            .resources
            .get(resource)
            .and_then(|queue| queue.front())
            .ok_or("Resource has no holder")?;
        let allowed = match holder {
            // M frees a crashed holder after checking its windows and data are closed.
            Some(holder) => {
                front.worker == holder
                    && state
                        .workers
                        .get(holder)
                        .is_some_and(|worker| worker.manager == actor)
            }
            None => front.worker == actor,
        };
        if !allowed {
            return Err("Only the current holder (or its M with --holder) may release".into());
        }
        // Keep a running holder until explicit release even if the plan changed. A newer
        // plan can invalidate a waiting request, but it cannot undo an open window or DB handle.
        let mut queue = state.resources.remove(resource).unwrap();
        queue.pop_front();
        queue.retain(|entry| current_reservation(state, entry));
        let next = queue.front().map(|entry| entry.worker.clone());
        if !queue.is_empty() {
            state.resources.insert(resource.to_owned(), queue);
        }
        self.mark_workspace_store_dirty();
        self.nmk_publish_tick_watch();
        if next.is_some() {
            self.nmk_grant_front(index, resource);
        }
        Ok(json!({"resource":resource,"released":true,"next":next}))
    }

    /// Drop queue entries of an accepted change, e.g. c3 accepted -> its waiting desktop slot goes.
    pub(in crate::gui::app) fn nmk_release_change_resources(
        &mut self,
        index: usize,
        change_id: &str,
    ) {
        let state = &mut self.workspaces[index].nmk;
        let mut regrant = Vec::new();
        state.resources.retain(|name, queue| {
            let holder_left = queue.front().is_some_and(|e| e.change_id == change_id);
            queue.retain(|entry| entry.change_id != change_id);
            if holder_left && !queue.is_empty() {
                regrant.push(name.clone());
            }
            !queue.is_empty()
        });
        for name in regrant {
            self.nmk_grant_front(index, &name);
        }
        self.mark_workspace_store_dirty();
        self.nmk_publish_tick_watch();
    }

    /// Notify the queue front, unless the desktop is locked. Example: unlocked -> k2 gets a grant.
    pub(in crate::gui::app) fn nmk_grant_front(&mut self, index: usize, resource: &str) {
        let path = self.workspaces[index].path.clone();
        if resource == "desktop" && self.nmk_screen_locked == Some(true) {
            // Recoverable: wake the display; the next unlocked tick grants. Freeze until then.
            self.nmk_views.entry(path).or_default().desktop_frozen = true;
            self.background_runtime
                .spawn(crate::gui::nmk_guard::wake_display());
            return;
        }
        let state = &self.workspaces[index].nmk;
        let Some(entry) = state
            .resources
            .get(resource)
            .and_then(|q| q.front())
            .cloned()
        else {
            return;
        };
        let view = self.nmk_views.entry(path).or_default();
        view.desktop_frozen = false;
        let mut limit = String::new();
        if resource == "desktop" {
            // Display sleep marks the session locked; wake it before the K touches the screen.
            self.background_runtime
                .spawn(crate::gui::nmk_guard::wake_display());
            if view
                .desktop_lease
                .as_ref()
                .is_none_or(|lease| lease.0 != entry.id)
            {
                view.desktop_lease = Some((entry.id.clone(), Instant::now(), false));
            }
            limit = format!(
                " The lease lasts {} min while others wait; release between steps.",
                lease_limit().as_secs() / 60
            );
        }
        self.nmk_notify(
            index,
            &entry.worker,
            None,
            MailEntry::new(
                Some((&entry.change_id, entry.plan)),
                format!("resource {resource} granted for {} plan {} (grant {})\nUse it now.{limit} When the windows and data you opened are closed, run `gsdv nmk release {resource}`.", entry.change_id, entry.plan, entry.id),
            ),
        );
    }

    /// Enforce the desktop time slice, e.g. k2 held it 10 min with k3 waiting -> warn, then
    /// after the grace period move k2 behind k3 and grant k3.
    pub(in crate::gui::app) fn nmk_check_desktop_lease(&mut self, index: usize) {
        let path = self.workspaces[index].path.clone();
        let Some(view) = self.nmk_views.get_mut(&path) else {
            return;
        };
        let Some((grant, since, warned)) = view.desktop_lease.clone() else {
            return;
        };
        let state = &mut self.workspaces[index].nmk;
        let Some(queue) = state.resources.get_mut("desktop") else {
            view.desktop_lease = None;
            return;
        };
        if queue.front().is_none_or(|front| front.id != grant) {
            view.desktop_lease = None;
            return;
        }
        let waiting = queue.len() > 1;
        if !waiting {
            return;
        }
        let holder = queue.front().cloned().unwrap();
        if !warned && since.elapsed() >= lease_limit() {
            view.desktop_lease = Some((grant, Instant::now(), true));
            self.nmk_notify(
                index,
                &holder.worker,
                None,
                MailEntry::new(
                    Some((&holder.change_id, holder.plan)),
                    format!("desktop lease over (grant {}). Others are waiting: finish the current step, close what you opened and run `gsdv nmk release desktop` within {} s, or gsdv moves you behind the others.", holder.id, lease_grace().as_secs()),
                ),
            );
        } else if warned && since.elapsed() >= lease_grace() {
            // Rotate: the holder keeps its claim at the back of the queue.
            let mut queue = state.resources.remove("desktop").unwrap_or_default();
            queue.pop_front();
            queue.retain(|entry| current_reservation(state, entry));
            if current_reservation(state, &holder) {
                let mut requeued = holder.clone();
                requeued.id = format!("{:032x}", rand::random::<u128>());
                queue.push_back(requeued);
            }
            if !queue.is_empty() {
                state.resources.insert("desktop".into(), queue);
            }
            view.desktop_lease = None;
            self.mark_workspace_store_dirty();
            self.nmk_notify(
                index,
                &holder.worker,
                None,
                MailEntry::new(
                    Some((&holder.change_id, holder.plan)),
                    format!("desktop lease revoked (grant {}). Stop using the desktop now; gsdv queued you again and will grant it back.", holder.id),
                ),
            );
            self.nmk_grant_front(index, "desktop");
        }
    }
}

/// Desktop time slice while others wait, e.g. `GSDV_NMK_DESKTOP_LEASE_SECS=600` (default 10 min).
fn lease_limit() -> std::time::Duration {
    env_secs("GSDV_NMK_DESKTOP_LEASE_SECS", 600)
}

/// Time a warned holder gets to release, e.g. default 120 s.
fn lease_grace() -> std::time::Duration {
    env_secs("GSDV_NMK_DESKTOP_GRACE_SECS", 120)
}

/// Read a seconds value from the environment, e.g. ("X", 60) with X unset -> 60 s.
fn env_secs(name: &str, default: u64) -> std::time::Duration {
    std::time::Duration::from_secs(
        std::env::var(name)
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(default),
    )
}
