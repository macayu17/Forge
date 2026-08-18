//! Codex (OpenAI) OAuth flow against `auth.openai.com`.
//!
//! OpenAI publishes a public OAuth API for ChatGPT account
//! access at `https://auth.openai.com`. The flow is:
//!
//! 1. Build an authorization URL with PKCE.
//! 2. The user opens the URL in a browser and signs in with
//!    their ChatGPT account.
//! 3. OpenAI redirects back to our local callback with a
//!    one-time `code` and our `state` token.
//! 4. We POST the `code` (plus the PKCE verifier) to
//!    `https://auth.openai.com/api/accounts/oauth/token` and
//!    receive an access token (and refresh token) back.
//! 5. We persist the access token in the OS keychain. The
//!    daemon injects it into the PTY as `OPENAI_API_KEY` so
//!    the existing `codex` provider spawn path works
//!    unmodified.
//!
//! This module owns the two provider-specific calls: building
//! the auth URL and exchanging the code. The callback server
//! and the registry live in `mod.rs`.

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const OAUTH_AUTHORIZE_URL: &str = "https://auth.openai.com/authorize";
const OAUTH_TOKEN_URL: &str = "https://auth.openai.com/api/accounts/oauth/token";

/// OpenAI's documented OAuth client id for the Codex CLI.
/// This is the same client id the `codex` CLI itself uses, so
/// using it from FORGE produces a token that the local
/// `codex` install will accept (and vice versa). It is not a
/// secret.
const OAUTH_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

/// Scopes we request. The OpenAI Codex CLI requests these
/// scopes; matching them means the resulting token is usable
/// for the same things a `codex login` user gets.
const OAUTH_SCOPES: &str = "openid profile email offline_access";

/// Begin a new flow: build the authorization URL with PKCE,
/// return it along with the CSRF `state` and the PKCE
/// `verifier` (which the manager must hand back at code-
/// exchange time).
pub async fn begin(redirect_uri: &str) -> Result<(String, String, Option<String>)> {
    let state = random_urlsafe(24);
    let verifier = random_urlsafe(64);
    let challenge = pkce_challenge(&verifier);

    // The `id_token_add_organizations` and `codex_cli_simplified_flow`
    // query parameters are documented as part of the OpenAI
    // OAuth flow that the Codex CLI uses; including them gives
    // the user the same first-run experience as `codex login`.
    let url = format!(
        "{authorize}?response_type=code&client_id={client_id}&redirect_uri={redirect}&scope={scope}&state={state}&code_challenge={challenge}&code_challenge_method=S256&prompt=login&audience=https://api.openai.com/v1&originator=forge&id_token_add_organizations=true",
        authorize = OAUTH_AUTHORIZE_URL,
        client_id = urlencoding(OAUTH_CLIENT_ID),
        redirect = urlencoding(redirect_uri),
        scope = urlencoding(OAUTH_SCOPES),
        state = urlencoding(&state),
        challenge = urlencoding(&challenge),
    );

    Ok((url, state, Some(verifier)))
}

/// Exchange the auth `code` for an access token. The PKCE
/// `verifier` is the one we returned from `begin`. Returns the
/// raw access token string on success; the caller is
/// responsible for storing it in the keychain.
pub async fn exchange_code(
    code: &str,
    redirect_uri: &str,
    verifier: Option<&str>,
) -> Result<String> {
    let verifier = verifier
        .ok_or_else(|| anyhow!("Codex OAuth requires a PKCE verifier (call begin() to get one)"))?;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .context("failed to build reqwest client")?;

    let resp = client
        .post(OAUTH_TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", OAUTH_CLIENT_ID),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
        ])
        .send()
        .await
        .context("Codex token exchange HTTP request failed")?;

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(anyhow!(
            "Codex token exchange returned HTTP {}: {}",
            status,
            truncate(&body_text, 512)
        ));
    }
    let parsed: TokenResponse =
        serde_json::from_str(&body_text).context("Codex token response was not valid JSON")?;
    Ok(parsed.access_token)
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    // The OAuth spec also returns refresh_token, id_token,
    // expires_in. We do not currently use them; FORGE stores
    // the access token and re-prompts the user on expiry.
    // Adding refresh-token support is a follow-up.
    #[serde(default)]
    #[allow(dead_code)]
    refresh_token: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    id_token: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    expires_in: Option<u64>,
}

fn pkce_challenge(verifier: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(verifier.as_bytes());
    let digest = hasher.finalize();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

fn random_urlsafe(n_bytes: usize) -> String {
    let mut buf = vec![0u8; n_bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&buf)
}

fn urlencoding(s: &str) -> String {
    // Minimal RFC 3986 percent-encoding for OAuth query
    // parameters. We only encode the characters OAuth cares
    // about (the `scope` value contains spaces and colons).
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        let c = *b;
        let is_unreserved =
            c.is_ascii_alphanumeric() || c == b'-' || c == b'.' || c == b'_' || c == b'~';
        if is_unreserved {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(hex(c >> 4));
            out.push(hex(c & 0x0f));
        }
    }
    out
}

fn hex(nibble: u8) -> char {
    match nibble & 0x0f {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

fn truncate(s: &str, n: usize) -> &str {
    if s.len() <= n { s } else { &s[..n] }
}
