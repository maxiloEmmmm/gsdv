//! Who may use the web API: one user name and password from the settings, sent as HTTP Basic or in a
//! cookie with the same value. The page keeps it in the browser and sets the cookie, since a browser
//! adds no header of the page's to a WebSocket or an image. Plain HTTP and a password in the store: it
//! keeps passers-by out, no more.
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

/// What a request has to carry: base64 of "user:password", e.g. "YWRtaW46MTIzMTIz".
#[derive(Clone)]
pub(super) struct Login(Arc<str>);

impl Login {
    /// The login of the settings. Example: ("admin", "123123") -> "YWRtaW46MTIzMTIz".
    pub(super) fn new(user: &str, password: &str) -> Self {
        let text = format!("{user}:{password}");
        Self(
            base64::engine::general_purpose::STANDARD
                .encode(text)
                .into(),
        )
    }

    /// Whether `headers` carry it, as Basic or in the cookie. Example: `Cookie: a=1;
    /// gsdv_auth=YWRtaW46MTIzMTIz` -> true; neither -> false.
    fn admits(&self, headers: &HeaderMap) -> bool {
        let basic = headers.get(header::AUTHORIZATION);
        let basic = basic
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                let (scheme, token) = value.split_once(' ')?;
                scheme.eq_ignore_ascii_case("basic").then_some(token.trim())
            });
        let cookies = headers.get_all(header::COOKIE).iter();
        let mut cookies = cookies
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter_map(|(name, value)| (name == COOKIE).then_some(value));
        basic.is_some_and(|token| self.is(token)) || cookies.any(|token| self.is(token))
    }

    /// Whether `token` is it, taking as long for a wrong one of the same length. Example: its own
    /// value -> true.
    fn is(&self, token: &str) -> bool {
        let (own, token) = (self.0.as_bytes(), token.as_bytes());
        let differ = own.iter().zip(token).fold(0, |all, (a, b)| all | (a ^ b));
        own.len() == token.len() && differ == 0
    }
}

/// Let a request with the login through. Another gets 401 without `WWW-Authenticate`: the page asks
/// for the login itself, a browser's own box would come first. Example: `curl -u admin:123123
/// …/api/workspace` -> 200; without `-u` -> 401.
pub(super) async fn require_login(
    State(login): State<Login>,
    request: Request,
    next: Next,
) -> Response {
    if login.admits(request.headers()) {
        return next.run(request).await;
    }
    let error = json!({"code": "login_required", "message": "user name and password needed"});
    (StatusCode::UNAUTHORIZED, Json(json!({ "error": error }))).into_response()
}
