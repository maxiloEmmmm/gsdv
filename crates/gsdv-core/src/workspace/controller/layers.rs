use super::*;
/// Payload of a frontend-only layer, owned by the stack and typed by its frontend.
///
/// Example: the TUI pushes `Box::new(TuiOverlay(form))` and reads it back with `downcast_mut`.
pub type NativeLayer = Box<dyn std::any::Any>;
/// Payload for one open instance. Example: App(Help) above a Terminal drawer.
pub enum AppLayer {
    /// Terminal-only menu, entry form or confirmation.
    Native(NativeLayer),
    /// Application modal and its editable state.
    App(AppDialog),
    /// Child confirmation of the workflow modal.
    Quick(AppDialog),
    /// Workspace terminal drawer.
    Terminal,
    /// Workspace Helix editor drawer.
    Helix,
    /// Window-wide notification drawer.
    Notifications,
    /// Window-wide image viewer, shared with the terminal frontend.
    ImageGallery(local_image::ImageGalleryState),
    /// External tools drawer.
    ExtraTools,
    /// Window-wide work warning or rest animation.
    Pomodoro(pomodoro::PomodoroOverlay),
    /// Foreground live panel in this workspace.
    LivePanel(String),
    /// Shortcut toolbar displayed while Alt is held in the desktop shell.
    WorkspaceActions,
    /// Timed message which passes input to underlying layers.
    Toast(Toast),
}

/// Presentation kind for selecting a renderer and its input behavior.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum LayerKind {
    /// Interactive terminal frontend overlay.
    Native,
    /// Main modal.
    App,
    /// Workflow child modal.
    Quick,
    /// Terminal drawer.
    Terminal,
    /// Helix drawer.
    Helix,
    /// Notification drawer.
    Notifications,
    /// Image viewer.
    ImageGallery,
    /// External tools drawer.
    ExtraTools,
    /// Passive Pomodoro animation.
    Pomodoro,
    /// Live panel using modal placement.
    LivePanel,
    /// Fullscreen actions with pointer interaction and keyboard passthrough.
    WorkspaceActions,
    /// Passive toast.
    Toast,
}

impl AppLayer {
    /// Select the view for this instance, e.g. App(Help) -> App.
    pub fn kind(&self) -> LayerKind {
        match self {
            Self::Native(_) => LayerKind::Native,
            Self::App(_) => LayerKind::App,
            Self::Quick(_) => LayerKind::Quick,
            Self::Terminal => LayerKind::Terminal,
            Self::Helix => LayerKind::Helix,
            Self::Notifications => LayerKind::Notifications,
            Self::ImageGallery(_) => LayerKind::ImageGallery,
            Self::ExtraTools => LayerKind::ExtraTools,
            Self::Pomodoro(_) => LayerKind::Pomodoro,
            Self::LivePanel(_) => LayerKind::LivePanel,
            Self::WorkspaceActions => LayerKind::WorkspaceActions,
            Self::Toast(_) => LayerKind::Toast,
        }
    }
}
/// Layer kinds a frontend routes input to; a constant the frontend passes at construction.
///
/// Example: TUI -> `LayerMask::of(&[Native, LivePanel, ImageGallery, Pomodoro])`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerMask(u16);
impl LayerMask {
    /// Mask holding exactly these kinds. Example: `of(&[Native])` -> only Native.
    pub const fn of(kinds: &[LayerKind]) -> Self {
        let mut bits = 0;
        let mut i = 0;
        while i < kinds.len() {
            bits |= 1 << kinds[i] as u16;
            i += 1;
        }
        Self(bits)
    }
    /// Mask holding every kind but these. Example: `all_except(&[Toast])` -> Toast never takes input.
    pub const fn all_except(kinds: &[LayerKind]) -> Self {
        Self(!Self::of(kinds).0)
    }
    /// Whether the kind is in the mask. Example: TUI mask has Native -> true.
    pub const fn has(self, kind: LayerKind) -> bool {
        self.0 & (1 << kind as u16) != 0
    }
}
/// One window-global or workspace-local instance, e.g. a confirmation in workspace A.
pub struct ScopedLayer {
    /// Workspace root for local instances, or None for the whole window / empty window.
    pub owner: Option<PathBuf>,
    /// Instance data, including modal drafts.
    pub layer: AppLayer,
}
/// 全局浮层栈持有的一条短提示，例如保存成功后显示四秒。
pub struct Toast {
    /// 展示给用户的提示文字。
    pub message: String,
    /// 状态圆点与边框使用的语义等级，颜色由前端决定。
    pub level: ToastLevel,
    /// 消费显示事件的时刻，用于计算这个实例的到期时间。
    pub created_at: Instant,
}
