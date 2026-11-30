use std::collections::{BTreeMap, HashMap, HashSet};

use egui::{Id, Key, Response, Ui};

use crate::InputStatus;

use super::super::form::{
    FormAction, FormLabelTooltip, FormLayoutOptions, FormPresentation, form_actions,
    form_field_with_messages, form_input_with_messages, form_with_layout,
};
use super::{FormEvent, FormIssue, FormTrigger};

/// One segment of a named field. The key `"0"` and the index `0` address different containers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FormPathSegment<'a> {
    /// Named object property.
    Key(&'a str),
    /// Zero-based array index.
    Index(usize),
}

/// A native form submission containing values of independent field types.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum FormValue {
    /// An empty or missing value.
    #[default]
    Null,
    /// Editable text.
    Text(String),
    /// Boolean selection.
    Boolean(bool),
    /// Finite or nonfinite number as supplied by the caller.
    Number(f64),
    /// Ordered nested values.
    Array(Vec<Self>),
    /// Named nested values.
    Object(BTreeMap<String, Self>),
}

impl FormValue {
    /// Look up a nested value. Example: `[Key("users"), Index(0), Key("name")]` reads the first name.
    pub fn get(&self, path: &[FormPathSegment<'_>]) -> Option<&Self> {
        let mut value = self;
        for segment in path {
            value = match (value, segment) {
                (Self::Object(object), FormPathSegment::Key(key)) => object.get(*key)?,
                (Self::Array(array), FormPathSegment::Index(index)) => array.get(*index)?,
                _ => return None,
            };
        }
        Some(value)
    }

    /// Mutably borrow an existing nested value, such as the array belonging to a list.
    pub fn get_mut(&mut self, path: &[FormPathSegment<'_>]) -> Option<&mut Self> {
        let mut value = self;
        for segment in path {
            value = match (value, segment) {
                (Self::Object(object), FormPathSegment::Key(key)) => object.get_mut(*key)?,
                (Self::Array(array), FormPathSegment::Index(index)) => array.get_mut(*index)?,
                _ => return None,
            };
        }
        Some(value)
    }

    /// Assign a leaf and create the missing containers. Example: `[Key("users"), Index(0)]` grows an array.
    ///
    /// Returns false if an index exceeds the maximum vector capacity.
    pub fn set(&mut self, path: &[FormPathSegment<'_>], new_value: Self) -> bool {
        if let Some(current) = self.get_mut(path) {
            *current = new_value;
            return true;
        }
        // Build missing parents separately so an invalid array index cannot partially change the form.
        self.set_missing(path, new_value)
    }

    /// Delete a value while keeping the other array positions. Example: deleting index 0 leaves
    /// index 1 in place.
    pub fn remove(&mut self, path: &[FormPathSegment<'_>]) -> Option<Self> {
        let Some((last, parents)) = path.split_last() else {
            return Some(std::mem::take(self));
        };
        match (self.get_mut(parents)?, last) {
            (Self::Object(object), FormPathSegment::Key(key)) => object.remove(*key),
            (Self::Array(array), FormPathSegment::Index(index)) => {
                array.get_mut(*index).map(std::mem::take)
            }
            _ => None,
        }
    }

    /// Grow a missing path from the first absent segment and commit it only after allocation succeeds.
    fn set_missing(&mut self, path: &[FormPathSegment<'_>], new_value: Self) -> bool {
        let Some((segment, rest)) = path.split_first() else {
            *self = new_value;
            return true;
        };
        match (self, segment) {
            (Self::Object(object), FormPathSegment::Key(key)) => {
                if let Some(child) = object.get_mut(*key) {
                    child.set_missing(rest, new_value)
                } else {
                    let mut child = Self::Null;
                    if !child.set_missing(rest, new_value) {
                        return false;
                    }
                    object.insert((*key).into(), child);
                    true
                }
            }
            (Self::Array(array), FormPathSegment::Index(index)) => {
                if let Some(child) = array.get_mut(*index) {
                    return child.set_missing(rest, new_value);
                }
                let mut child = Self::Null;
                if !child.set_missing(rest, new_value) {
                    return false;
                }
                let Some(length) = index.checked_add(1) else {
                    return false;
                };
                if array.try_reserve(length - array.len()).is_err() {
                    return false;
                }
                array.resize(length, Self::Null);
                array[*index] = child;
                true
            }
            (value, _) => {
                let mut parent = match segment {
                    FormPathSegment::Key(_) => Self::Object(BTreeMap::new()),
                    FormPathSegment::Index(_) => Self::Array(Vec::new()),
                };
                if !parent.set_missing(path, new_value) {
                    return false;
                }
                *value = parent;
                true
            }
        }
    }

    /// Read a text leaf. Example: a number leaves the fallback up to the caller.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// A full-path validation rule. The value is absent for a field which has yet to be edited.
pub type FormPathRule =
    fn(&FormValue, Option<&FormValue>, &[Option<&FormValue>]) -> Option<FormIssue>;

/// Binding and validation for one structure-backed field.
pub struct FormPathField<'a> {
    /// Stable editor identity. Use a Form.List row ID plus the field name.
    pub id: Id,
    /// Current index and keys of the field. Recompute after moving rows.
    pub path: &'a [FormPathSegment<'a>],
    /// Label rendered before the input.
    pub label: &'a str,
    /// Display the required indicator.
    pub required: bool,
    /// Rules evaluated with the current form model, leaf, and dependencies in declaration order.
    pub rules: &'a [FormPathRule],
    /// Which edit or focus event evaluates rules.
    pub trigger: FormTrigger,
    /// Full paths observed by the field, including any array index.
    pub dependencies: &'a [&'a [FormPathSegment<'a>]],
    /// Keep the edited value in the form model when this field is unmounted.
    pub preserve: bool,
}

/// Values and validation state for a path-based form.
#[derive(Clone)]
pub struct FormPathState {
    /// Live nested values, including preserved values for unmounted fields.
    pub values: FormValue,
    /// Baseline restored by resetting the form.
    pub initial: FormValue,
    /// Validation feedback indexed by stable editor identity and ordered by severity.
    issues: HashMap<Id, Vec<FormIssue>>,
    /// Editors changed by the user since the last reset.
    touched: HashSet<Id>,
    /// Last known dependency values by editor.
    dependencies: HashMap<Id, Vec<Option<FormValue>>>,
    /// Fields registered in the most recent render.
    mounted: HashMap<Id, FieldMount>,
    /// Form-wide widget generation, incremented by a full reset.
    generation: u64,
    /// Generations of individual fields reset in the current form.
    field_generations: HashMap<Id, u64>,
    /// Whether the user has attempted to submit.
    submitted: bool,
}

impl FormPathState {
    /// Create a form from its structured baseline. Example: start with an empty users array.
    pub fn new(initial: FormValue) -> Self {
        Self {
            values: initial.clone(),
            initial,
            issues: HashMap::new(),
            touched: HashSet::new(),
            dependencies: HashMap::new(),
            mounted: HashMap::new(),
            generation: 0,
            field_generations: HashMap::new(),
            submitted: false,
        }
    }

    /// Return validation feedback for the stable field ID, even if its path changes.
    pub fn issue(&self, id: Id) -> Option<&FormIssue> {
        self.issues(id).first()
    }

    /// Borrow all current messages. Example: a length error can accompany a format warning.
    pub fn issues(&self, id: Id) -> &[FormIssue] {
        self.issues.get(&id).map(Vec::as_slice).unwrap_or_default()
    }

    /// Check whether the user has edited a field. Example: changing a prefilled email marks it touched.
    pub fn is_touched(&self, id: Id) -> bool {
        self.touched.contains(&id)
    }

    /// Validate a field without changing visible errors or focus.
    /// Example: a required empty field can disable a submit button without showing an error.
    pub fn validate_only(&self, field: &FormPathField<'_>) -> Option<FormIssue> {
        self.evaluate_field(field).into_iter().next()
    }

    /// Evaluate a field against its current dependencies. Example: compare two password values.
    fn evaluate_field(&self, field: &FormPathField<'_>) -> Vec<FormIssue> {
        let dependencies = field
            .dependencies
            .iter()
            .map(|path| self.values.get(path))
            .collect::<Vec<_>>();
        validate_rules(
            &self.values,
            self.values.get(field.path),
            &dependencies,
            field.rules,
        )
    }

    /// Validate a field and update its visible feedback. Example: recheck a nickname after enabling its requirement.
    pub fn validate_field(&mut self, field: &FormPathField<'_>) -> Option<FormIssue> {
        let issues = self.evaluate_field(field);
        let first = issues.first().cloned();
        self.set_issues(field.id, issues);
        first
    }

    /// Record current feedback. Example: successful validation removes the previous error.
    fn set_issues(&mut self, id: Id, issues: Vec<FormIssue>) {
        if issues.is_empty() {
            self.issues.remove(&id);
        } else {
            self.issues.insert(id, issues);
        }
    }

    /// Copy currently registered values, as returned on a normal Ant Design form submit.
    /// Example: a preserved but currently hidden `nickname` is absent here.
    pub fn registered_values(&self) -> FormValue {
        let mut values = FormValue::Object(BTreeMap::new());
        for field in self.mounted.values() {
            if let Some(value) = field.path.get(&self.values) {
                values.set(&field.path.borrowed(), value.clone());
            }
        }
        values
    }

    /// Restore selected paths from the baseline and remount matching editors.
    /// Example: resetting `[Key("profile")]` resets its descendant fields only.
    pub fn reset_fields(&mut self, paths: &[&[FormPathSegment<'_>]]) {
        for path in paths {
            restore_path(&mut self.values, &self.initial, path);
        }
        for (id, field) in &self.mounted {
            let path = field.path.borrowed();
            if paths.iter().any(|prefix| path.starts_with(prefix)) {
                self.issues.remove(id);
                self.touched.remove(id);
                self.dependencies.remove(id);
                *self.field_generations.entry(*id).or_default() += 1;
            }
        }
    }

    /// Restore the baseline and remount all editors. Example: Reset clears the cursor selection.
    pub fn reset(&mut self) {
        self.values = self.initial.clone();
        self.issues.clear();
        self.touched.clear();
        self.dependencies.clear();
        self.generation += 1;
        self.field_generations.clear();
        self.submitted = false;
    }
}

/// Restore a baseline value or remove its live entry. Example: a new nickname disappears on reset.
fn restore_path(values: &mut FormValue, initial: &FormValue, path: &[FormPathSegment<'_>]) {
    if let Some(initial) = initial.get(path) {
        values.set(path, initial.clone());
    } else {
        values.remove(path);
    }
}

/// Last registered path and unmount behavior of a field.
#[derive(Clone)]
struct FieldMount {
    /// Current structured location.
    path: OwnedPath,
    /// Whether removal leaves the edited value in the model.
    preserve: bool,
}

/// Field registration details retained until the current frame has finished drawing.
struct RegisteredField {
    /// Stable editor identity.
    id: Id,
    /// Path and removal behavior in the current pass.
    mount: FieldMount,
    /// Observed paths in declaration order.
    dependencies: Vec<OwnedPath>,
    /// Rules for the current leaf.
    rules: Vec<FormPathRule>,
    /// Event that evaluates the rules.
    trigger: FormTrigger,
    /// Editor that can receive focus after a failed submit.
    response: Response,
    /// Whether the value changed.
    changed: bool,
}

/// Owned path segments retained after the caller's row callback exits.
#[derive(Clone, Eq, Hash, PartialEq)]
struct OwnedPath(Vec<OwnedSegment>);

/// Retained object key or array index.
#[derive(Clone, Eq, Hash, PartialEq)]
enum OwnedSegment {
    /// Object key.
    Key(String),
    /// Array index.
    Index(usize),
}

impl OwnedPath {
    /// Retain a borrowed path until the form validates at the end of the frame.
    fn new(path: &[FormPathSegment<'_>]) -> Self {
        Self(
            path.iter()
                .map(|segment| match segment {
                    FormPathSegment::Key(key) => OwnedSegment::Key((*key).into()),
                    FormPathSegment::Index(index) => OwnedSegment::Index(*index),
                })
                .collect(),
        )
    }

    /// Compare path segments without allocating. Example: array index zero differs from key "0".
    fn matches(&self, path: &[FormPathSegment<'_>]) -> bool {
        self.0.len() == path.len()
            && self
                .0
                .iter()
                .zip(path)
                .all(|(owned, borrowed)| match (owned, borrowed) {
                    (OwnedSegment::Key(left), FormPathSegment::Key(right)) => left == right,
                    (OwnedSegment::Index(left), FormPathSegment::Index(right)) => left == right,
                    _ => false,
                })
    }

    /// Borrow retained keys for mutation. Example: an owned index becomes `Index(0)`.
    fn borrowed(&self) -> Vec<FormPathSegment<'_>> {
        self.0
            .iter()
            .map(|segment| match segment {
                OwnedSegment::Key(key) => FormPathSegment::Key(key),
                OwnedSegment::Index(index) => FormPathSegment::Index(*index),
            })
            .collect()
    }

    /// Traverse the current value tree without allocating new path segments.
    fn get<'v>(&self, root: &'v FormValue) -> Option<&'v FormValue> {
        self.0
            .iter()
            .try_fold(root, |value, segment| match (value, segment) {
                (FormValue::Object(object), OwnedSegment::Key(key)) => object.get(key),
                (FormValue::Array(array), OwnedSegment::Index(index)) => array.get(*index),
                _ => None,
            })
    }
}

/// A scoped collector for native controls bound to structured values.
pub struct FormPathEditor<'a> {
    /// Values borrowed for this frame.
    state: &'a mut FormPathState,
    /// Fields in frame order.
    fields: Vec<RegisteredField>,
    /// Geometry shared by the form items.
    layout: FormLayoutOptions,
    /// Whether the form currently accepts edits.
    enabled: bool,
    /// Whether Enter can submit in this frame.
    enter_submit: bool,
}

impl<'frame> FormPathEditor<'frame> {
    /// Check all rendered fields without displaying feedback. Example: get whether a submit action can be enabled.
    pub fn can_submit(&self) -> bool {
        let values = &self.state.values;
        self.fields.iter().all(|field| {
            let dependencies = field
                .dependencies
                .iter()
                .map(|path| path.get(values))
                .collect::<Vec<_>>();
            validate_rules(
                values,
                field.mount.path.get(values),
                &dependencies,
                &field.rules,
            )
            .first()
            .is_none_or(|issue| issue.status != InputStatus::Error)
        })
    }

    /// Configure implicit submit for the current frame. Example: gate Enter until all required fields are valid.
    pub fn submit_on_enter(&mut self, enabled: bool) {
        self.enter_submit = enabled;
    }

    /// Scroll a mounted field into view. Example: `scroll_to_field(&[Key("bio")], None, false)`
    /// brings the biography editor into view without requesting focus.
    pub fn scroll_to_field(
        &self,
        path: &[FormPathSegment<'_>],
        align: Option<egui::Align>,
        focus: bool,
    ) -> bool {
        let Some(field) = self
            .fields
            .iter()
            .find(|field| field.mount.path.matches(path))
        else {
            return false;
        };
        field.response.scroll_to_me(align);
        if focus {
            field.response.request_focus();
        }
        true
    }

    /// Draw a text input at a path. Missing text becomes a stored string when edited.
    pub fn input(&mut self, ui: &mut Ui, field: FormPathField<'_>) -> Response {
        self.input_with_layout(ui, field, self.layout)
    }

    /// Override one field's layout. Example: draw a vertical address in a horizontal form.
    pub fn input_with_layout(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        layout: FormLayoutOptions,
    ) -> Response {
        let mut text = self
            .state
            .values
            .get(field.path)
            .and_then(FormValue::as_text)
            .unwrap_or_default()
            .to_owned();
        let issues: Vec<_> = self
            .state
            .issues(field.id)
            .iter()
            .map(|issue| (issue.status, issue.message.as_str()))
            .collect();
        let response = ui
            .push_id(self.widget_id(field.id), |ui| {
                ui.add_enabled_ui(self.enabled, |ui| {
                    form_input_with_messages(
                        ui,
                        field.label,
                        &mut text,
                        field.required,
                        &issues,
                        layout,
                    )
                })
                .inner
            })
            .inner;
        let changed =
            response.changed() && self.state.values.set(field.path, FormValue::Text(text));
        self.record(field, response, changed)
    }

    /// Bind a custom control to a typed leaf. Return its changed value to commit it.
    pub fn field_with(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        control: impl FnOnce(
            &mut Ui,
            Id,
            InputStatus,
            Option<&FormValue>,
        ) -> (Response, Option<FormValue>),
    ) -> Response {
        self.field_with_layout(ui, field, self.layout, control)
    }

    /// Bind a custom control in a particular layout. Example: omit a nested control's label column.
    pub fn field_with_layout(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        layout: FormLayoutOptions,
        control: impl FnOnce(
            &mut Ui,
            Id,
            InputStatus,
            Option<&FormValue>,
        ) -> (Response, Option<FormValue>),
    ) -> Response {
        self.field_control(ui, field, layout, None, true, control, |value, _, _| {
            Some(value)
        })
    }

    /// Bind a control with label help. Example: a Nickname label explains its purpose.
    pub fn field_with_tooltip(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        tooltip: FormLabelTooltip<'_>,
        control: impl FnOnce(
            &mut Ui,
            Id,
            InputStatus,
            Option<&FormValue>,
        ) -> (Response, Option<FormValue>),
    ) -> Response {
        self.field_control(
            ui,
            field,
            self.layout,
            Some(tooltip),
            true,
            control,
            |value, _, _| Some(value),
        )
    }

    /// Register an unlabeled control whose validation messages are displayed by its parent.
    /// Example: the Address row displays both province and street errors.
    pub fn field_without_item(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        control: impl FnOnce(
            &mut Ui,
            Id,
            InputStatus,
            Option<&FormValue>,
        ) -> (Response, Option<FormValue>),
    ) -> Response {
        self.field_control(
            ui,
            field,
            self.layout,
            None,
            false,
            control,
            |value, _, _| Some(value),
        )
    }

    /// Read a field's current validation message. Example: the parent combines child messages.
    pub fn issue(&self, id: Id) -> Option<&FormIssue> {
        self.state.issue(id)
    }

    /// Whether a field has been changed or included in a submit attempt.
    /// Example: a valid edited password can show its success indicator.
    pub fn validation_visible(&self, id: Id) -> bool {
        self.state.submitted || self.state.is_touched(id)
    }

    /// Project a stored value into control props and normalize the next emitted event.
    ///
    /// `get_value_from_event` receives the payload returned by the control, including tuples
    /// when a widget emits multiple arguments. `normalize` sees the extracted value, the
    /// previous field value, and the form before this edit. The absence of an event leaves
    /// the stored value intact. Use `FormValue::Null` to represent a cleared control.
    ///
    /// Example: display a stored timestamp as a date, extract the selected date's timestamp,
    /// then store that timestamp as text.
    pub fn field_with_transform<Props, Event>(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        get_value_props: impl FnOnce(Option<&FormValue>) -> Props,
        control: impl FnOnce(&mut Ui, Id, InputStatus, Props) -> (Response, Option<Event>),
        get_value_from_event: impl FnOnce(Event) -> FormValue,
        normalize: impl FnOnce(FormValue, Option<&FormValue>, &FormValue) -> FormValue,
    ) -> Response {
        self.field_control(
            ui,
            field,
            self.layout,
            None,
            true,
            |ui, label_id, status, current| control(ui, label_id, status, get_value_props(current)),
            |event, previous, values| {
                let next = normalize(get_value_from_event(event), previous, values);
                (previous != Some(&next)).then_some(next)
            },
        )
    }

    /// Draw and record a typed control. Example: commit an extracted selection after normalization.
    fn field_control<Event>(
        &mut self,
        ui: &mut Ui,
        field: FormPathField<'_>,
        layout: FormLayoutOptions,
        tooltip: Option<FormLabelTooltip<'_>>,
        draw_item: bool,
        control: impl FnOnce(&mut Ui, Id, InputStatus, Option<&FormValue>) -> (Response, Option<Event>),
        to_value: impl FnOnce(Event, Option<&FormValue>, &FormValue) -> Option<FormValue>,
    ) -> Response {
        let issues: Vec<_> = self
            .state
            .issues(field.id)
            .iter()
            .map(|issue| (issue.status, issue.message.as_str()))
            .collect();
        let current = self.state.values.get(field.path);
        let (response, changed) = ui
            .push_id(self.widget_id(field.id), |ui| {
                ui.add_enabled_ui(self.enabled, |ui| {
                    if draw_item {
                        form_field_with_messages(
                            ui,
                            field.label,
                            field.required,
                            &issues,
                            layout,
                            tooltip,
                            |ui, label, status| control(ui, label, status, current),
                        )
                    } else {
                        let status = issues
                            .first()
                            .map_or(InputStatus::Normal, |(status, _)| *status);
                        control(ui, field.id, status, current)
                    }
                })
                .inner
            })
            .inner;
        let changed = self.enabled
            && changed
                .and_then(|event| to_value(event, current, &self.state.values))
                .is_some_and(|value| self.state.values.set(field.path, value));
        self.record(field, response, changed)
    }

    /// Remount a reset editor while preserving the stable ID used for validation.
    fn widget_id(&self, id: Id) -> Id {
        id.with((
            self.state.generation,
            self.state.field_generations.get(&id).copied().unwrap_or(0),
        ))
    }

    /// Save a focus and validation target for the end of the frame.
    fn record(&mut self, config: FormPathField<'_>, response: Response, changed: bool) -> Response {
        if changed {
            self.state.touched.insert(config.id);
        }
        self.fields.push(RegisteredField {
            id: config.id,
            mount: FieldMount {
                path: OwnedPath::new(config.path),
                preserve: config.preserve,
            },
            dependencies: config
                .dependencies
                .iter()
                .map(|path| OwnedPath::new(path))
                .collect(),
            rules: config.rules.to_vec(),
            trigger: config.trigger,
            response: response.clone(),
            changed,
        });
        response
    }
}

/// Render path-bound controls and collect synchronous validation and submit events.
///
/// Each path is resolved against the current nested model. A caller can apply list additions,
/// moves and removals after this call before the next render.
pub fn form_paths<'frame, R>(
    ui: &mut Ui,
    id: Id,
    state: &'frame mut FormPathState,
    layout: FormLayoutOptions,
    content: impl FnOnce(&mut Ui, &mut FormPathEditor<'frame>) -> R,
) -> (R, Option<FormEvent>) {
    form_paths_with_actions(ui, id, state, layout, content, form_actions)
}

/// Draw a path-bound form with caller-defined actions. Example: render Submit in the horizontal
/// control column and omit Reset.
pub fn form_paths_with_actions<'frame, R>(
    ui: &mut Ui,
    id: Id,
    state: &'frame mut FormPathState,
    layout: FormLayoutOptions,
    content: impl FnOnce(&mut Ui, &mut FormPathEditor<'frame>) -> R,
    actions: impl FnOnce(&mut Ui, bool) -> Option<FormAction>,
) -> (R, Option<FormEvent>) {
    let mut editor = FormPathEditor {
        state,
        fields: Vec::new(),
        layout,
        enabled: ui.is_enabled(),
        enter_submit: true,
    };
    let (result, action) = form_with_layout(ui, id, layout, |ui| {
        let result = content(ui, &mut editor);
        let enter = editor.enabled
            && editor.enter_submit
            && ui.input(|input| input.key_pressed(Key::Enter))
            && editor
                .fields
                .iter()
                .any(|field| field.response.lost_focus());
        (
            result,
            actions(ui, editor.enabled)
                .filter(|_| editor.enabled)
                .or(enter.then_some(FormAction::Submit)),
        )
    })
    .inner;
    reconcile_mounts(&mut editor);
    let event = if action == Some(FormAction::Reset) {
        editor.state.reset();
        Some(FormEvent::Reset)
    } else {
        validate_paths(ui, &mut editor, action == Some(FormAction::Submit))
    };
    if event.is_some() {
        ui.ctx().request_repaint();
    }
    (result, event)
}

/// Restore fields opted out of preservation after unmount. Example: hiding a temporary note
/// restores its initial text while the model retains an independently preserved nickname.
fn reconcile_mounts(editor: &mut FormPathEditor<'_>) {
    let state = &mut editor.state;
    let mounted: HashMap<_, _> = editor
        .fields
        .iter()
        .map(|field| (field.id, field.mount.clone()))
        .collect();
    let previous = std::mem::replace(&mut state.mounted, mounted);
    for (id, field) in previous {
        if field.preserve || state.mounted.contains_key(&id) {
            continue;
        }
        // A list edit can shift other rows into the old path or remove the index entirely.
        // The list owner already updated those values, so restore only an unclaimed live field.
        let path = field.path.borrowed();
        if state.values.get(&path).is_some()
            && !state.mounted.values().any(|active| {
                field.path.0.starts_with(&active.path.0) || active.path.0.starts_with(&field.path.0)
            })
        {
            restore_path(&mut state.values, &state.initial, &path);
        }
    }
}

/// Validate edits, blur, dependencies, and all fields on submit. Example: an index-based confirmation revalidates after reorder.
fn validate_paths(ui: &Ui, editor: &mut FormPathEditor<'_>, submit: bool) -> Option<FormEvent> {
    let state = &mut editor.state;
    state.submitted |= submit;
    state.issues.retain(|id, _| state.mounted.contains_key(id));
    state.touched.retain(|id| state.mounted.contains_key(id));
    state
        .dependencies
        .retain(|id, _| state.mounted.contains_key(id));
    let mut changed = false;
    let mut first_error = None;
    for field in &editor.fields {
        changed |= field.changed;
        let current: Vec<_> = field
            .dependencies
            .iter()
            .map(|path| path.get(&state.values))
            .collect();
        let dependency_changed = !current.is_empty()
            && state
                .dependencies
                .insert(
                    field.id,
                    current.iter().map(|value| value.cloned()).collect(),
                )
                .is_some_and(|old| {
                    old.len() != current.len()
                        || old
                            .iter()
                            .zip(&current)
                            .any(|(old, value)| old.as_ref() != *value)
                });
        let triggered = match field.trigger {
            FormTrigger::Change => field.changed,
            FormTrigger::Blur => field.response.lost_focus(),
            FormTrigger::Submit => false,
        };
        if submit
            || triggered
            || dependency_changed && (state.submitted || state.touched.contains(&field.id))
        {
            let issues = validate_rules(
                &state.values,
                field.mount.path.get(&state.values),
                &current,
                &field.rules,
            );
            if state.issues(field.id) != issues {
                state.set_issues(field.id, issues);
                ui.ctx().request_repaint();
            }
        }
        if first_error.is_none()
            && state
                .issue(field.id)
                .is_some_and(|issue| issue.status == InputStatus::Error)
        {
            first_error = Some(&field.response);
        }
    }
    if submit {
        if let Some(error) = first_error {
            if FormPresentation::current(ui).focus_first_error {
                error.scroll_to_me(None);
                error.request_focus();
            }
            Some(FormEvent::Invalid)
        } else {
            Some(FormEvent::Finish)
        }
    } else {
        changed.then_some(FormEvent::Change)
    }
}

/// Evaluate all rules and preserve declaration order within each severity.
/// Example: a later error appears before an earlier warning without discarding it.
fn validate_rules(
    values: &FormValue,
    value: Option<&FormValue>,
    dependencies: &[Option<&FormValue>],
    rules: &[FormPathRule],
) -> Vec<FormIssue> {
    let mut issues: Vec<_> = rules
        .iter()
        .filter_map(|rule| rule(values, value, dependencies))
        .collect();
    issues.sort_by_key(|issue| match issue.status {
        InputStatus::Error => 0,
        InputStatus::Warning => 1,
        InputStatus::Normal => 2,
    });
    issues
}
