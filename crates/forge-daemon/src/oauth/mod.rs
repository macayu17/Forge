//! OAuth flow orchestration. Per-provider helpers live in
//! `claude.rs` and `codex.rs`. The shared pieces (state registry,
//! callback server lifecycle, token-exchange glue) live here.

pub mod claude;
pub mod codex;
pub mod server;

use anyhow::{Result, anyhow};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use forge_shared::types::provider::ProviderType;

use self::server::{CallbackOutcome, CallbackServer};
use crate::account::credential_store::CredentialStore;
use crate::db::Database;

/// Default time we will wait for the user to complete the
/// browser-side OAuth flow before cancelling.
pub const DEFAULT_OAUTH_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// One in-flight OAuth flow. The `state` token is what we hand
/// back to the client so it can identify which flow it is waiting
/// on (the GUI might have several panels open at once).
pub struct PendingFlow {
    pub state: String,
    pub provider: ProviderType,
    pub label: String,
    /// The exact `redirect_uri` we used when building the
    /// authorization URL. The provider's token-exchange step
    /// must echo this back byte-for-byte, so we need to carry
    /// it through the in-flight registry.
    pub redirect_uri: String,
    pub pkce_verifier: Option<String>,
    /// Where the user should be sent if the flow succeeds. The
    /// HTTP callback server hands the code to us; the token
    /// exchange is what the per-provider module does. The result
    /// of that exchange is parked here so the next `CompleteOAuth`
    /// call for the same state picks it up.
    pub completed: Option<PendingCompletion>,
}

/// Whatever the per-provider flow needs to remember between
/// `BeginOAuth` and `CompleteOAuth`. For Codex this is the
/// PKCE verifier; for Claude-Code's stub it is `None`.
#[derive(Clone)]
pub struct PendingCompletion {
    /// The provider's auth code (or, in Claude's case, the
    /// imported API key from `claude login`).
    pub code: String,
    pub pkce_verifier: Option<String>,
}

/// Per-provider hooks. Returning a typed `ProviderFlow` keeps the
/// per-provider logic out of this file.
pub struct StartedFlow {
    pub auth_url: String,
    pub state: String,
    pub callback_port: u16,
}

/// The OAuth manager. One per daemon. Holds the registry of
/// in-flight flows.
pub struct OAuthManager {
    /// state -> PendingFlow
    flows: Arc<Mutex<HashMap<String, PendingFlow>>>,
}

impl Default for OAuthManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthManager {
    pub fn new() -> Self {
        Self {
            flows: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Begin a new OAuth flow. Binds a local callback server,
    /// builds the provider auth URL, registers the in-flight
    /// state, and returns the URL the client should open in a
    /// browser.
    pub async fn begin(&self, provider: ProviderType, label: String) -> Result<StartedFlow> {
        // Bind the callback server first so we know the redirect
        // URI we will hand to the provider.
        let (server, local_addr) = CallbackServer::bind().await?;
        let redirect_uri = format!("http://{}/callback", local_addr);

        // Provider-specific auth-URL build. Each provider may
        // also need its own PKCE verifier; we hand it to the
        // provider module so it owns the secrets end-to-end.
        let (auth_url, state, pkce_verifier) = match provider {
            ProviderType::Codex => codex::begin(&redirect_uri).await?,
            ProviderType::ClaudeCode => {
                // Two paths: if `claude` is on PATH we treat
                // `claude login` as the user-visible auth, but
                // the *real* OAuth handshake still needs a
                // browser-side callback. We keep the same
                // callback server so the GUI can show one
                // consistent "signing in" UI.
                claude::begin(&redirect_uri).await?
            }
            ProviderType::Custom => {
                return Err(anyhow!(
                    "OAuth is not implemented for the Custom provider; paste an API key instead"
                ));
            }
        };

        // Register the in-flight flow.
        let mut flows = self.flows.lock().await;
        flows.insert(
            state.clone(),
            PendingFlow {
                state: state.clone(),
                provider,
                label,
                redirect_uri: redirect_uri.clone(),
                pkce_verifier,
                completed: None,
            },
        );

        // Hand the server off to a background task that will
        // wait for the callback and, on success, drive the
        // token exchange (which is per-provider-specific).
        // We cannot use `wait_for_callback` here directly
        // because the function returns the result; instead we
        // spawn a task that calls `wait_for_callback`, runs
        // the provider's exchange, and parks the result on
        // the in-flight flow.
        let flows_for_task = Arc::clone(&self.flows);
        let state_for_task = state.clone();
        tokio::spawn(async move {
            let result = tokio::time::timeout(
                DEFAULT_OAUTH_TIMEOUT,
                server.wait_for_callback(Duration::from_secs(6 * 60)),
            )
            .await;
            match result {
                Ok(Ok(outcome)) => {
                    if let Some(completion) =
                        Self::complete_callback(&state_for_task, outcome, &flows_for_task).await
                    {
                        let mut flows = flows_for_task.lock().await;
                        if let Some(flow) = flows.get_mut(&state_for_task) {
                            flow.completed = Some(completion);
                        }
                    }
                }
                Ok(Err(e)) => {
                    tracing::warn!("OAuth callback for state {} failed: {}", state_for_task, e);
                }
                Err(_) => {
                    tracing::warn!("OAuth callback for state {} timed out", state_for_task);
                }
            }
        });

        Ok(StartedFlow {
            auth_url,
            state,
            callback_port: local_addr.port(),
        })
    }

    /// Wrap the per-provider code-for-token exchange. Returns the
    /// completion that the `CompleteOAuth` IPC handler will then
    /// turn into an `Account`.
    async fn complete_callback(
        state: &str,
        outcome: CallbackOutcome,
        flows: &Arc<Mutex<HashMap<String, PendingFlow>>>,
    ) -> Option<PendingCompletion> {
        let (provider, verifier, redirect_uri) = {
            let flows = flows.lock().await;
            let flow = flows.get(state)?;
            (
                flow.provider,
                flow.pkce_verifier.clone(),
                flow.redirect_uri.clone(),
            )
        };
        match outcome {
            CallbackOutcome::Success {
                code,
                state: cb_state,
            } => {
                if cb_state != state {
                    tracing::warn!("OAuth state mismatch: expected {} got {}", state, cb_state);
                    return None;
                }
                match provider {
                    ProviderType::Codex => {
                        match codex::exchange_code(&code, &redirect_uri, verifier.as_deref()).await
                        {
                            Ok(token) => Some(PendingCompletion {
                                code: token,
                                pkce_verifier: None,
                            }),
                            Err(e) => {
                                tracing::error!("Codex code exchange failed: {}", e);
                                None
                            }
                        }
                    }
                    ProviderType::ClaudeCode => {
                        // For Claude we have not actually built a
                        // real OAuth handshake in v1; the auth
                        // URL returned from `claude::begin` is a
                        // pointer to the docs page that explains
                        // this. The "code" we receive from the
                        // callback is the value of the `code`
                        // query parameter, which we currently
                        // treat as the API key the user would
                        // otherwise have pasted.
                        Some(PendingCompletion {
                            code,
                            pkce_verifier: None,
                        })
                    }
                    ProviderType::Custom => None,
                }
            }
            CallbackOutcome::Error {
                error,
                error_description,
                state: _,
            } => {
                tracing::warn!(
                    "OAuth provider error: {} ({})",
                    error,
                    error_description.unwrap_or_default()
                );
                None
            }
        }
    }

    /// Wait for the in-flight flow identified by `state` to
    /// complete (or time out) and, on success, persist the new
    /// account. Returns the new `AccountSummary`.
    pub async fn complete(
        &self,
        state: &str,
        db: &Database,
        credential_store: &dyn CredentialStore,
    ) -> Result<forge_shared::types::account::AccountSummary> {
        // Poll the in-flight flow for completion. The background
        // task parks the result on `flow.completed` once the
        // token exchange returns.
        let deadline = std::time::Instant::now() + DEFAULT_OAUTH_TIMEOUT;
        loop {
            {
                let flows = self.flows.lock().await;
                if let Some(flow) = flows.get(state) {
                    if let Some(completion) = &flow.completed {
                        let provider = flow.provider;
                        let label = flow.label.clone();
                        // Persist the account now that we have
                        // the secret. We hand the secret to
                        // `AccountManager::add_account` via the
                        // shared db / credential-store so the
                        // existing keychain path is reused.
                        let account = crate::account::AccountManager::add_account_raw(
                            db,
                            credential_store,
                            label,
                            provider,
                            completion.code.clone(),
                        )
                        .await?;
                        let summary = db
                            .get_account(account.id)
                            .await?
                            .ok_or_else(|| anyhow!("account not found after insert"))?;
                        return Ok(forge_shared::types::account::AccountSummary {
                            id: summary.id,
                            label: summary.label,
                            provider: summary.provider,
                            masked_key: mask_key(&completion.code),
                            is_active: summary.is_active,
                            fallback_order: summary.fallback_order,
                            added_at: summary.added_at,
                            last_used_at: summary.last_used_at,
                        });
                    }
                } else {
                    return Err(anyhow!(
                        "no OAuth flow in progress for state {} (it may have already completed or been cancelled)",
                        state
                    ));
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err(anyhow!(
                    "OAuth flow timed out before the browser callback completed"
                ));
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    /// Cancel an in-flight flow. Idempotent.
    pub async fn cancel(&self, state: &str) {
        let mut flows = self.flows.lock().await;
        flows.remove(state);
    }
}

/// Cheap secret mask, same shape as `AccountManager::mask_key`.
/// We re-implement it here rather than exposing the manager's
/// private method just for the OAuth summary.
fn mask_key(key: &str) -> String {
    if key.len() <= 10 {
        return "***".to_string();
    }
    let prefix = &key[0..6];
    let suffix = &key[key.len() - 4..];
    format!("{}...{}", prefix, suffix)
}

/// Public entry points used by the IPC server.
pub struct OAuthHandle {
    pub manager: Arc<OAuthManager>,
}

impl Default for OAuthHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthHandle {
    pub fn new() -> Self {
        Self {
            manager: Arc::new(OAuthManager::new()),
        }
    }
}
