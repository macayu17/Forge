//! End-to-end tests for the OAuth flow IPC requests
//! (`BeginOAuth`, `CompleteOAuth`, `CancelOAuth`).
//!
//! Scope: we do NOT exercise the real `auth.openai.com` round-trip
//! (that requires network and a real ChatGPT account). We exercise
//! only the parts the daemon owns:
//!   - the local-loopback callback server is bound to a real TCP
//!     port (so the auth URL would actually work),
//!   - the in-flight flow registry is populated and the
//!     `OAuthStarted` response is well-formed,
//!   - `CancelOAuth` removes the flow and the next
//!     `CompleteOAuth` for the same `state` fails cleanly.
//!
//! Codex returns a real `auth.openai.com` URL; Claude returns the
//! Anthropic keys page (a documented stub for v1).

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use std::time::Duration;
use tokio::time::sleep;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn begin_oauth_returns_auth_url_and_state_for_codex() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let resp = common::call(
        &pipe,
        IpcRequest::BeginOAuth {
            provider: ProviderType::Codex,
            label: "test-codex".to_string(),
        },
    )
    .await;
    match resp {
        IpcResponse::OAuthStarted {
            auth_url,
            state,
            callback_port,
        } => {
            // The Codex PKCE URL must point at the real OpenAI
            // authorization endpoint and include the public
            // client id.
            assert!(
                auth_url.contains("auth.openai.com"),
                "Codex auth_url should target auth.openai.com, got {}",
                auth_url
            );
            assert!(
                auth_url.contains("app_EMoamEEZ73f0CkXaXp7hrann"),
                "Codex auth_url should include the public Codex CLI client id, got {}",
                auth_url
            );
            assert!(
                auth_url.contains("response_type=code"),
                "Codex auth_url should be a PKCE authorization request, got {}",
                auth_url
            );
            assert!(!state.is_empty(), "OAuthStarted.state should be non-empty");
            assert!(
                callback_port > 0,
                "OAuthStarted.callback_port should be a real OS port, got {}",
                callback_port
            );
        }
        other => panic!("expected OAuthStarted for Codex, got {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn begin_oauth_for_claude_returns_anthropic_keys_url() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let resp = common::call(
        &pipe,
        IpcRequest::BeginOAuth {
            provider: ProviderType::ClaudeCode,
            label: "test-claude".to_string(),
        },
    )
    .await;
    match resp {
        IpcResponse::OAuthStarted {
            auth_url,
            state,
            callback_port,
        } => {
            // Claude's v1 stub: the auth URL is a pointer at
            // the Anthropic console keys page so the user can
            // paste an API key. We assert the host is
            // Anthropic's, not a fake handshake.
            assert!(
                auth_url.contains("console.anthropic.com"),
                "Claude auth_url should point at console.anthropic.com, got {}",
                auth_url
            );
            assert!(!state.is_empty(), "OAuthStarted.state should be non-empty");
            assert!(
                callback_port > 0,
                "OAuthStarted.callback_port should be a real OS port, got {}",
                callback_port
            );
        }
        other => panic!("expected OAuthStarted for ClaudeCode, got {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_oauth_removes_in_flight_flow() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // Begin a Codex flow. We do not need a real browser round-trip;
    // we just need a state token to cancel.
    let state = match common::call(
        &pipe,
        IpcRequest::BeginOAuth {
            provider: ProviderType::Codex,
            label: "to-be-cancelled".to_string(),
        },
    )
    .await
    {
        IpcResponse::OAuthStarted { state, .. } => state,
        other => panic!("expected OAuthStarted, got {:?}", other),
    };

    // Cancelling the in-flight flow must return Success.
    let cancel_resp = common::call(
        &pipe,
        IpcRequest::CancelOAuth {
            state: state.clone(),
        },
    )
    .await;
    assert!(
        matches!(cancel_resp, IpcResponse::Success),
        "CancelOAuth should return Success, got {:?}",
        cancel_resp
    );

    // Completing a cancelled (or unknown) flow must return an
    // error -- the state is no longer in the registry.
    let complete_resp = common::call(
        &pipe,
        IpcRequest::CompleteOAuth {
            state: state.clone(),
        },
    )
    .await;
    match complete_resp {
        IpcResponse::Error { message } => {
            assert!(
                message.to_lowercase().contains("no oauth flow")
                    || message.to_lowercase().contains("not in progress")
                    || message.to_lowercase().contains("not ready")
                    || message.to_lowercase().contains("timed out")
                    || message.contains(&state),
                "CompleteOAuth after Cancel should mention missing flow, got: {}",
                message
            );
        }
        other => panic!(
            "expected Error from CompleteOAuth after Cancel, got {:?}",
            other
        ),
    }

    // A second cancel must be idempotent.
    let cancel_again = common::call(
        &pipe,
        IpcRequest::CancelOAuth {
            state: state.clone(),
        },
    )
    .await;
    assert!(
        matches!(cancel_again, IpcResponse::Success),
        "second CancelOAuth should still return Success, got {:?}",
        cancel_again
    );
}
