//! NMK settings table: one draft of the project role settings and the global defaults.
//! Cells are addressed by (role, column) enums; drawing and hit testing share one layout.
use super::*;
use gsdv_core::nmk_model::{Effort, NmkRole, default_model};
use termframe::text::display_width;
use termframe::widgets::DialogEvent;

/// A column of the project role table, e.g. Effort of M.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Column {
    /// Agent the role runs.
    Agent,
    /// Model of the role's effective agent.
    Model,
    /// Effort of the role's effective agent.
    Effort,
    /// Codex provider of the role (Codex rows only).
    Provider,
}

impl Column {
    /// Columns in display order.
    const ALL: [Self; 4] = [Self::Agent, Self::Model, Self::Effort, Self::Provider];

    /// Untranslated heading, e.g. Effort -> "Effort".
    fn heading(self) -> &'static str {
        match self {
            Self::Agent => "Agent",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Provider => "Provider",
        }
    }
}

/// Field of one global role setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    /// Model name.
    Model,
    /// Reasoning effort.
    Effort,
}

/// One editable cell of the table, e.g. `Role(M, Effort)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cell {
    /// Project setting of a role.
    Role(NmkRole, Column),
    /// Project-wide shared Codex provider.
    SharedProvider,
    /// Global default agent.
    GlobalAgent,
    /// Global Codex provider.
    GlobalProvider,
    /// Global model or effort of a role and agent.
    Global(NmkRole, AgentKind, Field),
    /// Global Suite concurrency.
    Suite,
}

/// A value chosen from a dropdown or typed into a column form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Value {
    /// Agent choice; None inherits.
    Agent(Option<AgentKind>),
    /// Effort choice; None inherits.
    Effort(Option<Effort>),
    /// Text for a model or provider.
    Text(String),
}

/// An edit sent back to the open table by one of its popups.
#[derive(Debug, Clone)]
pub(crate) enum Edit {
    /// Set one cell, e.g. M's Effort -> medium.
    Cell(Cell, Value),
    /// Set a whole project column where it applies, e.g. Provider skips Claude rows.
    Column(Column, Value),
}

/// Action buttons on the bottom row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    /// Save and close.
    Save,
    /// Close without saving.
    Cancel,
}

/// One positioned element of the table.
#[derive(Debug, Clone)]
enum Item {
    /// Static text.
    Label(String),
    /// Project column heading; clicking edits the whole column.
    Header(Column),
    /// Editable cell.
    Cell(Cell),
    /// Action button with its translated label.
    Button(Button, &'static str),
    /// Key hints or the validation error beside the buttons.
    Hint(String),
}

/// What a key or click asks the TUI to do next.
pub(super) enum Outcome {
    /// Repaint only.
    None,
    /// Save the draft.
    Submit,
    /// Close without saving.
    Cancel,
    /// Open a popup layer, e.g. a dropdown.
    Open(Box<TuiLayer>),
}

/// Open settings draft for one workspace.
#[derive(Debug, Clone)]
pub(super) struct Table {
    /// Workspace the draft is saved to.
    path: PathBuf,
    /// Workspace agent, inherited when the global agent is D.
    workspace_agent: AgentKind,
    /// Workspace Codex provider shown when the global provider is D.
    workspace_provider: Option<String>,
    /// Project role settings draft.
    models: NmkWorkspaceModels,
    /// Global defaults draft.
    defaults: NmkDefaults,
    /// Suite concurrency text; empty inherits.
    suite: String,
    /// Focused cell.
    focus: Cell,
    /// Validation error shown instead of the hints.
    error: Option<String>,
}

impl Table {
    /// Start a draft from saved settings, e.g. a Claude M keeps its hidden Codex model.
    pub(super) fn new(
        ws: &WorkspaceViewData,
        defaults: &NmkDefaults,
        provider: Option<String>,
    ) -> Self {
        Self {
            path: ws.path.clone(),
            workspace_agent: ws.agent_kind,
            workspace_provider: provider,
            models: ws.nmk.models.clone(),
            defaults: defaults.clone(),
            suite: defaults
                .suite_concurrency
                .map(|n| n.to_string())
                .unwrap_or_default(),
            focus: Cell::Role(NmkRole::N, Column::Agent),
            error: None,
        }
    }

    /// Agent a D role runs, e.g. global D -> the workspace agent.
    fn inherited(&self) -> AgentKind {
        self.defaults.agent.unwrap_or(self.workspace_agent)
    }

    /// Effective agent of a role row, e.g. M set to Claude -> Claude.
    fn kind(&self, role: NmkRole) -> AgentKind {
        self.models.role(role).agent.unwrap_or(self.inherited())
    }

    /// Whether a cell can be edited, e.g. a Claude row has no provider.
    fn editable(&self, cell: Cell) -> bool {
        match cell {
            Cell::Role(role, Column::Provider) => self.kind(role) == AgentKind::Codex,
            _ => true,
        }
    }

    /// Editable cells in Tab order, e.g. a Claude row skips Provider.
    fn tab_order(&self) -> Vec<Cell> {
        let mut cells: Vec<_> = NmkRole::ALL
            .into_iter()
            .flat_map(|role| Column::ALL.map(|col| Cell::Role(role, col)))
            .collect();
        cells.extend([
            Cell::SharedProvider,
            Cell::GlobalAgent,
            Cell::GlobalProvider,
        ]);
        for role in NmkRole::ALL {
            for kind in AgentKind::all() {
                cells.extend([Field::Model, Field::Effort].map(|f| Cell::Global(role, kind, f)));
            }
        }
        cells.push(Cell::Suite);
        cells.retain(|&cell| self.editable(cell));
        cells
    }

    /// Text behind a text cell, e.g. `Role(K, Model)` -> K's model for its agent.
    fn text_mut(&mut self, cell: Cell) -> Option<&mut String> {
        if !self.editable(cell) {
            return None;
        }
        Some(match cell {
            Cell::Role(role, Column::Model) => {
                let kind = self.kind(role);
                &mut self.models.role_mut(role).models.get_mut(kind).model
            }
            Cell::Role(role, Column::Provider) => &mut self.models.role_mut(role).provider,
            Cell::SharedProvider => &mut self.models.model_provider,
            Cell::GlobalProvider => &mut self.defaults.provider,
            Cell::Global(role, kind, Field::Model) => {
                &mut self.defaults.roles[role.index()].get_mut(kind).model
            }
            Cell::Suite => &mut self.suite,
            _ => return None,
        })
    }

    /// Dropdown choices of a choice cell, e.g. Claude effort -> D, medium, high.
    fn choices(&self, cell: Cell) -> Option<Vec<Value>> {
        match cell {
            Cell::Role(_, Column::Agent) | Cell::GlobalAgent => Some(agent_values()),
            Cell::Role(role, Column::Effort) => Some(effort_values(self.kind(role))),
            Cell::Global(_, kind, Field::Effort) => Some(effort_values(kind)),
            _ => None,
        }
    }

    /// Current value of a choice cell, e.g. an unset effort -> Effort(None).
    fn choice(&self, cell: Cell) -> Option<Value> {
        Some(match cell {
            Cell::Role(role, Column::Agent) => Value::Agent(self.models.role(role).agent),
            Cell::GlobalAgent => Value::Agent(self.defaults.agent),
            Cell::Role(role, Column::Effort) => {
                Value::Effort(self.models.role(role).models.get(self.kind(role)).effort)
            }
            Cell::Global(role, kind, Field::Effort) => {
                Value::Effort(self.defaults.setting(role, kind).effort)
            }
            _ => return None,
        })
    }

    /// Store a value in one cell; a mismatched value is ignored, e.g. xhigh on a Claude row.
    fn set(&mut self, cell: Cell, value: Value) {
        match (cell, value) {
            (Cell::Role(role, Column::Agent), Value::Agent(agent)) => {
                self.models.role_mut(role).agent = agent
            }
            (Cell::GlobalAgent, Value::Agent(agent)) => self.defaults.agent = agent,
            (Cell::Role(role, Column::Effort), Value::Effort(level)) => {
                let kind = self.kind(role);
                if level.is_none_or(|level| level.supported(kind)) {
                    self.models.role_mut(role).models.get_mut(kind).effort = level;
                }
            }
            (Cell::Global(role, kind, Field::Effort), Value::Effort(level))
                if level.is_none_or(|level| level.supported(kind)) =>
            {
                self.defaults.roles[role.index()].get_mut(kind).effort = level;
            }
            (cell, Value::Text(text)) => {
                if let Some(value) = self.text_mut(cell) {
                    *value = text;
                }
            }
            _ => {}
        }
    }

    /// Apply a popup edit, e.g. Provider "next" for every Codex role.
    pub(super) fn apply(&mut self, edit: Edit) {
        match edit {
            Edit::Cell(cell, value) => self.set(cell, value),
            Edit::Column(column, value) => {
                for role in NmkRole::ALL {
                    self.set(Cell::Role(role, column), value.clone());
                }
            }
        }
    }

    /// Paste into the focused text cell without line breaks.
    pub(super) fn paste(&mut self, text: &str) {
        if let Some(value) = self.text_mut(self.focus) {
            value.push_str(&text.replace(['\r', '\n'], ""));
        }
    }

    /// Displayed value or its inherited fallback, e.g. an empty Codex K global model -> gpt-6.2-sol.
    fn display(&self, cell: Cell, language: AppLanguage) -> String {
        if !self.editable(cell) {
            return "-".into();
        }
        let text = |value: &str, fallback: &str| {
            if value.is_empty() {
                fallback.to_owned()
            } else {
                value.to_owned()
            }
        };
        match cell {
            Cell::Role(role, Column::Agent) => self
                .models
                .role(role)
                .agent
                .map_or("D", AgentKind::title)
                .into(),
            Cell::Role(role, Column::Model) => text(
                &self.models.role(role).models.get(self.kind(role)).model,
                "D",
            ),
            Cell::Role(role, Column::Effort) => self
                .models
                .role(role)
                .models
                .get(self.kind(role))
                .effort
                .map_or("D", Effort::as_str)
                .into(),
            Cell::Role(role, Column::Provider) => text(&self.models.role(role).provider, "D"),
            Cell::SharedProvider => text(&self.models.model_provider, "D"),
            Cell::GlobalAgent => self
                .defaults
                .agent
                .unwrap_or(self.workspace_agent)
                .title()
                .into(),
            Cell::GlobalProvider => text(
                &self.defaults.provider,
                self.workspace_provider
                    .as_deref()
                    .unwrap_or(i18n::text(language, "Codex CLI default")),
            ),
            Cell::Global(role, kind, Field::Model) => text(
                &self.defaults.setting(role, kind).model,
                default_model(role, kind),
            ),
            Cell::Global(role, kind, Field::Effort) => {
                self.defaults.effort(role, kind).as_str().into()
            }
            Cell::Suite => text(
                &self.suite,
                &gsdv_core::nmk_run_slots::default_limit().to_string(),
            ),
        }
    }

    /// Validate and build the saved values, e.g. Suite "0" -> error.
    fn values(&self, language: AppLanguage) -> Result<(NmkWorkspaceModels, NmkDefaults), String> {
        let limit = self.suite.trim();
        let suite_concurrency = if limit.is_empty() {
            None
        } else {
            Some(limit.parse().map_err(|_| {
                i18n::text(language, "Suite concurrency must be a positive integer").to_owned()
            })?)
        };
        let defaults = NmkDefaults {
            suite_concurrency,
            ..self.defaults.clone()
        };
        Ok((self.models.clone().normalized(), defaults.normalized()))
    }

    /// Build the save action, or show the validation error in the table.
    pub(super) fn submit(&mut self, language: AppLanguage) -> Option<TuiAppAction> {
        match self.values(language) {
            Ok((models, defaults)) => Some(TuiAppAction::NmkWorkspaceModels(
                self.path.clone(),
                models,
                defaults,
            )),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// Place every element; both drawing and hit testing read this, e.g. a Japanese
    /// `[取消]` button gets exactly its own width.
    fn layout(&self, screen: (u16, u16), language: AppLanguage) -> (TuiRect, Vec<(Item, TuiRect)>) {
        let tr = |key| i18n::text(language, key);
        let width = screen.0.saturating_sub(2).min(92);
        let height = screen.1.min(15);
        let rect = TuiRect::new(
            screen.0.saturating_sub(width) / 2,
            screen.1.saturating_sub(height) / 2,
            width,
            height,
        );
        let left = rect.x + 2;
        let right = rect.right().saturating_sub(2);
        // Role tables: a 3-column label gutter, then columns by share of the rest.
        let columns = |shares: [u16; 4]| {
            let start = rect.x + 5;
            let available = right.saturating_sub(start);
            let mut stops = [0u16; 5];
            for (i, share) in shares.iter().enumerate() {
                stops[i + 1] = stops[i] + share;
            }
            let total = stops[4].max(1);
            std::array::from_fn::<_, 4, _>(|i| {
                let x = start + available * stops[i] / total;
                let end = start + available * stops[i + 1] / total;
                (x, end.saturating_sub(x))
            })
        };
        let project = columns([2, 3, 2, 3]);
        let global = columns([3, 2, 3, 2]);
        let mut items = Vec::new();
        // The last two rows hold the buttons and the border; a short screen drops table rows.
        let buttons = rect.height.saturating_sub(2);
        let mut place = |item: Item, x: u16, row: u16, w: u16| {
            if row < buttons || matches!(item, Item::Button(..) | Item::Hint(_)) {
                let w = w.min(right.saturating_sub(x));
                items.push((item, TuiRect::new(x, rect.y + row, w, 1)));
            }
        };
        // Places text, returning the column after it plus a gap.
        let label = |place: &mut dyn FnMut(Item, u16, u16, u16), text: &str, x, row| {
            let w = display_width(text) as u16;
            place(Item::Label(text.to_owned()), x, row, w);
            x + w + 2
        };
        for (col, (x, w)) in Column::ALL.into_iter().zip(project) {
            place(Item::Header(col), x, 1, w);
        }
        for (i, role) in NmkRole::ALL.into_iter().enumerate() {
            let row = 2 + i as u16;
            label(&mut place, role.title(), left, row);
            for (col, (x, w)) in Column::ALL.into_iter().zip(project) {
                place(Item::Cell(Cell::Role(role, col)), x, row, w);
            }
        }
        label(&mut place, tr("Shared Codex provider"), left, 5);
        let (x, w) = project[3];
        place(Item::Cell(Cell::SharedProvider), x, 5, w);
        label(
            &mut place,
            tr("Global defaults · D inherits · next agent launch"),
            left,
            6,
        );
        let x = label(&mut place, tr("Agent / Provider"), left, 7);
        place(Item::Cell(Cell::GlobalAgent), x, 7, 12);
        place(Item::Cell(Cell::GlobalProvider), x + 14, 7, 30);
        let fields = AgentKind::all().map(|kind| [(kind, Field::Model), (kind, Field::Effort)]);
        for ((kind, field), (x, w)) in fields.into_iter().flatten().zip(global) {
            let heading = match field {
                Field::Model => tr("Model"),
                Field::Effort => tr("Effort"),
            };
            place(Item::Label(format!("{} {heading}", kind.title())), x, 8, w);
        }
        for (i, role) in NmkRole::ALL.into_iter().enumerate() {
            let row = 9 + i as u16;
            label(&mut place, role.title(), left, row);
            for ((kind, field), (x, w)) in fields.into_iter().flatten().zip(global) {
                place(Item::Cell(Cell::Global(role, kind, field)), x, row, w);
            }
        }
        let x = label(&mut place, tr("Suite concurrency (global)"), left, 12);
        place(Item::Cell(Cell::Suite), x, 12, 10);
        let mut x = left;
        for (button, key) in [(Button::Save, "[Save]"), (Button::Cancel, "[Cancel]")] {
            let text = tr(key);
            let w = display_width(text) as u16;
            place(Item::Button(button, text), x, buttons, w);
            x += w + 2;
        }
        let hint = self.error.clone().unwrap_or_else(|| {
            tr("Tab: Next    Space: Choose    Click a heading to set all").to_owned()
        });
        place(Item::Hint(hint), x + 2, buttons, right);
        (rect, items)
    }

    /// Dropdown for one cell or a whole column under `at`, e.g. M's Agent -> D, codex, claude.
    fn dropdown(
        &self,
        parent: uiloop::OverlayId,
        target: DropTarget,
        at: TuiRect,
    ) -> Option<TuiLayer> {
        let (choices, current) = match target {
            DropTarget::Cell(cell) => (self.choices(cell)?, self.choice(cell)),
            DropTarget::Column(Column::Agent) => (agent_values(), None),
            DropTarget::Column(Column::Effort) => {
                // A mixed column offers the Codex levels; Claude rows skip xhigh.
                let codex = NmkRole::ALL
                    .iter()
                    .any(|&role| self.kind(role) == AgentKind::Codex);
                let kind = if codex {
                    AgentKind::Codex
                } else {
                    AgentKind::Claude
                };
                (effort_values(kind), None)
            }
            DropTarget::Column(_) => return None,
        };
        let items = choices
            .iter()
            .map(|value| {
                let edit = match target {
                    DropTarget::Cell(cell) => Edit::Cell(cell, value.clone()),
                    DropTarget::Column(column) => Edit::Column(column, value.clone()),
                };
                MenuItem {
                    label: value_label(value).to_owned(),
                    action: Some(MenuAction::Queue(TuiAppAction::NmkSettingsEdit(
                        parent, edit,
                    ))),
                }
            })
            .collect();
        let mut menu = ContextMenu::new(at.x, at.y + 1, items);
        if let Some(current) = current {
            menu.selected = choices.iter().position(|v| *v == current).unwrap_or(0);
        }
        Some(TuiLayer::Menu(menu))
    }

    /// Form that sets a text column for every role it applies to, e.g. Model.
    fn column_form(
        &self,
        parent: uiloop::OverlayId,
        column: Column,
        language: AppLanguage,
    ) -> Option<TuiLayer> {
        let applies = NmkRole::ALL
            .iter()
            .any(|&role| self.editable(Cell::Role(role, column)));
        let heading = i18n::text(language, column.heading());
        applies.then(|| {
            TuiLayer::Form(FormDialog {
                title: i18n::text_with_arg(
                    language,
                    "Set {column} for all applicable roles",
                    "{column}",
                    heading,
                ),
                fields: vec![FormField::Text {
                    label: heading.into(),
                    value: String::new(),
                }],
                active: 0,
                submit: FormSubmit::NmkColumn(parent, column),
                error: None,
            })
        })
    }

    /// Handle a key, e.g. Space on an Effort cell opens its dropdown and Enter saves.
    pub(super) fn key(
        &mut self,
        key: &KeyEvent,
        parent: uiloop::OverlayId,
        screen: (u16, u16),
        language: AppLanguage,
    ) -> Outcome {
        let typing = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Esc => return Outcome::Cancel,
            KeyCode::Enter => return Outcome::Submit,
            KeyCode::Tab | KeyCode::BackTab => {
                let order = self.tab_order();
                let at = order.iter().position(|&c| c == self.focus).unwrap_or(0);
                let step = if key.code == KeyCode::BackTab {
                    order.len() - 1
                } else {
                    1
                };
                self.focus = order[(at + step) % order.len()];
            }
            KeyCode::Char(' ') | KeyCode::Down | KeyCode::Up | KeyCode::Left | KeyCode::Right
                if self.choices(self.focus).is_some() =>
            {
                let (_, items) = self.layout(screen, language);
                let at = items.iter().find_map(|(item, rect)| {
                    matches!(item, Item::Cell(cell) if *cell == self.focus).then_some(*rect)
                });
                if let Some(layer) =
                    at.and_then(|at| self.dropdown(parent, DropTarget::Cell(self.focus), at))
                {
                    return Outcome::Open(Box::new(layer));
                }
            }
            KeyCode::Backspace => {
                if let Some(value) = self.text_mut(self.focus) {
                    value.pop();
                }
            }
            KeyCode::Char(ch) if typing => {
                if let Some(value) = self.text_mut(self.focus) {
                    value.push(ch);
                }
            }
            _ => {}
        }
        Outcome::None
    }

    /// Handle a left click: focus a cell, open its dropdown, edit a column, or press a button.
    pub(super) fn click(
        &mut self,
        x: u16,
        y: u16,
        parent: uiloop::OverlayId,
        screen: (u16, u16),
        language: AppLanguage,
    ) -> Outcome {
        let (_, items) = self.layout(screen, language);
        let Some((item, rect)) = items.into_iter().find(|(_, rect)| rect.contains(x, y)) else {
            return Outcome::None;
        };
        match item {
            Item::Button(Button::Save, _) => Outcome::Submit,
            Item::Button(Button::Cancel, _) => Outcome::Cancel,
            Item::Header(column @ (Column::Agent | Column::Effort)) => self
                .dropdown(parent, DropTarget::Column(column), rect)
                .map_or(Outcome::None, |layer| Outcome::Open(Box::new(layer))),
            Item::Header(column) => self
                .column_form(parent, column, language)
                .map_or(Outcome::None, |layer| Outcome::Open(Box::new(layer))),
            Item::Cell(cell) if self.editable(cell) => {
                self.focus = cell;
                self.dropdown(parent, DropTarget::Cell(cell), rect)
                    .map_or(Outcome::None, |layer| Outcome::Open(Box::new(layer)))
            }
            _ => Outcome::None,
        }
    }

    /// Paint the table, e.g. the focused cell starts with `›` and dropdown cells end with `▾`.
    pub(super) fn draw(&self, language: AppLanguage, frame: &mut [RenderLine], screen: (u16, u16)) {
        let (rect, items) = self.layout(screen, language);
        draw_box(
            frame,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            i18n::text(language, "NMK Settings"),
        );
        for (item, at) in items {
            let text = match item {
                Item::Label(text) | Item::Hint(text) => text,
                Item::Header(column) => format!(" {}", i18n::text(language, column.heading())),
                Item::Button(_, text) => text.to_owned(),
                Item::Cell(cell) => {
                    let marker = if cell == self.focus { "›" } else { " " };
                    let arrow = if self.editable(cell) && self.choices(cell).is_some() {
                        " ▾"
                    } else {
                        ""
                    };
                    format!("{marker}{}{arrow}", self.display(cell, language))
                }
            };
            overlay_text(frame, at.y, at.x, &clip_text(&text, at.width));
        }
    }
}

/// What a dropdown edits.
#[derive(Clone, Copy)]
enum DropTarget {
    /// One cell.
    Cell(Cell),
    /// Every applicable role in a project column.
    Column(Column),
}

/// Agent choices with D first: D, codex, claude.
fn agent_values() -> Vec<Value> {
    [None, Some(AgentKind::Codex), Some(AgentKind::Claude)]
        .map(Value::Agent)
        .to_vec()
}

/// Effort choices of an agent with D first, e.g. Claude -> D, medium, high.
fn effort_values(kind: AgentKind) -> Vec<Value> {
    std::iter::once(None)
        .chain(Effort::levels(kind).iter().copied().map(Some))
        .map(Value::Effort)
        .collect()
}

/// Menu text of a choice, e.g. Effort(None) -> "D".
fn value_label(value: &Value) -> &str {
    match value {
        Value::Agent(agent) => agent.map_or("D", AgentKind::title),
        Value::Effort(level) => level.map_or("D", Effort::as_str),
        Value::Text(text) => text,
    }
}
