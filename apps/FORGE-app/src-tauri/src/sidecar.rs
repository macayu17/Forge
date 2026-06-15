//! FORGE daemon sidecar: spawns the daemon as a child process when the
//! Tauri app starts, and tears it down on app exit.
//!
//! Design notes:
//! - The sidecar is best-effort. If the binary is not found, or if the
//!   named pipe is already occupied (another FORGE app is running), we
//!   fall through silently so the existing IpcClient::connect path can
//!   try to attach to a daemon started outside the app.
//! - The daemon's stdout/stderr are redirected to `daemon-sidecar.log`
//!   inside the platform app-data dir so the Tauri webview console is
//!   not flooded with daemon logs.
//! - The child is registered with Tauri's on_window_event close handler
//!   so the daemon is killed when the user closes the window. (Killing
//!   the parent process is the fallback.)
//!
//! This is Windows-only for MVP. macOS/Linux paths are marked TODO.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\forge-ipc-v1";
const SIDECAR_LOG_NAME: &str = "daemon-sidecar.log";

/// The state of the sidecar process. Held by `AppState`.
pub struct SidecarState {
    /// The child process, if we successfully spawned one.
    pub child: Mutex<Option<Child>>,
}

impl SidecarState {
    pub fn new() -> Self {
        Self {
            child: Mutex::new(None),
        }
    }

    /// Kill the daemon child if it is still running. Safe to call
    /// multiple times.
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Drop for SidecarState {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Resolve the path to `forge-daemon.exe` for the sidecar.
///
/// Search order:
/// 1. `FORGE_DAEMON_BIN` env var (explicit override)
/// 2. `<exe_dir>/forge-daemon.exe` (production: bundled next to the
///    Tauri exe)
/// 3. `target/debug/forge-daemon.exe` (dev: workspace target)
/// 4. `target/release/forge-daemon.exe` (dev release builds)
pub fn resolve_daemon_binary() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("FORGE_DAEMON_BIN") {
        let path = PathBuf::from(p);
        if path.exists() {
            return Some(path);
        }
    }

    // The Tauri app exe directory
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join("forge-daemon.exe");
            if candidate.exists() {
                return Some(candidate);
            }
            // In dev the exe lives in apps/FORGE-app/src-tauri/target/<profile>/
            // and the daemon is at the workspace target dir.
            // Walk up until we find a Cargo.toml to compute the workspace target.
            for ancestor in parent.ancestors() {
                let candidate = ancestor
                    .join("target")
                    .join("debug")
                    .join("forge-daemon.exe");
                if candidate.exists() {
                    return Some(candidate);
                }
                let candidate = ancestor
                    .join("target")
                    .join("release")
                    .join("forge-daemon.exe");
                if candidate.exists() {
                    return Some(candidate);
                }
                if ancestor.join("Cargo.toml").exists() && ancestor.join("crates").exists() {
                    break;
                }
            }
        }
    }
    None
}

/// The platform-appropriate FORGE data dir. Mirrors what the daemon
/// does in the absence of `FORGE_DATA_DIR`.
pub fn default_data_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|p| p.join("FORGE"))
}

/// Best-effort: try to spawn the sidecar daemon. Returns `Ok(Some(child)`
/// if we launched one, `Ok(None)` if there was nothing to do (no binary
/// found, or another FORGE is already listening), and `Err` only on hard
/// I/O failure (e.g. cannot open the log file).
pub fn try_spawn() -> io::Result<Option<Child>> {
    let Some(bin) = resolve_daemon_binary() else {
        log::warn!("forge-daemon binary not found; skipping sidecar");
        return Ok(None);
    };

    // If the pipe is already reachable, another FORGE app or external
    // daemon is running. Skip the sidecar and let the IPC client attach.
    if pipe_is_listening_public(DEFAULT_PIPE_NAME) {
        log::info!("named pipe already in use; skipping sidecar");
        return Ok(None);
    }

    let data_dir = default_data_dir().unwrap_or_else(|| PathBuf::from("."));
    let _ = std::fs::create_dir_all(&data_dir);
    let log_path = data_dir.join(SIDECAR_LOG_NAME);
    let log_file = File::create(&log_path)?;

    let mut cmd = Command::new(&bin);
    cmd.arg("daemon")
        .arg("start")
        .env(
            "FORGE_DATA_DIR",
            std::env::var("FORGE_DATA_DIR").unwrap_or_else(|_| {
                data_dir.to_string_lossy().into_owned()
            }),
        )
        .env(
            "FORGE_PIPE_NAME",
            std::env::var("FORGE_PIPE_NAME").unwrap_or_else(|_| DEFAULT_PIPE_NAME.to_string()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file.try_clone()?))
        .stderr(Stdio::from(log_file));

    // On Windows, prevent a console window from flashing up.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    log::info!("spawning forge-daemon sidecar: {}", bin.display());
    let child = cmd.spawn()?;
    Ok(Some(child))
}

/// Best-effort check whether the named pipe is currently being listened
/// on by another process. Uses a short connect timeout.
pub fn pipe_is_listening_public(pipe_name: &str) -> bool {
    // The daemon is on Windows; on other platforms this is a no-op.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the pipe with a short read timeout via the FileOptions API.
        // If the open succeeds, the daemon is listening.
        let result = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x80000000 /* FILE_FLAG_OVERLAPPED */)
            .open(pipe_name);
        return result.is_ok();
    }
    #[cfg(not(windows))]
    {
        // TODO: macOS/Linux pipe check (uses Unix domain sockets)
        let _ = pipe_name;
        false
    }
}
