// End-to-end daemon integration test.
//
// Spawns the `forge-daemon` binary in a child process, waits for the IPC
// address to become available, then drives the real IPC protocol and
// exercises the core request/response surface.
//
// Each test uses its own address so they can be run in any order without
// colliding with sibling daemons (or with a separately-running production
// daemon on the same machine). The address is platform-conditional
// (named pipe on Windows, Unix socket on macOS / Linux) and is selected
// by the shared `common` fixture.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::workspace::CreateWorkspacePayload;
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

/// Send a request and return the matching Response body. Cross-platform
/// wrapper around the platform-conditional IPC stream.
async fn exchange_body(pipe_name: &str, req: IpcRequest) -> IpcResponse {
    common::call(pipe_name, req).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daemon_starts_and_opens_address() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_responds_to_get_full_state() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let resp = exchange_body(&pipe, IpcRequest::GetFullState).await;
    assert!(
        matches!(resp, IpcResponse::FullState(_)),
        "did not receive FullState response, got {:?}",
        resp
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_responds_to_create_workspace() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let tmp = std::env::temp_dir().join(format!("forge-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();

    let resp = exchange_body(
        &pipe,
        IpcRequest::CreateWorkspace(CreateWorkspacePayload {
            name: "ITest WS".into(),
            root_directory: tmp.to_string_lossy().to_string(),
            icon: Some("\u{1F4C1}".into()),
            color: Some("#6366f1".into()),
            tags: Some(vec!["it".into()]),
            description: None,
            default_provider: Some(ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Workspace(_)),
        "did not receive Workspace response"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_create_session_then_list_then_state() {
    use forge_shared::types::provider::ProviderType;
    use forge_shared::types::session::CreateSessionPayload;

    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // 1. Create a workspace.
    let tmp = std::env::temp_dir().join(format!("forge-e2e-sess-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let resp = exchange_body(
        &pipe,
        IpcRequest::CreateWorkspace(CreateWorkspacePayload {
            name: "Sess WS".into(),
            root_directory: tmp.to_string_lossy().to_string(),
            icon: Some("\u{1F4C1}".into()),
            color: Some("#abcdef".into()),
            tags: Some(vec!["e2e".into()]),
            description: None,
            default_provider: Some(ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Workspace(_)),
        "did not receive Workspace response"
    );

    // 2. Read the workspace back via GetFullState so we can grab its id.
    let full_resp = exchange_body(&pipe, IpcRequest::GetFullState).await;
    let ws = match full_resp {
        IpcResponse::FullState(fs) => fs
            .workspaces
            .into_iter()
            .find(|w| w.name == "Sess WS")
            .expect("workspace not in FullState"),
        other => panic!("expected FullState, got {:?}", other),
    };

    // 3. Create a session in that workspace.
    let resp = exchange_body(
        &pipe,
        IpcRequest::CreateSession(CreateSessionPayload {
            workspace_id: ws.id,
            name: "e2e-sess".into(),
            provider: ProviderType::ClaudeCode,
            account_id: None,
            command: None,
            args: None,
            working_directory: None,
            git_worktree: None,
            pinned: None,
        }),
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Session(_)),
        "did not receive Session response from CreateSession"
    );

    // 4. List sessions for that workspace.
    let resp = exchange_body(
        &pipe,
        IpcRequest::ListSessions {
            workspace_id: ws.id,
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Sessions(_)),
        "did not receive Sessions response from ListSessions"
    );

    // 5. Get the session state (should be Error for a fresh id).
    let resp = exchange_body(
        &pipe,
        IpcRequest::GetSessionState {
            session_id: Uuid::new_v4(),
        },
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "expected Error response for unknown session id, got {:?}",
        resp
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
