//! Phase 5: scrollback persistence round-trip via the real daemon IPC.
//!
//! Spawns a real `forge-daemon`, asks it to start a session that
//! emits a recognizable marker, asks the daemon to flush the
//! scrollback via the PtyGetScrollback round-trip (the daemon
//! flushes on stop, then the new scrollback reflects the prior
//! state on the next start).
//!
//! This file is integration-only: it does not poke at PtyManager
//! internals. The contract under test is the daemon's end-to-end
//! stop/start cycle plus its scrollback persistence on disk.
//!
//! Cross-platform: uses the shared `common` fixture for the daemon
//! subprocess, IPC address, and request/response plumbing. On
//! Windows the IPC transport is a named pipe; on macOS / Linux it
//! is a Unix domain socket. The test logic is identical.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::CreateSessionPayload;
use forge_shared::types::workspace::CreateWorkspacePayload;
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scrollback_survives_stop_then_start() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn_with_prefix(&pipe, "FORGE-scroll");
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // 1. Create a workspace.
    let tmp = std::env::temp_dir().join(format!("forge-scroll-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let ws_resp = common::call(
        &pipe,
        IpcRequest::CreateWorkspace(CreateWorkspacePayload {
            name: "Scroll WS".into(),
            root_directory: tmp.to_string_lossy().to_string(),
            icon: Some("\u{1F4C1}".into()),
            color: Some("#6366f1".into()),
            tags: Some(vec!["scroll".into()]),
            description: None,
            default_provider: Some(ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    let ws_id = match ws_resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: unexpected response: {:?}", other),
    };
    let _ = std::fs::remove_dir_all(&tmp);

    // 2. Create a session with a custom command that emits a marker
    //    on stdout. On Windows we use `cmd /C "echo PRIOR_HISTORY"`;
    //    on macOS / Linux we use `sh -c "echo PRIOR_HISTORY"`. Either
    //    way the scrollback has something recognizable to persist.
    let (command, args) = if cfg!(windows) {
        (
            "cmd.exe".to_string(),
            vec!["/C".to_string(), "echo PRIOR_HISTORY && exit".to_string()],
        )
    } else {
        (
            "sh".to_string(),
            vec!["-c".to_string(), "echo PRIOR_HISTORY".to_string()],
        )
    };
    let sess_resp = common::call(
        &pipe,
        IpcRequest::CreateSession(CreateSessionPayload {
            workspace_id: ws_id,
            name: "scroll-sess".into(),
            provider: ProviderType::ClaudeCode,
            account_id: None,
            command: Some(command),
            args: Some(args),
            working_directory: None,
            git_worktree: None,
            pinned: None,
        }),
    )
    .await;
    let session_id = match sess_resp {
        IpcResponse::Session(s) => s.id,
        other => panic!("CreateSession: unexpected response: {:?}", other),
    };

    // 3. Start the session and give the shell a moment to emit output.
    common::call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_secs(2)).await;

    // 4. Stop the session. This must flush the scrollback to disk.
    common::call(&pipe, IpcRequest::StopSession { session_id }).await;

    // 5. Start the session again. The new PTY must have its
    //    scrollback pre-populated from disk.
    common::call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_millis(500)).await;

    // 6. Read the scrollback via IPC. Look up the new pty_id from the
    //    session state, then ask for the scrollback bytes.
    let state_resp = common::call(&pipe, IpcRequest::GetSessionState { session_id }).await;
    let pty_id = match state_resp {
        IpcResponse::SessionState(s) => s.pty_id,
        IpcResponse::Error { message } => panic!("GetSessionState error: {}", message),
        other => panic!("GetSessionState: unexpected response: {:?}", other),
    };
    let pty_id = pty_id.expect("session should have a pty_id after start");
    let sb_resp = common::call(&pipe, IpcRequest::PtyGetScrollback { pty_id }).await;
    let data = match sb_resp {
        IpcResponse::Scrollback { data, .. } => data,
        other => panic!("PtyGetScrollback: unexpected response: {:?}", other),
    };
    let marker = b"PRIOR_HISTORY".to_vec();
    assert!(
        data.windows(marker.len()).any(|w| w == marker.as_slice()),
        "restored scrollback should contain PRIOR_HISTORY; got: {:?}",
        String::from_utf8_lossy(&data)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn flush_all_scrollbacks_persists_active_session_to_disk() {
    // Phase 5 invariant: the daemon periodically flushes active
    // scrollbacks so a hard crash does not lose recent output.
    // This test exercises the same code path the 30s loop uses
    // (now exposed via the explicit FlushAllScrollbacks IPC), and
    // confirms a session in the Running state has its scrollback
    // persisted to disk ready to be restored on the next start.
    let pipe = common::unique_addr();
    let daemon = common::DaemonHandle::spawn_with_prefix(&pipe, "FORGE-flush");
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let tmp_root = std::env::temp_dir().join(format!("forge-flush-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_root).unwrap();
    let ws_resp = common::call(
        &pipe,
        IpcRequest::CreateWorkspace(CreateWorkspacePayload {
            name: "Flush WS".into(),
            root_directory: tmp_root.to_string_lossy().to_string(),
            icon: None,
            color: None,
            tags: None,
            description: None,
            default_provider: Some(ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    let ws_id = match ws_resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: {:?}", other),
    };
    let _ = std::fs::remove_dir_all(&tmp_root);

    // On Windows: cmd /C "echo MARKER && ping -n 4 127.0.0.1 >NUL"
    // On Unix:   sh -c "echo MARKER; sleep 4"
    let (command, args) = if cfg!(windows) {
        (
            "cmd.exe".to_string(),
            vec![
                "/C".to_string(),
                "echo PERIODIC_FLUSH_MARKER && ping -n 4 127.0.0.1 >NUL".to_string(),
            ],
        )
    } else {
        (
            "sh".to_string(),
            vec![
                "-c".to_string(),
                "echo PERIODIC_FLUSH_MARKER; sleep 4".to_string(),
            ],
        )
    };
    let sess_resp = common::call(
        &pipe,
        IpcRequest::CreateSession(CreateSessionPayload {
            workspace_id: ws_id,
            name: "flush-sess".into(),
            provider: ProviderType::ClaudeCode,
            account_id: None,
            command: Some(command),
            args: Some(args),
            working_directory: None,
            git_worktree: None,
            pinned: None,
        }),
    )
    .await;
    let session_id = match sess_resp {
        IpcResponse::Session(s) => s.id,
        other => panic!("CreateSession: {:?}", other),
    };

    common::call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_millis(1500)).await;

    let resp = common::call(&pipe, IpcRequest::FlushAllScrollbacks).await;
    let flushed = match resp {
        IpcResponse::FlushReport { flushed } => flushed,
        IpcResponse::Error { message } => panic!("flush error: {}", message),
        other => panic!("FlushAllScrollbacks: {:?}", other),
    };
    assert!(
        flushed >= 1,
        "expected at least one active session flushed, got {} (session may have already exited)",
        flushed
    );

    let scrollback_path = daemon
        .data_dir
        .join("scrollback")
        .join(format!("{}.bin", session_id));
    assert!(
        scrollback_path.exists(),
        "expected scrollback file at {:?} after explicit flush",
        scrollback_path
    );
    let bytes = std::fs::read(&scrollback_path).expect("read scrollback file");
    let marker = b"PERIODIC_FLUSH_MARKER".to_vec();
    assert!(
        bytes.windows(marker.len()).any(|w| w == marker.as_slice()),
        "on-disk scrollback should contain PERIODIC_FLUSH_MARKER; got: {:?}",
        String::from_utf8_lossy(&bytes)
    );

    let resp = common::call(&pipe, IpcRequest::FlushAllScrollbacks).await;
    match resp {
        IpcResponse::FlushReport { flushed } => assert!(
            flushed >= 1,
            "second flush should still see the active session, got {}",
            flushed
        ),
        IpcResponse::Error { message } => panic!("second flush error: {}", message),
        other => panic!("second FlushAllScrollbacks: {:?}", other),
    }
}
