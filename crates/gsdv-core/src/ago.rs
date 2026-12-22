//! How long ago something happened, in the UI language: the one table behind the ages on
//! 待确认 items and changes and in the `gsdv nmk` replies.
use crate::data::AppLanguage;
use crate::i18n;

/// The age of `at` (Unix ms) at `now`. Example (Chinese): 20 s -> "刚刚", 12 min -> "12 分钟前",
/// 3 h -> "3 小时前", 2 d -> "2 天前"; English 12 min -> "12 min ago".
pub fn ago(language: AppLanguage, now: u64, at: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    let (source, count) = match minutes {
        0 => return i18n::text(language, "just now").to_owned(),
        1..=119 => ("{count} min ago", minutes),
        120..=2879 => ("{count} h ago", minutes / 60),
        _ => ("{count} d ago", minutes / 1440),
    };
    i18n::text_with_arg(language, source, "{count}", count.to_string())
}
