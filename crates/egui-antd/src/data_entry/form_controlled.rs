use std::collections::{BTreeMap, BTreeSet};

use egui::{Id, Key, Ui};

use crate::InputStatus;

#[path = "form_async.rs"]
mod asynchronous;
pub use asynchronous::{
    AsyncFormField, AsyncFormOutput, AsyncFormState, FormValidationMode, FormValidationRequest,
};

#[path = "form_provider.rs"]
mod provider;
pub use provider::{FormFieldChange, FormProvider, FormProviderEvent};

#[path = "form_paths.rs"]
mod paths;
pub use paths::{
    FormPathEditor, FormPathField, FormPathFieldOptions, FormPathRule, FormPathSegment,
    FormPathState, FormValue, form_paths, form_paths_with_actions,
};

use super::form::{
    FormAction, FormLayoutOptions, FormPresentation, form_actions, form_input_with,
    form_with_layout,
};

/// When a field runs its own rules after editing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormTrigger {
    /// Validate when the value changes, including when clearing it.
    #[default]
    Change,
    /// Validate when the text field loses focus.
    Blur,
    /// Validate when the form is submitted.
    Submit,
}

/// A field result from a validation rule or caller-supplied server response.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormIssue {
    /// Error, warning, or neutral feedback.
    pub status: InputStatus,
    /// Message rendered under the field.
    pub message: String,
}

impl FormIssue {
    /// Rank feedback for display, strongest first. Example: Error -> 0, Warning -> 1, Normal -> 2.
    pub(super) fn severity(&self) -> u8 {
        match self.status {
            InputStatus::Error => 0,
            InputStatus::Warning => 1,
            InputStatus::Normal => 2,
        }
    }
}

/// A controlled string field within the caller's typed form model.
pub struct FormField<'a, Values> {
    /// Stable field key used for validation and dependencies.
    pub name: &'a str,
    /// Accessible label rendered above the input.
    pub label: &'a str,
    /// Whether to display the required marker.
    pub required: bool,
    /// Project the editable field from the model.
    pub value: fn(&mut Values) -> &mut String,
    /// Ordered rules. Each sees the entire model for cross-field checks.
    pub rules: &'a [fn(&Values) -> Option<FormIssue>],
    /// Validation event for live feedback.
    pub trigger: FormTrigger,
    /// Other field keys whose changes can invalidate this field.
    pub dependencies: &'a [&'a str],
}

/// Values, dirty field state, and validation feedback controlled by the caller.
#[derive(Clone)]
pub struct FormState<Values> {
    /// Current values. The caller may replace them directly.
    pub values: Values,
    /// Baseline restored by Reset.
    pub initial: Values,
    /// Field-level validation messages, including caller-provided errors.
    pub issues: BTreeMap<String, FormIssue>,
    /// Fields changed by the user since the last reset.
    pub touched: BTreeSet<String>,
    /// Whether all rules were checked by a submit attempt.
    pub submitted: bool,
}

impl<Values: Clone> FormState<Values> {
    /// Initialize values and their reset baseline. Example: `FormState::new(Profile::default())`.
    pub fn new(initial: Values) -> Self {
        Self {
            values: initial.clone(),
            initial,
            issues: BTreeMap::new(),
            touched: BTreeSet::new(),
            submitted: false,
        }
    }

    /// Restore the baseline and clear feedback. Example: reset restores the original email.
    pub fn reset(&mut self) {
        self.values = self.initial.clone();
        self.issues.clear();
        self.touched.clear();
        self.submitted = false;
    }

    /// Check the named fields against current values. Example: validate after a host update.
    pub fn validate(&mut self, fields: &[FormField<'_, Values>]) -> bool {
        for field in fields {
            self.validate_field(field);
        }
        !fields.iter().any(|field| {
            self.issues
                .get(field.name)
                .is_some_and(|issue| issue.status == InputStatus::Error)
        })
    }

    /// Run one field's rules. Example: a failed confirmation rule replaces earlier feedback.
    pub fn validate_field(&mut self, field: &FormField<'_, Values>) {
        let issues = field.rules.iter().filter_map(|rule| rule(&self.values));
        // The first issue of the strongest severity wins: Normal then Warning shows the Warning.
        let mut strongest: Option<FormIssue> = None;
        for issue in issues {
            if strongest
                .as_ref()
                .is_none_or(|kept| issue.severity() < kept.severity())
            {
                let error = issue.status == InputStatus::Error;
                strongest = Some(issue);
                // Nothing outranks an error, so later rules need not run.
                if error {
                    break;
                }
            }
        }
        if let Some(issue) = strongest {
            self.issues.insert(field.name.to_owned(), issue);
        } else {
            self.issues.remove(field.name);
        }
    }
}

/// Visible outcome of a controlled form interaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormEvent {
    /// A field changed.
    Change,
    /// All rules passed. The caller can submit `state.values`.
    Finish,
    /// At least one field has a blocking issue.
    Invalid,
    /// Values were restored to their baseline.
    Reset,
}

/// String fields and actions bound to caller-owned form state.
pub struct ControlledForm<'a, Values> {
    /// ID scope for the form.
    pub id: Id,
    /// Fields in reading and keyboard order.
    pub fields: &'a [FormField<'a, Values>],
    /// Whether this form accepts edits and submissions.
    pub enabled: bool,
}

/// Values that can invalidate another rendered field.
#[derive(Clone)]
struct FormDependencies {
    /// Visible keys used to recognize a conditional field on its return.
    mounted: BTreeSet<String>,
    /// Last rendered value of each dependency exposed by a visible field.
    values: BTreeMap<String, String>,
}

impl<Values: Clone> ControlledForm<'_, Values> {
    /// Render the fields and apply form events. Example: Enter validates and submits the focused input.
    pub fn show(&self, ui: &mut Ui, state: &mut FormState<Values>) -> Option<FormEvent> {
        self.show_with_layout(ui, state, FormLayoutOptions::default())
    }

    /// Render controlled fields with the requested geometry. Example: selecting Inline changes placement.
    pub fn show_with_layout(
        &self,
        ui: &mut Ui,
        state: &mut FormState<Values>,
        options: FormLayoutOptions,
    ) -> Option<FormEvent> {
        self.show_with_layout_reporting(ui, state, options, |_, _| {})
    }

    /// Report the changed keys while drawing a named form. Example: editing Email reports its new string.
    fn show_with_layout_reporting(
        &self,
        ui: &mut Ui,
        state: &mut FormState<Values>,
        options: FormLayoutOptions,
        mut report: impl FnMut(&str, &str),
    ) -> Option<FormEvent> {
        let presentation = FormPresentation::current(ui);
        let enabled = self.enabled && ui.is_enabled();
        let dependency_id = ui.make_persistent_id(self.id.with("dependency-values"));
        let current_dependencies = self.dependencies(&mut state.values);
        if let Some(current) = &current_dependencies {
            let previous = ui.data(|data| data.get_temp::<FormDependencies>(dependency_id));
            if let Some(previous) = previous {
                // Validate before drawing so externally updated values are paired
                // with their current messages in the same frame.
                for field in self.fields {
                    if !field.dependencies.is_empty()
                        && (state.submitted || state.touched.contains(field.name))
                        && (!previous.mounted.contains(field.name)
                            || field
                                .dependencies
                                .iter()
                                .any(|key| previous.values.get(*key) != current.values.get(*key)))
                    {
                        state.validate_field(field);
                    }
                }
            }
        }
        let (changed, action, responses) = form_with_layout(ui, self.id, options, |ui| {
            let mut enter = false;
            let mut changed = BTreeSet::new();
            let mut blurred = BTreeSet::new();
            let mut responses = Vec::with_capacity(self.fields.len());
            for field in self.fields {
                let issue = state
                    .issues
                    .get(field.name)
                    .map(|issue| (issue.status, issue.message.as_str()));
                let response = ui
                    .push_id(field.name, |ui| {
                        ui.add_enabled_ui(enabled, |ui| {
                            form_input_with(
                                ui,
                                field.label,
                                (field.value)(&mut state.values),
                                field.required,
                                issue,
                                options,
                            )
                        })
                        .inner
                    })
                    .inner;
                if response.changed() {
                    changed.insert(field.name);
                    state.touched.insert(field.name.to_owned());
                    report(field.name, (field.value)(&mut state.values));
                }
                if enabled && response.lost_focus() {
                    blurred.insert(field.name);
                    enter |= ui.input(|input| input.key_pressed(Key::Enter));
                }
                responses.push(response);
            }
            for field in self.fields {
                let validate_edit =
                    changed.contains(field.name) && field.trigger == FormTrigger::Change;
                let validate_blur =
                    blurred.contains(field.name) && field.trigger == FormTrigger::Blur;
                let validate_dependency =
                    field.dependencies.iter().any(|key| changed.contains(key))
                        && (state.submitted || state.touched.contains(field.name));
                if validate_edit || validate_blur || validate_dependency {
                    state.validate_field(field);
                    ui.ctx().request_repaint();
                }
            }
            let action =
                form_actions(ui, enabled).or((enabled && enter).then_some(FormAction::Submit));
            (!changed.is_empty(), action, responses)
        })
        .inner;
        if action.is_some() {
            ui.ctx().request_repaint();
        }
        let event = match action {
            Some(FormAction::Submit) => {
                state.submitted = true;
                if state.validate(self.fields) {
                    Some(FormEvent::Finish)
                } else {
                    for (field, response) in self
                        .fields
                        .iter()
                        .zip(responses)
                        .filter(|_| presentation.focus_first_error)
                    {
                        if state
                            .issues
                            .get(field.name)
                            .is_some_and(|issue| issue.status == InputStatus::Error)
                        {
                            response.scroll_to_me(None);
                            response.request_focus();
                            break;
                        }
                    }
                    Some(FormEvent::Invalid)
                }
            }
            Some(FormAction::Reset) => {
                state.reset();
                Some(FormEvent::Reset)
            }
            None => changed.then_some(FormEvent::Change),
        };
        if let Some(previous) = current_dependencies {
            let current = if changed || matches!(event, Some(FormEvent::Reset)) {
                self.dependencies(&mut state.values).unwrap_or(previous)
            } else {
                previous
            };
            ui.data_mut(|data| data.insert_temp(dependency_id, current));
        } else {
            // Track that a dependent control left the view, even if no other
            // dependent field remains mounted to carry the snapshot.
            ui.data_mut(|data| {
                if let Some(previous) = data.get_temp::<FormDependencies>(dependency_id) {
                    let mut previous = previous;
                    previous
                        .mounted
                        .retain(|name| self.fields.iter().any(|field| field.name == name));
                    data.insert_temp(dependency_id, previous);
                }
            });
        }
        event
    }

    /// Collect only the values read by dependency links. Example: confirmation observes email.
    fn dependencies(&self, values: &mut Values) -> Option<FormDependencies> {
        let dependencies: BTreeSet<_> = self
            .fields
            .iter()
            .flat_map(|field| field.dependencies.iter().copied())
            .collect();
        if dependencies.is_empty() {
            return None;
        }
        Some(FormDependencies {
            mounted: self
                .fields
                .iter()
                .map(|field| field.name.to_owned())
                .collect(),
            values: self
                .fields
                .iter()
                .filter(|field| dependencies.contains(field.name))
                .map(|field| (field.name.to_owned(), (field.value)(values).clone()))
                .collect(),
        })
    }
}
