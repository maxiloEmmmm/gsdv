//! Who guesses the web password too often is locked out: more than [`GUESSES`] wrong ones from an address
//! within [`WINDOW`], and nothing of it gets in for [`lock_time`], the right password neither. In memory
//! only: a restart of the server, also by another password, forgets it.
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Wrong passwords an address may send within [`WINDOW`]; one more locks it.
const GUESSES: usize = 3;
/// The time they are counted in.
const WINDOW: Duration = Duration::from_secs(3);

/// How long an address stays locked: 10 minutes, or `GSDV_WEB_LOCK_SECS` (tests).
fn lock_time() -> Duration {
    let seconds = std::env::var("GSDV_WEB_LOCK_SECS").ok();
    Duration::from_secs(seconds.and_then(|text| text.parse().ok()).unwrap_or(600))
}

/// What an address did, e.g. two wrong passwords just now.
#[derive(Default)]
struct Guesser {
    /// Its different wrong passwords of the last [`WINDOW`]. One sent again is no new guess: a page with a
    /// changed password connects again and again.
    wrong: Vec<(Instant, String)>,
    /// Locked until then.
    until: Option<Instant>,
}

/// The guessers by address.
#[derive(Default)]
pub(super) struct Lockout(Mutex<HashMap<IpAddr, Guesser>>);

impl Lockout {
    /// How long `address` is still locked; None when it is not. Example: locked 4 minutes ago -> 6
    /// minutes.
    pub(super) fn left(&self, address: IpAddr) -> Option<Duration> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let left = all.get(&address)?.until?;
        let left = left.saturating_duration_since(Instant::now());
        (!left.is_zero()).then_some(left)
    }

    /// Count a wrong password of `address`; how long it is locked when that was one too many. Example:
    /// the 4th different one within 3 s -> 10 minutes; the same one four times -> None.
    pub(super) fn wrong(&self, address: IpAddr, password: &str) -> Option<Duration> {
        let now = Instant::now();
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Forget who has nothing recent, so the map stays as small as the present trouble.
        all.retain(|_, one| {
            one.wrong.retain(|(at, _)| now.duration_since(*at) < WINDOW);
            one.until = one.until.filter(|until| *until > now);
            !one.wrong.is_empty() || one.until.is_some()
        });
        let one = all.entry(address).or_default();
        if !one.wrong.iter().any(|(_, known)| known == password) {
            one.wrong.push((now, password.to_owned()));
        }
        if one.wrong.len() <= GUESSES {
            return None;
        }
        one.wrong.clear();
        one.until = Some(now + lock_time());
        log::warn!("web: {address} locked out after too many wrong passwords");
        Some(lock_time())
    }
}
