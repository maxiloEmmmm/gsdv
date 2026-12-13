use std::borrow::Cow;

/// Case-insensitive substring search used by Select, Tree and Transfer filters.
/// An ASCII query may use any case and an ASCII label is compared without allocating.
/// A non-ASCII query must already be lowercase. An empty query matches every label.
/// Example: `label_contains("BERLIN", "ber") → true`, `label_contains("Ärger", "är") → true`.
pub(crate) fn label_contains(label: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if !query.is_ascii() {
        return label.to_lowercase().contains(query);
    }
    let label = if label.is_ascii() {
        Cow::Borrowed(label)
    } else {
        Cow::Owned(label.to_lowercase())
    };
    label
        .as_bytes()
        .windows(query.len())
        .any(|window| window.eq_ignore_ascii_case(query.as_bytes()))
}
