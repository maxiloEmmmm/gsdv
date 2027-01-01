//! The words of the overview in the UI language: phases, what a waiting row wants, the notes and
//! durations of a row's story.
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_read::{Down, Phase, Why};

/// A phase in one word, e.g. (Dev, Chinese) -> "开发"; Wait -> "等".
pub fn phase(phase: Phase, language: AppLanguage) -> &'static str {
    i18n::text(
        language,
        match phase {
            Phase::Dev => "Develop",
            Phase::Verify => "Verify",
            Phase::Land => "Land",
            Phase::You => "For you",
            Phase::Stuck => "Stuck",
            Phase::Wait => "Wait",
        },
    )
}

/// How long something took, e.g. 42 s -> "42s", 12 min 30 s -> "12m", 3 h 5 min -> "3h05m",
/// 50 h -> "2d2h".
pub fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{minutes}m"),
        3600..86_400 => format!("{hours}h{:02}m", minutes % 60),
        _ => format!("{}d{}h", hours / 24, hours % 24),
    }
}

/// The reason of a phase as its row says it right of now. `name` words a change by ID. Example:
/// (Question("覆盖还是改名？")) -> "覆盖还是改名？"; (Down {m1, Stopped}, Chinese) -> "启动 m1（已
/// 停）"; (Changes([c7])) -> "c7 失败重试".
pub fn why(why: &Why, name: &dyn Fn(&str) -> String, language: AppLanguage) -> String {
    let with = |source: &'static str, detail: &str| {
        i18n::text_with_arg(language, source, "{detail}", detail)
    };
    let text = |source: &'static str| i18n::text(language, source).to_owned();
    match why {
        Why::Case(case) => with("failed: case \"{detail}\"", case),
        Why::Failed(what) => with("failed: {detail}", what),
        Why::Returned(feedback) => with("sent back: {detail}", feedback),
        Why::Conflict => text("conflicts with the target branch"),
        Why::Question(text) | Why::Held(text) | Why::Mark(text) | Why::Prerequisites(text) => {
            text.clone()
        }
        Why::Down { m, down } => match down {
            Down::Stopped => with("start {detail} (stopped)", m),
            Down::Exited(status) => {
                with("start {detail} (its process ended: {status})", m).replace("{status}", status)
            }
            Down::Identity => with("{detail} has no git identity", m),
            Down::Unconnected => with("look at {detail}'s terminal: it never connected", m),
            Down::Lease => text("settle the test machines and how tests run"),
        },
        Why::Paused(reason) => with("confirm the resume (paused: {detail})", reason),
        Why::Changes(ids) => ids.iter().map(|id| name(id)).collect::<Vec<_>>().join("、"),
        Why::Unclaimed => text("no K on it yet"),
        Why::Inactive => text("Inactive"),
    }
}

/// The text of a waiting row: its phase in words and what is wanted. Example: (You,
/// "覆盖还是改名？", Chinese) -> "等你：覆盖还是改名？"; (Wait, "c7 失败重试") -> "等 c7 失败重试".
pub fn wanted(phase: Phase, what: &str, language: AppLanguage) -> String {
    let source = match phase {
        Phase::You => "For you: {detail}",
        Phase::Stuck => "Stuck: {detail}",
        _ => "Waits for {detail}",
    };
    i18n::text_with_arg(language, source, "{detail}", what)
}
