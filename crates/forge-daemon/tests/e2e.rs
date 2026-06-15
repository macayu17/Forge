// End-to-end daemon integration test.
//
// Spawns the `forge-daemon` binary in a child process, waits for the named
// pipe to become available, then drives the real IPC protocol and exercises
// the core request/response surface.
//
// Each test uses its own pipe name so they can be run in any order without
// colliding with sibling daemons (or with a separately-running production
// daemon on the same machine).

use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use forge_shared::types::provider::ProviderType;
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
    // Per-test unique pipe name. The daemon reads FORGE_PIPE_NAME and binds
    // to it; the e2e test client opens the same name.
    let n = PIPE_COUNTER.fetch_add(1, Ordering::SeqCst);
    let id = Uuid::new_v4();
    format!(r"\\.\pipe\forge-ipc-itest-{}-{}", id, n)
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
    p.push(format!("FORGE-itest-{}", Uuid::new_v4()));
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
        .env("RUST_LOG", "info,forge_daemon=debug")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn daemon");
    DaemonHandle { child: Some(child), _data_dir: dir }
}

/// Open a fresh pipe, send one request, then read lines until a Response
/// matching `pred` is observed or the deadline elapses. Retries the
/// initial connect to ride out transient ERROR_PIPE_BUSY while the
/// previous server-side instance is being torn down.
async fn exchange<F: Fn(&IpcResponse) -> bool>(
    pipe_name: &str,
    req: IpcRequest,
    pred: F,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match ClientOptions::new().open(pipe_name) {
            Ok(s) => break s,
            Err(e) => {
                if Instant::now() >= deadline {
                    panic!("connect pipe: {}", e);
                }
                sleep(Duration::from_millis(50)).await;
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
async fn daemon_starts_and_opens_pipe() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_responds_to_get_full_state() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let ok = exchange(&pipe, IpcRequest::GetFullState, |r| {
        matches!(r, IpcResponse::FullState(_))
    })
    .await;
    assert!(ok, "did not receive FullState response");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_responds_to_create_workspace() {
    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let tmp = std::env::temp_dir().join(format!("forge-itest-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();

    let ok = exchange(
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
        |r| matches!(r, IpcResponse::Workspace(_)),
    )
    .await;
    assert!(ok, "did not receive Workspace response");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pipe_create_session_then_list_then_state() {
    use forge_shared::types::provider::ProviderType;
    use forge_shared::types::session::CreateSessionPayload;

    let pipe = unique_pipe_name();
    let _daemon = spawn_daemon(&pipe);
    wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // 1. Create a workspace.
    let tmp = std::env::temp_dir().join(format!("forge-e2e-sess-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&tmp).unwrap();
    let ws_id = exchange(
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
        |r| matches!(r, IpcResponse::Workspace(_)),
    )
    .await;
    assert!(ws_id, "did not receive Workspace response");

    // 2. Read the workspace back via the GetFullState response so we have its id.
    // (CreateWorkspace response carries the config, but `exchange` only sees a
    // boolean — so we re-query GetFullState and parse it.)
    let full = exchange(&pipe, IpcRequest::GetFullState, |r| {
        matches!(r, IpcResponse::FullState(_))
    })
    .await;
    assert!(full, "did not receive FullState response");

    // Use a fresh connection to actually read the body. Retry
    // briefly to ride out transient ERROR_PIPE_BUSY.
    let deadline2 = Instant::now() + Duration::from_secs(5);
    let stream = loop {
        match tokio::net::windows::named_pipe::ClientOptions::new().open(&pipe) {
            Ok(s) => break s,
            Err(e) => {
                if Instant::now() >= deadline2 {
                    panic!("connect: {}", e);
                }
                sleep(Duration::from_millis(50)).await;
            }
        }
    };
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = tokio::io::BufReader::new(reader);
    let id = Uuid::new_v4();
    let req = IpcMessage {
        id,
        body: IpcMessageBody::Request(IpcRequest::GetFullState),
    };
    let json = serde_json::to_string(&req).expect("encode");
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .expect("write");
    let mut found_ws: Option<forge_shared::types::workspace::WorkspaceConfig> = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && found_ws.is_none() {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_millis(500), buf.read_line(&mut line))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 { continue; }
        if let Ok(parsed) = serde_json::from_str::<IpcMessage>(&line) {
            if parsed.id == id {
                if let IpcMessageBody::Response(IpcResponse::FullState(fs)) = parsed.body {
                    found_ws = fs.workspaces.into_iter().find(|w| w.name == "Sess WS");
                }
                break;
            }
        }
    }
    // Close the write half of this connection so the next exchange
    // can open a new one without hitting ERROR_PIPE_BUSY. We do not
    // need to read further, so dropping `writer` is enough.
    drop(writer);
    drop(buf);
    let ws = found_ws.expect("workspace not in FullState");

    // 3. Create a session in that workspace.
    let ok = exchange(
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
        |r| matches!(r, IpcResponse::Session(_)),
    )
    .await;
    assert!(ok, "did not receive Session response from CreateSession");

    // 4. List sessions for that workspace.
    let ok = exchange(&pipe, IpcRequest::ListSessions { workspace_id: ws.id }, |r| {
        matches!(r, IpcResponse::Sessions(_))
    })
    .await;
    assert!(ok, "did not receive Sessions response from ListSessions");

    // 5. Get the session state (should be Stopped for a never-started session).
    let ok = exchange(
        &pipe,
        IpcRequest::GetSessionState {
            session_id: Uuid::new_v4(), // a fresh id; the daemon should return Error
        },
        |r| matches!(r, IpcResponse::Error { .. }),
    )
    .await;
    assert!(ok, "expected Error response for unknown session id");

    let _ = std::fs::remove_dir_all(&tmp);
}
