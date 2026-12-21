//! A plain Agent terminal's capability for `gsdv spec add-step` / `gsdv spec submit`: derived
//! from a secret of this gsdv process, injected at launch and recomputed to check a call.
use std::path::Path;
use std::sync::OnceLock;

/// Environment variable carrying a plain agent's spec capability.
pub const TOKEN_ENV: &str = "GSDV_SPEC_TOKEN";

/// Secret of this gsdv process; capabilities derived from it die with the process.
/// Example: two calls in one process -> the same value.
fn secret() -> u128 {
    static SECRET: OnceLock<u128> = OnceLock::new();
    *SECRET.get_or_init(rand::random)
}

/// The spec capability of one plain agent of one workspace, injected as [`TOKEN_ENV`] at
/// launch and recomputed to check a call; it cannot be derived without the process secret.
/// Example: (/w, "a2") -> "9f…" (32 hex digits), the same for every launch in this process.
pub fn spec_token(workspace: &Path, agent: &str) -> String {
    let mut bytes = secret().to_le_bytes().to_vec();
    bytes.extend_from_slice(workspace.as_os_str().as_encoded_bytes());
    bytes.push(0);
    bytes.extend_from_slice(agent.as_bytes());
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&bytes))
}
