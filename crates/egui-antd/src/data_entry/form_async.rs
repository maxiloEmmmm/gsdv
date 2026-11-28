use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};

use egui::{Key, Ui};

use crate::InputStatus;

use super::super::form::{
    FormAction, FormFeedback, FormItemOptions, FormLayoutOptions, FormPresentation, form_actions,
    form_input_item_with_messages, form_with_layout,
};
use super::{ControlledForm, FormEvent, FormIssue, FormState, FormTrigger};

/// Determines when the asynchronous rules for a field finish.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormValidationMode {
    /// Dispatch all rules together and report all results in rule order.
    #[default]
    All,
    /// Dispatch rules in order and stop after the first blocking error.
    First,
    /// Dispatch all rules together and stop on the first blocking completion.
    FirstParallel,
}

/// Asynchronous rules registered for a field in a controlled form.
#[derive(Clone, Copy, Debug)]
pub struct AsyncFormField<'a> {
    /// The matching `FormField::name`.
    pub name: &'a str,
    /// Delay after an edit or blur. Submitting bypasses this delay.
    pub debounce: Duration,
    /// Number of zero-based rules implemented by the caller for this field.
    pub rule_count: usize,
    /// Dispatch and short-circuit behavior of these rules.
    pub mode: FormValidationMode,
}

/// One due rule to run through the application's asynchronous facilities.
pub struct FormValidationRequest<Values> {
    /// Field whose rules are being evaluated.
    pub field: String,
    /// Zero-based index of the rule within the field.
    pub rule: usize,
    /// The form values at the time validation was scheduled.
    pub values: Arc<Values>,
    /// Identifies an individual dispatched rule, even across a reset.
    request: u64,
    /// Distinguishes requests from different form states.
    scope: Arc<()>,
}

/// Result of processing a frame of a controlled async form.
pub struct AsyncFormOutput<Values> {
    /// Latest edit, reset or outcome of a finished submit.
    pub event: Option<FormEvent>,
    /// New asynchronous work ready for the caller to dispatch.
    pub requests: Vec<FormValidationRequest<Values>>,
    /// A previous submit was superseded by an edit or a newer submit.
    pub out_of_date: bool,
}

/// Caller-owned values and async lifecycle for one form.
pub struct AsyncFormState<Values> {
    /// Current controlled values, baseline, and strongest issue for each field.
    pub form: FormState<Values>,
    /// In-flight and debounced field batches.
    pending: BTreeMap<String, ValidationBatch<Values>>,
    /// Completed issues in rule order, including supplemental warnings.
    messages: BTreeMap<String, Vec<FormIssue>>,
    /// Visible string values from the previous frame.
    visible_values: BTreeMap<String, String>,
    /// ID for the next dispatched rule.
    next_request: u64,
    /// Identity shared only by this form and the requests it issues.
    request_scope: Arc<()>,
    /// Whether the current form revision is being submitted.
    submitting: bool,
}

/// A snapshot and results for one field validation.
struct ValidationBatch<Values> {
    /// Instant after which the rules may be dispatched, in egui's frame clock.
    due: f64,
    /// Application values shared by requests in this batch.
    values: Arc<Values>,
    /// Per-rule lifecycle, indexed in order of definition.
    rules: Vec<RuleResult>,
    /// Synchronous feedback from the same snapshot.
    issues: Vec<FormIssue>,
    /// Rule dispatch and short-circuit behavior.
    mode: FormValidationMode,
}

/// A rule's lifecycle within a field batch.
enum RuleResult {
    /// This rule is eligible for a request at the next dispatch.
    Waiting,
    /// This rule was sent and is awaiting this request ID.
    Pending(u64),
    /// The rule resolved, with an optional message.
    Done(Option<FormIssue>),
}

impl<Values: Clone> AsyncFormState<Values> {
    /// Start a form with no pending requests. Example: `AsyncFormState::new(Profile::default())`.
    pub fn new(initial: Values) -> Self {
        Self {
            form: FormState::new(initial),
            pending: BTreeMap::new(),
            messages: BTreeMap::new(),
            visible_values: BTreeMap::new(),
            next_request: 0,
            request_scope: Arc::new(()),
            submitting: false,
        }
    }

    /// Restore the initial values and invalidate every request. Late completions return false.
    pub fn reset(&mut self) {
        self.form.reset();
        self.pending.clear();
        self.messages.clear();
        self.visible_values.clear();
        self.submitting = false;
    }

    /// Read every message currently visible for a field. Example: an error followed by a warning.
    pub fn messages(&self, field: &str) -> &[FormIssue] {
        self.messages.get(field).map_or(&[], Vec::as_slice)
    }

    /// Check whether a field is waiting for its debounce or rule results.
    pub fn is_validating(&self, field: &str) -> bool {
        self.pending.contains_key(field)
    }

    /// Deliver a rule result and wake the UI. A superseded or duplicate request returns false.
    pub fn complete(
        &mut self,
        ctx: &egui::Context,
        request: FormValidationRequest<Values>,
        issue: Option<FormIssue>,
    ) -> bool {
        if !Arc::ptr_eq(&self.request_scope, &request.scope) {
            return false;
        }
        let Some(batch) = self.pending.get_mut(&request.field) else {
            return false;
        };
        let Some(rule) = batch.rules.get_mut(request.rule) else {
            return false;
        };
        if !matches!(rule, RuleResult::Pending(id) if *id == request.request) {
            return false;
        }
        let blocking = issue
            .as_ref()
            .is_some_and(|issue| issue.status == InputStatus::Error);
        *rule = RuleResult::Done(issue);
        let finished = (blocking && batch.mode != FormValidationMode::All)
            || batch
                .rules
                .iter()
                .all(|rule| matches!(rule, RuleResult::Done(_)));
        if finished && let Some(batch) = self.pending.remove(&request.field) {
            let mut issues = batch.issues;
            issues.extend(batch.rules.into_iter().filter_map(|rule| match rule {
                RuleResult::Done(issue) => issue,
                _ => None,
            }));
            self.store_messages(&request.field, issues);
        }
        ctx.request_repaint();
        true
    }

    /// Store all ordered messages and project the strongest onto the synchronous FormState API.
    fn store_messages(&mut self, field: &str, issues: Vec<FormIssue>) {
        let strongest = [
            InputStatus::Error,
            InputStatus::Warning,
            InputStatus::Normal,
        ]
        .into_iter()
        .find_map(|status| issues.iter().find(|issue| issue.status == status));
        if let Some(issue) = strongest {
            self.form.issues.insert(field.to_owned(), issue.clone());
            self.messages.insert(field.to_owned(), issues);
        } else {
            self.form.issues.remove(field);
            self.messages.remove(field);
        }
    }

    /// Clear feedback and give the latest value a new validation batch.
    fn schedule(
        &mut self,
        field: &super::FormField<'_, Values>,
        settings: Option<&AsyncFormField<'_>>,
        due: f64,
        values: &Arc<Values>,
    ) {
        self.pending.remove(field.name);
        let mut issues = Vec::new();
        for issue in field.rules.iter().filter_map(|rule| rule(values)) {
            let blocking = issue.status == InputStatus::Error;
            issues.push(issue);
            if blocking && settings.is_some_and(|config| config.mode != FormValidationMode::All) {
                self.store_messages(field.name, issues);
                return;
            }
        }
        if let Some(settings) = settings.filter(|settings| settings.rule_count > 0) {
            self.store_messages(field.name, Vec::new());
            self.pending.insert(
                field.name.to_owned(),
                ValidationBatch {
                    due,
                    values: values.clone(),
                    rules: (0..settings.rule_count)
                        .map(|_| RuleResult::Waiting)
                        .collect(),
                    issues,
                    mode: settings.mode,
                },
            );
        } else {
            self.store_messages(field.name, issues);
        }
    }

    /// Collect eligible requests and arrange a single wake for the next debounce deadline.
    fn dispatch(&mut self, ui: &Ui, now: f64) -> Vec<FormValidationRequest<Values>> {
        let mut requests = Vec::new();
        let mut next_due = f64::INFINITY;
        for (field, batch) in &mut self.pending {
            if batch.due > now {
                next_due = next_due.min(batch.due);
                continue;
            }
            let sequential = batch.mode == FormValidationMode::First;
            if sequential
                && batch
                    .rules
                    .iter()
                    .any(|rule| matches!(rule, RuleResult::Pending(_)))
            {
                continue;
            }
            for (index, rule) in batch.rules.iter_mut().enumerate() {
                if matches!(rule, RuleResult::Waiting) {
                    self.next_request = self
                        .next_request
                        .checked_add(1)
                        .expect("form request IDs exhausted");
                    *rule = RuleResult::Pending(self.next_request);
                    requests.push(FormValidationRequest {
                        field: field.clone(),
                        rule: index,
                        values: batch.values.clone(),
                        request: self.next_request,
                        scope: self.request_scope.clone(),
                    });
                    if sequential {
                        break;
                    }
                }
            }
        }
        if next_due.is_finite() {
            ui.ctx().request_repaint_after_secs((next_due - now) as f32);
        }
        requests
    }
}

impl<Values: Clone> ControlledForm<'_, Values> {
    /// Render asynchronous fields and return work to dispatch. Example: submit waits for each field's results.
    pub fn show_async(
        &self,
        ui: &mut Ui,
        state: &mut AsyncFormState<Values>,
        settings: &[AsyncFormField<'_>],
        layout: FormLayoutOptions,
    ) -> AsyncFormOutput<Values> {
        self.show_async_with_actions(ui, state, settings, layout, form_actions)
    }

    /// Render asynchronous fields with custom footer actions. Example: omit the footer for
    /// an edit-only form that validates on change or blur.
    pub fn show_async_with_actions(
        &self,
        ui: &mut Ui,
        state: &mut AsyncFormState<Values>,
        settings: &[AsyncFormField<'_>],
        layout: FormLayoutOptions,
        actions: impl FnOnce(&mut Ui, bool) -> Option<FormAction>,
    ) -> AsyncFormOutput<Values> {
        self.show_async_reporting(ui, state, settings, layout, |_, _| {}, actions)
    }

    /// Report the edited field names and values to a provider as the async form is drawn.
    pub(super) fn show_async_reporting(
        &self,
        ui: &mut Ui,
        state: &mut AsyncFormState<Values>,
        settings: &[AsyncFormField<'_>],
        layout: FormLayoutOptions,
        mut report: impl FnMut(&str, &str),
        actions: impl FnOnce(&mut Ui, bool) -> Option<FormAction>,
    ) -> AsyncFormOutput<Values> {
        let now = ui.input(|input| input.time);
        let enabled = self.enabled && ui.is_enabled();
        let mut visible: BTreeMap<_, _> = self
            .fields
            .iter()
            .map(|field| {
                (
                    field.name.to_owned(),
                    (field.value)(&mut state.form.values).clone(),
                )
            })
            .collect();
        let mut changed: BTreeSet<String> = visible
            .iter()
            .filter_map(|(name, value)| {
                state
                    .visible_values
                    .get(name)
                    .filter(|previous| *previous != value)
                    .map(|_| name.to_owned())
            })
            .collect();
        let unmounted: Vec<_> = state
            .visible_values
            .keys()
            .filter(|name| !visible.contains_key(*name))
            .cloned()
            .collect();
        for field in self.fields {
            if changed.contains(field.name)
                || field
                    .dependencies
                    .iter()
                    .any(|key| changed.contains(*key) || unmounted.iter().any(|name| name == key))
            {
                state.pending.remove(field.name);
                state.store_messages(field.name, Vec::new());
            }
        }
        for name in &unmounted {
            state.pending.remove(name);
            state.store_messages(name, Vec::new());
        }
        let mount_changed = !state.visible_values.is_empty()
            && state.visible_values.len() != visible.len()
            || !unmounted.is_empty();
        let mut out_of_date = state.submitting && (mount_changed || !changed.is_empty());
        state.submitting &= !out_of_date;

        let (action, responses, edited, blurred) = form_with_layout(ui, self.id, layout, |ui| {
            let mut entered = false;
            let mut responses = Vec::with_capacity(self.fields.len());
            let mut edited = BTreeSet::new();
            let mut blurred = BTreeSet::new();
            for field in self.fields {
                let stored = state
                    .messages
                    .get(field.name)
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let mut messages: Vec<_> = stored
                    .iter()
                    .map(|issue| (issue.status, issue.message.as_str()))
                    .collect();
                if messages.is_empty()
                    && let Some(issue) = state.form.issues.get(field.name)
                {
                    messages.push((issue.status, &issue.message));
                }
                let feedback = if state.is_validating(field.name) {
                    FormFeedback::Validating
                } else if messages.is_empty()
                    && (state.form.touched.contains(field.name) || state.form.submitted)
                {
                    FormFeedback::Success
                } else {
                    FormFeedback::None
                };
                let value = (field.value)(&mut state.form.values);
                let response = ui
                    .push_id(field.name, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            form_input_item_with_messages(
                                ui,
                                field.label,
                                value,
                                FormItemOptions {
                                    required: field.required,
                                    feedback,
                                    has_feedback: true,
                                    ..Default::default()
                                },
                                layout,
                                &messages,
                            )
                        })
                        .inner
                    })
                    .inner;
                if response.changed() {
                    edited.insert(field.name);
                    state.form.touched.insert(field.name.to_owned());
                    report(field.name, value);
                    visible.insert(field.name.to_owned(), value.clone());
                }
                if enabled && response.lost_focus() {
                    blurred.insert(field.name);
                    entered |= ui.input(|input| input.key_pressed(Key::Enter));
                }
                responses.push(response);
            }
            let action = actions(ui, enabled)
                .filter(|_| enabled)
                .or((enabled && entered).then_some(FormAction::Submit));
            (action, responses, edited, blurred)
        })
        .inner;

        if action == Some(FormAction::Reset) {
            out_of_date |= state.submitting;
            state.reset();
            ui.ctx().request_repaint();
            return AsyncFormOutput {
                event: Some(FormEvent::Reset),
                requests: Vec::new(),
                out_of_date,
            };
        }
        for name in &edited {
            changed.insert((*name).to_owned());
            state.pending.remove(*name);
            state.store_messages(name, Vec::new());
        }
        let mut invalidated_dependencies = BTreeSet::new();
        for field in self.fields {
            if field.dependencies.iter().any(|key| edited.contains(key)) {
                if state.pending.remove(field.name).is_some() {
                    invalidated_dependencies.insert(field.name);
                }
                state.store_messages(field.name, Vec::new());
            }
        }
        let submit = action == Some(FormAction::Submit);
        if state.submitting && (submit || !edited.is_empty()) {
            out_of_date = true;
            state.submitting = false;
        }
        if submit {
            state.form.submitted = true;
            state.submitting = true;
        }
        let mut values = None;
        for field in self.fields {
            let dependency_changed = !field.dependencies.is_empty()
                && field.dependencies.iter().any(|key| changed.contains(*key))
                && (state.form.touched.contains(field.name)
                    || state.form.submitted
                    || invalidated_dependencies.contains(field.name));
            let triggered = match field.trigger {
                FormTrigger::Change => changed.contains(field.name),
                FormTrigger::Blur => blurred.contains(field.name),
                FormTrigger::Submit => false,
            };
            if submit || triggered || dependency_changed {
                let rules = settings.iter().find(|settings| settings.name == field.name);
                let delay = if submit {
                    0.0
                } else {
                    rules.map_or(0.0, |settings| settings.debounce.as_secs_f64())
                };
                let values = values.get_or_insert_with(|| Arc::new(state.form.values.clone()));
                state.schedule(field, rules, now + delay, values);
                ui.ctx().request_repaint();
            }
        }
        state.visible_values = visible;
        let requests = state.dispatch(ui, now);
        let event = if state.submitting && state.pending.is_empty() {
            state.submitting = false;
            let first_error = self.fields.iter().position(|field| {
                state
                    .form
                    .issues
                    .get(field.name)
                    .is_some_and(|issue| issue.status == InputStatus::Error)
            });
            if let Some(index) = first_error {
                if FormPresentation::current(ui).focus_first_error {
                    responses[index].scroll_to_me(None);
                    responses[index].request_focus();
                }
                Some(FormEvent::Invalid)
            } else {
                Some(FormEvent::Finish)
            }
        } else {
            (!edited.is_empty()).then_some(FormEvent::Change)
        };
        AsyncFormOutput {
            event,
            requests,
            out_of_date,
        }
    }
}
