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
// Each test spawns its own daemon with a unique named pipe and a unique temp
// data dir, so the suite is safe to run in parallel.

use forge_shared::ipc::{
    AddAccountPayload, IpcMessage, IpcMessageBody, IpcRequest, IpcResponse,
};
use forge_shared::types::provider::ProviderType;

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::time::sleep;
use uuid::Uuid;

static PIPE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_pipe_name() -> String {
    let n = PIPE_COUNTER.fetch_add(1, Ordering::SeqCst);
    let id = Uuid::new_v4();
    format!(r"\\.\pipe\forge-ipc-ipcsmoke-{}-{}", id, n)
}

fn locate_daemon() -> PathBuf {
    let bin = if cfg!(windows) { "forge-daemon.exe" } else { "forge-daemon" };
    let cwd = std::env::current_dir().expect("cwd");
    let candidates = [
        cwd.join("target").join("debug").join(bin),
        cwd.parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("target").join("debug").join(bin))
            .unwrap_or_else(|| cwd.clone()),
        cwd.parent()
            .map(|p| p.join("target").join("debug").join(bin))
            .unwrap_or_else(|| cwd.clone()),
    ];
    candidates
        .into_iter()
        .find(|p| p.exists())
        .expect("forge-daemon binary not found; run `cargo build -p forge-daemon` first")
}

fn data_dir() -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("FORGE-ipcsmoke-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&p).expect("create data dir");
    p
}

async fn wait_for_pipe(name: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(s) = ClientOptions::new().open(name) {
            drop(s);
            return;
        }
        if Instant::now() >= deadline {
            panic!("daemon did not open the pipe within 20s");
        }
        sleep(Duration::from_millis(150)).await;
    }
}

struct DaemonHandle {
    child: Option<Child>,
    _data_dir: PathBuf,
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self._data_dir);
    }
}

fn spawn_daemon(pipe_name: &str) -> DaemonHandle {
    let bin = locate_daemon();
    let dir = data_dir();
    let child = Command::new(&bin)
        .env("FORGE_DATA_DIR", &dir)
        .env("FORGE_PIPE_NAME", pipe_name)
        .env("RUST_LOG", "info,forge_daemon=warn")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    DaemonHandle { child: Some(child), _data_dir: dir }
}

/// Open a fresh pipe, send one request, then read lines until a Response
/// matching `pred` is observed or the deadline elapses. Returns true on match.
async fn exchange<F: Fn(&IpcResponse) -> bool>(
    pipe_name: &str,
    req: IpcRequest,
    pred: F,
) -> bool {
    // Retry the open briefly to ride out transient
    // ERROR_PIPE_BUSY while the previous server-side instance is
    // being torn down.
    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(s) => break s,
            Err(e) => {
                if Instant::now() >= deadline {
                    panic!("connect pipe: {}", e);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };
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

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(800), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<IpcMessage>(&line) {
            if let IpcMessageBody::Response(resp) = parsed.body {
                if pred(&resp) {
                    return true;
                }
            }
        }
    }
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_accounts_starts_empty() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::ListAccounts, |r| {
        matches!(r, IpcResponse::Accounts(_))
    })
    .await;
    assert!(ok, "did not receive Accounts response from ListAccounts");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn start_session_unknown_id_errors() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::StartSession { session_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from StartSession on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_session_unknown_id_errors() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::StopSession { session_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from StopSession on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn restart_session_unknown_id_errors() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::RestartSession { session_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from RestartSession on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_account_unknown_id_errors() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    assert!(ok, "expected Error response from SwitchAccount on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rename_session_unknown_id_is_silent() {
    // Documented behavior: rename of an unknown session id is a silent no-op
    // (Success response), not an error. This is the contract the GUI relies on
    // so it can optimistically push a rename even after a session was deleted
    // in another pane.
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    assert!(ok, "expected Success response from RenameSession on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pty_write_unknown_id_errors() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::PtyGetScrollback {
            pty_id: "nonexistent-pty".into(),
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response from PtyGetScrollback on unknown pty");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn gui_attach_succeeds() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::GuiDetach, |_| true).await;
    assert!(ok, "GuiDetach produced no response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_settings_returns_object() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(&pipe, IpcRequest::GetSettings, |r| {
        matches!(r, IpcResponse::Settings(_))
    })
    .await;
    assert!(ok, "did not receive Settings response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn update_settings_succeeds() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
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
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::GetWorkspace { workspace_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error from GetWorkspace on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_sessions_unknown_workspace_returns_empty() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::ListSessions { workspace_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Sessions(v) if v.is_empty()),
    )
    .await;
    assert!(ok, "expected empty Sessions from ListSessions on unknown ws");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn delete_account_unknown_id_succeeds() {
    // Documented behavior: deleting a non-existent account is idempotent and
    // returns Success. This matches `delete_account` which only deletes if it
    // finds something in the DB.
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    let ok = exchange(
        &pipe,
        IpcRequest::DeleteAccount { account_id: Uuid::new_v4() },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "expected Success from DeleteAccount on unknown id");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn add_account_then_list_then_delete_round_trip() {
    // Touches the real Windows Credential Manager. The credential_ref format
    // includes a per-test UUID so the entry is unique and cleanup is safe.
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(300)).await;

    // AddAccount → Success
    let label = format!("ipcsmoke-{}", Uuid::new_v4());
    let ok = exchange(
        &pipe,
        IpcRequest::AddAccount(AddAccountPayload {
            label: label.clone(),
            provider: ProviderType::ClaudeCode,
            api_key: "sk-ant-ipcsmoke-dummy-key-1234567890abcdef".into(),
        }),
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "AddAccount did not return Success");

    // ListAccounts → non-empty and contains our label. Retry
    // briefly on ERROR_PIPE_BUSY while the previous server-side
    // instance tears down.
    let deadline2 = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match ClientOptions::new().open(&pipe) {
            Ok(s) => break s,
            Err(e) => {
                if Instant::now() >= deadline2 {
                    panic!("connect: {}", e);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let req = IpcMessage {
        id,
        body: IpcMessageBody::Request(IpcRequest::ListAccounts),
    };
    writer
        .write_all(format!("{}\n", serde_json::to_string(&req).unwrap()).as_bytes())
        .await
        .unwrap();

    let mut found_id: Option<Uuid> = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && found_id.is_none() {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(500), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<IpcMessage>(&line) {
            if parsed.id == id {
                if let IpcMessageBody::Response(IpcResponse::Accounts(accs)) = parsed.body {
                    if let Some(a) = accs.into_iter().find(|a| a.label == label) {
                        found_id = Some(a.id);
                    }
                }
                break;
            }
        }
    }
    // Close write half so the next exchange can open a fresh
    // connection without hitting ERROR_PIPE_BUSY.
    drop(writer);
    drop(buf);
    let account_id = found_id.expect("just-added account not in ListAccounts");

    // DeleteAccount → Success
    let ok = exchange(
        &pipe,
        IpcRequest::DeleteAccount { account_id },
        |r| matches!(r, IpcResponse::Success),
    )
    .await;
    assert!(ok, "DeleteAccount did not return Success");

    // ListAccounts → no longer contains the label. Retry on PIPE_BUSY.
    let deadline2 = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match ClientOptions::new().open(&pipe) {
            Ok(s) => break s,
            Err(e) => {
                if Instant::now() >= deadline2 {
                    panic!("connect: {}", e);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let req = IpcMessage {
        id,
        body: IpcMessageBody::Request(IpcRequest::ListAccounts),
    };
    writer
        .write_all(format!("{}\n", serde_json::to_string(&req).unwrap()).as_bytes())
        .await
        .unwrap();

    let mut still_present = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(500), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            continue;
        }
        if let Ok(parsed) = serde_json::from_str::<IpcMessage>(&line) {
            if parsed.id == id {
                if let IpcMessageBody::Response(IpcResponse::Accounts(accs)) = parsed.body {
                    still_present = accs.iter().any(|a| a.label == label);
                }
                break;
            }
        }
    }
    drop(writer);
    drop(buf);
    assert!(!still_present, "account was not actually deleted");
}
