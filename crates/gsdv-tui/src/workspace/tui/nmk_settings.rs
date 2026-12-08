//! NMK settings table. Hidden agent-specific fields stay in the draft when a role switches agent.
use super::*;
use gsdv_core::nmk_model::{
    NmkRole, RoleDefaults, default_effort, default_model, nmk_effort_levels,
};
use termframe::widgets::DialogEvent;

const ROLES: [(NmkRole, &str); 3] = [(NmkRole::N, "N"), (NmkRole::M, "M"), (NmkRole::K, "K")];
const HEADINGS: [&str; 4] = ["Agent", "Model", "Effort", "Provider"];
// Draft order within a role: agent, Codex model/effort, Claude model/effort, Codex provider.
const STRIDE: usize = 6;
const SHARED: usize = ROLES.len() * STRIDE;

const GLOBAL_AGENT: usize = SHARED + 1;
const GLOBAL_PROVIDER: usize = GLOBAL_AGENT + 1;
const GROUPS: [(&str, NmkRole, AgentKind); 3] = [
    ("Codex N/M", NmkRole::N, AgentKind::Codex),
    ("Codex K", NmkRole::K, AgentKind::Codex),
    ("Claude N/M/K", NmkRole::N, AgentKind::Claude),
];

const SUITE_CONCURRENCY: usize = GLOBAL_PROVIDER + 1 + GROUPS.len() * 2;

/// Build a choice with D at index zero, e.g. an unset Claude effort shows D.
fn choice(label: &str, options: &[&str], value: Option<&str>) -> FormField {
    FormField::Choice {
        label: label.into(),
        selected: options
            .iter()
            .position(|v| Some(*v) == value)
            .map_or(0, |i| i + 1),
        options: std::iter::once("D")
            .chain(options.iter().copied())
            .map(str::to_owned)
            .collect(),
    }
}

/// Open the workspace draft, e.g. keep the saved Codex model behind a Claude row.
pub(super) fn form(
    ws: &WorkspaceViewData,
    defaults: &NmkDefaults,
    provider: Option<String>,
) -> FormDialog {
    let mut models = ws.nmk.models.clone();
    let mut fields = Vec::with_capacity(SUITE_CONCURRENCY + 1);
    for (role, _) in ROLES {
        fields.push(choice(
            "Agent",
            &AgentKind::all().map(AgentKind::title),
            models.role_agent_mut(role).map(AgentKind::title),
        ));
        for kind in AgentKind::all() {
            let entry = models.role_fields(role, kind);
            fields.push(FormField::Text {
                label: "Model".into(),
                value: std::mem::take(entry.model),
            });
            fields.push(choice(
                "Effort",
                nmk_effort_levels(kind),
                entry.effort.as_deref(),
            ));
        }
        let provider = models
            .role_fields(role, AgentKind::Codex)
            .provider
            .expect("Codex provider");
        fields.push(FormField::Text {
            label: "Provider".into(),
            value: std::mem::take(provider),
        });
    }
    fields.push(FormField::Text {
        label: "Shared Codex provider".into(),
        value: models.model_provider,
    });
    fields.push(choice(
        "Global agent",
        &AgentKind::all().map(AgentKind::title),
        defaults.agent.map(AgentKind::title),
    ));
    fields.push(FormField::Text {
        label: "Global Codex provider".into(),
        value: defaults.provider.clone(),
    });
    for (_, role, kind) in GROUPS {
        let group = defaults.group(role, kind);
        fields.push(FormField::Text {
            label: "Global model".into(),
            value: group.model.clone(),
        });
        fields.push(choice(
            "Global effort",
            nmk_effort_levels(kind),
            Some(&group.effort),
        ));
    }
    fields.push(FormField::Text {
        label: "Suite concurrency (global)".into(),
        value: defaults
            .suite_concurrency
            .map(|n| n.to_string())
            .unwrap_or_default(),
    });
    FormDialog {
        title: "NMK Settings".into(),
        fields,
        active: 0,
        error: None,
        submit: FormSubmit::NmkWorkspaceModels(ws.path.clone(), ws.agent_kind, provider),
    }
}

/// Resolve the selected role agent, e.g. D returns None so the workspace agent applies.
fn agent(form: &FormDialog, field: usize) -> Option<AgentKind> {
    match form_choice(form, field) {
        1 => Some(AgentKind::Codex),
        2 => Some(AgentKind::Claude),
        _ => None,
    }
}

/// Read the entire draft on save, e.g. an inactive Claude model survives a switch to Codex.
pub(super) fn values(form: &FormDialog) -> NmkWorkspaceModels {
    let mut models = NmkWorkspaceModels::default();
    for (row, (role, _)) in ROLES.into_iter().enumerate() {
        let base = row * STRIDE;
        *models.role_agent_mut(role) = agent(form, base);
        for (offset, kind) in [(1, AgentKind::Codex), (3, AgentKind::Claude)] {
            let entry = models.role_fields(role, kind);
            *entry.model = form_text(form, base + offset);
            *entry.effort = form_choice(form, base + offset + 1)
                .checked_sub(1)
                .and_then(|i| nmk_effort_levels(kind).get(i))
                .map(|v| (*v).to_owned());
            if let Some(provider) = entry.provider {
                *provider = form_text(form, base + 5);
            }
        }
    }
    models.model_provider = form_text(form, SHARED);
    models
}

/// Collect the global draft only on Save, e.g. clearing the Claude effort restores high.
pub(super) fn global_values(
    form: &FormDialog,
    language: AppLanguage,
) -> Result<NmkDefaults, String> {
    let group = |row: usize| {
        let field = GLOBAL_PROVIDER + 1 + row * 2;
        let effort = match &form.fields[field + 1] {
            FormField::Choice {
                options, selected, ..
            } if *selected > 0 => options[*selected].clone(),
            _ => String::new(),
        };
        RoleDefaults {
            model: form_text(form, field),
            effort,
        }
    };
    let limit = form_text(form, SUITE_CONCURRENCY);
    let suite_concurrency = if limit.trim().is_empty() {
        None
    } else {
        Some(limit.trim().parse().map_err(|_| {
            i18n::text(language, "Suite concurrency must be a positive integer").to_owned()
        })?)
    };
    Ok(NmkDefaults {
        suite_concurrency,
        agent: agent(form, GLOBAL_AGENT),
        provider: form_text(form, GLOBAL_PROVIDER),
        codex_nm: group(0),
        codex_k: group(1),
        claude: group(2),
    })
}

/// Map the four displayed columns to form fields, e.g. a Claude provider has no focus target.
fn cells(form: &FormDialog, inherited: AgentKind, row: usize) -> [Option<usize>; 4] {
    let base = row * STRIDE;
    let codex = agent(form, base)
        .or_else(|| agent(form, GLOBAL_AGENT))
        .unwrap_or(inherited)
        == AgentKind::Codex;
    let model = base + if codex { 1 } else { 3 };
    [
        Some(base),
        Some(model),
        Some(model + 1),
        codex.then_some(base + 5),
    ]
}

/// Open a dropdown or batch text field for the addressed cells, e.g. an Effort heading targets three roles.
fn editor(
    form: &FormDialog,
    parent: uiloop::OverlayId,
    inherited: AgentKind,
    row: Option<usize>,
    col: usize,
    rect: TuiRect,
) -> Option<TuiLayer> {
    let targets: Vec<_> = (0..ROLES.len())
        .filter(|&i| row.is_none_or(|selected| selected == i))
        .filter_map(|i| cells(form, inherited, i)[col])
        .collect();
    let (&first, _) = targets.split_first()?;
    match &form.fields[first] {
        FormField::Text { .. } if row.is_none() => Some(TuiLayer::Form(FormDialog {
            title: format!("Set {} for all applicable roles", HEADINGS[col]),
            fields: vec![FormField::Text {
                label: HEADINGS[col].into(),
                value: String::new(),
            }],
            active: 0,
            submit: FormSubmit::NmkColumn(parent, targets),
            error: None,
        })),
        FormField::Choice { .. } => {
            let (x, _) = column(rect, col);
            choice_menu(
                form,
                parent,
                targets,
                x,
                rect.y + row.map_or(2, |i| 3 + i as u16),
            )
        }
        _ => None,
    }
}

/// Open a cell or column dropdown, e.g. a mixed effort column offers all Codex choices.
fn choice_menu(
    form: &FormDialog,
    parent: uiloop::OverlayId,
    targets: Vec<usize>,
    x: u16,
    y: u16,
) -> Option<TuiLayer> {
    let options = targets
        .iter()
        .filter_map(|&i| match &form.fields[i] {
            FormField::Choice { options, .. } => Some(options),
            _ => None,
        })
        .max_by_key(|options| options.len())?;
    let items = options
        .iter()
        .map(|value| MenuItem {
            label: value.clone(),
            action: Some(MenuAction::Queue(TuiAppAction::NmkSettingsDraft(
                parent,
                targets.clone(),
                value.clone(),
            ))),
        })
        .collect();
    let mut menu = ContextMenu::new(x, y, items);
    if targets.len() == 1 {
        menu.selected = form_choice(form, targets[0]);
    }
    Some(TuiLayer::Menu(menu))
}

/// Place global field pairs in their own rows, e.g. the final row holds Claude model and effort.
fn global_cell(rect: TuiRect, field: usize) -> TuiRect {
    if field == SUITE_CONCURRENCY {
        let (left, row) = if rect.height < 13 {
            (rect.width.saturating_sub(8), 5)
        } else {
            (30.min(rect.width.saturating_sub(8)), 11)
        };
        return TuiRect::new(
            rect.x + left,
            rect.y + row,
            rect.width.saturating_sub(left + 2),
            1,
        );
    }
    let offset = field - GLOBAL_AGENT;
    let split = rect.width * 3 / 5;
    let label = if rect.width < 60 { 15 } else { 27 };
    let (left, right) = if offset % 2 == 0 {
        (label, split)
    } else {
        (split, rect.width.saturating_sub(2))
    };
    TuiRect::new(
        rect.x + left,
        rect.y + 7 + (offset / 2) as u16,
        right.saturating_sub(left),
        1,
    )
}

/// Click a header to edit its whole column, or a choice cell for its dropdown.
pub(super) fn mouse_editor(
    form: &mut FormDialog,
    parent: uiloop::OverlayId,
    inherited: AgentKind,
    x: u16,
    y: u16,
    screen: (u16, u16),
) -> Option<TuiLayer> {
    let rect = layout(screen);
    if let Some(field) =
        (GLOBAL_AGENT..form.fields.len()).find(|&field| global_cell(rect, field).contains(x, y))
    {
        form.active = field;
        let cell = global_cell(rect, field);
        return choice_menu(form, parent, vec![field], cell.x, cell.y + 1);
    }
    if !rect.contains(x, y) || !(rect.y + 1..=rect.y + 4).contains(&y) {
        return None;
    }
    let col = (0..HEADINGS.len()).find(|&col| {
        let (start, width) = column(rect, col);
        (start..start + width).contains(&x)
    })?;
    let row = usize::from(y - rect.y - 1).checked_sub(1);
    if let Some(i) = row {
        form.active = cells(form, inherited, i)[col]?;
    }
    editor(form, parent, inherited, row, col, rect)
}

/// Open the focused choice, e.g. Down on M's Agent opens D, codex and claude.
pub(super) fn key_editor(
    form: &FormDialog,
    parent: uiloop::OverlayId,
    inherited: AgentKind,
    key: &KeyEvent,
    screen: (u16, u16),
) -> Option<TuiLayer> {
    if !matches!(
        key.code,
        KeyCode::Char(' ') | KeyCode::Down | KeyCode::Up | KeyCode::Left | KeyCode::Right
    ) || !matches!(form.fields.get(form.active), Some(FormField::Choice { .. }))
    {
        return None;
    }
    if form.active >= GLOBAL_AGENT {
        let cell = global_cell(layout(screen), form.active);
        return choice_menu(form, parent, vec![form.active], cell.x, cell.y + 1);
    }
    let row = form.active / STRIDE;
    let col = cells(form, inherited, row)
        .iter()
        .position(|field| *field == Some(form.active))?;
    editor(form, parent, inherited, Some(row), col, layout(screen))
}

/// Apply to the originating settings draft, e.g. mixed Effort xhigh only updates Codex rows.
pub(super) fn apply(form: &mut FormDialog, fields: &[usize], value: &str) {
    for &i in fields {
        match form.fields.get_mut(i) {
            Some(FormField::Text { value: text, .. }) => value.clone_into(text),
            Some(FormField::Choice {
                options, selected, ..
            }) => {
                if let Some(index) = options.iter().position(|option| option == value) {
                    *selected = index;
                }
            }
            None => {}
        }
    }
}

/// Tab traverses visible fields only. Example: Claude effort → next role's agent.
pub(super) fn key(form: &mut FormDialog, inherited: AgentKind, key: &KeyEvent) -> DialogEvent {
    if !matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        return form.handle_key(key);
    }
    let visible: Vec<_> = (0..ROLES.len())
        .flat_map(|row| cells(form, inherited, row))
        .flatten()
        .chain(SHARED..form.fields.len())
        .collect();
    let i = visible
        .iter()
        .position(|&field| field == form.active)
        .unwrap_or(0);
    let step = if key.code == KeyCode::BackTab {
        visible.len() - 1
    } else {
        1
    };
    form.active = visible[(i + step) % visible.len()];
    DialogEvent::None
}

/// Use the same geometry for drawing and input, e.g. a narrow terminal still has four columns.
fn layout(screen: (u16, u16)) -> TuiRect {
    let width = screen.0.saturating_sub(2).min(92);
    let height = screen.1.min(14);
    TuiRect::new(
        (screen.0 - width) / 2,
        (screen.1 - height) / 2,
        width,
        height,
    )
}

/// Return a table column's horizontal bounds, e.g. Model gets two shares for a longer name.
fn column(rect: TuiRect, col: usize) -> (u16, u16) {
    let available = rect.width.saturating_sub(7);
    let stops = [0, 2, 5, 7, 10].map(|part| available * part / 10);
    (rect.x + 5 + stops[col], stops[col + 1] - stops[col])
}

/// On a 12-line terminal use the bottom border for actions so the legend stays readable.
fn button_row(rect: TuiRect) -> u16 {
    rect.bottom()
        .saturating_sub(if rect.height <= 13 { 1 } else { 2 })
}

/// Click a field or button, e.g. clicking '-' cannot edit the saved Codex provider.
pub(super) fn click(
    form: &mut FormDialog,
    inherited: AgentKind,
    x: u16,
    y: u16,
    screen: (u16, u16),
) -> DialogEvent {
    let rect = layout(screen);
    if !rect.contains(x, y) {
        return DialogEvent::None;
    }
    let row = y - rect.y;
    if (2..=4).contains(&row) {
        for (col, field) in cells(form, inherited, usize::from(row - 2))
            .into_iter()
            .enumerate()
        {
            let (left, width) = column(rect, col);
            if let Some(field) = field.filter(|_| (left..left + width).contains(&x)) {
                form.active = field;
                break;
            }
        }
    } else if global_cell(rect, SUITE_CONCURRENCY).contains(x, y) {
        form.active = SUITE_CONCURRENCY;
    } else if row == 5 {
        form.active = SHARED;
    } else if y == button_row(rect) {
        return match x - rect.x {
            2..=7 => DialogEvent::Submit,
            10..=17 => DialogEvent::Cancel,
            _ => DialogEvent::None,
        };
    }
    DialogEvent::None
}

/// Draw the field value and focus marker, e.g. an empty editable model displays D.
fn draw_cell(
    form: &FormDialog,
    field: Option<usize>,
    frame: &mut [RenderLine],
    y: u16,
    x: u16,
    width: u16,
    fallback: &str,
) {
    let value = match field.and_then(|i| form.fields.get(i)) {
        Some(FormField::Text { value, .. }) if value.is_empty() => fallback,
        Some(FormField::Text { value, .. }) => value.as_str(),
        Some(FormField::Choice {
            options, selected, ..
        }) => {
            if *selected == 0 {
                fallback
            } else {
                options[*selected].as_str()
            }
        }
        None => "-",
    };
    let arrow = if matches!(
        field.and_then(|i| form.fields.get(i)),
        Some(FormField::Choice { .. })
    ) {
        " ▾"
    } else {
        ""
    };
    let marker = if field == Some(form.active) {
        "›"
    } else {
        " "
    };
    overlay_text(
        frame,
        y,
        x,
        &clip_text(&format!("{marker}{value}{arrow}"), width),
    );
}

/// Paint the role table with its defaults and actions, e.g. N, M and K share column headings.
pub(super) fn draw(
    language: AppLanguage,
    form: &FormDialog,
    inherited: AgentKind,
    provider: Option<&str>,
    frame: &mut [RenderLine],
    screen: (u16, u16),
) {
    let tr = |key| i18n::text(language, key);
    let rect = layout(screen);
    draw_box(
        frame,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        tr("NMK Settings"),
    );
    for (col, heading) in HEADINGS.iter().enumerate() {
        let (x, width) = column(rect, col);
        overlay_text(
            frame,
            rect.y + 1,
            x + 1,
            &clip_text(tr(heading), width.saturating_sub(1)),
        );
    }
    for (row, (_, name)) in ROLES.into_iter().enumerate() {
        let y = rect.y + 2 + row as u16;
        overlay_text(frame, y, rect.x + 2, name);
        for (col, field) in cells(form, inherited, row).into_iter().enumerate() {
            let (x, width) = column(rect, col);
            draw_cell(form, field, frame, y, x, width, "D");
        }
    }
    overlay_text(frame, rect.y + 5, rect.x + 2, tr("Shared Codex provider"));
    draw_cell(
        form,
        Some(SHARED),
        frame,
        rect.y + 5,
        rect.x + 24,
        (if rect.height < 13 {
            rect.width / 2
        } else {
            rect.width.saturating_sub(2)
        })
        .saturating_sub(24),
        "D",
    );
    let inner = rect.width.saturating_sub(4);
    overlay_text(
        frame,
        rect.y + 6,
        rect.x + 2,
        &clip_text(
            tr("Global defaults · D inherits · next agent launch"),
            inner,
        ),
    );
    overlay_text(
        frame,
        rect.y + 7,
        rect.x + 2,
        &clip_text(
            tr("Agent / Provider"),
            global_cell(rect, GLOBAL_AGENT).x.saturating_sub(rect.x + 2),
        ),
    );
    for (row, (label, _, _)) in GROUPS.iter().enumerate() {
        let label = if rect.width >= 60 {
            format!("{label} {}", tr("model/effort"))
        } else {
            label.to_string()
        };
        overlay_text(frame, rect.y + 8 + row as u16, rect.x + 2, &label);
    }
    let limit_cell = global_cell(rect, SUITE_CONCURRENCY);
    let limit_label = if rect.height < 13 {
        rect.x + rect.width / 2
    } else {
        rect.x + 2
    };
    overlay_text(
        frame,
        limit_cell.y,
        limit_label,
        &clip_text(
            tr("Suite concurrency (global)"),
            limit_cell.x.saturating_sub(limit_label),
        ),
    );
    let fallback_limit = gsdv_core::nmk_run_slots::default_limit().to_string();
    for field in GLOBAL_AGENT..form.fields.len() {
        let cell = global_cell(rect, field);
        let fallback = match field {
            SUITE_CONCURRENCY => &fallback_limit,
            GLOBAL_AGENT => inherited.title(),
            GLOBAL_PROVIDER => provider.unwrap_or(tr("Codex CLI default")),
            _ => {
                let offset = field - GLOBAL_PROVIDER - 1;
                let (_, role, kind) = GROUPS[offset / 2];
                if offset % 2 == 0 {
                    default_model(role, kind)
                } else {
                    default_effort(role, kind)
                }
            }
        };
        draw_cell(
            form,
            Some(field),
            frame,
            cell.y,
            cell.x,
            cell.width,
            fallback,
        );
    }
    if let Some(error) = &form.error {
        overlay_text(
            frame,
            button_row(rect),
            rect.x + 2,
            &clip_text(error, inner),
        );
        return;
    }
    overlay_text(
        frame,
        button_row(rect),
        rect.x + 2,
        &clip_text(
            tr("[Save]  [Cancel]    Tab: Next    Space: Choose    Click a heading to set all"),
            inner,
        ),
    );
}
