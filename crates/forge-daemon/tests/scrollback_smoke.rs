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

use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
use forge_shared::types::session::CreateSessionPayload;
use forge_shared::types::workspace::CreateWorkspacePayload;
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
    format!(r"\\.\pipe\forge-ipc-scroll-{}-{}", id, n)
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
    p.push(format!("FORGE-scroll-{}", Uuid::new_v4()));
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

async fn open_with_retry(name: &str) -> tokio::net::windows::named_pipe::NamedPipeClient {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ClientOptions::new().open(name) {
            Ok(s) => return s,
            Err(_) => {
                if Instant::now() >= deadline {
                    panic!("pipe open timeout");
                }
                sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

async fn call(
    pipe_name: &str,
    req: IpcRequest,
) -> IpcResponse {
    let stream = open_with_retry(pipe_name).await;
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let msg = IpcMessage { id, body: IpcMessageBody::Request(req) };
    let json = serde_json::to_string(&msg).expect("encode");
    writer.write_all(format!("{}\n", json).as_bytes()).await.expect("write");
    drop(writer);

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stray: Option<IpcResponse> = None;
    loop {
        if Instant::now() >= deadline {
            panic!("timeout waiting for response to {}", id);
        }
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(500), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            continue;
        }
        let parsed: IpcMessage = match serde_json::from_str(&line) {
            Ok(p) => p,
            Err(_) => continue,
        };
        if let IpcMessageBody::Response(resp) = parsed.body {
            if parsed.id == id {
                return resp;
            }
            if stray.is_none() {
                stray = Some(resp);
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scrollback_survives_stop_then_start() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // 1. Create a workspace.
    let tmp = std::env::temp_dir().join(format!("forge-scroll-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let ws_resp = call(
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
    //    on stdout. We use `cmd /C "echo PRIOR_HISTORY"` so the
    //    scrollback has something to persist.
    let sess_resp = call(
        &pipe,
        IpcRequest::CreateSession(CreateSessionPayload {
            workspace_id: ws_id,
            name: "scroll-sess".into(),
            // The provider must be registered; we override command/args below
        // so the provider's defaults are bypassed.
        provider: ProviderType::ClaudeCode,
            account_id: None,
            command: Some("cmd.exe".into()),
            args: Some(vec!["/C".into(), "echo PRIOR_HISTORY && exit".into()]),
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
    call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_secs(2)).await;

    // 4. Stop the session. This must flush the scrollback to disk.
    call(&pipe, IpcRequest::StopSession { session_id }).await;

    // 5. Start the session again. The new PTY must have its scrollback
    //    pre-populated from disk.
    call(&pipe, IpcRequest::StartSession { session_id }).await;
    sleep(Duration::from_millis(500)).await;

    // 6. Read the scrollback via IPC. Look up the new pty_id from the
    //    session state, then ask for the scrollback bytes.
    let state_resp = call(&pipe, IpcRequest::GetSessionState { session_id }).await;
    let pty_id = match state_resp {
        IpcResponse::SessionState(s) => s.pty_id,
        IpcResponse::Error { message } => panic!("GetSessionState error: {}", message),
        other => panic!("GetSessionState: unexpected response: {:?}", other),
    };
    let pty_id = pty_id.expect("session should have a pty_id after start");
    let sb_resp = call(&pipe, IpcRequest::PtyGetScrollback { pty_id }).await;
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
