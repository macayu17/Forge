//! Claude Code OAuth helper.
//!
//! Anthropic's Claude Code CLI does not currently expose a public
//! OAuth handshake that we can run from outside the CLI. The
//! CLI itself uses `ANTHROPIC_API_KEY` (env var or a key file).
//!
//! For the v1 of FORGE we implement a no-op OAuth for Claude:
//! the auth URL we return is a pointer to a page that explains
//! this and shows the user how to paste an API key. The state
//! round-trips through the callback server so the GUI has a
//! consistent flow UI (it opens a browser window, the page
//! loads, the user pastes the key into the GUI's AddAccount
//! form, and then the in-flight flow is cancelled).
//!
//! This is intentionally a stub rather than a fake flow: a
//! real Anthropic OAuth client would need a registered
//! `client_id` and `client_secret` which FORGE does not have
//! (and should not hard-code). If Anthropic publishes a public
//! OAuth API in the future, this file is the one to update.

use anyhow::Result;
use base64::Engine;
use rand::RngCore;

const CLAUDE_OAUTH_INFO_URL: &str = "https://console.anthropic.com/settings/keys";

/// Build the auth URL the GUI should open. For Claude this is
/// just a documentation page; the user pastes an API key into
/// the GUI's AddAccount form, then cancels the in-flight
/// OAuth flow. We still return a `state` token and an
/// empty PKCE verifier so the rest of the OAuth plumbing
/// can stay provider-agnostic.
pub async fn begin(redirect_uri: &str) -> Result<(String, String, Option<String>)> {
    let _ = redirect_uri; // unused for the stub
    let state = random_urlsafe(24);
    // We do not actually require PKCE for the stub, but we
    // round-trip an empty `Option<String>` so the registry's
    // `pkce_verifier` field stays typed.
    Ok((CLAUDE_OAUTH_INFO_URL.to_string(), state, None))
}

/// Helper: base64url-encoded random bytes. Used for `state`
/// (CSRF).
fn random_urlsafe(n_bytes: usize) -> String {
    let mut buf = vec![0u8; n_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&buf)
}
