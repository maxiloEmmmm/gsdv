//! Who may use the web API once the settings have a password for it: a request carries it as HTTP Basic
//! (whatever the user name) or in a cookie with the same value. The page keeps it in the browser and sets
//! the cookie, since a browser adds no header of the page's to a WebSocket or an image. Plain HTTP and a
//! password in the store: it keeps passers-by out, no more.
use super::remote_listener::Peer;
use super::remote_lockout::Lockout;
use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// The page's cookie (`web/src/auth.js`).
const COOKIE: &str = "gsdv_auth";

/// The password a request has to carry, e.g. "0000", and who guessed it too often; None lets everyone in.
#[derive(Clone)]
pub(super) struct Login(Option<Arc<(String, Lockout)>>);

/// What becomes of a request.
enum Admission {
    /// It may go on.
    In,
    /// It carries no password, or a wrong one.
    Out,
    /// Its address guessed too often: nothing for that long.
    Locked(Duration),
}

impl Login {
    /// The login of the settings. Example: "" -> everyone; "0000" -> who has it.
    pub(super) fn new(password: &str) -> Self {
        Self((!password.is_empty()).then(|| Arc::new((password.to_owned(), Lockout::default()))))
    }

    /// What becomes of a request with `headers` from `peer`: it goes on with the password, as Basic or in
    /// the cookie, or when none is needed. Example: "0000" with `Cookie: a=1; gsdv_auth=OjAwMDA=`
    /// (":0000") -> In; neither -> Out; the 4th wrong one within 3 s -> Locked(10 minutes).
    fn admits(&self, headers: &HeaderMap, peer: Peer) -> Admission {
        let Some((password, lockout)) = self.0.as_deref() else {
            return Admission::In;
        };
        if let Some(left) = lockout.left(peer.0) {
            return Admission::Locked(left);
        }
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
        let given: Vec<&str> = basic.into_iter().chain(cookies).collect();
        if given.iter().any(|token| carries(token, password)) {
            return Admission::In;
        }
        let locked = given.iter().find_map(|token| lockout.wrong(peer.0, token));
        locked.map_or(Admission::Out, Admission::Locked)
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
/// for it itself, a browser's own box would come first; who guesses gets 429 with the seconds left.
/// Example: `curl -u :0000 …/api/workspace` -> 200; without `-u` -> 401.
pub(super) async fn require_login(
    State(login): State<Login>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    request: Request,
    next: Next,
) -> Response {
    match login.admits(request.headers(), peer) {
        Admission::In => next.run(request).await,
        Admission::Out => {
            let error = json!({"code": "login_required", "message": "password needed"});
            (StatusCode::UNAUTHORIZED, Json(json!({ "error": error }))).into_response()
        }
        Admission::Locked(left) => {
            let seconds = left.as_secs().max(1);
            let message = format!("too many wrong passwords; try again in {seconds} s");
            let error = json!({"code": "locked_out", "message": message});
            let headers = [(header::RETRY_AFTER, seconds.to_string())];
            let body = Json(json!({ "error": error }));
            (StatusCode::TOO_MANY_REQUESTS, headers, body).into_response()
        }
    }
}
