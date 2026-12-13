use egui::{
    Align, Color32, Id, InnerResponse, Layout, Rect, Response, Role, Sense, Ui, UiBuilder,
    WidgetInfo, pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};

use crate::{
    Accent, Button, ComponentTokens, IconColors, IconStyle, Input, InputStatus, InputVariant,
    OfficialIcon, PopupBehavior, PopupOptions, PopupTrigger, Size, Theme, ThemeMetrics,
};

use super::paint_text;

/// Actions emitted by a form footer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormAction {
    /// Validate and deliver the current values.
    Submit,
    /// Restore the caller's initial values.
    Reset,
}

/// Ant Design geometry for labels and fields.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormLayout {
    /// Put each label above its field.
    #[default]
    Vertical,
    /// Align label and control columns across rows.
    Horizontal,
    /// Wrap items horizontally with each label beside its control.
    Inline,
}

/// Required and optional marker policy for all fields in a form.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormRequiredMark {
    /// Draw a red asterisk before each required label.
    #[default]
    Required,
    /// Mark optional fields and hide asterisks.
    Optional,
    /// Omit both markers.
    Hidden,
}

/// A tag placed before a field label by a form's custom required mark.
#[derive(Clone, Copy, Debug)]
pub struct FormRequiredTag {
    /// Caption inside the tag.
    pub text: &'static str,
    /// Tag palette from the current theme.
    pub accent: Accent,
}

/// Configure the tooltip attached to one form label.
#[derive(Clone, Copy, Debug)]
pub struct FormLabelTooltip<'a> {
    /// Text displayed inside the tooltip.
    pub title: &'a str,
    /// Custom label icon. An omitted icon uses QuestionCircleOutlined.
    pub icon: Option<OfficialIcon>,
    /// Optional tooltip surface color.
    pub color: Option<Color32>,
    /// Preferred placement, trigger and arrow settings.
    pub popup: PopupOptions,
    /// Trigger combination and open/close delays.
    pub behavior: PopupBehavior<'a>,
}

impl<'a> FormLabelTooltip<'a> {
    /// Create an Ant label tooltip. Example: `FormLabelTooltip::new("Use your legal name")`.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            icon: None,
            color: None,
            popup: PopupOptions::default(),
            behavior: PopupBehavior {
                triggers: &[PopupTrigger::Hover, PopupTrigger::Focus],
                ..PopupBehavior::default()
            },
        }
    }
}

/// Alignment and spacing for drawing a form with Ant Design's layout variants.
#[derive(Clone, Copy, Debug)]
pub struct FormLayoutOptions {
    /// Arrangement of labels and controls.
    pub layout: FormLayout,
    /// Width of the right-aligned label column in horizontal forms.
    pub label_width: f32,
    /// Width of each input. Horizontal items shrink to the available width.
    pub input_width: f32,
    /// Add a colon to labels in horizontal or inline forms.
    pub colon: bool,
    /// Which field markers to paint.
    pub required_mark: FormRequiredMark,
}

/// Validation appearance displayed by a form item.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormFeedback {
    /// Ordinary input appearance.
    #[default]
    None,
    /// Validation completed successfully.
    Success,
    /// A warning was returned.
    Warning,
    /// A blocking error was returned.
    Error,
    /// A caller-owned validation request is in progress.
    Validating,
}

/// Visible help and feedback for a labeled text field.
#[derive(Clone, Copy, Debug, Default)]
pub struct FormItemOptions<'a> {
    /// Display and announce a required-field marker.
    pub required: bool,
    /// Primary message below the input.
    pub help: Option<&'a str>,
    /// Persistent guidance below the primary message.
    pub extra: Option<&'a str>,
    /// Explanation from the question mark adjacent to the label.
    pub tooltip: Option<&'a str>,
    /// Validation appearance and status glyph token.
    pub feedback: FormFeedback,
    /// Whether to display the status glyph.
    pub has_feedback: bool,
}

/// Native form presentation inherited by inputs and layout helpers in the scope.
#[derive(Clone, Copy, Debug)]
pub struct FormPresentation {
    /// Size of text inputs and form actions.
    pub size: Size,
    /// Surface treatment of the form's text inputs.
    pub variant: InputVariant,
    /// Horizontal label placement inside its reserved width.
    pub label_align: Align,
    /// Wrap labels when their text is wider than the reserved column.
    pub label_wrap: bool,
    /// Stack horizontal fields when the viewport reaches this width.
    pub stack_at: Option<f32>,
    /// Focus and scroll to the first visible error after an invalid submission.
    pub focus_first_error: bool,
    /// Override the label and colon color. The required marker retains its error color.
    pub label_color: Option<Color32>,
    /// Indent controls and their feedback relative to the start of the content column.
    pub content_indent: f32,
}

impl Default for FormPresentation {
    /// Use Ant Design sizing and responsive layout. Example: 575 points triggers stacking.
    fn default() -> Self {
        Self {
            size: Size::Middle,
            variant: InputVariant::Outlined,
            label_align: Align::Max,
            label_wrap: false,
            stack_at: Some(575.0),
            focus_first_error: false,
            label_color: None,
            content_indent: 0.0,
        }
    }
}

impl FormPresentation {
    /// Scope presentation to one form. Example: compact fields can use `Size::Small`.
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let key = Id::unique("egui-antd.form-presentation");
        let previous = ui.data_mut(|data| {
            let previous = data.get_temp::<Self>(key);
            data.insert_temp(key, self);
            previous
        });
        let response = ui.scope(content);
        ui.data_mut(|data| {
            if let Some(previous) = previous {
                data.insert_temp(key, previous);
            } else {
                data.remove::<Self>(key);
            }
        });
        response
    }

    /// Scope custom marker tags to a form. Example: required fields display a red Required tag.
    pub fn show_with_required_mark<R>(
        self,
        ui: &mut Ui,
        mark: fn(&str, bool, Theme) -> Option<FormRequiredTag>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        self.show(ui, |ui| {
            let key = Id::unique("egui-antd.form-required-mark");
            let previous = ui.data_mut(|data| {
                let previous = data.get_temp::<RequiredMarkRenderer>(key);
                data.insert_temp(key, mark);
                previous
            });
            let result = content(ui);
            ui.data_mut(|data| {
                if let Some(previous) = previous {
                    data.insert_temp(key, previous);
                } else {
                    data.remove::<RequiredMarkRenderer>(key);
                }
            });
            result
        })
    }

    /// Resolve scoped settings while preserving the original focus behavior in existing forms.
    pub(super) fn current(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp(Id::unique("egui-antd.form-presentation")))
            .unwrap_or(Self {
                focus_first_error: true,
                ..Self::default()
            })
    }

    /// Stack horizontal labels on a narrow viewport. Example: a 500-point viewport is vertical.
    fn resolve_layout(self, ui: &Ui, mut options: FormLayoutOptions) -> FormLayoutOptions {
        if options.layout == FormLayout::Horizontal
            && self
                .stack_at
                .is_some_and(|width| ui.ctx().content_rect().width() <= width)
        {
            options.layout = FormLayout::Vertical;
        }
        options
    }
}

/// Resolve a label's custom mark. Example: optional fields can return no tag.
type RequiredMarkRenderer = fn(&str, bool, Theme) -> Option<FormRequiredTag>;

impl Default for FormLayoutOptions {
    /// Keep the original stacked form layout. Example: width 320 for an unconstrained field.
    fn default() -> Self {
        Self {
            layout: FormLayout::Vertical,
            label_width: 136.0,
            input_width: 320.0,
            colon: true,
            required_mark: FormRequiredMark::Required,
        }
    }
}

/// Scope a form and its field IDs. Example: `form(ui, id, draw_fields)`.
pub fn form<R>(ui: &mut Ui, id: Id, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    form_with_layout(ui, id, FormLayoutOptions::default(), content)
}

/// Scope columns or wrapping items. Example: two inline fields appear on the same line at wide widths.
pub fn form_with_layout<R>(
    ui: &mut Ui,
    id: Id,
    options: FormLayoutOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    ui.push_id(id, |ui| {
        let spacing = ThemeMetrics::current(ui).spacing;
        if options.layout == FormLayout::Inline {
            ui.spacing_mut().item_spacing = vec2(spacing * 2.0, 0.0);
            // Validation below one control must not vertically center its neighbors.
            ui.with_layout(
                Layout::left_to_right(Align::Min).with_main_wrap(true),
                content,
            )
            .inner
        } else {
            ui.spacing_mut().item_spacing.y = spacing * 3.0;
            ui.with_layout(Layout::top_down(Align::Min), content).inner
        }
    })
}

/// Label a field and show a validation message. Example: `form_field(ui, "Name", true, error, draw_control)`.
pub fn form_field<R>(
    ui: &mut Ui,
    label: &str,
    required: bool,
    validation: Option<(InputStatus, &str)>,
    control: impl FnOnce(&mut Ui, Id, InputStatus) -> R,
) -> R {
    form_field_with(
        ui,
        label,
        required,
        validation,
        FormLayoutOptions::default(),
        control,
    )
}

/// Draw one field in a configured form. Example: a horizontal validation message sits directly under its input.
pub fn form_field_with<R>(
    ui: &mut Ui,
    label: &str,
    required: bool,
    validation: Option<(InputStatus, &str)>,
    options: FormLayoutOptions,
    control: impl FnOnce(&mut Ui, Id, InputStatus) -> R,
) -> R {
    form_field_with_messages(
        ui,
        label,
        required,
        validation.as_slice(),
        options,
        None,
        control,
    )
}

/// Draw an item with reports from several children. Example: province and street share Address.
pub fn form_field_with_messages<R>(
    ui: &mut Ui,
    label: &str,
    required: bool,
    messages: &[(InputStatus, &str)],
    options: FormLayoutOptions,
    tooltip: Option<FormLabelTooltip<'_>>,
    control: impl FnOnce(&mut Ui, Id, InputStatus) -> R,
) -> R {
    draw_form_field(
        ui,
        label,
        required,
        messages,
        options,
        None,
        tooltip,
        |ui, label_id, status| (control(ui, label_id, status), None),
    )
}

/// Place a control and its messages. A returned input ID links messages to that input.
#[allow(clippy::too_many_arguments)]
fn draw_form_field<R>(
    ui: &mut Ui,
    label: &str,
    required: bool,
    validation: &[(InputStatus, &str)],
    options: FormLayoutOptions,
    extra: Option<&str>,
    tooltip: Option<FormLabelTooltip<'_>>,
    control: impl FnOnce(&mut Ui, Id, InputStatus) -> (R, Option<Id>),
) -> R {
    let presentation = FormPresentation::current(ui);
    let mut options = presentation.resolve_layout(ui, options);
    let renderer = ui.data(|data| {
        data.get_temp::<RequiredMarkRenderer>(Id::unique("egui-antd.form-required-mark"))
    });
    if renderer.is_some() {
        options.required_mark = FormRequiredMark::Hidden;
    }
    let mark = if label.is_empty() {
        None
    } else {
        renderer.and_then(|draw| draw(label, required, Theme::current(ui)))
    };
    let feedback_space = if options.layout == FormLayout::Inline {
        0.0
    } else {
        ui.spacing().item_spacing.y.max(0.0)
    };
    let draw = |ui: &mut Ui| {
        let spacing = ThemeMetrics::current(ui).spacing;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let label_id = form_label(ui, label, required, options, tooltip, mark);
        if options.layout == FormLayout::Vertical && !label.is_empty() {
            ui.add_space(spacing);
        }
        if options.layout != FormLayout::Vertical {
            ui.add_space(presentation.content_indent.max(0.0));
        }
        ui.vertical(|ui| {
            let status = validation_status(validation);
            let (result, input_id) = control(ui, label_id, status);
            if !validation.is_empty() || extra.is_some() {
                let theme = Theme::current(ui);
                let font = ThemeMetrics::current(ui).font(Size::Middle);
                let bounds = Rect::from_min_max(ui.next_widget_position(), ui.max_rect().max);
                let mut feedback =
                    ui.new_child(UiBuilder::new().id_salt("feedback").max_rect(bounds));
                let mut descriptions = Vec::new();
                // Ant Design places blocking errors before warnings and preserves order within each group.
                for (status, color) in [
                    (InputStatus::Error, theme.error.normal),
                    (InputStatus::Warning, theme.warning.normal),
                    (InputStatus::Normal, theme.tertiary_text()),
                ] {
                    for &(_, message) in validation.iter().filter(|(kind, _)| *kind == status) {
                        let response = paint_text(&mut feedback, message, color, font.clone());
                        if input_id.is_some() {
                            descriptions.push(response.id.accesskit_id());
                        }
                    }
                }
                if let Some(extra) = extra {
                    let response =
                        paint_text(&mut feedback, extra, theme.tertiary_text(), font.clone());
                    if input_id.is_some() {
                        descriptions.push(response.id.accesskit_id());
                    }
                }
                if let Some(input_id) = input_id {
                    feedback.ctx().accesskit_node_builder(input_id, |node| {
                        node.set_described_by(descriptions);
                    });
                }
                // Spend the existing item margin first, so one-line feedback need not
                // move the following control. Extra wrapped lines still extend the form.
                let overflow = (feedback.min_rect().height() - feedback_space).max(0.0);
                ui.allocate_space(vec2(0.0, overflow));
            }
            result
        })
        .inner
    };
    match options.layout {
        FormLayout::Vertical => ui.vertical(draw).inner,
        FormLayout::Horizontal => ui.horizontal_top(draw).inner,
        FormLayout::Inline => {
            let metrics = ThemeMetrics::current(ui);
            let label_width = label_job(ui, label, required, options, f32::INFINITY)
                .galley
                .size()
                .x
                + if label.is_empty() {
                    0.0
                } else {
                    metrics.spacing
                };
            let tooltip_width =
                if !label.is_empty() && tooltip.is_some_and(|tip| !tip.title.is_empty()) {
                    18.0
                } else {
                    0.0
                };
            let width = (label_width
                + tooltip_width
                + required_tag_width(ui, mark)
                + presentation.content_indent.max(0.0)
                + options.input_width.max(40.0))
            .min(ui.available_width());
            // Reserve the item's total width before drawing so egui wraps the whole item.
            ui.allocate_ui_with_layout(
                vec2(width, metrics.height(presentation.size)),
                Layout::left_to_right(Align::Min),
                draw,
            )
            .inner
        }
    }
}

/// Pick the strongest input status. Example: a warning and error yield an error border.
fn validation_status(messages: &[(InputStatus, &str)]) -> InputStatus {
    if messages
        .iter()
        .any(|(status, _)| *status == InputStatus::Error)
    {
        InputStatus::Error
    } else if messages
        .iter()
        .any(|(status, _)| *status == InputStatus::Warning)
    {
        InputStatus::Warning
    } else {
        InputStatus::Normal
    }
}

/// A measured label with its inline colors and accessibility name.
struct FormLabel<'a> {
    /// Shaped text fragments, including visual markers.
    galley: std::sync::Arc<egui::Galley>,
    /// Original field name for assistive technology.
    name: &'a str,
}

/// Shape a form label with tokens. Example: horizontal `Email` gains a spaced colon.
fn label_job<'a>(
    ui: &Ui,
    label: &'a str,
    required: bool,
    options: FormLayoutOptions,
    wrap: f32,
) -> FormLabel<'a> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let colon = options.layout != FormLayout::Vertical && options.colon;
    let name = if colon {
        label.trim_end().trim_end_matches([':', '：'])
    } else {
        label
    };
    let font = metrics.font(Size::Middle);
    let label_color = FormPresentation::current(ui)
        .label_color
        .unwrap_or(theme.text);
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    let mut append = |text: &str, spacing: f32, color: Color32| {
        let mut format = TextFormat::simple(font.clone(), color);
        format.line_height = Some((font.size * (22.0 / 14.0)).round());
        job.append(text, spacing, format);
    };
    if !name.is_empty() {
        let mark = required && options.required_mark == FormRequiredMark::Required;
        if mark {
            append("*", 0.0, theme.error.normal);
        }
        append(
            name,
            if mark { metrics.spacing * 0.5 } else { 0.0 },
            label_color,
        );
        if options.required_mark == FormRequiredMark::Optional && !required {
            append("(optional)", metrics.spacing * 0.5, theme.tertiary_text());
        }
        if colon {
            append(":", metrics.spacing * 0.25, label_color);
        }
    }
    FormLabel {
        galley: ui.fonts_mut(|fonts| fonts.layout_job(job)),
        name,
    }
}

/// Paint and identify the label. Example: a horizontal column right-aligns captions at the control edge.
fn form_label(
    ui: &mut Ui,
    label: &str,
    required: bool,
    options: FormLayoutOptions,
    tooltip: Option<FormLabelTooltip<'_>>,
    mark: Option<FormRequiredTag>,
) -> Id {
    let metrics = ThemeMetrics::current(ui);
    let presentation = FormPresentation::current(ui);
    let gap = if label.is_empty() {
        0.0
    } else {
        metrics.spacing
    };
    let available = ui.available_width();
    let mark_width = required_tag_width(ui, mark);
    let tooltip_width = if !label.is_empty() && tooltip.is_some_and(|tip| !tip.title.is_empty()) {
        18.0
    } else {
        0.0
    };
    let column = options
        .label_width
        .max(0.0)
        .min((available - 40.0).max(0.0));
    let wrap = match options.layout {
        FormLayout::Vertical => (available - tooltip_width - mark_width).max(1.0),
        FormLayout::Horizontal if presentation.label_wrap => {
            (column - gap - tooltip_width - mark_width).max(1.0)
        }
        _ => f32::INFINITY,
    };
    let label = label_job(ui, label, required, options, wrap);
    let width = label.galley.size().x;
    let height = metrics.height(presentation.size);
    let size = match options.layout {
        FormLayout::Vertical => vec2(
            (mark_width + width + tooltip_width).min(available),
            label.galley.size().y,
        ),
        FormLayout::Horizontal => vec2(column, label.galley.size().y.max(height)),
        FormLayout::Inline => vec2(
            (mark_width + width + gap + tooltip_width).min((available - 40.0).max(0.0)),
            height,
        ),
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let right = rect.right()
        - if options.layout == FormLayout::Vertical {
            0.0
        } else {
            gap
        };
    let text_right = (right - tooltip_width).max(rect.left());
    let span = (text_right - rect.left() - mark_width - width).max(0.0);
    let left = rect.left()
        + match (options.layout, presentation.label_align) {
            (FormLayout::Horizontal, Align::Max) => span,
            (FormLayout::Horizontal, Align::Center) => span * 0.5,
            _ => 0.0,
        };
    if !label.name.is_empty() {
        response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), label.name));
        let painter = ui.painter().with_clip_rect(rect.with_max_x(text_right));
        if let Some(mark) = mark {
            // Draw the tag in the reserved label prefix so it cannot shift the support icon.
            let bounds =
                Rect::from_min_size(pos2(left, rect.center().y - 11.0), vec2(mark_width, 22.0));
            let mut tag = ui.new_child(
                UiBuilder::new()
                    .id_salt(response.id.with("required-mark"))
                    .max_rect(bounds)
                    .layout(Layout::top_down(Align::Min)),
            );
            tag.set_clip_rect(painter.clip_rect());
            crate::tag_with(
                &mut tag,
                mark.text,
                crate::TagOptions {
                    variant: crate::TagVariant::Filled,
                    accent: Some(&mark.accent),
                    ..Default::default()
                },
            );
        }
        painter.galley(
            pos2(
                left + mark_width,
                rect.center().y - label.galley.size().y * 0.5,
            ),
            label.galley,
            Color32::PLACEHOLDER,
        );
        if let Some(tooltip) = tooltip.filter(|tooltip| !tooltip.title.is_empty())
            && right - rect.left() >= tooltip_width
        {
            let position = pos2(
                (left + mark_width + width).min(text_right) + 11.0,
                rect.center().y,
            );
            let bounds = Rect::from_center_size(position, vec2(14.0, 14.0));
            let clickable = if tooltip.behavior.triggers.is_empty() {
                matches!(
                    tooltip.popup.trigger,
                    PopupTrigger::Click | PopupTrigger::ContextMenu
                )
            } else {
                tooltip.behavior.triggers.iter().any(|trigger| {
                    matches!(trigger, PopupTrigger::Click | PopupTrigger::ContextMenu)
                })
            };
            let help = ui
                .interact(
                    bounds,
                    response.id.with("label-help"),
                    if clickable {
                        Sense::click()
                    } else {
                        Sense::focusable_noninteractive()
                    },
                )
                .on_hover_cursor(egui::CursorIcon::Help);
            help.widget_info(|| {
                WidgetInfo::labeled(
                    Role::Button,
                    ui.is_enabled(),
                    format!("About {}", label.name),
                )
            });
            if let Some(icon) = tooltip
                .icon
                .or_else(|| OfficialIcon::find("question-circle", IconStyle::Outlined))
            {
                icon.paint(
                    ui,
                    bounds,
                    IconColors {
                        primary: Theme::current(ui).tertiary_text(),
                        secondary: Color32::TRANSPARENT,
                    },
                );
            }
            crate::tooltip_with_behavior(
                help,
                tooltip.title,
                tooltip.color.unwrap_or(Color32::from_gray(46)),
                tooltip.popup,
                tooltip.behavior,
                None,
            );
        }
    }
    response.id
}

/// Measure the Ant Tag. Example: a 45-point caption uses 61 points.
fn required_tag_width(ui: &Ui, mark: Option<FormRequiredTag>) -> f32 {
    mark.map_or(0.0, |mark| {
        // Read metrics before locking the fonts; context reads inside `fonts_mut` deadlock.
        let font = ThemeMetrics::current(ui).small_font();
        let text = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap(mark.text.to_owned(), font, Color32::PLACEHOLDER)
        });
        text.size().x + 16.0
    })
}

/// Draw a text input with Form.Item feedback, extra help, and a label tooltip.
pub fn form_input_item(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    item: FormItemOptions<'_>,
    layout: FormLayoutOptions,
) -> Response {
    form_input_item_with_messages(ui, label, value, item, layout, &[])
}

/// Draw errors before warnings and supplemental messages. Example: show both password rules.
///
/// An explicit `item.help` replaces the generated messages.
pub fn form_input_item_with_messages(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    item: FormItemOptions<'_>,
    layout: FormLayoutOptions,
    messages: &[(InputStatus, &str)],
) -> Response {
    form_input_item_presented(ui, label, value, item, layout, messages, None)
}

/// Paint a Form.Item with a custom label tooltip. Example: use InfoCircleOutlined and right placement.
pub fn form_input_item_presented(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    item: FormItemOptions<'_>,
    layout: FormLayoutOptions,
    messages: &[(InputStatus, &str)],
    tooltip: Option<FormLabelTooltip<'_>>,
) -> Response {
    let feedback = match (item.feedback, validation_status(messages)) {
        (FormFeedback::None, InputStatus::Error) => FormFeedback::Error,
        (FormFeedback::None, InputStatus::Warning) => FormFeedback::Warning,
        (feedback, _) => feedback,
    };
    let status = match feedback {
        FormFeedback::Error => InputStatus::Error,
        FormFeedback::Warning => InputStatus::Warning,
        _ => InputStatus::Normal,
    };
    let help = item.help.map(|message| (status, message));
    let validation = if help.is_some() {
        help.as_slice()
    } else {
        messages
    };
    draw_form_field(
        ui,
        label,
        item.required,
        validation,
        layout,
        item.extra,
        tooltip.or_else(|| item.tooltip.map(FormLabelTooltip::new)),
        |ui, label_id, _| {
            let presentation = FormPresentation::current(ui);
            let show_icon = item.has_feedback && feedback != FormFeedback::None;
            let icon_size = ThemeMetrics::current(ui).font(Size::Middle).size;
            let response = ui.add(
                Input::new(value)
                    .labelled_by(label_id)
                    .status(status)
                    .size(presentation.size)
                    .variant(presentation.variant)
                    .width(layout.input_width)
                    .trailing_reserved(if show_icon { icon_size + 4.0 } else { 0.0 }),
            );
            ui.ctx().accesskit_node_builder(response.id, |node| {
                if item.required {
                    node.set_required();
                }
                if feedback == FormFeedback::Error {
                    node.set_invalid(egui::accesskit::Invalid::True);
                }
                if feedback == FormFeedback::Validating {
                    node.set_busy();
                }
            });
            if show_icon {
                paint_form_feedback(ui, response.rect, feedback, presentation.size, icon_size);
            }
            let input_id = response.id;
            (response, Some(input_id))
        },
    )
}

/// Draw the status glyph inside the input's trailing padding. Validating rotates once per second.
pub(crate) fn paint_form_feedback(
    ui: &Ui,
    rect: Rect,
    feedback: FormFeedback,
    size: Size,
    icon_size: f32,
) {
    let theme = Theme::current(ui);
    let (name, style, color) = match feedback {
        FormFeedback::Success => ("check-circle", IconStyle::Filled, theme.success.normal),
        FormFeedback::Warning => (
            "exclamation-circle",
            IconStyle::Filled,
            theme.warning.normal,
        ),
        FormFeedback::Error => ("close-circle", IconStyle::Filled, theme.error.normal),
        FormFeedback::Validating => ("loading", IconStyle::Outlined, theme.primary.normal),
        FormFeedback::None => return,
    };
    if let Some(icon) = OfficialIcon::find(name, style) {
        let padding = ComponentTokens::current(ui)
            .input
            .and_then(|input| input.padding_inline)
            .unwrap_or(if size == Size::Small { 7 } else { 11 })
            .min(127);
        let bounds = Rect::from_center_size(
            pos2(
                rect.right() - f32::from(padding) - icon_size * 0.5,
                rect.center().y,
            ),
            vec2(icon_size, icon_size),
        );
        let angle = if feedback == FormFeedback::Validating
            && ThemeMetrics::current(ui).motion
            && ui.is_rect_visible(bounds)
        {
            ui.ctx().request_repaint();
            ui.input(|input| input.time.rem_euclid(1.0) as f32 * std::f32::consts::TAU)
        } else {
            0.0
        };
        icon.paint_rotated(
            ui,
            bounds,
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
            angle,
        );
    }
}

/// Show a single-line form field. Example: `form_input(ui, "Email", &mut email, true, error)`.
pub fn form_input(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    required: bool,
    validation: Option<(InputStatus, &str)>,
) -> Response {
    form_input_with(
        ui,
        label,
        value,
        required,
        validation,
        FormLayoutOptions::default(),
    )
}

/// Show a labeled Input in a configured form. Example: an inline input uses the supplied width.
pub fn form_input_with(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    required: bool,
    validation: Option<(InputStatus, &str)>,
    options: FormLayoutOptions,
) -> Response {
    form_input_with_messages(ui, label, value, required, validation.as_slice(), options)
}

/// Draw labeled input feedback. Example: a length error appears above a nonblocking warning.
pub(super) fn form_input_with_messages(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    required: bool,
    validation: &[(InputStatus, &str)],
    options: FormLayoutOptions,
) -> Response {
    draw_form_field(
        ui,
        label,
        required,
        validation,
        options,
        None,
        None,
        |ui, label_id, status| {
            let width = options.input_width.max(40.0).min(ui.available_width());
            let presentation = FormPresentation::current(ui);
            let response = ui.add(
                Input::new(value)
                    .labelled_by(label_id)
                    .status(status)
                    .size(presentation.size)
                    .variant(presentation.variant)
                    .width(width),
            );
            ui.ctx().accesskit_node_builder(response.id, |node| {
                if required {
                    node.set_required();
                }
                if status == InputStatus::Error {
                    node.set_invalid(egui::accesskit::Invalid::True);
                }
            });
            let input_id = response.id;
            (response, Some(input_id))
        },
    )
}

/// Draw Submit and Reset actions. Example: `form_actions(ui, !saving) == Some(FormAction::Submit)`.
pub fn form_actions(ui: &mut Ui, enabled: bool) -> Option<FormAction> {
    let size = FormPresentation::current(ui).size;
    ui.horizontal(|ui| {
        let submit = ui
            .add(Button::primary("Submit").size(size).enabled(enabled))
            .clicked();
        let reset = ui
            .add(Button::new("Reset").size(size).enabled(enabled))
            .clicked();
        if submit {
            Some(FormAction::Submit)
        } else {
            reset.then_some(FormAction::Reset)
        }
    })
    .inner
}
