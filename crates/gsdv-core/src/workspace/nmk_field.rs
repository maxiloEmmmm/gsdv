use crate::nmk_model::NmkAgentAction;
use std::path::PathBuf;
/// Editable fields from the shared Agent menu. Example: Set model -> a single model name.
#[derive(Clone, Copy, PartialEq)]
pub enum NmkField {
    /// Provider model identifier.
    Model,
    /// Codex provider for the addressed Agent.
    ModelProvider,
    /// Process working directory.
    WorkDir,
    /// Directory used for opening code references.
    HelixDir,
    /// User-visible name of a manager or worker.
    Name,
    /// Restart from the saved session or start fresh.
    Restart,
}
impl NmkField {
    /// Choose the ordinary dialog title. Example: Model -> Agent model.
    pub fn title(self) -> &'static str {
        match self {
            Self::Model => "Agent model",
            Self::ModelProvider => "Agent model provider",
            Self::WorkDir => "Agent work-dir",
            Self::HelixDir => "Code work-dir",
            Self::Name => "Rename",
            Self::Restart => "Restart Agent",
        }
    }

    /// Convert the user's confirmed field to a workspace command. Example: blank Model -> inherit.
    pub fn save(self, text: &str, resume: bool) -> NmkAgentAction {
        let value = text.trim();
        let optional = || (!value.is_empty()).then(|| value.to_owned());
        match self {
            Self::Model => NmkAgentAction::Model(optional()),
            Self::ModelProvider => NmkAgentAction::ModelProvider(optional()),
            Self::WorkDir => NmkAgentAction::WorkDir(optional().map(PathBuf::from)),
            Self::HelixDir => NmkAgentAction::HelixWorkDir(optional().map(PathBuf::from)),
            Self::Name => NmkAgentAction::Rename(value.to_owned()),
            Self::Restart => NmkAgentAction::Restart { resume },
        }
    }
}
