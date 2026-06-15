use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::time::sleep;
use uuid::Uuid;

static PIPE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn unique_pipe_name() -> String {
    let n = PIPE_COUNTER.fetch_add(1, Ordering::SeqCst);
    let id = Uuid::new_v4();
    format!(r"\\.\pipe\forge-ipc-{}-{}-{}", id, n, std::process::id())
}

pub fn locate_daemon() -> PathBuf {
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

pub fn fresh_data_dir(prefix: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("{}-{}", prefix, Uuid::new_v4()));
    std::fs::create_dir_all(&p).expect("create data dir");
    p
}

pub async fn wait_for_pipe(name: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(s) = ClientOptions::new().open(name) {
            drop(s);
            return;
        }
        if Instant::now() >= deadline {
            panic!("daemon did not open the pipe within 20s: {}", name);
        }
        sleep(Duration::from_millis(150)).await;
    }
}

pub struct DaemonHandle {
    pub child: Option<Child>,
    pub data_dir: PathBuf,
}

impl DaemonHandle {
    pub fn spawn(pipe_name: &str) -> Self {
        let bin = locate_daemon();
        let dir = fresh_data_dir("FORGE-itest");
        let child = Command::new(&bin)
            .env("FORGE_DATA_DIR", &dir)
            .env("FORGE_PIPE_NAME", pipe_name)
            .env("RUST_LOG", "info,forge_daemon=warn")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn daemon");
        DaemonHandle {
            child: Some(child),
            data_dir: dir,
        }
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

async fn open_with_retry(name: &str) -> tokio::net::windows::named_pipe::NamedPipeClient {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ClientOptions::new().open(name) {
            Ok(s) => return s,
            Err(_) => {
                if Instant::now() >= deadline {
                    panic!("pipe open timeout: {}", name);
                }
                sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

pub async fn call(pipe_name: &str, req: IpcRequest) -> IpcResponse {
    let stream = open_with_retry(pipe_name).await;
    let (reader, mut writer) = tokio::io::split(stream);
    let mut buf = BufReader::new(reader);
    let id = Uuid::new_v4();
    let msg = IpcMessage {
        id,
        body: IpcMessageBody::Request(req),
    };
    let json = serde_json::to_string(&msg).expect("encode");
    writer
        .write_all(format!("{}\n", json).as_bytes())
        .await
        .expect("write");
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