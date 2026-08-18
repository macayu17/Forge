//! `forge account login|logout` — interact with the daemon's
//! account store. Login drives the same OAuth flow the GUI
//! uses (see `crates/forge-daemon/src/oauth/`).
//!
//! For now the CLI side of the flow is intentionally simple:
//! it sends `BeginOAuth`, opens the returned URL in the
//! user's default browser, and then polls `CompleteOAuth`
//! until the daemon reports the new account is ready (or the
//! user cancels). The OAuth manager inside the daemon owns
//! the actual state machine.

use crate::ipc_client;
use crate::output::Renderer;
use anyhow::Result;
use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use std::time::Duration;

/// Drive the OAuth flow from start to finish for `provider`,
/// prompting the user to sign in via their default browser.
/// On success returns the new account summary. The CLI
/// timeout is 6 minutes to match the daemon's internal
/// `DEFAULT_OAUTH_TIMEOUT`.
pub async fn login(renderer: &Renderer, provider: ProviderType, label: String) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::BeginOAuth { provider, label })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let (auth_url, state) = match resp {
        IpcResponse::OAuthStarted {
            auth_url,
            state,
            callback_port: _,
        } => (auth_url, state),
        IpcResponse::Error { message } => {
            return Err(anyhow::anyhow!("BeginOAuth failed: {}", message));
        }
        _ => return Err(anyhow::anyhow!("unexpected response to BeginOAuth")),
    };

    renderer.write_human(format!("Opening browser to sign in to {:?}...", provider))?;
    renderer.write_human("If your browser does not open, visit:".to_string())?;
    renderer.write_human(format!("  {}", auth_url))?;
    if let Err(e) = webbrowser::open(&auth_url) {
        renderer.write_human(format!(
            "(webbrowser::open failed: {} -- open the URL above manually)",
            e
        ))?;
    }

    // Poll the daemon for completion. We re-send the same
    // IpcRequest::CompleteOAuth on a 2s tick; the daemon
    // itself owns the deadline, so we let it return its own
    // error when the user takes too long.
    let deadline = std::time::Instant::now() + Duration::from_secs(6 * 60);
    loop {
        if std::time::Instant::now() >= deadline {
            // Best-effort cleanup so the in-flight flow does
            // not linger until the daemon timeout fires.
            let _ = ipc_client::call(IpcRequest::CancelOAuth {
                state: state.clone(),
            })
            .await;
            return Err(anyhow::anyhow!(
                "OAuth flow timed out after 6 minutes; the in-flight flow has been cancelled"
            ));
        }

        let resp = ipc_client::call(IpcRequest::CompleteOAuth {
            state: state.clone(),
        })
        .await;
        match resp {
            Ok(IpcResponse::OAuthAccount(summary)) => {
                renderer.write_human(format!(
                    "Signed in. New account: {} ({:?}) id={}",
                    summary.label, summary.provider, summary.id
                ))?;
                renderer.write(&summary)?;
                return Ok(());
            }
            Ok(IpcResponse::Error { message }) => {
                // The daemon returns a generic "not ready yet"
                // error while the flow is still in flight; we
                // treat it as a non-fatal retry trigger.
                if message.to_lowercase().contains("not ready")
                    || message.to_lowercase().contains("timed out")
                {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
                return Err(anyhow::anyhow!("CompleteOAuth failed: {}", message));
            }
            Ok(other) => {
                return Err(anyhow::anyhow!(
                    "unexpected response to CompleteOAuth: {:?}",
                    other
                ));
            }
            Err(e) => {
                // Transient IPC errors should not abort the
                // flow; back off and retry.
                eprintln!("(waiting for daemon: {})", e);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
}

/// Delete an account by id. Mirrors the `delete_account`
/// IPC; the daemon is the authority for the actual
/// keychain/SQLite update.
pub async fn logout(renderer: &Renderer, account_id: uuid::Uuid) -> Result<()> {
    // There is no dedicated `IpcRequest::DeleteAccount` in
    // the protocol today; the GUI deletes via its own
    // `delete_account` Tauri command which calls
    // `IpcRequest::DeleteAccount { account_id }`. The CLI
    // path mirrors that.
    let resp = ipc_client::call(IpcRequest::DeleteAccount { account_id })
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Accounts(list) => {
            renderer.write_human(format!(
                "Deleted account {}. {} account{} remaining.",
                account_id,
                list.len(),
                if list.len() == 1 { "" } else { "s" }
            ))?;
            renderer.write(&list)?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response to DeleteAccount")),
    }
}
