//! Toast severity shared by the controller and both frontends.

/// Severity of a toast; each frontend picks the color.
///
/// Example: a failed worktree spawn -> `Error` (danger red dot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    /// Neutral result, e.g. a step summary.
    Info,
    /// Completed action, e.g. a development request queued.
    Success,
    /// Needs attention but nothing failed, e.g. a session provider mismatch.
    Warning,
    /// Failed action, e.g. a lane error.
    Error,
}
