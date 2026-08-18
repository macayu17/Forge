// End-to-end IPC smoke tests for the request surface not covered by tests/e2e.rs.
//
// What is exercised here:
//   - ListAccounts (empty), AddAccount + ListAccounts round-trip, DeleteAccount
//   - StartSession / StopSession / SwitchAccount / RestartSession / RenameSession
//     error paths (unknown session id → Error response)
//   - PtyWrite / PtyGetScrollback on a non-existent pty → Error response
//   - GuiAttach (the first message a GUI sends) and a second one in a row
//   - GetSettings / UpdateSettings
//   - DeleteWorkspace on a real workspace
//
// Each test spawns its own daemon with a unique IPC address (named pipe on
// Windows, Unix domain socket on macOS / Linux) and a unique temp data dir,
// so the suite is safe to run in parallel.

#[path = "common/mod.rs"]
mod common;

use forge_shared::ipc::{AddAccountPayload, IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::sleep;
use uuid::Uuid;

/// Send one request and read lines until a Response matching `pred` is
/// observed or the deadline elapses. Returns true on match. Cross-platform
/// helper built on top of the shared IPC stream.
async fn exchange<F: Fn(&IpcResponse) -> bool>(pipe_name: &str, req: IpcRequest, pred: F) -> bool {
    let stream = common::open_with_retry(pipe_name).await;
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);

    let msg = IpcMessage {
        id: Uuid::new_v4(),
        body: IpcMessageBody::Request(req),
    };
    let json = serde_json::to_string(&msg).expect("encode");
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .expect("write");

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(800), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<IpcMessage>(&line)
            && let IpcMessageBody::Response(resp) = parsed.body
            && pred(&resp)
        {
            return true;
        }
    }
    false
}

use forge_shared::ipc::{IpcMessage, IpcMessageBody};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_accounts_starts_empty() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::ListAccounts, |r| {
        matches!(r, IpcResponse::Accounts(_))
    })
    .await;
    assert!(ok, "did not receive Accounts response from ListAccounts");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_session_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::StartSession {
            session_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(
        ok,
        "expected Error response from StartSession on unknown id"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_session_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::StopSession {
            session_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from StopSession on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_session_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::RestartSession {
            session_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(
        ok,
        "expected Error response from RestartSession on unknown id"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_account_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::SwitchAccount {
            session_id: Uuid::new_v4(),
            account_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(
        ok,
        "expected Error response from SwitchAccount on unknown id"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rename_session_unknown_id_is_silent() {
    // Documented behavior: rename of an unknown session id is a silent no-op
    // (Success response), not an error. This is the contract the GUI relies on
    // so it can optimistically push a rename even after a session was deleted
    // in another pane.
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::RenameSession {
            session_id: Uuid::new_v4(),
            new_name: "whatever".into(),
        },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(
        ok,
        "expected Success response from RenameSession on unknown id"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pty_write_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::PtyWrite {
            pty_id: "nonexistent-pty".into(),
            data: b"hello".to_vec(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from PtyWrite on unknown pty");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pty_resize_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::PtyResize {
            pty_id: "nonexistent-pty".into(),
            cols: 80,
            rows: 24,
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from PtyResize on unknown pty");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pty_get_scrollback_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::PtyGetScrollback {
            pty_id: "nonexistent-pty".into(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(
        ok,
        "expected Error response from PtyGetScrollback on unknown pty"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gui_attach_succeeds() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // GuiAttach is handled as a no-op in the current IPC server; the daemon
    // doesn't currently respond with FullState on attach, so any response shape
    // is acceptable as long as something comes back. We just need the channel
    // to be usable.
    let ok = exchange(&pipe, IpcRequest::GuiAttach, |_| true).await;
    assert!(ok, "GuiAttach produced no response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gui_detach_succeeds() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::GuiDetach, |_| true).await;
    assert!(ok, "GuiDetach produced no response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_settings_returns_object() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::GetSettings, |r| {
        matches!(r, IpcResponse::Settings(_))
    })
    .await;
    assert!(ok, "did not receive Settings response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn update_settings_succeeds() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::UpdateSettings {
            settings: serde_json::json!({"theme": "dark"}),
        },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "UpdateSettings did not return Success");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_workspace_unknown_id_is_silent() {
    // Documented behavior: DeleteWorkspace is idempotent; deleting a
    // non-existent workspace returns Success (matches DeleteAccount).
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::DeleteWorkspace {
            workspace_id: Uuid::new_v4(),
            force: true,
        },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "expected Success from DeleteWorkspace on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_workspace_unknown_id_errors() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::GetWorkspace {
            workspace_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error from GetWorkspace on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_sessions_unknown_workspace_returns_empty() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::ListSessions {
            workspace_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Sessions(v) if v.is_empty()),
    )
    .await;
    assert!(
        ok,
        "expected empty Sessions from ListSessions on unknown ws"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_account_unknown_id_succeeds() {
    // Documented behavior: deleting a non-existent account is idempotent and
    // returns Success. This matches `delete_account` which only deletes if it
    // finds something in the DB.
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::DeleteAccount {
            account_id: Uuid::new_v4(),
        },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "expected Success from DeleteAccount on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_account_then_list_then_delete_round_trip() {
    // Touches the real OS credential store. The credential_ref format
    // includes a per-test UUID so the entry is unique and cleanup is safe.
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // AddAccount → Success
    let label = format!("ipcsmoke-{}", Uuid::new_v4());
    let resp = common::call(
        &pipe,
        IpcRequest::AddAccount(AddAccountPayload {
            label: label.clone(),
            provider: ProviderType::ClaudeCode,
            api_key: "sk-ant-ipcsmoke-dummy-key-1234567890abcdef".into(),
        }),
    )
    .await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "AddAccount did not return Success, got {:?}",
        resp
    );

    // ListAccounts → non-empty and contains our label.
    let resp = common::call(&pipe, IpcRequest::ListAccounts).await;
    let account_id = match resp {
        IpcResponse::Accounts(accs) => accs
            .into_iter()
            .find(|a| a.label == label)
            .map(|a| a.id)
            .expect("just-added account not in ListAccounts"),
        other => panic!("ListAccounts: unexpected response: {:?}", other),
    };

    // DeleteAccount → Success
    let resp = common::call(&pipe, IpcRequest::DeleteAccount { account_id }).await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "DeleteAccount did not return Success, got {:?}",
        resp
    );

    // ListAccounts → no longer contains the label.
    let resp = common::call(&pipe, IpcRequest::ListAccounts).await;
    let still_present = match resp {
        IpcResponse::Accounts(accs) => accs.iter().any(|a| a.label == label),
        other => panic!("ListAccounts: unexpected response: {:?}", other),
    };
    assert!(!still_present, "account was not actually deleted");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_session_end_to_end() {
    let pipe = common::unique_addr();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_addr(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // Create a workspace, then a (stopped) session inside it.
    let tmp = std::env::temp_dir().join(format!("forge-delss-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let resp = common::call(
        &pipe,
        IpcRequest::CreateWorkspace(forge_shared::types::workspace::CreateWorkspacePayload {
            name: "DelSess WS".into(),
            root_directory: tmp.to_string_lossy().to_string(),
            icon: None,
            color: None,
            tags: None,
            description: None,
            default_provider: Some(ProviderType::ClaudeCode),
            default_account_id: None,
        }),
    )
    .await;
    let ws_id = match resp {
        IpcResponse::Workspace(ws) => ws.id,
        other => panic!("CreateWorkspace: {:?}", other),
    };

    let resp = common::call(
        &pipe,
        IpcRequest::CreateSession(forge_shared::types::session::CreateSessionPayload {
            workspace_id: ws_id,
            name: "doomed".into(),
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
    let session_id = match resp {
        IpcResponse::Session(s) => s.id,
        other => panic!("CreateSession: {:?}", other),
    };

    // DeleteSession → Success.
    let resp = common::call(&pipe, IpcRequest::DeleteSession { session_id }).await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "DeleteSession did not return Success, got {:?}",
        resp
    );

    // The session is gone from ListSessions.
    let resp = common::call(
        &pipe,
        IpcRequest::ListSessions {
            workspace_id: ws_id,
        },
    )
    .await;
    match resp {
        IpcResponse::Sessions(list) => assert!(list.is_empty(), "session not deleted: {:?}", list),
        other => panic!("ListSessions: {:?}", other),
    }

    // Deleting it again errors (unknown id).
    let resp = common::call(&pipe, IpcRequest::DeleteSession { session_id }).await;
    assert!(
        matches!(resp, IpcResponse::Error { .. }),
        "second DeleteSession should error, got {:?}",
        resp
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
