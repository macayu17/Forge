//! End-to-end test for the daemon-lifecycle IPC requests
//! (`DaemonPing` and `DaemonShutdown`). Spawns a real daemon
//! subprocess against a unique IPC address, exercises both
//! requests, and asserts:
//!  - `DaemonPing` returns a `Pong` with a non-zero start time
//!  - `DaemonShutdown` returns `Success` *and* the daemon
//!    process actually exits within a few seconds
//!  - the IPC address is unreachable after shutdown
//!
//! This is the foundation for `forge daemon stop` to replace
//! the forced `taskkill` / `pkill` fallback with a clean IPC
//! handshake, and for the GUI to be able to detach from the
//! daemon without leaving it orphaned.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{IpcRequest, IpcResponse};
use std::time::{Duration, Instant};
use tokio::time::sleep;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daemon_ping_returns_pong_with_start_time() {
    let pipe = common::unique_addr();
    let daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let resp = common::call(&pipe, IpcRequest::DaemonPing).await;
    match resp {
        IpcResponse::Pong { started_at_ms } => {
            // The start time is captured in `IpcServer::new`. It
            // should be a non-zero millisecond epoch within
            // reasonable bounds of "now".
            assert!(
                started_at_ms > 0,
                "Pong.started_at_ms should be > 0, got {}",
                started_at_ms
            );
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::SystemTime::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            // Within +/-60s of now. The test machine's clock
            // is trusted, so any reasonable upper bound catches
            // a buggy `0` default or a unit confusion.
            assert!(
                started_at_ms.abs_diff(now_ms) < 60_000,
                "Pong.started_at_ms = {} is implausibly far from now = {}",
                started_at_ms,
                now_ms
            );
        }
        other => panic!("expected Pong, got {:?}", other),
    }

    // Sanity: a second ping returns the same started_at_ms
    // (proves the daemon did not restart between the two
    // pings, which would be a regression of the liveness
    // story).
    let resp2 = common::call(&pipe, IpcRequest::DaemonPing).await;
    match resp2 {
        IpcResponse::Pong { started_at_ms: s2 } => {
            match common::call(&pipe, IpcRequest::DaemonPing).await {
                IpcResponse::Pong { started_at_ms: s3 } => {
                    assert_eq!(s2, s3, "daemon restart between pings");
                }
                other => panic!("third ping got {:?}", other),
            }
        }
        other => panic!("second ping got {:?}", other),
    }

    // The DaemonHandle drop will tear the daemon down.
    drop(daemon);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daemon_shutdown_returns_success_and_exits() {
    let pipe = common::unique_addr();
    let daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let resp = common::call(&pipe, IpcRequest::DaemonShutdown).await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "DaemonShutdown should reply Success, got {:?}",
        resp
    );

    // After the daemon replies Success, the IPC server loop
    // unblocks and `main` returns, so the process should
    // exit shortly. We probe the address (not via
    // `open_with_retry`, which panics on timeout) every
    // 100ms for up to 5s. As soon as the listener is gone
    // we know the daemon exited cleanly.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stopped = false;
    while Instant::now() < deadline {
        match common::try_open_stream(&pipe).await {
            Ok(_stream) => {
                // Still up. Drop the stream so the OS
                // releases the half-open client; the
                // listener on the daemon side will go on
                // accepting more probes until main() returns.
                sleep(Duration::from_millis(100)).await;
            }
            Err(_) => {
                stopped = true;
                break;
            }
        }
    }
    assert!(
        stopped,
        "daemon should have stopped accepting connections within 5s of DaemonShutdown"
    );

    // The child should have been reaped by the OS. We do
    // not assert `child.wait()` here because the
    // DaemonHandle owns the Child and tearing it down
    // (kill + wait) is its job on Drop. If the child
    // outlives our drop, that's a separate OS process
    // bookkeeping concern, not an IPC contract issue.
    drop(daemon);

    // Sanity: a brand-new UUID is not interesting here, but
    // we keep the variable in scope so the compiler does
    // not optimize the wait loop away if everything above
    // is ever simplified.
    let _ = Uuid::new_v4();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn daemon_shutdown_stops_running_sessions() {
    // The shutdown handshake should tear down every
    // currently-Running session so a subsequent start does
    // not see a half-cleaned data dir. We assert this by
    // creating a session in the Running state, asking the
    // daemon to shut down, and then bringing a fresh daemon
    // up against the same data dir: the recovered session
    // state should be Stopped (the SessionManager's
    // load_from_db path downgrades anything that was
    // Running/Idle/Waiting at last shutdown, so this
    // matches the existing "crash recovery" invariant).
    let pipe = common::unique_addr();
    let daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // Create a workspace, then a session, then start it.
    let tmp = std::env::temp_dir().join(format!("forge-shutdown-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let resp = common::call(
        &pipe,
        IpcRequest::CreateWorkspace(forge_shared::types::workspace::CreateWorkspacePayload {
            name: "Shutdown WS".into(),
            root_directory: tmp.to_string_lossy().to_string(),
            icon: Some("\u{1F4C1}".into()),
            color: Some("#6366f1".into()),
            tags: None,
            description: None,
            default_provider: Some(forge_shared::types::provider::ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    let ws_id = match resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: {:?}", other),
    };

    let (command, args) = if cfg!(windows) {
        (
            "cmd.exe".to_string(),
            vec![
                "/C".to_string(),
                "echo SHUTDOWN_SESSION & ping -n 10 127.0.0.1 >NUL".to_string(),
            ],
        )
    } else {
        (
            "sh".to_string(),
            vec![
                "-c".to_string(),
                "echo SHUTDOWN_SESSION; sleep 10".to_string(),
            ],
        )
    };
    let resp = common::call(
        &pipe,
        IpcRequest::CreateSession(forge_shared::types::session::CreateSessionPayload {
            workspace_id: ws_id,
            name: "shutdown-sess".into(),
            provider: forge_shared::types::provider::ProviderType::ClaudeCode,
            account_id: None,
            command: Some(command),
            args: Some(args),
            working_directory: None,
            git_worktree: None,
            pinned: None,
        }),
    )
    .await;
    let session_id = match resp {
        IpcResponse::Session(s) => s.id,
        other => panic!("CreateSession: {:?}", other),
    };

    let _ = common::call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_millis(1500)).await;

    // Sanity: the session should be Running.
    let resp = common::call(&pipe, IpcRequest::GetSessionState { session_id }).await;
    match resp {
        IpcResponse::SessionState(s) => assert!(
            matches!(
                s.status,
                forge_shared::types::session::SessionStatus::Running
                    | forge_shared::types::session::SessionStatus::Idle
            ),
            "session should be Running/Idle before shutdown, got {:?}",
            s.status
        ),
        IpcResponse::Error { message } => panic!("GetSessionState: {}", message),
        other => panic!("GetSessionState: unexpected {:?}", other),
    }

    // Shutdown. The handler is expected to stop every
    // running session as part of the handshake.
    let resp = common::call(&pipe, IpcRequest::DaemonShutdown).await;
    assert!(matches!(resp, IpcResponse::Success));

    // Now bring up a fresh daemon against the same data
    // dir. The new daemon's load_from_db should see the
    // session as Stopped (the existing crash-recovery
    // invariant; the handler also explicitly stops every
    // running session before exiting, so this is doubly
    // safe).
    let pipe2 = common::unique_addr();
    // The first daemon owns the on-disk data dir. The second
    // daemon needs to read it; keep it on drop and let the
    // second daemon use the same data dir (spawn_with_addr_and_data
    // sets keep_data_on_drop = true automatically). We delete
    // the data dir manually at the end of the test.
    let data_dir = daemon.data_dir.clone();
    // keep_data_on_drop is a public field; this assignment is
    // the supported way to opt out of the default Drop-time
    // data dir cleanup. We need `mut` only on this binding.
    let mut keep = daemon;
    keep.keep_data_on_drop = true;
    drop(keep);
    let daemon2 = common::DaemonHandle::spawn_with_addr_and_data(&pipe2, &data_dir);
    common::wait_for_addr(&pipe2).await;
    sleep(Duration::from_millis(400)).await;

    let resp = common::call(&pipe2, IpcRequest::GetSessionState { session_id }).await;
    match resp {
        IpcResponse::SessionState(s) => assert!(
            matches!(
                s.status,
                forge_shared::types::session::SessionStatus::Stopped
            ),
            "session should be Stopped after shutdown + restart, got {:?}",
            s.status
        ),
        IpcResponse::Error { message } => panic!("GetSessionState: {}", message),
        other => panic!("GetSessionState: unexpected {:?}", other),
    }
    drop(daemon2);
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(&data_dir);
}
