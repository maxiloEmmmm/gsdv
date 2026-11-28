use std::{any::Any, collections::BTreeMap};

use egui::Ui;

use super::{
    AsyncFormField, AsyncFormOutput, AsyncFormState, ControlledForm, FormEvent, FormState,
};
use crate::{FormLayoutOptions, form_actions};

/// The current text value of one field edited in a named form.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormFieldChange {
    /// Stable key supplied by the field definition.
    pub field: String,
    /// Value after the edit.
    pub value: String,
}

/// A change or successful submission emitted by a named form in a provider.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FormProviderEvent<'a> {
    /// One or more fields were edited.
    Change {
        /// Source form name.
        name: &'a str,
        /// Fields edited during the pass, in render order.
        fields: Vec<FormFieldChange>,
    },
    /// A form passed validation. Its typed values are available in the provider.
    Finish {
        /// Source form name.
        name: &'a str,
    },
}

/// The named forms mounted together for one render pass.
///
/// Create a provider inside the host's render call and register its visible forms.
/// State stays with the host, and a form removed from the view is absent from the next provider.
#[derive(Default)]
pub struct FormProvider<'a> {
    /// The caller-owned state of each mounted form.
    forms: BTreeMap<&'a str, &'a mut dyn Any>,
    /// Edit and finish notifications in the order the forms emitted them.
    events: Vec<FormProviderEvent<'a>>,
}

impl<'a> FormProvider<'a> {
    /// Register a visible form. Empty or duplicate names return false. Example: register `basicForm`.
    pub fn register<T: 'static>(&mut self, name: &'a str, state: &'a mut T) -> bool {
        if name.is_empty() || self.forms.contains_key(name) {
            return false;
        }
        self.forms.insert(name, state);
        true
    }

    /// Remove a form immediately. Example: call when the dialog closes during this pass.
    pub fn unregister(&mut self, name: &str) -> bool {
        self.forms.remove(name).is_some()
    }

    /// Get mounted names in sorted order. Example: `basicForm` and then `userForm`.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.forms.keys().copied()
    }

    /// Borrow a sibling's mounted state. Example: obtain `FormState<User>` when a user form finishes.
    pub fn state<T: 'static>(&self, name: &str) -> Option<&T> {
        self.forms.get(name)?.downcast_ref()
    }

    /// Update a sibling's mounted state. Example: append a saved user to the group form.
    pub fn state_mut<T: 'static>(&mut self, name: &str) -> Option<&mut T> {
        self.forms.get_mut(name)?.downcast_mut()
    }

    /// Draw a namespaced registered form and capture its field edits and successful submission.
    pub fn show<Values: Clone + 'static>(
        &mut self,
        ui: &mut Ui,
        name: &str,
        form: &ControlledForm<'_, Values>,
        options: FormLayoutOptions,
    ) -> Option<FormEvent> {
        let (&name, _) = self.forms.get_key_value(name)?;
        let state = self.state_mut::<FormState<Values>>(name)?;
        let mut changes = Vec::new();
        let event = ui
            .push_id(name, |ui| {
                form.show_with_layout_reporting(ui, state, options, |field, value| {
                    changes.push(FormFieldChange {
                        field: field.into(),
                        value: value.into(),
                    });
                })
            })
            .inner;
        self.record(name, changes, event);
        event
    }

    /// Draw a registered async form. Its finish notification follows the latest completed submit.
    pub fn show_async<Values: Clone + 'static>(
        &mut self,
        ui: &mut Ui,
        name: &str,
        form: &ControlledForm<'_, Values>,
        settings: &[AsyncFormField<'_>],
        options: FormLayoutOptions,
    ) -> Option<AsyncFormOutput<Values>> {
        let (&name, _) = self.forms.get_key_value(name)?;
        let state = self.state_mut::<AsyncFormState<Values>>(name)?;
        let mut changes = Vec::new();
        let output = ui
            .push_id(name, |ui| {
                form.show_async_reporting(
                    ui,
                    state,
                    settings,
                    options,
                    |field, value| {
                        changes.push(FormFieldChange {
                            field: field.into(),
                            value: value.into(),
                        });
                    },
                    form_actions,
                )
            })
            .inner;
        self.record(name, changes, output.event);
        Some(output)
    }

    /// Take notifications for host coordination. Example: inspect a finish, then update a sibling.
    pub fn take_events(&mut self) -> Vec<FormProviderEvent<'a>> {
        std::mem::take(&mut self.events)
    }

    /// Queue edits before a finish when both occurred during the same render pass.
    fn record(&mut self, name: &'a str, fields: Vec<FormFieldChange>, event: Option<FormEvent>) {
        if !fields.is_empty() {
            self.events.push(FormProviderEvent::Change { name, fields });
        }
        if event == Some(FormEvent::Finish) {
            self.events.push(FormProviderEvent::Finish { name });
        }
    }
}
