//! Multi-session concurrency e2e: prove that 2+ sessions in the same
//! workspace can run independently through the real daemon IPC.
//!
//! The test creates a workspace, starts two parallel `cmd /C` sessions
//! that run a long-enough loop to give the test time to verify
//! concurrency, then verifies each session has its own pty_id and
//! scrollback buffer, and that stopping one session does not affect
//! the other.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::{CreateSessionPayload, SessionStatus};
use forge_shared::types::workspace::CreateWorkspacePayload;
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

fn ws_payload(name: &str) -> CreateWorkspacePayload {
    CreateWorkspacePayload {
        name: name.to_string(),
        root_directory: format!("F:/dev/{}", name),
        icon: Some("\u{1F4C1}".into()),
        color: Some("#6366f1".into()),
        tags: None,
        description: None,
        default_provider: Some(ProviderType::ClaudeCode),
        default_account_id: None,
    }
}

fn session_payload(workspace_id: Uuid, name: &str, marker: &str) -> CreateSessionPayload {
    // Run a 30-second timeout via cmd's built-in. The session will
    // stay alive for the duration of the test, which gives us a wide
    // window to check that both sessions are Running concurrently.
    // We do NOT exit; the test stops the sessions explicitly.
    CreateSessionPayload {
        workspace_id,
        name: name.to_string(),
        provider: ProviderType::ClaudeCode,
        account_id: None,
        command: Some("cmd.exe".into()),
        args: Some(vec![
            "/C".into(),
            format!(
                "echo {} & ping -n 30 127.0.0.1 >NUL",
                marker
            ),
        ]),
        working_directory: None,
        git_worktree: None,
        pinned: Some(false),
    }
}

async fn create_workspace(pipe: &str, name: &str) -> Uuid {
    let resp = common::call(
        pipe,
        IpcRequest::CreateWorkspace(ws_payload(name)),
    )
    .await;
    match resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: {:?}", other),
    }
}

async fn create_session(pipe: &str, workspace_id: Uuid, name: &str, marker: &str) -> Uuid {
    let resp = common::call(
        pipe,
        IpcRequest::CreateSession(session_payload(workspace_id, name, marker)),
    )
    .await;
    match resp {
        IpcResponse::Session(s) => s.id,
        other => panic!("CreateSession({}): {:?}", name, other),
    }
}

async fn session_pty_id(pipe: &str, session_id: Uuid) -> String {
    let resp = common::call(pipe, IpcRequest::GetSessionState { session_id }).await;
    match resp {
        IpcResponse::SessionState(s) => s.pty_id.expect("session should have pty_id after start"),
        IpcResponse::Error { message } => panic!("GetSessionState error: {}", message),
        other => panic!("GetSessionState: {:?}", other),
    }
}

async fn session_status(pipe: &str, session_id: Uuid) -> SessionStatus {
    let resp = common::call(pipe, IpcRequest::GetSessionState { session_id }).await;
    match resp {
        IpcResponse::SessionState(s) => s.status,
        IpcResponse::Error { message } => panic!("GetSessionState error: {}", message),
        other => panic!("GetSessionState: {:?}", other),
    }
}

async fn scrollback_contains(pipe: &str, pty_id: &str, marker: &str) -> bool {
    let resp = common::call(pipe, IpcRequest::PtyGetScrollback { pty_id: pty_id.to_string() }).await;
    match resp {
        IpcResponse::Scrollback { data, .. } => {
            data.windows(marker.len()).any(|w| w == marker.as_bytes())
        }
        other => panic!("PtyGetScrollback: {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_sessions_run_concurrently_in_one_workspace() {
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // 1. Create a workspace.
    let ws_id = create_workspace(&pipe, "Multi-WS").await;

    // 2. Create two sessions with distinct markers.
    let s1 = create_session(&pipe, ws_id, "session-A", "MARK_A").await;
    let s2 = create_session(&pipe, ws_id, "session-B", "MARK_B").await;
    assert_ne!(s1, s2, "session ids must differ");

    // 3. List sessions under the workspace; both must be present.
    let listed = common::call(&pipe, IpcRequest::ListSessions { workspace_id: ws_id }).await;
    let sessions = match listed {
        IpcResponse::Sessions(s) => s,
        other => panic!("ListSessions: {:?}", other),
    };
    let ids: std::collections::HashSet<Uuid> = sessions.iter().map(|s| s.id).collect();
    assert!(ids.contains(&s1), "ListSessions should include session A");
    assert!(ids.contains(&s2), "ListSessions should include session B");

    // 4. Start both concurrently. The cmd processes ping for 30s
    //    so we have a wide window to verify concurrent liveness.
    common::call(&pipe, IpcRequest::StartSession { session_id: s1 }).await;
    common::call(&pipe, IpcRequest::StartSession { session_id: s2 }).await;
    sleep(Duration::from_millis(500)).await;

    let pty1 = session_pty_id(&pipe, s1).await;
    let pty2 = session_pty_id(&pipe, s2).await;
    assert_ne!(pty1, pty2, "each session must have its own pty_id");

    // 5. Each session's scrollback should contain its own marker.
    //    Crucially, the buffers must not be cross-contaminated.
    assert!(
        scrollback_contains(&pipe, &pty1, "MARK_A").await,
        "session A scrollback must contain MARK_A"
    );
    assert!(
        scrollback_contains(&pipe, &pty2, "MARK_B").await,
        "session B scrollback must contain MARK_B"
    );
    assert!(
        !scrollback_contains(&pipe, &pty1, "MARK_B").await,
        "session A scrollback must not contain MARK_B (cross-contamination)"
    );
    assert!(
        !scrollback_contains(&pipe, &pty2, "MARK_A").await,
        "session B scrollback must not contain MARK_A (cross-contamination)"
    );

    // 6. Both sessions must be alive concurrently.
    let st1 = session_status(&pipe, s1).await;
    let st2 = session_status(&pipe, s2).await;
    assert!(
        matches!(st1, SessionStatus::Running | SessionStatus::Idle),
        "session A should be Running or Idle while ping is looping, got: {:?}",
        st1
    );
    assert!(
        matches!(st2, SessionStatus::Running | SessionStatus::Idle),
        "session B should be Running or Idle while ping is looping, got: {:?}",
        st2
    );

    // 7. Stop them independently. Stopping A must not affect B.
    common::call(&pipe, IpcRequest::StopSession { session_id: s1 }).await;
    sleep(Duration::from_millis(500)).await;
    let st1_after = session_status(&pipe, s1).await;
    let st2_after = session_status(&pipe, s2).await;
    assert_eq!(
        st1_after,
        SessionStatus::Stopped,
        "session A should be Stopped after explicit stop"
    );
    assert!(
        matches!(st2_after, SessionStatus::Running | SessionStatus::Idle),
        "session B should remain Running when session A is stopped, got: {:?}",
        st2_after
    );

    // 8. Stop the other one too.
    common::call(&pipe, IpcRequest::StopSession { session_id: s2 }).await;
    sleep(Duration::from_millis(500)).await;
    let st2_final = session_status(&pipe, s2).await;
    assert_eq!(
        st2_final,
        SessionStatus::Stopped,
        "session B should be Stopped after explicit stop"
    );
}