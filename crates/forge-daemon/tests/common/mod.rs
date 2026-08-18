//! Cross-platform test fixture for spawning a real `forge-daemon`
//! subprocess and talking to it over the same IPC transport the GUI /
//! TUI / CLI use. Used by every `*_smoke.rs` test in this crate.
//!
//! The transport is platform-conditional:
//!   * Windows: named pipe (`\\.\pipe\forge-ipc-...`).
//!   * macOS / Linux: Unix domain socket (`/tmp/forge-ipc-...sock`).
//!
//! The address is selected by `unique_addr` and passed to the daemon
//! via `FORGE_PIPE_NAME` so each test gets its own listener and the
//! suite is safe to run in parallel.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use forge_shared::ipc::{IpcMessage, IpcMessageBody, IpcRequest, IpcResponse};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::sleep;
use uuid::Uuid;

static ADDR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Build a unique IPC address for this test. The format matches the
/// daemon's own default for the current platform so the daemon can
/// bind it without a per-platform code path.
pub fn unique_addr() -> String {
    let n = ADDR_COUNTER.fetch_add(1, Ordering::SeqCst);
    let id = Uuid::new_v4();
    if cfg!(windows) {
        format!(r"\\.\pipe\forge-ipc-{}-{}-{}", id, n, std::process::id())
    } else {
        let path = std::env::temp_dir().join(format!(
            "forge-ipc-{}-{}-{}.sock",
            id,
            n,
            std::process::id()
        ));
        path.to_string_lossy().into_owned()
    }
}

pub fn locate_daemon() -> PathBuf {
    let bin = if cfg!(windows) {
        "forge-daemon.exe"
    } else {
        "forge-daemon"
    };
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

/// Block until the daemon IPC address is reachable, polling every 150ms
/// for at most 20 seconds. Panics if the daemon never comes up.
pub async fn wait_for_addr(addr: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if try_open(addr).await.is_ok() {
            return;
        }
        if Instant::now() >= deadline {
            panic!("daemon did not open the IPC address within 20s: {}", addr);
        }
        sleep(Duration::from_millis(150)).await;
    }
}

#[allow(dead_code)]
pub struct DaemonHandle {
    pub child: Option<Child>,
    pub data_dir: PathBuf,
    pub addr: String,
    /// When true, the Drop impl will not delete data_dir.
    /// Used by lifecycle tests that need to inspect the on-disk
    /// state after a daemon has been torn down (or by tests
    /// that intentionally share the data dir across multiple
    /// DaemonHandles).
    pub keep_data_on_drop: bool,
}

impl DaemonHandle {
    #[allow(dead_code)]
    pub fn spawn(addr: &str) -> Self {
        Self::spawn_with_prefix(addr, "FORGE-itest")
    }

    /// Like [Self::spawn], but uses the given data-dir prefix so
    /// tests that need to inspect a specific on-disk layout can name
    /// the temp dir after their own concern (e.g. FORGE-scroll).
    pub fn spawn_with_prefix(addr: &str, prefix: &str) -> Self {
        let bin = locate_daemon();
        let dir = fresh_data_dir(prefix);
        // On Unix, make sure no stale socket file is sitting there from
        // a crashed prior run; the daemon does this itself but doing
        // it here too keeps the test harness resilient to a previous
        // panic.
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(addr);
        }
        let child = Command::new(&bin)
            .env("FORGE_DATA_DIR", &dir)
            .env("FORGE_PIPE_NAME", addr)
            .env("RUST_LOG", "info,forge_daemon=warn")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn daemon");
        DaemonHandle {
            child: Some(child),
            data_dir: dir,
            addr: addr.to_string(),
            keep_data_on_drop: false,
        }
    }

    /// Spawn a daemon bound to the given IPC address *and* the
    /// given on-disk data directory. Used by lifecycle tests
    /// that need two daemons to share the same persistent
    /// state (e.g. daemon_shutdown_stops_running_sessions,
    /// which spins up a fresh daemon against the prior
    /// daemon's data dir to verify crash-recovery semantics).
    #[allow(dead_code)]
    pub fn spawn_with_addr_and_data(addr: &str, data_dir: &std::path::Path) -> Self {
        let bin = locate_daemon();
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(addr);
        }
        let child = Command::new(&bin)
            .env("FORGE_DATA_DIR", data_dir)
            .env("FORGE_PIPE_NAME", addr)
            .env("RUST_LOG", "info,forge_daemon=warn")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn daemon");
        DaemonHandle {
            child: Some(child),
            data_dir: data_dir.to_path_buf(),
            addr: addr.to_string(),
            // The caller passed in an existing data dir; do not
            // let the default Drop impl remove it. The caller is
            // responsible for cleaning up if they want to.
            keep_data_on_drop: true,
        }
    }
}

impl Drop for DaemonHandle {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if !self.keep_data_on_drop {
            let _ = std::fs::remove_dir_all(&self.data_dir);
        }
        // The daemon removes the socket file on shutdown, but if the
        // test panicked before the daemon received its stop signal the
        // file may be left behind. Clean it up.
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.addr);
        }
    }
}

/// One-shot open of the IPC address. Returns `Ok(())` if a connection
/// could be established, `Err(())` otherwise. Used by `wait_for_addr`.
async fn try_open(addr: &str) -> Result<(), ()> {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        match ClientOptions::new().open(addr) {
            Ok(s) => {
                drop(s);
                Ok(())
            }
            Err(_) => Err(()),
        }
    }
    #[cfg(unix)]
    {
        use tokio::net::UnixStream;
        match UnixStream::connect(addr).await {
            Ok(s) => {
                drop(s);
                Ok(())
            }
            Err(_) => Err(()),
        }
    }
}

/// Open the IPC address with a 5s retry window. The actual stream
/// type is hidden behind a boxed `AsyncRead + AsyncWrite + Unpin +
/// Send` so the call-site is platform-agnostic.
pub async fn open_with_retry(addr: &str) -> IpcStream {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(s) = try_open_stream(addr).await {
            return s;
        }
        if Instant::now() >= deadline {
            panic!("IPC open timeout: {}", addr);
        }
        sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(windows)]
pub type IpcStream = tokio::net::windows::named_pipe::NamedPipeClient;

#[cfg(unix)]
pub type IpcStream = tokio::net::UnixStream;

#[cfg(windows)]
pub async fn try_open_stream(addr: &str) -> Result<IpcStream, ()> {
    use tokio::net::windows::named_pipe::ClientOptions;
    ClientOptions::new().open(addr).map_err(|_| ())
}

#[cfg(unix)]
pub async fn try_open_stream(addr: &str) -> Result<IpcStream, ()> {
    use tokio::net::UnixStream;
    UnixStream::connect(addr).await.map_err(|_| ())
}

/// Send one request and read the matching response, ignoring any
/// events or stray messages that the daemon broadcasts in the
/// meantime. Panics on timeout.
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

// ---------------------------------------------------------------------------
// Backward-compatible aliases for the original `unique_pipe_name` /
// `wait_for_pipe` API. New code should prefer `unique_addr` /
// `wait_for_addr`, but the older names read more clearly for code
// that has not been updated to the new transport abstraction.
// ---------------------------------------------------------------------------

#[allow(dead_code)]
pub fn unique_pipe_name() -> String {
    unique_addr()
}

#[allow(dead_code)]
pub async fn wait_for_pipe(name: &str) {
    wait_for_addr(name).await
}
