//! Who may use the web API once the settings have a password for it: a request carries it as HTTP Basic
//! (whatever the user name) or in a cookie with the same value. The page keeps it in the browser and sets
//! the cookie, since a browser adds no header of the page's to a WebSocket or an image. Plain HTTP and a
//! password in the store: it keeps passers-by out, no more.
use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use serde_json::json;
use std::sync::Arc;

/// The page's cookie (`web/src/auth.js`).
const COOKIE: &str = "gsdv_auth";

/// The password a request has to carry, e.g. "0000"; None lets everyone in.
#[derive(Clone)]
pub(super) struct Login(Option<Arc<str>>);

impl Login {
    /// The login of the settings. Example: "" -> everyone; "0000" -> who has it.
    pub(super) fn new(password: &str) -> Self {
        Self((!password.is_empty()).then(|| password.into()))
    }

    /// Whether `headers` carry the password, as Basic or in the cookie, or none is needed. Example:
    /// "0000" with `Cookie: a=1; gsdv_auth=OjAwMDA=` (":0000") -> true; neither -> false.
    fn admits(&self, headers: &HeaderMap) -> bool {
        let Some(password) = &self.0 else {
            return true;
        };
        let basic = headers.get(header::AUTHORIZATION);
        let basic = basic
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                let (scheme, token) = value.split_once(' ')?;
                scheme.eq_ignore_ascii_case("basic").then_some(token.trim())
            });
        let cookies = headers.get_all(header::COOKIE).iter();
        let cookies = cookies
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter_map(|(name, value)| (name == COOKIE).then_some(value));
        basic
            .into_iter()
            .chain(cookies)
            .any(|token| carries(token, password))
    }
}

/// Whether `token`, base64 of "user:password", has `password`, taking as long for a wrong one of the same
/// length. Example: ("OjAwMDA=", "0000") -> true.
fn carries(token: &str, password: &str) -> bool {
    let Ok(text) = base64::engine::general_purpose::STANDARD.decode(token) else {
        return false;
    };
    let Some(colon) = text.iter().position(|byte| *byte == b':') else {
        return false;
    };
    let (given, own) = (&text[colon + 1..], password.as_bytes());
    let differ = own.iter().zip(given).fold(0, |all, (a, b)| all | (a ^ b));
    own.len() == given.len() && differ == 0
}

/// Let a request with the password through. Another gets 401 without `WWW-Authenticate`: the page asks
/// for it itself, a browser's own box would come first. Example: `curl -u :0000 …/api/workspace` -> 200;
/// without `-u` -> 401.
pub(super) async fn require_login(
    State(login): State<Login>,
    request: Request,
    next: Next,
) -> Response {
    if login.admits(request.headers()) {
        return next.run(request).await;
    }
    let error = json!({"code": "login_required", "message": "password needed"});
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": error }))).into_response()
}
