#![cfg(feature = "gallery")]

use egui_antd::gallery as ui;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use egui::{Color32, Id, Key, Rect, Role, Ui, vec2};
use egui_antd::{
    AsyncFormField, AsyncFormState, Button, ComponentDefaults, ComponentTokens, ConfigProvider,
    ControlledForm, FormEvent, FormFeedback, FormField, FormIssue, FormItemOptions,
    FormLabelTooltip, FormLayout, FormLayoutOptions, FormPathField, FormPathSegment, FormPathState,
    FormPresentation, FormRequiredMark, FormRequiredTag, FormState, FormTrigger,
    FormValidationMode, FormValidationRequest, FormValue, IconStyle, InputStatus, InputVariant,
    OfficialIcon, PopupTrigger, Size, Theme, ThemeMetrics, Upload, UploadAccept,
    UploadAcceptFilter, UploadAction, UploadFile, UploadFilePresentation, UploadItemActions,
    UploadOptions, UploadPicture, UploadPictureLayout, UploadPresentation, UploadRejectionReason,
    UploadStatus, UploadView, UploadViewOptions,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;

/// Values used to exercise changing the layout while an input contains data.
#[derive(Clone, Default)]
struct Profile {
    /// Required profile name.
    name: String,
    /// Optional caption.
    note: String,
}

/// Fixture exposing dispatched tickets without tying the form to an executor.
struct AsyncProfile {
    /// UI context used by the caller when a rule completes.
    context: egui::Context,
    /// Caller-owned validation state.
    form: AsyncFormState<Profile>,
    /// Rule requests received by the caller.
    requests: Vec<FormValidationRequest<Profile>>,
    /// Events delivered while the fixture renders.
    events: Vec<FormEvent>,
    /// Count of submissions superseded before they resolved.
    outdated: usize,
    /// Select whether rules run independently or short circuit.
    mode: FormValidationMode,
}

/// Draw one async form field. Example: editing Profile schedules availability rules.
fn draw_async_profile(ui: &mut Ui, state: &mut AsyncProfile) {
    state.context = ui.ctx().clone();
    fixture_surface(ui, 360.0);
    let fields = [FormField {
        name: "name",
        label: "Account",
        required: true,
        value: |profile: &mut Profile| &mut profile.name,
        rules: &[],
        trigger: FormTrigger::Change,
        dependencies: &[],
    }];
    let output = ControlledForm {
        id: Id::unique("async-profile"),
        fields: &fields,
        enabled: true,
    }
    .show_async(
        ui,
        &mut state.form,
        &[AsyncFormField {
            name: "name",
            debounce: Duration::from_secs(1),
            rule_count: 2,
            mode: state.mode,
        }],
        FormLayoutOptions::default(),
    );
    state.requests.extend(output.requests);
    state.events.extend(output.event);
    state.outdated += usize::from(output.out_of_date);
}

/// Complete one dispatched request and wake its form. Example: None represents a passing rule.
fn finish_profile_request(
    harness: &mut Harness<'_, AsyncProfile>,
    request: FormValidationRequest<Profile>,
    issue: Option<FormIssue>,
) -> bool {
    let ctx = harness.state().context.clone();
    harness.state_mut().form.complete(&ctx, request, issue)
}

/// Exercise fast typing, out-of-order rules, a stale submission, focus, reset, and a warning-only success.
#[test]
fn form_async_debounces_ignores_stale_results_and_waits_before_submit() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([600.0, 245.0])
        .with_step_dt(0.01)
        .build_ui_state(
            draw_async_profile,
            AsyncProfile {
                context: egui::Context::default(),
                form: AsyncFormState::new(Profile::default()),
                requests: Vec::new(),
                events: Vec::new(),
                outdated: 0,
                mode: FormValidationMode::All,
            },
        );
    let input = "Account";
    harness
        .get_by_role_and_label(Role::TextInput, input)
        .click();
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, input)
        .type_text("A");
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, input)
        .type_text("very");
    harness.run_steps(2);
    assert!(harness.state().requests.is_empty());
    assert!(
        harness
            .get_by_role_and_label(Role::TextInput, input)
            .accesskit_node()
            .is_busy()
    );
    capture(&mut harness, "form/38-async-debouncing");

    harness.run_steps(105);
    assert_eq!(harness.state().requests.len(), 2);
    assert!(
        harness
            .state()
            .requests
            .iter()
            .all(|request| request.values.name == "Avery")
    );
    let live = std::mem::take(&mut harness.state_mut().requests);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    assert_eq!(harness.state().requests.len(), 2);
    assert!(!harness.state().events.contains(&FormEvent::Finish));
    for request in live {
        assert!(!finish_profile_request(&mut harness, request, None));
    }

    let obsolete = std::mem::take(&mut harness.state_mut().requests);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    assert_eq!(harness.state().outdated, 1);
    for request in obsolete {
        assert!(!finish_profile_request(&mut harness, request, None));
    }

    let second = harness
        .state_mut()
        .requests
        .pop()
        .expect("second parallel rule");
    assert_eq!(second.rule, 1);
    assert!(finish_profile_request(
        &mut harness,
        second,
        Some(FormIssue {
            status: InputStatus::Warning,
            message: "Consider a longer name".into(),
        })
    ));
    harness.run_steps(2);
    assert!(!harness.state().events.contains(&FormEvent::Finish));
    let first = harness
        .state_mut()
        .requests
        .pop()
        .expect("first parallel rule");
    assert!(finish_profile_request(
        &mut harness,
        first,
        Some(FormIssue {
            status: InputStatus::Error,
            message: "Account already exists".into(),
        })
    ));
    harness.run_steps(3);
    assert_eq!(harness.state().events.last(), Some(&FormEvent::Invalid));
    assert!(
        harness
            .get_by_role_and_label(Role::TextInput, input)
            .is_focused()
    );
    harness.get_by_label("Account already exists");
    harness.get_by_label("Consider a longer name");
    capture(&mut harness, "form/39-async-blocking-result");

    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    let pending = std::mem::take(&mut harness.state_mut().requests);
    harness.get_by_label("Reset").click();
    harness.run_steps(3);
    assert_eq!(harness.state().events.last(), Some(&FormEvent::Reset));
    assert_eq!(harness.state().outdated, 2);
    assert!(harness.state().form.form.values.name.is_empty());
    for request in pending {
        assert!(!finish_profile_request(&mut harness, request, None));
    }

    harness.state_mut().mode = FormValidationMode::First;
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    assert_eq!(harness.state().requests.len(), 1);
    let first = harness
        .state_mut()
        .requests
        .pop()
        .expect("first serial rule");
    assert_eq!(first.rule, 0);
    assert!(finish_profile_request(
        &mut harness,
        first,
        Some(FormIssue {
            status: InputStatus::Warning,
            message: "Consider a longer name".into(),
        })
    ));
    harness.run_steps(3);
    let second = harness
        .state_mut()
        .requests
        .pop()
        .expect("second serial rule");
    assert_eq!(second.rule, 1);
    assert!(finish_profile_request(&mut harness, second, None));
    harness.run_steps(3);
    assert_eq!(harness.state().events.last(), Some(&FormEvent::Finish));
    harness.get_by_label("Consider a longer name");
    capture(&mut harness, "form/40-async-warning-submitted");

    harness.state_mut().mode = FormValidationMode::FirstParallel;
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    let last = harness.state_mut().requests.pop().expect("parallel rule");
    let pending = harness.state_mut().requests.pop().expect("parallel rule");
    assert_eq!(last.rule, 1);
    assert!(finish_profile_request(
        &mut harness,
        last,
        Some(FormIssue {
            status: InputStatus::Error,
            message: "First completed failure".into(),
        })
    ));
    harness.run_steps(3);
    assert_eq!(harness.state().events.last(), Some(&FormEvent::Invalid));
    harness.get_by_label("First completed failure");
    assert!(!finish_profile_request(&mut harness, pending, None));

    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    let stale = std::mem::take(&mut harness.state_mut().requests);
    harness.state_mut().form.form.values.name = "Updated externally".into();
    harness.run_steps(3);
    assert_eq!(harness.state().outdated, 3);
    for request in stale {
        assert!(!finish_profile_request(&mut harness, request, None));
    }
}

/// Form inputs and the most recent action.
struct FormDemo {
    /// Active layout shown by the fixture.
    layout: FormLayout,
    /// Controlled form values, rules, and issue state.
    form: FormState<Profile>,
    /// Latest visible form outcome.
    event: Option<FormEvent>,
}

/// Render the controlled form at each layout. Example: Horizontal reserves an aligned label column.
fn draw_form(ui: &mut Ui, state: &mut FormDemo) {
    fixture_surface(ui, 660.0);
    ui.horizontal(|ui| {
        for (title, layout) in [
            ("Horizontal", FormLayout::Horizontal),
            ("Vertical", FormLayout::Vertical),
            ("Inline", FormLayout::Inline),
        ] {
            if ui.add(Button::new(title)).clicked() {
                state.layout = layout;
            }
        }
    });
    ui.add_space(16.0);
    let fields = [
        FormField {
            name: "name",
            label: "Name",
            required: true,
            value: |value: &mut Profile| &mut value.name,
            rules: &[|value: &Profile| {
                value.name.is_empty().then(|| FormIssue {
                    status: InputStatus::Error,
                    message: "Enter a name".into(),
                })
            }],
            trigger: FormTrigger::Submit,
            dependencies: &[],
        },
        FormField {
            name: "note",
            label: "Description",
            required: false,
            value: |value: &mut Profile| &mut value.note,
            rules: &[],
            trigger: FormTrigger::Change,
            dependencies: &[],
        },
    ];
    if let Some(event) = (ControlledForm {
        id: Id::unique("profile-layout"),
        fields: &fields,
        enabled: true,
    })
    .show_with_layout(
        ui,
        &mut state.form,
        FormLayoutOptions {
            layout: state.layout,
            label_width: 150.0,
            input_width: 140.0,
            required_mark: FormRequiredMark::Optional,
            ..Default::default()
        },
    ) {
        state.event = Some(event);
    }
}

/// Switch layouts, verify field coordinates, and submit a real keyboard edit.
#[test]
fn form_layout_preserves_input_and_places_validation_under_the_control() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 400.0])
        .build_ui_state(
            draw_form,
            FormDemo {
                layout: FormLayout::Horizontal,
                form: FormState::new(Profile::default()),
                event: None,
            },
        );
    let name = harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .rect();
    let note = harness
        .get_by_role_and_label(Role::TextInput, "Description")
        .rect();
    let label = harness.get_by_role_and_label(Role::Label, "Name").rect();
    assert_eq!(name.left(), note.left());
    assert!(label.right() <= name.left());
    capture(&mut harness, "form/06-horizontal");

    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    assert_eq!(harness.state().event, Some(FormEvent::Invalid));
    let issue = harness.get_by_label("Enter a name").rect();
    assert_eq!(issue.left(), name.left());
    assert!(issue.top() >= name.bottom());
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Description")
            .rect()
            .top(),
        note.top()
    );
    capture(&mut harness, "form/07-horizontal-validation");

    let field = harness.get_by_role_and_label(Role::TextInput, "Name");
    assert!(field.is_focused());
    assert!(field.accesskit_node().is_required());
    field.type_text("Ada");
    harness.run_steps(2);
    harness.get_by_label("Inline").click();
    harness.run_steps(3);
    let name = harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .rect();
    let note = harness
        .get_by_role_and_label(Role::TextInput, "Description")
        .rect();
    assert!(note.left() > name.right());
    assert_eq!(name.top(), note.top());
    assert_eq!(harness.state().form.values.name, "Ada");
    capture(&mut harness, "form/08-inline");

    harness.get_by_label("Vertical").click();
    harness.run_steps(3);
    let field = harness.get_by_role_and_label(Role::TextInput, "Name");
    let label = harness.get_by_role_and_label(Role::Label, "Name").rect();
    assert_eq!(field.rect().left(), label.left());
    assert!(field.rect().top() > label.bottom());
    capture(&mut harness, "form/09-vertical");
    harness
        .get_by_role_and_label(Role::TextInput, "Name")
        .click();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert_eq!(harness.state().event, Some(FormEvent::Finish));
}

/// Resize a horizontal form and verify its configured surface and size remain active.
#[test]
fn form_presentation_stacks_at_the_viewport_breakpoint() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 310.0])
        .build_ui_state(
            |ui, value| {
                fixture_surface(ui, 330.0);
                FormPresentation {
                    size: Size::Large,
                    variant: InputVariant::Filled,
                    label_align: egui::Align::Min,
                    label_wrap: true,
                    ..Default::default()
                }
                .show(ui, |ui| {
                    egui_antd::form_input_with(
                        ui,
                        "Name on your travel documents",
                        value,
                        true,
                        None,
                        FormLayoutOptions {
                            layout: FormLayout::Horizontal,
                            label_width: 105.0,
                            ..Default::default()
                        },
                    );
                });
            },
            String::new(),
        );
    let label = "Name on your travel documents";
    let input = harness.get_by_role_and_label(Role::TextInput, label).rect();
    let caption = harness.get_by_role_and_label(Role::Label, label).rect();
    assert!(caption.right() <= input.left());
    assert!(caption.height() > input.height());
    assert_eq!(input.height(), 40.0);
    let filled = capture(&mut harness, "form/10-wrapped-large-filled");
    assert_eq!(
        filled
            .get_pixel((input.right() - 12.0) as u32, input.center().y as u32)
            .0,
        [245, 245, 245, 255]
    );
    harness.set_size(egui::vec2(575.0, 310.0));
    harness.run_steps(3);
    let input = harness.get_by_role_and_label(Role::TextInput, label).rect();
    let caption = harness.get_by_role_and_label(Role::Label, label).rect();
    assert_eq!(caption.left(), input.left());
    assert!(caption.bottom() < input.top());
    assert_eq!(input.height(), 40.0);
    capture(&mut harness, "form/11-responsive");
}

/// Show help, persistent guidance and the error glyph while the field remains editable.
#[test]
fn form_item_places_help_and_feedback_around_the_input() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([600.0, 240.0])
        .build_ui_state(
            |ui, value| {
                fixture_surface(ui, 360.0);
                let feedback = if value == "Avery" {
                    FormFeedback::Success
                } else {
                    FormFeedback::Error
                };
                egui_antd::form_input_item(
                    ui,
                    "Passenger",
                    value,
                    FormItemOptions {
                        required: true,
                        help: (feedback == FormFeedback::Error)
                            .then_some("Enter the registered name"),
                        extra: Some("Use the name printed on the ticket"),
                        tooltip: Some("Passenger details are required"),
                        feedback,
                        has_feedback: true,
                    },
                    FormLayoutOptions::default(),
                );
            },
            String::new(),
        );
    let input = harness.get_by_role_and_label(Role::TextInput, "Passenger");
    let input_bounds = input.rect();
    let help = harness.get_by_label("Enter the registered name").rect();
    let extra = harness
        .get_by_label("Use the name printed on the ticket")
        .rect();
    assert!(input.rect().bottom() <= help.top() && help.bottom() <= extra.top());
    let tooltip = harness.get_by_label("About Passenger");
    assert_eq!(
        tooltip.accesskit_node().description().as_deref(),
        Some("Passenger details are required")
    );
    let failed = capture(&mut harness, "form/14-item-help-and-feedback");
    let edge = (input_bounds.center().x as u32, input_bounds.top() as u32);
    assert_eq!(failed.get_pixel(edge.0, edge.1).0, [255, 77, 79, 255]);
    harness
        .get_by_role_and_label(Role::TextInput, "Passenger")
        .click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "Passenger")
        .type_text("Avery");
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Enter the registered name")
            .is_none()
    );
    let success = capture(&mut harness, "form/15-item-success");
    assert_ne!(
        success.get_pixel(edge.0, edge.1),
        failed.get_pixel(edge.0, edge.1)
    );
}

/// Verify feedback color, motion and help placement as the caller controls the validation state.
#[test]
fn form_feedback_animates_validation_and_retains_help_and_extra() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([600.0, 245.0])
        .build_ui_state(
            |ui, state: &mut (String, FormFeedback, bool)| {
                fixture_surface(ui, 360.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Validate")).clicked() {
                        state.1 = FormFeedback::Validating;
                    }
                    if ui.add(Button::new("Approve")).clicked() {
                        state.1 = FormFeedback::Success;
                    }
                    if ui.add(Button::new("Toggle motion")).clicked() {
                        state.2 = !state.2;
                    }
                });
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics {
                        motion: state.2,
                        ..ThemeMetrics::NORMAL
                    },
                    ComponentTokens::current(ui),
                    ComponentDefaults::default(),
                    |ui| {
                        let feedback = state.1;
                        egui_antd::form_input_item(
                            ui,
                            "Account",
                            &mut state.0,
                            FormItemOptions {
                                feedback,
                                has_feedback: true,
                                help: Some(if feedback == FormFeedback::Success {
                                    "Account is available"
                                } else {
                                    "Checking availability"
                                }),
                                extra: Some("Use your account name"),
                                ..Default::default()
                            },
                            FormLayoutOptions::default(),
                        );
                    },
                );
            },
            ("Avery".to_owned(), FormFeedback::None, true),
        );
    harness.get_by_label("Validate").click();
    harness.run_steps(3);
    let input = harness.get_by_role_and_label(Role::TextInput, "Account");
    let bounds = input.rect();
    let icon = Rect::from_min_max(
        egui::pos2(bounds.right() - 9.0, bounds.top() + 5.0),
        egui::pos2(bounds.right() + 9.0, bounds.bottom() - 5.0),
    );
    assert!(input.accesskit_node().is_busy());
    assert_eq!(input.accesskit_node().data().described_by().len(), 2);
    assert!(
        harness
            .get_by_label("Checking availability")
            .rect()
            .bottom()
            <= harness.get_by_label("Use your account name").rect().top()
    );
    let first = capture(&mut harness, "form/34-validating-feedback");
    assert!(form_feedback_has_color(&first, icon, [22, 119, 255, 255]));
    harness.step();
    let next = harness.render().expect("second loading frame");
    assert!(!form_feedback_pixels_match(&first, &next, icon));
    harness.get_by_label("Toggle motion").click();
    harness.run_steps(3);
    let still = harness.render().expect("loading without animation");
    harness.run_steps(12);
    let still_later = harness.render().expect("stationary loading");
    assert!(form_feedback_pixels_match(&still, &still_later, icon));

    harness.get_by_label("Approve").click();
    harness.run_steps(3);
    let input = harness.get_by_role_and_label(Role::TextInput, "Account");
    assert!(!input.accesskit_node().is_busy());
    assert_eq!(input.accesskit_node().data().described_by().len(), 2);
    harness.get_by_label("Account is available");
    let success = capture(&mut harness, "form/35-success-help-and-extra");
    assert!(form_feedback_has_color(&success, icon, [82, 196, 26, 255]));
}

/// Compare the feedback glyph area while ignoring unrelated control animation.
fn form_feedback_pixels_match(first: &RgbaImage, next: &RgbaImage, bounds: Rect) -> bool {
    (bounds.top() as u32..bounds.bottom() as u32).all(|y| {
        (bounds.left() as u32..bounds.right() as u32)
            .all(|x| first.get_pixel(x, y) == next.get_pixel(x, y))
    })
}

/// Find status ink close to the expected color, including antialiased loading strokes.
fn form_feedback_has_color(image: &RgbaImage, bounds: Rect, color: [u8; 4]) -> bool {
    (bounds.top() as u32..bounds.bottom() as u32).any(|y| {
        (bounds.left() as u32..bounds.right() as u32).any(|x| {
            image
                .get_pixel(x, y)
                .0
                .into_iter()
                .zip(color)
                .all(|(actual, expected)| actual.abs_diff(expected) <= 35)
        })
    })
}

/// Toggle form-wide status tags and open the custom information icon with an actual pointer.
#[test]
fn form_label_custom_required_tags_and_tooltip_follow_form_state() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 360.0])
        .build_ui_state(
            |ui, state: &mut (bool, String, String)| {
                fixture_surface(ui, 400.0);
                if ui.add(Button::new("Customize")).clicked() {
                    state.0 = true;
                }
                ui.add_space(12.0);
                let draw_fields = |ui: &mut Ui| {
                    egui_antd::form_with_layout(
                        ui,
                        Id::unique("required-labels"),
                        Default::default(),
                        |ui| {
                            egui_antd::form_input_item(
                                ui,
                                "Field A",
                                &mut state.1,
                                FormItemOptions {
                                    required: true,
                                    tooltip: Some("This is a required field"),
                                    ..Default::default()
                                },
                                FormLayoutOptions {
                                    required_mark: FormRequiredMark::Optional,
                                    ..Default::default()
                                },
                            );
                            let mut tooltip = FormLabelTooltip::new("Tooltip with customize icon");
                            tooltip.icon = OfficialIcon::find("info-circle", IconStyle::Outlined);
                            tooltip.popup.trigger = PopupTrigger::Click;
                            tooltip.popup.placement = egui::RectAlign::RIGHT;
                            tooltip.behavior.triggers = &[];
                            egui_antd::form_input_item_with(
                                ui,
                                "Field B",
                                &mut state.2,
                                FormItemOptions::default(),
                                FormLayoutOptions {
                                    required_mark: FormRequiredMark::Optional,
                                    ..Default::default()
                                },
                                &[],
                                Some(tooltip),
                            );
                        },
                    );
                };
                if state.0 {
                    FormPresentation::default().show_with_required_mark(
                        ui,
                        |_, required, theme| {
                            Some(if required {
                                FormRequiredTag {
                                    text: "Required",
                                    accent: theme.error,
                                }
                            } else {
                                FormRequiredTag {
                                    text: "optional",
                                    accent: theme.warning,
                                }
                            })
                        },
                        draw_fields,
                    );
                } else {
                    FormPresentation::default().show(ui, draw_fields);
                }
            },
            (false, String::new(), String::new()),
        );
    assert!(
        harness
            .query_by_role_and_label(Role::Label, "Required")
            .is_none()
    );
    harness.get_by_label("Customize").click();
    harness.run_steps(3);
    let field = harness.get_by_role_and_label(Role::TextInput, "Field A");
    assert!(field.accesskit_node().is_required());
    let required = harness
        .get_by_role_and_label(Role::Label, "Required")
        .rect();
    let optional = harness
        .get_by_role_and_label(Role::Label, "optional")
        .rect();
    assert!(required.bottom() <= field.rect().top());
    assert!(required.top() < optional.top());
    capture(&mut harness, "form/30-custom-required-tags");

    let tooltip = harness.get_by_label("About Field B");
    let anchor = tooltip.rect();
    assert_eq!(
        tooltip.accesskit_node().description().as_deref(),
        Some("Tooltip with customize icon")
    );
    tooltip.hover();
    harness.run_steps(12);
    assert!(
        harness
            .query_by_label("Tooltip with customize icon")
            .is_none()
    );
    harness.get_by_label("About Field B").click();
    harness.run_steps(12);
    let popup = harness.get_by_label("Tooltip with customize icon").rect();
    assert!(popup.left() > anchor.right());
    capture(&mut harness, "form/31-custom-label-tooltip");
    harness.key_press(Key::Escape);
    harness.run_steps(12);
    assert!(
        harness
            .query_by_label("Tooltip with customize icon")
            .is_none()
    );
}

/// Render two rule errors with a warning and verify that explicit help takes precedence.
#[test]
fn form_item_shows_multiple_messages_and_respects_help_override() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([600.0, 275.0])
        .build_ui_state(
            |ui, state: &mut (String, bool)| {
                fixture_surface(ui, 360.0);
                if ui.add(Button::new("Use custom help")).clicked() {
                    state.1 = true;
                }
                egui_antd::form_input_item_with(
                    ui,
                    "Password",
                    &mut state.0,
                    FormItemOptions {
                        help: state.1.then_some("Review the password requirements"),
                        extra: Some("Use a password you have not used before"),
                        has_feedback: true,
                        ..Default::default()
                    },
                    FormLayoutOptions::default(),
                    &[
                        (InputStatus::Warning, "A longer password is safer"),
                        (InputStatus::Error, "Use at least eight characters"),
                        (InputStatus::Error, "Include a number"),
                    ],
                    None,
                );
            },
            (String::new(), false),
        );
    let first = harness.get_by_label("Use at least eight characters").rect();
    let second = harness.get_by_label("Include a number").rect();
    let warning = harness.get_by_label("A longer password is safer").rect();
    let extra = harness
        .get_by_label("Use a password you have not used before")
        .rect();
    assert!(first.bottom() <= second.top());
    assert!(second.bottom() <= warning.top());
    assert!(warning.bottom() <= extra.top());
    let field = harness.get_by_role_and_label(Role::TextInput, "Password");
    assert_eq!(field.accesskit_node().data().described_by().len(), 4);
    capture(&mut harness, "form/27-item-multiple-messages");
    harness.get_by_label("Use custom help").click();
    harness.run_steps(3);
    harness.get_by_label("Review the password requirements");
    harness.get_by_label("Use a password you have not used before");
    assert!(harness.query_by_label("Include a number").is_none());
    let field = harness.get_by_role_and_label(Role::TextInput, "Password");
    assert_eq!(field.accesskit_node().data().described_by().len(), 2);
}

/// Show metadata on the same line as the filename while maintaining the upload actions.
#[test]
fn upload_extra_stays_inline_and_preserves_file_actions() {
    let failed_name = format!("{}.png", "very-long-file-name-".repeat(8));
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 230.0])
        .build_ui_state(
            |ui, download| {
                fixture_surface(ui, 445.0);
                let files = [
                    UploadFile {
                        id: Id::unique("metadata-file"),
                        name: "private.png".into(),
                        status: UploadStatus::Done,
                    },
                    UploadFile {
                        id: Id::unique("failed-metadata-file"),
                        name: failed_name.clone(),
                        status: UploadStatus::Error,
                    },
                ];
                let result = Upload {
                    id: Id::unique("metadata-upload"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                }
                .show_with(
                    ui,
                    UploadView::Button { label: "Upload" },
                    UploadViewOptions {
                        downloadable: true,
                        file_presentation: Some(&|file| UploadFilePresentation {
                            extra: Some(if file.status == UploadStatus::Error {
                                " (650 KB)"
                            } else {
                                " (1.2 MB)"
                            }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                );
                if result.download.is_some() {
                    *download = result.download;
                }
            },
            None,
        );
    let name = harness.get_by_role_and_label(Role::Label, "private.png");
    assert_eq!(
        name.accesskit_node().description().as_deref(),
        Some("(1.2 MB)")
    );
    let name_bounds = name.rect();
    let failed = harness.get_by_role_and_label(Role::Label, failed_name.as_str());
    assert_eq!(
        failed.accesskit_node().description().as_deref(),
        Some("Upload error. (650 KB)")
    );
    let download = harness.get_by_label("Download private.png");
    assert_eq!(download.rect().center().y, name_bounds.center().y);
    assert!(name_bounds.right() < download.rect().left());
    download.hover();
    harness.run_steps(2);
    capture(&mut harness, "upload/40-inline-metadata");
    harness.get_by_label("Download private.png").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), Some(Id::unique("metadata-file")));
}

/// Render per-file action icons and verify that they dispatch the original file IDs.
#[test]
fn upload_renders_custom_icons_and_keeps_file_actions() {
    let custom_file = Id::unique("custom-upload-action");
    let fallback_file = Id::unique("default-upload-action");
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 230.0])
        .build_ui_state(
            |ui, state: &mut (bool, Option<Id>, Option<Id>)| {
                fixture_surface(ui, 445.0);
                if ui.add(Button::new("Customize")).clicked() {
                    state.0 = true;
                }
                let files = [(custom_file, "release.png"), (fallback_file, "notes.png")].map(
                    |(id, name)| UploadFile {
                        id,
                        name: name.into(),
                        status: UploadStatus::Done,
                    },
                );
                let result = Upload {
                    id: Id::unique("upload-glyphs"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                }
                .show_with(
                    ui,
                    UploadView::Button { label: "Upload" },
                    UploadViewOptions {
                        file_presentation: Some(&|file| {
                            if state.0 && file.id == custom_file {
                                UploadFilePresentation {
                                    remove_icon: OfficialIcon::find("star", IconStyle::Outlined),
                                    download_icon: OfficialIcon::find(
                                        "cloud-download",
                                        IconStyle::Outlined,
                                    ),
                                    ..Default::default()
                                }
                            } else {
                                UploadFilePresentation::default()
                            }
                        }),
                        downloadable: true,
                        ..Default::default()
                    },
                );
                if let Some(UploadAction::Remove(id)) = result.action {
                    state.1 = Some(id);
                }
                if let Some(id) = result.download {
                    state.2 = Some(id);
                }
            },
            (false, None, None),
        );
    let remove = harness.get_by_label("Remove release.png").rect();
    let download = harness.get_by_label("Download release.png").rect();
    harness.get_by_label("release.png").hover();
    harness.run_steps(2);
    let standard = harness.render().expect("standard action glyphs");

    harness.get_by_label("Customize").click();
    harness.run_steps(2);
    harness.get_by_label("release.png").hover();
    harness.run_steps(2);
    let customized = capture(&mut harness, "upload/42-custom-action-icons");
    for bounds in [remove, download] {
        let bounds = bounds.shrink(3.0);
        let changed = (bounds.top() as u32..bounds.bottom() as u32).any(|y| {
            (bounds.left() as u32..bounds.right() as u32)
                .any(|x| standard.get_pixel(x, y) != customized.get_pixel(x, y))
        });
        assert!(changed && has_ink(&customized, bounds));
    }
    harness.get_by_label("Download release.png").click();
    harness.run_steps(2);
    harness.get_by_label("Remove notes.png").click();
    harness.run_steps(2);
    assert_eq!(
        *harness.state(),
        (true, Some(fallback_file), Some(custom_file))
    );
}

/// Wrap the default row with a custom download action, then preview a replacement tile.
#[test]
fn upload_item_renderer_keeps_native_actions_and_picture_previews() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 440.0])
        .build_ui_state(
            |ui, state: &mut (bool, Option<Id>, Option<Id>, Option<egui::TextureHandle>)| {
                fixture_surface(ui, 410.0);
                if ui.add(Button::new("Picture card")).clicked() {
                    state.0 = true;
                }
                let texture = state.3.get_or_insert_with(|| {
                    ui.ctx().load_texture(
                        "custom item photo",
                        egui::ColorImage::filled([40, 40], Color32::LIGHT_BLUE),
                        egui::TextureOptions::LINEAR,
                    )
                });
                let file_id = Id::unique("custom-file");
                let files = [
                    UploadFile {
                        id: file_id,
                        name: "Report.pdf".into(),
                        status: UploadStatus::Done,
                    },
                    UploadFile {
                        id: Id::unique("custom-image"),
                        name: "Photo.png".into(),
                        status: UploadStatus::Done,
                    },
                ];
                let picture = |id| {
                    (id == files[1].id).then(|| UploadPicture {
                        thumbnail: texture.id(),
                        size: egui::vec2(40.0, 40.0),
                        preview: None,
                    })
                };
                let view = if state.0 {
                    UploadView::Pictures {
                        label: "Upload",
                        layout: UploadPictureLayout::PictureCard,
                        image: &picture,
                    }
                } else {
                    UploadView::Button { label: "Upload" }
                };
                let render = |ui: &mut Ui,
                              file: &UploadFile,
                              draw_default: &mut dyn FnMut(&mut Ui),
                              actions: &mut UploadItemActions| {
                    if state.0 && file.id != file_id {
                        actions.preview = Some(ui.add(Button::new("Open photo")));
                    } else {
                        ui.vertical(|ui| {
                            draw_default(ui);
                            if !state.0 && file.id == file_id {
                                actions.download = ui.add(Button::new("Download report")).clicked();
                            }
                        });
                    }
                };
                let upload = Upload {
                    id: Id::unique("custom-upload-item"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                };
                let output = upload.show_with(
                    ui,
                    view,
                    UploadViewOptions {
                        file_presentation: Some(&|file| UploadFilePresentation {
                            file_icon: (file.id == file_id)
                                .then(|| OfficialIcon::find("file-pdf", IconStyle::TwoTone))
                                .flatten(),
                            render_item: Some(&render),
                            ..Default::default()
                        }),
                        downloadable: true,
                        ..Default::default()
                    },
                );
                state.1 = output.download.or(state.1);
                if let Some(UploadAction::Remove(id)) = output.action {
                    state.2 = Some(id);
                }
            },
            (false, None, None, None),
        );
    let name = harness
        .get_by_role_and_label(Role::Label, "Report.pdf")
        .rect();
    let report = harness.get_by_role_and_label(Role::Button, "Download report");
    assert!(report.rect().top() >= name.bottom());
    let frame = capture(&mut harness, "upload/56-custom-item-row");
    let file_icon = Rect::from_min_max(
        egui::pos2(name.left() - 22.0, name.top()),
        egui::pos2(name.left() - 4.0, name.bottom()),
    );
    assert!(has_ink(&frame, file_icon));
    harness
        .get_by_role_and_label(Role::Button, "Download report")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.state().1, Some(Id::unique("custom-file")));
    harness.get_by_label("Remove Photo.png").click();
    harness.run_steps(3);
    assert_eq!(harness.state().2, Some(Id::unique("custom-image")));

    harness
        .get_by_role_and_label(Role::Button, "Picture card")
        .click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_role_and_label(Role::Label, "Photo.png")
            .is_none()
    );
    capture(&mut harness, "upload/57-custom-picture-card");
    harness.get_by_label("Open photo").click();
    harness.run_steps(16);
    harness.get_by_role_and_label(Role::Image, "Photo.png");
    capture(&mut harness, "upload/58-custom-item-preview");
    harness.get_by_label("Close").click();
    harness.run_steps(5);
    assert!(harness.get_by_label("Open photo").is_focused());
}

/// Show Download text on a long-name row, then click it across the list and tile layouts.
#[test]
fn upload_text_download_reserves_space_and_dispatches_through_picture_views() {
    let name = "A long release package name with build metadata and additional details.zip";
    let file_id = Id::unique("text-download");
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 285.0])
        .build_ui_state(
            |ui, state: &mut (Option<UploadPictureLayout>, Option<Id>)| {
                fixture_surface(ui, 445.0);
                if ui.add(Button::new("Picture")).clicked() {
                    state.0 = Some(UploadPictureLayout::Picture);
                }
                if ui.add(Button::new("Picture card")).clicked() {
                    state.0 = Some(UploadPictureLayout::PictureCard);
                }
                if ui.add(Button::new("Picture circle")).clicked() {
                    state.0 = Some(UploadPictureLayout::PictureCircle);
                }
                let files = [UploadFile {
                    id: file_id,
                    name: name.to_owned(),
                    status: UploadStatus::Done,
                }];
                let view = if let Some(layout) = state.0 {
                    UploadView::Pictures {
                        label: "Upload",
                        layout,
                        image: &|_| None,
                    }
                } else {
                    UploadView::Button { label: "Upload" }
                };
                let result = Upload {
                    id: Id::unique("text-download-gallery"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                }
                .show_with(
                    ui,
                    view,
                    UploadViewOptions {
                        file_presentation: Some(&|_| UploadFilePresentation {
                            download_text: Some("Download"),
                            ..Default::default()
                        }),
                        downloadable: true,
                        ..Default::default()
                    },
                );
                state.1 = result.download.or(state.1);
            },
            (None, None),
        );
    let action = format!("Download {name}");
    let remove_label = format!("Remove {name}");
    for (mode, screenshot, tile) in [
        (None, "upload/44-download-text", false),
        (Some("Picture"), "upload/45-picture-download-text", false),
        (Some("Picture card"), "upload/46-card-download-text", true),
        (
            Some("Picture circle"),
            "upload/50-circle-download-text",
            true,
        ),
    ] {
        if let Some(mode) = mode {
            harness.get_by_label(mode).click();
            harness.run_steps(3);
        }
        let button = harness.get_by_role_and_label(Role::Button, action.as_str());
        let bounds = button.rect();
        assert!(bounds.width() > 40.0);
        assert!(bounds.right() <= harness.get_by_label(remove_label.as_str()).rect().left());
        if !tile {
            assert!(
                harness
                    .get_by_role_and_label(Role::Label, name)
                    .rect()
                    .right()
                    <= bounds.left()
            );
        }
        button.hover();
        harness.run_steps(3);
        let frame = capture(&mut harness, screenshot);
        if !tile {
            assert!(has_ink(&frame, bounds.shrink(4.0)));
        }
        harness.get_by_label(action.as_str()).click();
        harness.run_steps(3);
        assert_eq!(harness.state().1, Some(file_id));
        harness.state_mut().1 = None;
    }
}

/// Request a retry for a failed ID and display the host's next transfer state.
#[test]
fn upload_retry_routes_the_failed_id_to_the_host() {
    let file_id = Id::unique("retry-queue");
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 240.0])
        .build_ui_state(
            move |ui, status| {
                fixture_surface(ui, 440.0);
                let files = [UploadFile {
                    id: file_id,
                    name: "private.png".into(),
                    status: *status,
                }];
                let result = Upload {
                    id: Id::unique("retry-upload"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                }
                .show_with(
                    ui,
                    UploadView::Button { label: "Upload" },
                    UploadViewOptions {
                        presentation: UploadPresentation {
                            error_message: Some(|id| {
                                (id == Id::unique("retry-queue")).then_some("Server Error 500")
                            }),
                            show_retry: Some(|_| true),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                if result.retry == Some(file_id) {
                    *status = UploadStatus::Uploading(0.5);
                    ui.ctx().request_repaint();
                }
            },
            UploadStatus::Error,
        );
    let failed = harness.get_by_role_and_label(Role::Label, "private.png");
    assert_eq!(
        failed.accesskit_node().description().as_deref(),
        Some("Server Error 500")
    );
    capture(&mut harness, "upload/36-retry-ready");
    harness.get_by_label("Retry private.png").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), UploadStatus::Uploading(0.5));
    assert!(harness.query_by_label("Retry private.png").is_none());
    harness.get_by_role_and_label(Role::ProgressIndicator, "private.png");
    capture(&mut harness, "upload/37-retry-progress");
}

/// Insert, reorder and remove nested rows while retaining validation by stable editor identity.
#[test]
fn form_nested_fields_follow_list_order_and_submit_structured_values() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Nested fields").click();
    harness.run_steps(3);
    harness.get_by_label("Add user row").click();
    harness.run_steps(3);
    for (index, label, value) in [
        (0, "User name", "Avery"),
        (0, "Confirm name", "Avery"),
        (1, "User name", "Blake"),
        (1, "Confirm name", "Blake"),
    ] {
        edit_nested_form_field(&mut harness, index, label, value, false);
    }
    let source = harness.get_by_label("Drag row 1").rect().center();
    let target = harness.get_by_label("Drag row 2").rect().center();
    harness.hover_at(source);
    harness.run_steps(2);
    pointer(&harness, source, true);
    harness.run_steps(2);
    harness.hover_at(target);
    harness.run_steps(3);
    capture(&mut harness, "form/official-list-dragging");
    pointer(&harness, target, false);
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Users saved: Blake, Avery. Invitations: off.");
    capture(&mut harness, "form/official-list-dragged");
    harness.get_by_label("Move row 2 up").click();
    harness.run_steps(3);

    harness.get_by_label("Move row 2 up").click();
    harness.run_steps(3);
    harness.get_by_label("Send invitations").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Users saved: Blake, Avery. Invitations: on.");
    capture(&mut harness, "form/50-nested-reordered-submit");

    edit_nested_form_field(&mut harness, 0, "User name", "Casey", true);
    harness.get_by_label("Names must match");
    capture(&mut harness, "form/51-nested-dependency-error");
    harness.get_by_label("Remove row 1").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Users saved: Avery. Invitations: on.");
    assert!(harness.query_by_label("Names must match").is_none());
    capture(&mut harness, "form/52-nested-removed-submit");
}

/// Reset one field and submit with optional controls unmounted and mounted again.
#[test]
fn form_resets_only_the_selected_path_and_preserves_configured_values() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Field controls").click();
    harness.run_steps(3);
    edit_nested_form_field(&mut harness, 0, "Nickname", "Ace", false);
    edit_nested_form_field(&mut harness, 0, "Details", "Temporary", true);
    edit_nested_form_field(&mut harness, 0, "Note", " ", true);
    harness.get_by_label("Enter a note");
    capture(&mut harness, "form/56-field-reset-error");

    harness.get_by_label("Reset note").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Enter a note").is_none());
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Saved note: Welcome. Nickname: Ace. Details: Temporary.");
    capture(&mut harness, "form/57-field-reset-selective");

    harness.get_by_label("Show additional fields").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Nickname")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Details")
            .is_none()
    );
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Saved note: Welcome. Nickname: —. Details: —.");
    capture(&mut harness, "form/58-field-preserve-hidden");

    harness.get_by_label("Show additional fields").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Saved note: Welcome. Nickname: Ace. Details: Default details.");
    capture(&mut harness, "form/59-field-preserve-restored");
}

/// Round-trip a numeric initial timestamp through a real DatePicker before submitting its normalized string.
#[test]
fn form_transforms_date_events_to_normalized_timestamp_strings() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Date value").click();
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::ComboBox, "2024-01-01");
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted timestamp: 1704067200000 (number)");
    capture(&mut harness, "form/64-timestamp-initial");

    harness
        .get_by_role_and_label(Role::ComboBox, "2024-01-01")
        .click();
    harness.run_steps(5);
    harness.get_by_role_and_label(Role::Button, "15").click();
    harness.run_steps(5);
    harness.get_by_role_and_label(Role::ComboBox, "2024-01-15");
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted timestamp: 1705276800000 (string)");
    capture(&mut harness, "form/65-timestamp-normalized");

    harness
        .get_by_role_and_label(Role::Button, "Clear date")
        .click();
    harness.run_steps(3);
    harness.get_by_role_and_label(Role::ComboBox, "Select date");
    harness.get_by_label("Select a date");
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Submitted timestamp: 1705276800000 (string)")
            .is_none()
    );
    let picker = harness
        .get_by_role_and_label(Role::ComboBox, "Select date")
        .rect();
    let image = capture(&mut harness, "form/66-timestamp-cleared");
    let border = Rect::from_min_max(
        picker.left_top() + vec2(8.0, 0.0),
        picker.right_top() + vec2(-8.0, 2.0),
    );
    assert!(form_feedback_has_color(&image, border, [255, 77, 79, 255]));
}

/// Exercise the official basic, mixed layout and disabled form scenarios.
#[test]
fn form_official_basic_layout_and_disabled_examples() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 1800.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    capture(&mut harness, "form/official-basic");
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Please input your username!");
    harness.get_by_label("Please input your password!");
    capture(&mut harness, "form/official-basic-invalid");
    edit_nested_form_field(&mut harness, 0, "Username", "Avery", false);
    harness.get_by_label("Show password").click();
    harness.run_steps(3);
    edit_nested_form_field(&mut harness, 0, "Password", "demopass", false);
    harness.get_by_label("Hide password").click();
    harness.run_steps(3);
    harness.get_by_label("Remember me").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted Avery. Remember me: false.");
    capture(&mut harness, "form/official-basic-submitted");

    harness.get_by_label("Mixed layout").click();
    harness.run_steps(3);
    let vertical = harness
        .query_all_by_role_and_label(Role::TextInput, "vertical")
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    let horizontal = harness
        .query_all_by_role_and_label(Role::TextInput, "horizontal")
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    assert_eq!(vertical.len(), 2);
    assert_eq!(horizontal.len(), 2);
    assert!(vertical[0].left() < horizontal[0].left());
    assert!(vertical[1].left() < horizontal[1].left());
    edit_nested_form_field(&mut harness, 0, "vertical", "Stacked", false);
    edit_nested_form_field(&mut harness, 1, "horizontal", "Aligned", false);
    capture(&mut harness, "form/official-mixed-layout");

    harness.get_by_label("Disabled").click();
    harness.run_steps(3);
    for (role, label) in [
        (Role::ComboBox, "Select"),
        (Role::ComboBox, "TreeSelect"),
        (Role::ComboBox, "Cascader"),
        (Role::ComboBox, "Select date"),
        (Role::ComboBox, "Start date"),
        (Role::SpinButton, "InputNumber"),
        (Role::RadioButton, "Apple"),
        (Role::Button, "Upload"),
        (Role::Button, "ColorPicker"),
        (Role::Slider, "Slider"),
    ] {
        let node = harness.get_by_role_and_label(role, label);
        assert!(node.accesskit_node().is_disabled(), "{label}");
    }
    assert!(
        harness
            .get_by_role_and_label(Role::TextInput, "Input")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        harness
            .get_by_role_and_label(Role::Button, "Button")
            .accesskit_node()
            .is_disabled()
    );
    for (label, expanded, selected) in [
        ("Parent 1", Some(true), false),
        ("Child 1-1", Some(false), true),
        ("Child 1-2", None, false),
        ("Parent 2", Some(true), false),
        ("Child 2-1", None, false),
    ] {
        let node = harness.get_by_role_and_label(Role::TreeItem, label);
        assert_eq!(node.accesskit_node().data().is_expanded(), expanded);
        assert_eq!(node.accesskit_node().is_selected(), Some(selected));
    }
    for (label, checked) in [
        ("Check Parent 1", egui::accesskit::Toggled::Mixed),
        ("Check Child 1-1", egui::accesskit::Toggled::True),
        ("Check Child 1-2", egui::accesskit::Toggled::False),
        ("Check Parent 2", egui::accesskit::Toggled::True),
        ("Check Child 2-1", egui::accesskit::Toggled::True),
    ] {
        let node = harness.get_by_role_and_label(Role::CheckBox, label);
        assert!(node.accesskit_node().is_disabled());
        assert_eq!(node.accesskit_node().toggled(), Some(checked));
    }
    assert!(
        harness
            .query_by_role_and_label(Role::TreeItem, "Grandchild 1-1-1")
            .is_none()
    );
    capture(&mut harness, "form/official-disabled");
    harness.get_by_label("Form disabled").click();
    harness.run_steps(3);
    assert!(
        !harness
            .get_by_role_and_label(Role::TextInput, "Input")
            .accesskit_node()
            .is_disabled()
    );
    edit_nested_form_field(&mut harness, 0, "Input", "Editable", false);
    harness
        .get_by_role_and_label(Role::CheckBox, "Checkbox")
        .click();
    harness.run_steps(3);
    capture(&mut harness, "form/official-disabled-enabled");
}

/// Exercise named paths, watched values, quiet validation and conditional requirements.
#[test]
fn form_official_watches_paths_and_validates_on_demand() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Watch").click();
    harness.run_steps(3);
    edit_nested_form_field(
        &mut harness,
        0,
        "Name (Watch to trigger rerender)",
        "Avery",
        false,
    );
    harness.get_by_label("Name Value: Avery");
    harness.get_by_label("Custom Value: name: Avery");
    let age = harness.get_by_role_and_label(Role::SpinButton, "Age (Not Watch)");
    age.click();
    harness.run_steps(3);
    harness
        .get_by_role_and_label(Role::SpinButton, "Age (Not Watch)")
        .type_text("32");
    harness.run_steps(3);
    harness.get_by_label("Name Value: Avery");
    harness.get_by_label("Custom Value: name: Avery");
    capture(&mut harness, "form/official-watch");

    harness.get_by_label("Field paths").click();
    harness.run_steps(3);
    for (field, value) in [("First Name", "Avery"), ("Last Name", "Ng"), ("Age", "32")] {
        edit_nested_form_field(&mut harness, 0, field, value, false);
    }
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted Avery Ng. Age: 32.");
    capture(&mut harness, "form/official-field-paths");

    harness.get_by_label("Validate only").click();
    harness.run_steps(3);
    assert!(
        harness
            .get_by_label("Submit")
            .accesskit_node()
            .is_disabled()
    );
    edit_nested_form_field(&mut harness, 0, "Name", "Avery", false);
    harness.key_press(Key::Enter);
    harness.run_steps(3);
    assert!(
        harness
            .get_by_label("Submit")
            .accesskit_node()
            .is_disabled()
    );
    assert!(harness.query_by_label("Enter a value").is_none());
    capture(&mut harness, "form/official-validate-only");
    edit_nested_form_field(&mut harness, 0, "Age", "32", false);
    assert!(
        !harness
            .get_by_label("Submit")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Values submitted");
    harness.get_by_label("Reset").click();
    harness.run_steps(3);
    assert!(
        harness
            .get_by_label("Submit")
            .accesskit_node()
            .is_disabled()
    );

    harness.get_by_label("Dynamic rule").click();
    harness.run_steps(3);
    harness.get_by_label("Nickname is required").click();
    harness.run_steps(3);
    harness.get_by_label("Please input your nickname");
    capture(&mut harness, "form/official-dynamic-rule");
    harness.get_by_label("Nickname is required").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_label("Please input your nickname")
            .is_none()
    );
    harness.get_by_label("Check").click();
    harness.run_steps(3);
    harness.get_by_label("Please input your name");
}

/// Revalidate the dependent password and show both stored values in the preview.
#[test]
fn form_official_dependencies_refresh_after_revalidation() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 790.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    for page in ["Examples", "Dependencies"] {
        harness.get_by_label(page).click();
        harness.run_steps(4);
    }
    edit_nested_form_field(&mut harness, 0, "Password", "First", false);
    edit_nested_form_field(&mut harness, 0, "Confirm Password", "First", false);
    let snapshot = "{\n  \"password\": \"First\",\n  \"password2\": \"First\"\n}";
    harness.get_by_label(snapshot);
    edit_nested_form_field(&mut harness, 0, "Password", "Second", true);
    harness.get_by_label("{\n  \"password\": \"Second\",\n  \"password2\": \"First\"\n}");
    harness.get_by_label("The new password that you entered do not match!");
    capture(&mut harness, "form/official-dependencies-stable");
    edit_nested_form_field(&mut harness, 0, "Confirm Password", "Second", true);
    assert!(harness.query_by_label(snapshot).is_none());
    assert!(
        harness
            .query_by_label("The new password that you entered do not match!")
            .is_none()
    );
    capture(&mut harness, "form/official-dependencies-updated");
}

/// Let a format warning submit, reject short values, and refill a valid URL.
#[test]
fn form_official_nonblocking_warning_respects_other_validation_rules() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 730.0])
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    for page in ["Examples", "Warning only"] {
        harness.get_by_label(page).click();
        harness.run_steps(4);
    }
    edit_nested_form_field(&mut harness, 0, "URL", "abcdef", false);
    harness
        .get_by_role_and_label(Role::Button, "Submit")
        .click();
    harness.run_steps(12);
    harness.get_by_label("'url' is not a valid url");
    harness.get_by_label("Submit success!");
    capture(&mut harness, "form/official-warning-submitted");
    edit_nested_form_field(&mut harness, 0, "URL", "abc", true);
    harness
        .get_by_role_and_label(Role::Button, "Submit")
        .click();
    harness.run_steps(12);
    harness.get_by_label("'url' must be at least 6 characters");
    let error = harness
        .get_by_label("'url' must be at least 6 characters")
        .rect();
    let warning = harness.get_by_label("'url' is not a valid url").rect();
    assert!(warning.top() >= error.bottom());
    harness.get_by_label("Submit failed!");
    capture(&mut harness, "form/official-warning-blocked");
    harness.get_by_role_and_label(Role::Button, "Fill").click();
    harness.run_steps(5);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "URL")
            .value()
            .as_deref(),
        Some("https://taobao.com/")
    );
    assert!(
        harness
            .query_by_label("'url' must be at least 6 characters")
            .is_none()
    );
    assert!(harness.query_by_label("'url' is not a valid url").is_none());
}

/// Exercise inherited form appearance and validation with a caller-owned numeric value.
#[test]
fn form_official_applies_size_variant_and_host_validation() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1140.0, 980.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Size").click();
    harness.run_steps(3);
    for (label, height) in [("Small", 24.0), ("Medium", 32.0), ("Large", 40.0)] {
        harness.get_by_label(label).click();
        harness.run_steps(3);
        for (role, field) in [
            (Role::TextInput, "Input"),
            (Role::SpinButton, "InputNumber"),
            (Role::ComboBox, "Select date"),
            (Role::ComboBox, "Select"),
            (Role::ComboBox, "TreeSelect"),
            (Role::ComboBox, "Cascader"),
            (Role::Button, "Button"),
        ] {
            assert!(
                (harness.get_by_role_and_label(role, field).rect().height() - height).abs() <= 1.0
            );
        }
        capture(
            &mut harness,
            &format!("form/official-size-{}", label.to_lowercase()),
        );
    }

    harness.get_by_label("Variant").click();
    harness.run_steps(3);
    let mut variants = Vec::new();
    for variant in ["outlined", "filled", "borderless", "underlined"] {
        harness.get_by_label(variant).click();
        harness.run_steps(3);
        let field = harness
            .get_by_role_and_label(Role::TextInput, "Input")
            .rect();
        let image = capture(&mut harness, &format!("form/official-variant-{variant}"));
        let x = field.center().x as u32;
        variants.push([
            image.get_pixel(x, field.top() as u32).0,
            image.get_pixel(x, field.center().y as u32).0,
            image.get_pixel(x, field.bottom() as u32 - 1).0,
        ]);
    }
    for (index, pixels) in variants.iter().enumerate() {
        assert!(!variants[..index].contains(pixels), "variant {index}");
    }
    harness
        .get_by_role_and_label(Role::Button, "Submit")
        .click();
    harness.run_steps(3);
    assert_eq!(harness.query_all_by_label("Please input!").count(), 9);

    harness.get_by_label("Host validation").click();
    harness.run_steps(3);
    let field = harness.get_by_role_and_label(Role::SpinButton, "Prime between 8 & 12");
    field.click();
    harness.run_steps(3);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(3);
    harness.get_by_label("The prime between 8 and 12 is 11!");
    capture(&mut harness, "form/official-host-validation-error");
    harness.key_press(Key::ArrowUp);
    harness.run_steps(3);
    harness.get_by_label("A prime is a natural number greater than 1 that has no positive divisors other than 1 and itself.");
    capture(&mut harness, "form/official-host-validation-success");
}

/// Verify an invalid modal submission stays open, a valid one saves, and cancellation clears the draft.
#[test]
fn form_official_modal_keeps_validation_visible_and_discards_closed_drafts() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1220.0, 680.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Collection").click();
    harness.run_steps(3);
    harness.get_by_label("New Collection").click();
    harness.run_steps(20);
    harness.get_by_label("Create").click();
    harness.run_steps(5);
    harness.get_by_label("Please input the title of collection!");
    capture(&mut harness, "form/official-modal-invalid");
    edit_nested_form_field(&mut harness, 0, "Title", "Tools", false);
    edit_nested_form_field(&mut harness, 0, "Description", "Daily references", false);
    harness.get_by_label("Private").click();
    harness.run_steps(3);
    harness.get_by_label("Create").click();
    harness.run_steps(20);
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Title")
            .is_none()
    );
    harness.get_by_label("Created Tools. Description: Daily references. Visibility: private.");
    capture(&mut harness, "form/official-modal-created");
    harness.get_by_label("New Collection").click();
    harness.run_steps(20);
    edit_nested_form_field(&mut harness, 0, "Title", "Cancelled", false);
    harness.get_by_label("Cancel").click();
    harness.run_steps(20);
    harness.get_by_label("New Collection").click();
    harness.run_steps(20);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Title")
            .value()
            .as_deref(),
        Some("")
    );
    capture(&mut harness, "form/official-modal-reopened");
}

/// Verify blur, debounce and ordered failure behavior from the official validation trigger example.
#[test]
fn form_official_validates_on_blur_after_debounce_and_in_order() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([760.0, 610.0])
        .with_step_dt(0.01)
        .build_ui_state(
            draw_official_validation,
            AsyncFormState::new([String::new(), String::new(), String::new()]),
        );
    for (field, value) in [
        ("Field A", "abcd"),
        ("Field B", "abcd"),
        ("Field C", "abcd"),
    ] {
        harness
            .get_by_role_and_label(Role::TextInput, field)
            .click();
        harness.run_steps(2);
        harness
            .get_by_role_and_label(Role::TextInput, field)
            .type_text(value);
        harness.run_steps(4);
        if field == "Field A" {
            assert!(
                harness
                    .query_by_label("'field_a' cannot be longer than 3 characters")
                    .is_none()
            );
        }
    }
    harness.get_by_label("'field_a' cannot be longer than 3 characters");
    harness.get_by_label("Continue input to exceed 6 chars");
    assert!(
        harness
            .query_by_label("'field_b' cannot be longer than 3 characters")
            .is_none()
    );
    capture(&mut harness, "form/official-validate-trigger-pending");
    harness
        .get_by_role_and_label(Role::TextInput, "Field C")
        .type_text("efg");
    harness.run_steps(5);
    harness.get_by_label("'field_c' cannot be longer than 6 characters");
    assert!(
        harness
            .query_by_label("Continue input to exceed 6 chars")
            .is_none()
    );
    harness.run_steps(105);
    harness.get_by_label("'field_b' cannot be longer than 3 characters");
    capture(&mut harness, "form/official-validate-trigger-completed");
}

/// Dispatch local validation using the asynchronous Form path. Example: Field B defers its 3-character rule.
fn draw_official_validation(ui: &mut Ui, state: &mut AsyncFormState<[String; 3]>) {
    fixture_surface(ui, 600.0);
    egui_antd::alert_with(
        ui,
        "Use 'max' rule, continue type chars to see it",
        None,
        egui_antd::AlertOptions::default(),
        |_| (),
    );
    ui.add_space(16.0);
    let fields = [
        FormField {
            name: "field_a",
            label: "Field A",
            required: false,
            value: |values: &mut [String; 3]| &mut values[0],
            rules: &[],
            trigger: FormTrigger::Blur,
            dependencies: &[],
        },
        FormField {
            name: "field_b",
            label: "Field B",
            required: false,
            value: |values: &mut [String; 3]| &mut values[1],
            rules: &[],
            trigger: FormTrigger::Change,
            dependencies: &[],
        },
        FormField {
            name: "field_c",
            label: "Field C",
            required: false,
            value: |values: &mut [String; 3]| &mut values[2],
            rules: &[],
            trigger: FormTrigger::Change,
            dependencies: &[],
        },
    ];
    let settings = [
        AsyncFormField {
            name: "field_a",
            debounce: Duration::ZERO,
            rule_count: 1,
            mode: FormValidationMode::All,
        },
        AsyncFormField {
            name: "field_b",
            debounce: Duration::from_secs(1),
            rule_count: 1,
            mode: FormValidationMode::All,
        },
        AsyncFormField {
            name: "field_c",
            debounce: Duration::ZERO,
            rule_count: 2,
            mode: FormValidationMode::First,
        },
    ];
    let output = ControlledForm {
        id: Id::unique("official trigger"),
        fields: &fields,
        enabled: true,
    }
    .show_async_with_actions(
        ui,
        state,
        &settings,
        FormLayoutOptions {
            input_width: 600.0,
            ..Default::default()
        },
        |_, _| None,
    );
    for request in output.requests {
        let (field, max, message) = match (request.field.as_str(), request.rule) {
            ("field_a", _) => (0, 3, "'field_a' cannot be longer than 3 characters"),
            ("field_b", _) => (1, 3, "'field_b' cannot be longer than 3 characters"),
            ("field_c", 0) => (2, 6, "'field_c' cannot be longer than 6 characters"),
            _ => (2, 3, "Continue input to exceed 6 chars"),
        };
        let issue = (request.values[field].chars().count() > max).then(|| FormIssue {
            status: InputStatus::Error,
            message: message.into(),
        });
        state.complete(ui.ctx(), request, issue);
    }
}

/// Exercise explicit field scrolling and the focus of the first error after submitting.
#[test]
fn form_official_scrolls_to_the_field_and_first_error() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1290.0, 400.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Scroll to field").click();
    harness.run_steps(3);
    harness.get_by_label("Scroll to Bio").click();
    harness.run_steps(30);
    let bio = harness.get_by_label("Bio");
    assert!(bio.rect().top() < 360.0);
    assert!(!bio.is_focused());
    capture(&mut harness, "form/official-scroll-to-bio");
    harness.get_by_label("Submit").scroll_to_me();
    harness.run_steps(30);
    harness.get_by_label("Submit").click();
    harness.run_steps(30);
    let username = harness.get_by_role_and_label(Role::TextInput, "UserName");
    assert!(username.is_focused());
    assert!(username.rect().top() < 360.0);
    harness.get_by_label("'username' is required");
    capture(&mut harness, "form/official-scroll-to-error");
}

/// Check nested list values after removing a sibling card and its child rows.
#[test]
fn form_official_nested_cards_retain_values_after_removal() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1420.0, 760.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Nested cards").click();
    harness.run_steps(3);
    harness.get_by_label("+ Add Item").click();
    harness.run_steps(3);
    for (index, title) in [(0, "Alpha"), (1, "Beta")] {
        edit_nested_form_field(&mut harness, index, "Name", title, false);
        harness
            .query_all_by_label("Add Sub Item")
            .nth(index)
            .expect("add subitem")
            .click();
        harness.run_steps(3);
    }
    for (index, first, second) in [(0, "one", "two"), (1, "three", "four")] {
        edit_nested_form_field(&mut harness, index, "first", first, false);
        edit_nested_form_field(&mut harness, index, "second", second, false);
    }
    harness.get_by_label("Beta: [three / four]");
    capture(&mut harness, "form/official-nested-cards-added");
    harness.get_by_label("Remove item 1").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Alpha: [one / two]").is_none());
    harness.get_by_label("Beta: [three / four]");
    capture(&mut harness, "form/official-nested-cards-shifted");
    harness.get_by_label("Remove row 1").click();
    harness.run_steps(3);
    harness.get_by_label("Beta: []");
    capture(&mut harness, "form/official-nested-cards-removed");
}

/// Exercise disabled submit, required prompts, and composite number-and-currency submission.
#[test]
fn form_official_login_and_composite_price() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1590.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Inline login").click();
    harness.run_steps(3);
    assert!(
        harness
            .get_by_label("Log in")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "form/official-inline-login-disabled");
    edit_nested_form_field(&mut harness, 0, "Username", "Avery", false);
    let password = harness.get_by_role_and_label(Role::PasswordInput, "Password");
    password.click();
    harness.run_steps(3);
    harness
        .get_by_role_and_label(Role::PasswordInput, "Password")
        .type_text("demo");
    harness.run_steps(3);
    harness.get_by_label("Log in").click();
    harness.run_steps(3);
    harness.get_by_label("Signed in as Avery.");
    capture(&mut harness, "form/official-inline-login-submitted");

    harness.get_by_label("Login").click();
    harness.run_steps(3);
    harness.get_by_label("Log in").click();
    harness.run_steps(3);
    harness.get_by_label("Please input your Username!");
    harness.get_by_label("Please input your Password!");
    capture(&mut harness, "form/official-login-invalid");
    edit_nested_form_field(&mut harness, 0, "Username", "Avery", false);
    harness
        .get_by_role_and_label(Role::PasswordInput, "Password")
        .click();
    harness.run_steps(3);
    harness
        .get_by_role_and_label(Role::PasswordInput, "Password")
        .type_text("demo");
    harness.run_steps(3);
    harness.get_by_label("Remember me").click();
    harness.run_steps(3);
    harness.get_by_label("Log in").click();
    harness.run_steps(3);
    harness.get_by_label("Signed in as Avery.");
    capture(&mut harness, "form/official-login-submitted");

    harness.get_by_label("Price control").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Price must be greater than zero!");
    capture(&mut harness, "form/official-price-invalid");
    edit_nested_form_field(&mut harness, 0, "Price", "24", true);
    harness
        .get_by_role_and_label(Role::ComboBox, "Currency")
        .click();
    harness.run_steps(10);
    harness.get_by_label("Dollar").click();
    harness.run_steps(10);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted price: 24 dollar.");
    capture(&mut harness, "form/official-price-submitted");
}

/// Confirm that field values and validation metadata remain readable in the parent form owner.
#[test]
fn form_official_reports_global_state() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 540.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Global state").click();
    harness.run_steps(3);
    harness.get_by_label("username: \"Ant Design\" · touched: false");
    edit_nested_form_field(&mut harness, 0, "Email", "avery@example.com", true);
    harness.get_by_label("profile.email: \"avery@example.com\" · touched: true");
    harness
        .get_by_role_and_label(Role::TextInput, "Username")
        .click();
    harness.run_steps(3);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run_steps(3);
    harness.get_by_label("username: \"\" · touched: true");
    assert!(harness.query_all_by_label("Username is required!").count() >= 2);
    capture(&mut harness, "form/official-global-state");
}

/// Confirm the extra criteria survive collapsing and reset clears text while restoring Select defaults.
#[test]
fn form_official_advanced_search_retains_hidden_criteria_until_reset() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([1230.0, 850.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Advanced search").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Field 9")
            .is_none()
    );
    harness.get_by_label("Search").click();
    harness.run_steps(3);
    assert_eq!(harness.query_all_by_label("Input something!").count(), 4);
    harness.get_by_label("Collapse").click();
    harness.run_steps(3);
    for (field, value) in [("Field 0", "Avery"), ("Field 9", "Tools")] {
        edit_nested_form_field(&mut harness, 0, field, value, false);
    }
    capture(&mut harness, "form/official-search-expanded");
    harness.get_by_label("Collapse").click();
    harness.run_steps(3);
    assert!(
        harness
            .query_by_role_and_label(Role::TextInput, "Field 9")
            .is_none()
    );
    capture(&mut harness, "form/official-search-collapsed");
    harness.get_by_label("Collapse").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Field 9")
            .value()
            .as_deref(),
        Some("Tools")
    );
    harness.get_by_label("Clear").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .get_by_role_and_label(Role::TextInput, "Field 9")
            .value()
            .as_deref(),
        Some("")
    );
    assert!(harness.query_by_label("Input something!").is_none());
    capture(&mut harness, "form/official-search-reset");
}

/// Bind independent values under shared visual labels, then submit the resulting address.
#[test]
fn form_official_compound_fields_submit_structured_values() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Examples").click();
    harness.run_steps(3);
    harness.get_by_label("Compound fields").click();
    harness.run_steps(3);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    for message in [
        "Username is required",
        "Province is required",
        "Street is required",
    ] {
        harness.get_by_label(message);
    }
    let province = harness.get_by_label("Province is required").rect();
    let street = harness.get_by_label("Street is required").rect();
    assert!((province.left() - street.left()).abs() < 1.0);
    assert!(street.top() >= province.bottom());
    capture(&mut harness, "form/official-compound-fields-invalid");
    for (field, text) in [
        ("Please input", "Avery"),
        ("Input street", "Main Street"),
        ("Input birth year", "1990"),
        ("Input birth month", "07"),
    ] {
        edit_nested_form_field(&mut harness, 0, field, text, false);
    }
    harness
        .get_by_role_and_label(Role::ComboBox, "Select province")
        .click();
    harness.run_steps(5);
    harness.get_by_label("Zhejiang").click();
    harness.run_steps(5);
    harness.get_by_label("Submit").click();
    harness.run_steps(3);
    harness.get_by_label("Submitted Avery · Zhejiang, Main Street · 1990-07");
    capture(&mut harness, "form/official-compound-fields-submitted");
}

/// Exercise every temporal editor and assert its formatted value after a successful submit.
#[test]
fn form_official_time_controls_validate_and_submit_formatted_values() {
    use chrono::Datelike;

    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 760.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    let click = |harness: &mut Harness<'_, ui::Gallery>, label: &str| {
        harness.get_by_label(label).click();
        harness.run_steps(4);
    };
    click(&mut harness, "Examples");
    click(&mut harness, "Time-related controls");
    click(&mut harness, "Submit");
    assert_eq!(harness.query_all_by_label("Please select time!").count(), 6);
    capture(&mut harness, "form/official-time-controls-invalid");

    let month = chrono::Local::now().date_naive();
    let day = |number| month.with_day(number).expect("valid day");
    let range = |harness: &mut Harness<'_, ui::Gallery>, index| {
        harness
            .query_all_by_label("Start date")
            .nth(index)
            .expect("range start")
            .click();
        harness.run_steps(4);
    };
    click(&mut harness, "Select date");
    click(&mut harness, "15");
    click(&mut harness, "Select date and time");
    click(&mut harness, "15");
    click(&mut harness, "Hour 02");
    click(&mut harness, "Set date and time");
    click(&mut harness, "Select month");
    click(&mut harness, "June");
    range(&mut harness, 0);
    click(&mut harness, "15");
    click(&mut harness, "16");
    range(&mut harness, 0);
    click(&mut harness, "15");
    click(&mut harness, "Hour 02");
    click(&mut harness, "Set start date and time");
    click(&mut harness, "16");
    click(&mut harness, "Hour 03");
    click(&mut harness, "Set end date and time");
    click(&mut harness, "Select time");
    click(&mut harness, "Hour 02");
    click(&mut harness, "Minute 03");
    click(&mut harness, "Second 04");
    click(&mut harness, "Set time");
    harness.run_steps(7);
    click(&mut harness, "Submit");
    let first = day(15);
    let second = day(16);
    let year = month.year();
    capture(&mut harness, "form/official-time-controls-submitted");
    harness.get_by_label(&format!(
        "Submitted {first} · {first} 02:00:00 · {year}-06 · {first} / {second} · {first} 02:00:00 / {second} 03:00:00 · 02:03:04",
    ));
}

/// Retain the first three files in the multiple queue and replace the previous single file.
#[test]
fn upload_official_limits_single_and_multiple_file_counts() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([640.0, 600.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    let click = |harness: &mut Harness<'_, ui::Gallery>, label: &str| {
        harness.get_by_label(label).click();
        harness.run_steps(5);
    };
    click(&mut harness, "Limit files");
    click(&mut harness, "Upload (Max: 1)");
    click(&mut harness, "Select first file");
    harness.get_by_label("first.txt");
    click(&mut harness, "Upload (Max: 1)");
    click(&mut harness, "Select second file");
    assert!(harness.query_by_label("first.txt").is_none());
    harness.get_by_label("second.txt");
    click(&mut harness, "Upload (Max: 3)");
    click(&mut harness, "Select four files");
    harness.get_by_label("first.txt");
    assert_eq!(harness.query_all_by_label("second.txt").count(), 2);
    harness.get_by_label("third.txt");
    assert!(harness.query_by_label("fourth.txt").is_none());
    capture(&mut harness, "upload/official-max-count");
}

/// Keep the file queued until the explicit host action, then clear it on completion.
#[test]
fn upload_official_manual_upload_waits_for_start_and_completion() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_step_dt(1.0 / 60.0)
        .with_size([640.0, 380.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    let click = |harness: &mut Harness<'_, ui::Gallery>, label: &str| {
        harness.get_by_label(label).click();
        harness.run_steps(5);
    };
    click(&mut harness, "Manual upload");
    assert!(
        harness
            .get_by_label("Start Upload")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "Select File");
    click(&mut harness, "Select notes.txt");
    harness.get_by_label("notes.txt");
    assert!(
        !harness
            .get_by_label("Start Upload")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "upload/official-manual-queued");
    click(&mut harness, "Start Upload");
    harness.get_by_label("Uploading");
    capture(&mut harness, "upload/official-manual-uploading");
    harness.run_steps(56);
    assert!(harness.query_by_label("notes.txt").is_none());
    harness.get_by_label("upload successfully.");
    assert!(
        harness
            .get_by_label("Start Upload")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut harness, "upload/official-manual-completed");
}

/// Verify that a folder selection accepts several files and keeps per-file remove actions working.
#[test]
fn upload_official_directory_queues_the_host_selection() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([640.0, 380.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    for label in ["Directory", "Upload Directory", "Select reports folder"] {
        harness.get_by_label(label).click();
        harness.run_steps(5);
    }
    harness.get_by_label("summary.txt");
    harness.get_by_label("notes.txt");
    capture(&mut harness, "upload/official-directory-queued");

    let summary = harness.get_by_label("summary.txt").rect();
    harness.hover_at(summary.center());
    harness.run_steps(5);
    harness.get_by_label("Remove summary.txt").click();
    harness.run_steps(5);
    assert!(harness.query_by_label("summary.txt").is_none());
    harness.get_by_label("notes.txt");
}

/// Show a three-point gradient as the host reports a fractional percentage.
#[test]
fn upload_official_uses_a_custom_progress_gradient() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([640.0, 380.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    for label in ["Custom progress", "Click to Upload", "Select transfer.txt"] {
        harness.get_by_label(label).click();
        harness.run_steps(5);
    }
    let bar = harness.get_by_role_and_label(Role::ProgressIndicator, "transfer.txt");
    assert!((bar.accesskit_node().numeric_value().unwrap() - 42.125).abs() < 0.002);
    let frame = capture(&mut harness, "upload/official-custom-progress");
    let colors: Vec<_> = frame
        .pixels()
        .filter(|pixel| pixel.0[0] < 135 && pixel.0[1] > 142 && pixel.0[2] > 104)
        .map(|pixel| pixel.0)
        .collect();
    assert!(colors.iter().any(|color| color[0] < 40 && color[2] > 204));
    assert!(colors.iter().any(|color| color[0] > 110 && color[2] < 135));
}

/// Reject invalid files, then show the completed avatar inside both upload triggers.
#[test]
fn upload_official_avatar_validates_and_updates_both_shapes() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([640.0, 380.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    harness.get_by_label("Avatar").click();
    harness.run_steps(5);
    let open = |harness: &mut Harness<'_, ui::Gallery>, index| {
        harness
            .query_all_by_role_and_label(Role::Button, "Upload")
            .nth(index)
            .expect("avatar upload tile")
            .click();
        harness.run_steps(5);
    };
    open(&mut harness, 0);
    harness.get_by_label("Select notes.txt").click();
    harness.run_steps(5);
    harness.get_by_label("You can only upload JPG/PNG file!");
    open(&mut harness, 1);
    harness.get_by_label("Select large.jpg").click();
    harness.run_steps(5);
    harness.get_by_label("Image must smaller than 2MB!");
    open(&mut harness, 1);
    harness.get_by_label("Select avatar.png").click();
    harness.run_steps(65);
    let tiles = harness
        .query_all_by_role_and_label(Role::Button, "Upload")
        .map(|node| node.rect())
        .collect::<Vec<_>>();
    assert_eq!(tiles.len(), 2);
    let frame = capture(&mut harness, "upload/official-avatar-uploaded");
    for rect in tiles {
        let x = rect.center().x.round() as u32;
        let y = (rect.center().y - 14.0).round() as u32;
        assert_eq!(frame.get_pixel(x, y).0, [74, 117, 184, 255]);
    }
}

/// Verify independent reset and validation for outlined and filled styled forms.
#[test]
fn form_official_styled_forms_reset_independently() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 800.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    for label in ["Examples", "Styles"] {
        harness.get_by_label(label).click();
        harness.run_steps(4);
    }
    let first = harness
        .query_all_by_label("Please enter username")
        .next()
        .unwrap();
    let filled = harness
        .query_all_by_label("Please enter username")
        .nth(1)
        .unwrap();
    assert!(filled.rect().top() > first.rect().bottom());
    let frame = capture(&mut harness, "form/official-style-class");
    assert!(
        frame
            .pixels()
            .any(|pixel| pixel.0 == Theme::LIGHT.primary.normal.to_array())
    );
    let submit = harness.query_all_by_label("Submit").nth(1).unwrap();
    submit.click();
    harness.run_steps(4);
    assert_eq!(
        harness.query_all_by_label("Please enter username!").count(),
        1
    );
    assert_eq!(harness.query_all_by_label("Please enter email!").count(), 1);
    edit_nested_form_field(&mut harness, 0, "Please enter username", "Keep", false);
    edit_nested_form_field(&mut harness, 1, "Please enter username", "Reset", false);
    harness.query_all_by_label("reset").nth(1).unwrap().click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Please enter email!").is_none());
    let values = harness
        .query_all_by_label("Please enter username")
        .map(|node| node.value())
        .collect::<Vec<_>>();
    assert_eq!(values[0].as_deref(), Some("Keep"));
    assert!(values[1].as_deref().is_none_or(str::is_empty));
    capture(&mut harness, "form/official-style-reset");
}

/// Register with composed fields and ensure password changes revalidate the confirmation.
#[test]
fn form_official_registration_revalidates_the_password_dependency() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 1250.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    for label in ["Examples", "Registration"] {
        harness.get_by_label(label).click();
        harness.run_steps(4);
    }
    let password = |harness: &mut Harness<'_, ui::Gallery>, label, text| {
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .click();
        harness.run_steps(2);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        harness
            .get_by_role_and_label(Role::PasswordInput, label)
            .type_text(text);
        harness.run_steps(3);
    };
    password(&mut harness, "Password", "First");
    password(&mut harness, "Confirm Password", "First");
    password(&mut harness, "Password", "Second");
    harness.get_by_label("The new password that you entered do not match!");
    let pass = harness
        .get_by_role_and_label(Role::PasswordInput, "Password")
        .rect();
    let confirmation = harness
        .get_by_role_and_label(Role::PasswordInput, "Confirm Password")
        .rect();
    let frame = capture(&mut harness, "form/official-register-dependency");
    let control_right = harness
        .get_by_role_and_label(Role::TextInput, "E-mail")
        .rect()
        .right();
    for (field, color) in [
        (pass, Theme::LIGHT.success.normal),
        (confirmation, Theme::LIGHT.error.normal),
    ] {
        let corner = egui::pos2(control_right - 18.0, field.center().y);
        let icon = Rect::from_center_size(corner, vec2(16.0, 16.0));
        assert!(
            form_feedback_has_color(&frame, icon, color.to_array()),
            "{field:?} {icon:?}"
        );
    }
    let help = harness.get_by_label("About Nickname").rect();
    harness.hover_at(help.center());
    harness.run_steps(5);
    harness.get_by_label("What do you want others to call you?");
    capture(&mut harness, "form/official-register-tooltip");
    password(&mut harness, "Confirm Password", "Second");
    assert!(
        harness
            .query_by_label("The new password that you entered do not match!")
            .is_none()
    );
    for (label, value) in [
        ("E-mail", "avery@example.com"),
        ("Nickname", "Avery"),
        ("Phone Number", "5550130"),
        ("Intro", "Hello, Ant Design"),
        ("Captcha", "1234"),
    ] {
        if label == "Intro" {
            harness
                .get_by_role_and_label(Role::MultilineTextInput, label)
                .click();
            harness.run_steps(2);
            harness
                .get_by_role_and_label(Role::MultilineTextInput, label)
                .type_text(value);
            harness.run_steps(3);
        } else {
            edit_nested_form_field(&mut harness, 0, label, value, false);
        }
    }
    harness
        .get_by_role_and_label(Role::TextInput, "Website")
        .click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "Website")
        .type_text("avery");
    harness.run_steps(4);
    harness.get_by_label("avery.org").click();
    harness.run_steps(4);
    for (trigger, item) in [("Prefix", "+87"), ("select your gender", "Female")] {
        harness
            .get_by_role_and_label(Role::ComboBox, trigger)
            .click();
        harness.run_steps(4);
        harness.get_by_label(item).click();
        harness.run_steps(4);
    }
    harness.get_by_label("I have read the agreement").click();
    harness.run_steps(3);
    harness.get_by_label("Register").click();
    harness.run_steps(4);
    harness.get_by_label("Registered avery@example.com · Avery · avery.org · +87 5550130 · female");
    capture(&mut harness, "form/official-register-submitted");
}

/// Render the two semantic upload styles and verify that each list owns its remove action.
#[test]
fn upload_official_styles_keep_lists_independent() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([640.0, 580.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    harness.get_by_label("Styles").click();
    harness.run_steps(5);
    let frame = capture(&mut harness, "upload/official-style-class");
    assert!(frame.pixels().any(|pixel| pixel.0 == [84, 89, 172, 255]));
    let second = harness.query_all_by_label("yyy.png").nth(1).unwrap().rect();
    harness.hover_at(second.center());
    harness.run_steps(4);
    harness
        .query_all_by_label("Remove yyy.png")
        .nth(1)
        .unwrap()
        .click();
    harness.run_steps(4);
    assert_eq!(harness.query_all_by_label("yyy.png").count(), 1);
    capture(&mut harness, "upload/official-style-removed");
}

/// Validate the required mixed controls, then submit and reset the normalized upload arrays.
#[test]
fn form_official_mixed_controls_validate_and_reset() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([960.0, 1500.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    let click = |harness: &mut Harness<'_, ui::Gallery>, label| {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(4);
    };
    for page in ["Examples", "Validate controls"] {
        harness.get_by_label(page).click();
        harness.run_steps(4);
    }
    click(&mut harness, "Submit");
    for error in [
        "Please select your country!",
        "Please select your favourite colors!",
        "Please pick an item!",
        "color is required!",
    ] {
        harness.get_by_label(error);
    }
    capture(&mut harness, "form/official-other-controls-invalid");
    for (trigger, option) in [
        ("Please select a country", "U.S.A"),
        ("Please select favourite colors", "Red"),
    ] {
        harness
            .get_by_role_and_label(Role::ComboBox, trigger)
            .click();
        harness.run_steps(4);
        harness.get_by_label(option).click();
        harness.run_steps(4);
    }
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    harness
        .query_all_by_role_and_label(Role::RadioButton, "item 2")
        .last()
        .unwrap()
        .click();
    harness.run_steps(4);
    click(&mut harness, "Click to upload");
    harness.get_by_label("sample.txt");
    click(&mut harness, "ColorPicker");
    let plane = harness.get_by_label("Saturation and brightness").rect();
    let point = plane.left_top() + vec2(plane.width() * 0.55, plane.height() * 0.25);
    pointer(&harness, point, true);
    harness.run_steps(2);
    pointer(&harness, point, false);
    harness.run_steps(4);
    let empty = egui::pos2(770.0, 660.0);
    pointer(&harness, empty, true);
    harness.run_steps(2);
    pointer(&harness, empty, false);
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Saturation and brightness")
            .is_none()
    );
    click(&mut harness, "Submit");
    capture(&mut harness, "form/official-other-controls-submitted");
    harness.get_by_label("Submitted usa · red · 1 files");
    click(&mut harness, "reset");
    assert!(harness.query_by_label("sample.txt").is_none());
    assert!(
        harness
            .query_by_label("Submitted usa · red · 1 files")
            .is_none()
    );
}

/// Transform the uploaded image before opening its full-size preview.
#[test]
fn upload_official_transforms_the_preview_pixels_before_upload() {
    let mut harness = upload_workflow_harness();
    harness.get_by_label("Transform file").click();
    harness.run_steps(4);
    for label in ["Upload", "Select landscape.png"] {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(4);
    }
    let name = harness.get_by_label("landscape.png").rect();
    harness.hover_at(name.center());
    harness.run_steps(4);
    harness
        .get_by_role_and_label(Role::Button, "Preview landscape.png")
        .click();
    harness.run_steps(7);
    let frame = capture(&mut harness, "upload/official-transformed-file");
    assert!(
        frame
            .pixels()
            .any(|pixel| pixel.0[0] > 215 && pixel.0[1] < 34 && pixel.0[2] < 34)
    );
}

/// Cancel a crop, then change zoom and rotation before confirming the new file.
#[test]
fn upload_official_crops_only_after_confirmation() {
    let mut harness = upload_workflow_harness();
    let click = |harness: &mut Harness<'_, ui::Gallery>, label| {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(4);
    };
    harness.get_by_label("Crop image").click();
    harness.run_steps(4);
    click(&mut harness, "Upload");
    click(&mut harness, "Select landscape.png");
    click(&mut harness, "Cancel");
    assert!(harness.query_by_label("Preview landscape.png").is_none());
    click(&mut harness, "Upload");
    click(&mut harness, "Select landscape.png");
    for label in ["Zoom", "Rotation"] {
        let rail = harness.get_by_role_and_label(Role::Slider, label).rect();
        let point = rail.left_center() + vec2(rail.width() * 0.75, 0.0);
        pointer(&harness, point, true);
        harness.run_steps(2);
        pointer(&harness, point, false);
        harness.run_steps(4);
    }
    let before = harness.render().expect("crop preview before dragging");
    let center = harness.get_by_label("Crop position").rect().center();
    let shifted = center + vec2(55.0, 20.0);
    pointer(&harness, center, true);
    harness.run_steps(2);
    harness.hover_at(shifted);
    harness.run_steps(3);
    pointer(&harness, shifted, false);
    harness.run_steps(4);
    let after = capture(&mut harness, "upload/official-crop-dialog");
    let x = center.x as u32;
    let y = center.y as u32;
    assert!(
        (x - 30..x + 30)
            .any(|x| { (y - 30..y + 30).any(|y| before.get_pixel(x, y) != after.get_pixel(x, y)) })
    );
    click(&mut harness, "OK");
    harness.get_by_label("Preview landscape.png");
    harness.get_by_label("Preview image.png");
    capture(&mut harness, "upload/official-crop-completed");
}

/// Assign an OSS object key through the host and remove the controlled photo entry.
#[test]
fn upload_official_oss_host_owns_object_keys_and_removal() {
    let mut harness = upload_workflow_harness();
    harness.get_by_label("OSS upload").click();
    harness.run_steps(4);
    for label in ["Click to Upload", "Select photo.png"] {
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run_steps(4);
    }
    harness.get_by_label("Object key user-dir/1.png");
    let name = harness.get_by_label("photo.png").rect();
    capture(&mut harness, "upload/official-oss-uploaded");
    harness.hover_at(name.center());
    harness.run_steps(4);
    harness
        .get_by_role_and_label(Role::Button, "Remove photo.png")
        .click();
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Object key user-dir/1.png")
            .is_none()
    );
}

/// Set up a wide gallery for upload workflows and their modal previews.
fn upload_workflow_harness() -> Harness<'static, ui::Gallery> {
    Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([870.0, 680.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        })
}

/// Edit a nested text field by its visible row position, preserving focus across keyboard events.
fn edit_nested_form_field(
    harness: &mut Harness<'_, ui::Gallery>,
    index: usize,
    label: &str,
    value: &str,
    replace: bool,
) {
    let field = harness
        .query_all_by_role_and_label(Role::TextInput, label)
        .nth(index)
        .expect("nested field");
    field.click();
    harness.run_steps(2);
    if replace {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    }
    harness
        .query_all_by_role_and_label(Role::TextInput, label)
        .nth(index)
        .expect("nested field")
        .type_text(value);
    harness.run_steps(3);
}

/// The Gallery provider routes modal edits and validated users to the group form.
#[test]
fn form_provider_coordinates_a_mounted_modal_form() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Form provider").click();
    harness.run_steps(4);
    harness.get_by_label("No user yet.");
    capture(&mut harness, "form/44-provider-empty");

    harness.get_by_label("Add user").click();
    harness.run_steps(12);
    harness.get_by_role_and_label(Role::TextInput, "User name");
    capture(&mut harness, "form/45-provider-modal");
    harness
        .get_by_role_and_label(Role::TextInput, "User name")
        .click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "User name")
        .type_text("Avery");
    harness.run_steps(3);
    harness.get_by_label("userForm · name updated");
    harness
        .get_by_role_and_label(Role::TextInput, "User age")
        .click();
    harness.run_steps(2);
    harness
        .get_by_role_and_label(Role::TextInput, "User age")
        .type_text("24");
    harness.run_steps(3);
    harness.get_by_label("userForm · age updated");
    harness
        .query_all_by_role_and_label(Role::Button, "Submit")
        .last()
        .expect("submit in the modal")
        .click();
    harness.run_steps(14);
    harness.get_by_label("Avery - 24");
    assert!(harness.query_by_label("User age").is_none());
    capture(&mut harness, "form/46-provider-user-added");

    harness.get_by_label("Add user").click();
    harness.run_steps(12);
    assert!(
        harness
            .get_by_role_and_label(Role::TextInput, "User name")
            .accesskit_node()
            .value()
            .is_none_or(|value| value.is_empty())
    );
    harness.get_by_label("Close").click();
    harness.run_steps(14);
    assert!(harness.query_by_label("User name").is_none());
}

/// Add, edit, move, and remove repeated fields without losing their values.
#[test]
fn form_list_preserves_fields_and_validates_the_group() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("form")
        });
    harness.get_by_label("Dynamic list").click();
    harness.run_steps(3);
    harness.get_by_label("Submit passengers").click();
    harness.run_steps(3);
    harness.get_by_label("At least 2 passengers");
    harness.get_by_label("Add field").click();
    harness.run_steps(3);
    harness.get_by_label("Add field at head").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("At least 2 passengers").is_none());
    harness.get_by_label("Please enter a passenger name");
    capture(&mut harness, "form/12-list-invalid");
    let inputs = harness
        .query_all_by_role_and_label(Role::TextInput, "Passenger name")
        .collect::<Vec<_>>();
    assert_eq!(inputs.len(), 2);
    inputs[1].click();
    harness.run_steps(3);
    harness
        .query_all_by_role_and_label(Role::TextInput, "Passenger name")
        .nth(1)
        .unwrap()
        .type_text("Avery");
    harness.run_steps(3);
    harness.get_by_label("Move row 2 up").click();
    harness.run_steps(3);
    harness.get_by_label("Submit passengers").click();
    harness.run_steps(3);
    harness.get_by_label("Saved passengers Avery, The head item");
    capture(&mut harness, "form/13-list-saved");
    harness.get_by_label("Remove row 2").click();
    harness.run_steps(3);
    assert_eq!(
        harness
            .query_all_by_role_and_label(Role::TextInput, "Passenger name")
            .count(),
        1
    );
    harness.get_by_label("At least 2 passengers");
}

/// Browser action counters and the visible upload list.
struct UploadDemo {
    /// Files displayed by the standard text list.
    files: Vec<UploadFile>,
    /// Number of activations of the file picker action.
    browses: usize,
}

/// Render the standard Upload trigger and update its controlled queue on removal.
fn draw_upload(ui: &mut Ui, state: &mut UploadDemo) {
    fixture_surface(ui, 420.0);
    let action = Upload {
        id: Id::unique("release-attachments"),
        files: &state.files,
        enabled: true,
        options: UploadOptions::default(),
    }
    .show_with(
        ui,
        UploadView::Button {
            label: "Click to Upload",
        },
        UploadViewOptions::default(),
    )
    .action;
    match action {
        Some(UploadAction::Browse) => state.browses += 1,
        Some(UploadAction::Remove(id)) => state.files.retain(|file| file.id != id),
        _ => {}
    }
}

/// Paint the viewport independently of egui's theme. Example: comparison frames use a white background.
fn fixture_surface(ui: &mut Ui, width: f32) {
    let bounds = ui.ctx().content_rect();
    ui.ctx()
        .layer_painter(egui::LayerId::background())
        .rect_filled(bounds, 0, Color32::WHITE);
    ui.painter().rect_filled(ui.max_rect(), 0, Color32::WHITE);
    ui.set_width(width);
}

/// Check the filename, progress, and hover painting before activating remove.
#[test]
fn upload_text_list_reveals_trailing_action_on_hover_and_keeps_error_action_visible() {
    let name = "Build artifact with a long descriptive filename and additional details.zip";
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([440.0, 260.0])
        .build_ui_state(
            draw_upload,
            UploadDemo {
                files: [
                    (name, UploadStatus::Done),
                    ("Uploading notes.txt", UploadStatus::Uploading(0.6)),
                    ("Failed log.txt", UploadStatus::Error),
                ]
                .into_iter()
                .map(|(name, status)| UploadFile {
                    id: Id::unique(name),
                    name: name.into(),
                    status,
                })
                .collect(),
                browses: 0,
            },
        );
    let remove = format!("Remove {name}");
    let regular = harness.get_by_label(&remove).rect();
    let failed = harness.get_by_label("Remove Failed log.txt").rect();
    assert_eq!(regular.right(), failed.right());
    assert_eq!(regular.height(), 22.0);
    let initial = capture(&mut harness, "upload/07-text-list");
    assert!(!has_ink(&initial, regular.shrink(4.0)));
    assert!(has_ink(&initial, failed.shrink(4.0)));

    harness.get_by_role_and_label(Role::Label, name).hover();
    harness.run_steps(2);
    let hovered = capture(&mut harness, "upload/08-text-list-hover");
    assert!(has_ink(&hovered, regular.shrink(4.0)));
    harness.get_by_label(&remove).click();
    harness.run_steps(3);
    assert_eq!(harness.state().files.len(), 2);
    assert!(harness.query_by_label(&remove).is_none());
    harness.get_by_label("Click to Upload").click();
    harness.run_steps(3);
    assert_eq!(harness.state().browses, 1);
}

/// Switch upload layouts, open a real texture preview, and exercise both file actions.
#[test]
fn upload_picture_card_previews_and_updates_the_live_queue() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    harness.get_by_label("Picture card").click();
    harness.run_steps(3);
    let preview = "Preview Mountain lake.png";
    let remove = "Remove Mountain lake.png";
    let trigger = harness.get_by_role_and_label(Role::Button, "Upload").rect();
    let eye = harness.get_by_role_and_label(Role::Button, preview).rect();
    assert_eq!(trigger.size(), egui::vec2(102.0, 102.0));
    assert!(trigger.left() > eye.right());
    harness.get_by_label(preview).hover();
    harness.run_steps(2);
    capture(&mut harness, "upload/09-picture-card-hover");
    harness.get_by_label(preview).click();
    harness.run_steps(18);
    harness.get_by_role_and_label(Role::Image, "Mountain lake.png");
    capture(&mut harness, "upload/10-picture-preview");
    harness.get_by_label("Rotate right").click();
    harness.run_steps(2);
    harness.get_by_label("Zoom in").click();
    harness.run_steps(2);
    capture(&mut harness, "upload/11-picture-preview-transformed");
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Rotate right").is_none());
    assert!(harness.get_by_label(preview).is_focused());
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    harness.get_by_role_and_label(Role::Image, "Mountain lake.png");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert!(harness.get_by_label(preview).is_focused());
    harness.get_by_label(remove).click();
    harness.run_steps(3);
    assert!(harness.query_by_label(preview).is_none());
    harness
        .get_by_role_and_label(Role::Button, "Upload")
        .click();
    harness.run_steps(2);
    harness.get_by_label("Attach mountain-lake.png").click();
    harness.run_steps(3);
    harness.get_by_label("Preview mountain-lake.png");

    harness.get_by_label("Picture").click();
    harness.run_steps(3);
    let preview = harness.get_by_label("Preview mountain-lake.png").rect();
    let remove = harness.get_by_label("Remove mountain-lake.png").rect();
    assert_eq!(preview.height(), 48.0);
    assert_eq!(preview.center().y, remove.center().y);
    capture(&mut harness, "upload/12-picture-list");
}

/// Compare the circular geometry and dispatch opt-in downloads from completed files.
#[test]
fn upload_circle_clips_thumbnail_and_routes_downloads_to_host() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    let download = "Download release-notes.pdf";
    harness
        .get_by_role_and_label(Role::Button, download)
        .hover();
    harness.run_steps(3);
    harness.get_by_label(download).click();
    harness.run_steps(3);
    harness.get_by_label("Download requested for release-notes.pdf");

    harness.get_by_label("Picture circle").click();
    harness.run_steps(3);
    let add = harness.get_by_role_and_label(Role::Button, "Upload").rect();
    assert_eq!(add.size(), egui::vec2(102.0, 102.0));
    let preview = "Preview Mountain lake.png";
    let download = "Download Mountain lake.png";
    assert!(
        harness
            .query_by_label("Download Landscape preview.png")
            .is_none()
    );
    assert!(
        harness
            .query_by_label("Download Missing picture.png")
            .is_none()
    );
    let remove = harness.get_by_label("Remove Mountain lake.png").rect();
    let save = harness.get_by_label(download).rect();
    let eye = harness.get_by_label(preview).rect();
    assert!(eye.right() < save.left() && save.right() < remove.left());
    let frame = capture(&mut harness, "upload/13-picture-circle");
    assert_eq!(
        frame
            .get_pixel((add.left() + 8.0) as u32, (add.top() + 8.0) as u32)
            .0,
        [255; 4]
    );
    harness.get_by_label(download).hover();
    harness.run_steps(3);
    capture(&mut harness, "upload/14-picture-circle-download");
    harness.get_by_label(download).click();
    harness.run_steps(3);
    harness.get_by_label("Download requested for Mountain lake.png");
    harness.get_by_role_and_label(Role::Button, preview).click();
    harness.run_steps(12);
    harness.get_by_role_and_label(Role::Image, "Mountain lake.png");
    harness.get_by_label("Close").click();
    harness.run_steps(3);
    assert!(harness.get_by_label(preview).is_focused());
}

/// Verify the native clipboard route, hidden actions and a styled progress rail.
#[test]
fn upload_presentation_routes_paste_without_opening_dialog() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 250.0])
        .build_ui_state(
            |ui, state: &mut (bool, usize, usize)| {
                fixture_surface(ui, 440.0);
                if ui.add(Button::new("Toggle queue")).clicked() {
                    state.0 = !state.0;
                }
                let files = [
                    UploadFile {
                        id: Id::unique("private"),
                        name: "private.png".into(),
                        status: UploadStatus::Done,
                    },
                    UploadFile {
                        id: Id::unique("transfer"),
                        name: "transfer.png".into(),
                        status: UploadStatus::Uploading(0.5),
                    },
                ];
                let upload = Upload {
                    id: Id::unique("clipboard-upload"),
                    files: &files,
                    enabled: true,
                    options: UploadOptions::default(),
                };
                let output = upload.show_with(
                    ui,
                    UploadView::Button {
                        label: "Paste picture",
                    },
                    UploadViewOptions {
                        presentation: UploadPresentation {
                            show_list: state.0,
                            open_file_dialog_on_click: false,
                            pastable: true,
                            show_remove: Some(|file| file.name != "private.png"),
                            show_download: Some(|file| file.name != "private.png"),
                            progress_width: 6.0,
                            progress_color: Some(Color32::from_rgb(82, 196, 26)),
                            ..Default::default()
                        },
                        downloadable: true,
                        ..Default::default()
                    },
                );
                if matches!(output.action, Some(UploadAction::Browse)) {
                    state.1 += 1;
                }
                if let Some(image) = output.pasted_image {
                    state.2 += image.pixels().len();
                }
            },
            (true, 0, 0),
        );
    assert!(harness.query_by_label("Remove private.png").is_none());
    assert!(harness.query_by_label("Download private.png").is_none());
    harness.get_by_role_and_label(Role::Button, "Remove transfer.png");
    let progress = harness
        .get_by_role_and_label(Role::ProgressIndicator, "transfer.png")
        .rect();
    assert_eq!(progress.height(), 6.0);
    let image = capture(&mut harness, "upload/32-presentation");
    assert_eq!(
        image
            .get_pixel((progress.left() + 20.0) as u32, progress.center().y as u32)
            .0,
        [82, 196, 26, 255]
    );
    harness.get_by_label("Paste picture").click();
    harness.run_steps(2);
    assert_eq!(harness.state().1, 0);
    harness.event(egui::Event::PasteImage(std::sync::Arc::new(
        egui::ColorImage::filled([2, 1], Color32::BLUE),
    )));
    harness.run_steps(3);
    assert_eq!(harness.state().2, 2);
    harness.get_by_label("Toggle queue").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("private.png").is_none());
    assert!(harness.query_by_label("transfer.png").is_none());
    harness.get_by_label("Paste picture");
    capture(&mut harness, "upload/33-list-hidden");
}

/// An opaque native file handle. Example: selection can inspect the path without reading it.
#[derive(Debug)]
struct UploadIntakeFile {
    /// File path supplied by the window integration.
    path: PathBuf,
}

impl egui::DroppedFile for UploadIntakeFile {
    /// Return the file's native path. Example: `report-a.txt`.
    fn path(&self) -> &Path {
        &self.path
    }

    /// Signal a regression if intake tries to read the contents before admitting the file.
    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("selection must not read file contents")
    }
}

/// Exercise custom accept rules through native drop and paste, including one-time consumption.
#[test]
fn upload_custom_intake_filters_native_drops_and_paste() {
    let png = Arc::new(egui::ColorImage::filled([12, 12], Color32::BLUE));
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([560.0, 340.0])
        .build_ui_state(
            |ui, state: &mut (bool, Vec<String>, Vec<UploadRejectionReason>, bool)| {
                fixture_surface(ui, 445.0);
                if ui.add(Button::new("Allow clipboard images")).clicked() {
                    state.0 = true;
                }
                let existing = [UploadFile {
                    id: Id::unique("intake-existing"),
                    name: state
                        .1
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "previous.txt".into()),
                    status: UploadStatus::Done,
                }];
                let allow_paste = state.0;
                let output = Upload {
                    id: Id::unique("custom-intake-upload"),
                    files: &existing,
                    enabled: true,
                    options: UploadOptions {
                        multiple: true,
                        max_count: Some(1),
                        ..Default::default()
                    },
                }
                .show_with(
                    ui,
                    UploadView::Dragger,
                    UploadViewOptions {
                        accept: Some(UploadAccept {
                            format: ".png",
                            filter: UploadAcceptFilter::Custom(&|name, mime| {
                                name.starts_with("report-")
                                    || (allow_paste && mime == Some("image/png"))
                            }),
                        }),
                        presentation: UploadPresentation {
                            pastable: true,
                            open_file_dialog_on_click: false,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                if let Some(UploadAction::Dropped(selection)) = output.action {
                    state
                        .1
                        .extend(selection.accepted.into_iter().map(|file| file.name));
                    state
                        .2
                        .extend(selection.rejected.into_iter().map(|file| file.reason));
                    state.3 = selection.replace_existing;
                }
                if let Some(rejection) = output.paste_rejection {
                    state.2.push(rejection.reason);
                }
                if output.pasted_image.is_some() {
                    state.1.push("clipboard.png".into());
                    state.3 = output.paste_replaces_existing;
                }
            },
            (false, Vec::new(), Vec::new(), false),
        );
    harness.get_by_label("Choose files").hover();
    harness.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("report-final.txt".into()),
        ..Default::default()
    });
    harness.run_steps(3);
    capture(&mut harness, "upload/52-custom-accept-dragging");
    harness.input_mut().hovered_files.clear();
    for path in ["bad.png", "report-draft.txt", "report-final.txt"] {
        harness
            .input_mut()
            .dropped_files
            .push(Arc::new(UploadIntakeFile { path: path.into() }));
    }
    harness.run_steps(3);
    assert_eq!(harness.state().1, ["report-final.txt"]);
    assert_eq!(
        harness.state().2,
        [
            UploadRejectionReason::FileType,
            UploadRejectionReason::MaxCount
        ]
    );
    assert!(harness.state().3);
    harness.get_by_role_and_label(Role::Label, "report-final.txt");

    harness.event(egui::Event::PasteImage(png.clone()));
    harness.run_steps(3);
    assert_eq!(harness.state().2.len(), 2);
    harness.get_by_label("Choose files").focus();
    harness.run_steps(3);
    harness.event(egui::Event::PasteImage(png.clone()));
    harness.run_steps(3);
    assert_eq!(
        harness.state().2.last(),
        Some(&UploadRejectionReason::FileType)
    );
    harness.get_by_label("Allow clipboard images").click();
    harness.run_steps(3);
    harness.get_by_label("Choose files").focus();
    harness.run_steps(3);
    harness.event(egui::Event::PasteImage(png));
    harness.run_steps(3);
    assert_eq!(harness.state().1, ["report-final.txt", "clipboard.png"]);
    assert!(harness.state().3);
    harness.get_by_role_and_label(Role::Label, "clipboard.png");
    capture(&mut harness, "upload/53-custom-accept-paste");
}

/// Drag a text row onto another file, then verify invalid target and Escape cancel without a change.
#[test]
fn upload_reorders_only_after_a_valid_pointer_drop() {
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([740.0, 610.0])
        .build_eframe(|context| {
            ui::configure_gallery_fonts(&context.egui_ctx);
            ui::Gallery::for_component("upload")
        });
    harness.get_by_label("Upload button").click();
    harness.run_steps(3);
    harness.get_by_label("Sort files by dragging").click();
    harness.run_steps(3);

    let first = "Sort release-notes.pdf";
    let second = "Sort prototype.fig";
    let last = "Sort archive.zip";
    let start = harness.get_by_label(first).rect().left_center() + egui::vec2(100.0, 0.0);
    let target = harness.get_by_label(last).rect().left_center() + egui::vec2(100.0, 0.0);
    let initial = capture(&mut harness, "upload/25-sort-ready");
    pointer(&harness, start, true);
    harness.run_steps(2);
    harness.hover_at(start + egui::vec2(0.0, 7.0));
    harness.run_steps(2);
    assert_eq!(harness.get_by_label(first).rect().center().y, start.y);
    harness.hover_at(target + egui::vec2(24.0, 0.0));
    harness.run_steps(3);
    let moved = capture(&mut harness, "upload/26-sorting-in-progress");
    assert_ne!(initial, moved);
    assert_eq!(harness.get_by_label(first).rect().center().y, start.y);
    pointer(&harness, target + egui::vec2(24.0, 0.0), false);
    harness.run_steps(3);
    assert!(harness.get_by_label(second).rect().top() < harness.get_by_label(last).rect().top());
    assert!(harness.get_by_label(last).rect().top() < harness.get_by_label(first).rect().top());
    capture(&mut harness, "upload/27-sorted");

    let start = harness.get_by_label(first).rect().center();
    let target = harness.get_by_label(second).rect().center();
    pointer(&harness, start, true);
    harness.run_steps(2);
    harness.hover_at(target);
    harness.run_steps(3);
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    pointer(&harness, target, false);
    harness.run_steps(3);
    assert_eq!(harness.get_by_label(first).rect().center(), start);

    pointer(&harness, start, true);
    harness.run_steps(2);
    let outside = egui::pos2(200.0, start.y + 80.0);
    harness.hover_at(outside);
    harness.run_steps(3);
    pointer(&harness, outside, false);
    harness.run_steps(3);
    assert_eq!(harness.get_by_label(first).rect().center(), start);

    harness.get_by_label("Picture card").click();
    harness.run_steps(3);
    let first = "Sort Mountain lake.png";
    let last = "Sort Missing picture.png";
    let first_bounds = harness.get_by_label(first).rect();
    let last_bounds = harness.get_by_label(last).rect();
    let source = first_bounds.center_top() + egui::vec2(0.0, 12.0);
    let target = last_bounds.center_top() + egui::vec2(0.0, 12.0);
    pointer(&harness, source, true);
    harness.run_steps(2);
    harness.hover_at(target);
    harness.run_steps(3);
    pointer(&harness, target, false);
    harness.run_steps(3);
    assert!(harness.get_by_label(last).rect().left() < harness.get_by_label(first).rect().left());
    assert!(harness.query_by_label("Rotate right").is_none());
    capture(&mut harness, "upload/28-sorted-picture-cards");
}

/// Send a physical primary button event. Example: press at the starting row to sort it.
fn pointer<State>(harness: &Harness<'_, State>, pos: egui::Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
}

/// Render a frame and publish it below the configured component screenshot directory.
fn capture<State>(harness: &mut Harness<'_, State>, name: &str) -> RgbaImage {
    let rendered = harness.render().expect("render component");
    if let Some(directory) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = Path::new(&directory).join(format!("{name}.png"));
        fs::create_dir_all(path.parent().expect("screenshot parent")).expect("component directory");
        let pending = path.with_extension("png.part");
        rendered
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save current frame");
        fs::rename(pending, path).expect("publish current frame");
    }
    rendered
}

/// Detect a dark or colored glyph by sampling its action bounds.
fn has_ink(image: &RgbaImage, rect: Rect) -> bool {
    (rect.left() as u32..rect.right() as u32).any(|x| {
        (rect.top() as u32..rect.bottom() as u32).any(|y| {
            let [red, green, blue, _] = image.get_pixel(x, y).0;
            red.min(green).min(blue) < 200
        })
    })
}

/// Rank feedback the same way in every form state: rules returning Normal then Warning show the Warning.
/// Example: `[Normal "Looks fine", Warning "Consider a longer name"]` -> Warning for typed, path and async forms.
#[test]
fn form_states_rank_warning_over_earlier_normal() {
    let normal = || FormIssue {
        status: InputStatus::Normal,
        message: "Looks fine".into(),
    };
    let warning = || FormIssue {
        status: InputStatus::Warning,
        message: "Consider a longer name".into(),
    };

    // Typed model: the warning from the second rule replaces the earlier neutral note.
    let mut typed = FormState::new(Profile::default());
    typed.validate_field(&FormField {
        name: "name",
        label: "Account",
        required: false,
        value: |profile: &mut Profile| &mut profile.name,
        rules: &[
            |_| {
                Some(FormIssue {
                    status: InputStatus::Normal,
                    message: "Looks fine".into(),
                })
            },
            |_| {
                Some(FormIssue {
                    status: InputStatus::Warning,
                    message: "Consider a longer name".into(),
                })
            },
        ],
        trigger: FormTrigger::Change,
        dependencies: &[],
    });
    assert_eq!(typed.issues.get("name"), Some(&warning()));

    // Path model: the strongest issue comes first and all messages are kept.
    let mut paths = FormPathState::new(FormValue::Object(Default::default()));
    let field = FormPathField {
        id: Id::unique("path-name"),
        path: &[FormPathSegment::Key("name")],
        label: "Account",
        required: false,
        rules: &[
            |_, _, _| {
                Some(FormIssue {
                    status: InputStatus::Normal,
                    message: "Looks fine".into(),
                })
            },
            |_, _, _| {
                Some(FormIssue {
                    status: InputStatus::Warning,
                    message: "Consider a longer name".into(),
                })
            },
        ],
        trigger: FormTrigger::Change,
        dependencies: &[],
        preserve: false,
    };
    assert_eq!(paths.validate_field(&field), Some(warning()));
    assert_eq!(paths.issues(field.id), [warning(), normal()]);

    // Async model: results keep rule order and the projected field issue is the warning.
    let mut harness = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([600.0, 245.0])
        .with_step_dt(0.01)
        .build_ui_state(
            draw_async_profile,
            AsyncProfile {
                context: egui::Context::default(),
                form: AsyncFormState::new(Profile::default()),
                requests: Vec::new(),
                events: Vec::new(),
                outdated: 0,
                mode: FormValidationMode::All,
            },
        );
    harness
        .get_by_role_and_label(Role::TextInput, "Account")
        .click();
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, "Account")
        .type_text("A");
    harness.run_steps(105);
    let mut requests = std::mem::take(&mut harness.state_mut().requests);
    assert_eq!(requests.len(), 2);
    requests.sort_by_key(|request| request.rule);
    let mut requests = requests.into_iter();
    let first = requests.next().expect("first rule");
    assert!(finish_profile_request(&mut harness, first, Some(normal())));
    let second = requests.next().expect("second rule");
    assert!(finish_profile_request(
        &mut harness,
        second,
        Some(warning())
    ));
    harness.run_steps(3);
    let form = &harness.state().form;
    assert_eq!(form.form.issues.get("name"), Some(&warning()));
    assert_eq!(form.messages("name"), [normal(), warning()]);
    harness.get_by_label("Consider a longer name");
}
