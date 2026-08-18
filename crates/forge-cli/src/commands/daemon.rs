//! `forge daemon start|stop|status` — process management for the daemon.
//!
//! On Windows we use `taskkill` to stop and spawn the binary with stdout/stderr
//! suppressed. The daemon is meant to be a long-lived background process; the
//! `start` subcommand returns immediately after the pipe is reachable.

use crate::commands::data_dir;
use crate::ipc_client;
use crate::output::Renderer;
use anyhow::{Context, Result};
use forge_shared::ipc::{IpcRequest, IpcResponse};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(unix)]
use std::os::unix::process::CommandExt as _;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub async fn start(renderer: &Renderer) -> Result<()> {
    let bin = locate_daemon_binary().context("could not locate forge-daemon binary")?;

    if ipc_reachable() {
        renderer.write_human("forge-daemon already running")?;
        return Ok(());
    }

    let _ = std::fs::create_dir_all(data_dir());
    let mut cmd = Command::new(&bin);
    cmd.env("FORGE_DATA_DIR", data_dir())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Detach so the daemon survives the CLI exiting. On Windows
    // we ask for a new process group plus no controlling console
    // window; on Unix we call setsid() in the child after fork
    // (via pre_exec) so the daemon becomes its own session leader
    // and is not killed by SIGHUP when the controlling terminal
    // closes.
    #[cfg(windows)]
    {
        // CREATE_NEW_PROCESS_GROUP = 0x00000200
        // DETACHED_PROCESS       = 0x00000008
        // CREATE_NO_WINDOW       = 0x08000000
        const FLAGS: u32 = 0x00000200 | 0x00000008 | 0x08000000;
        cmd.creation_flags(FLAGS);
    }
    #[cfg(unix)]
    unsafe {
        cmd.pre_exec(|| {
            // Become a session leader so the daemon is not
            // killed by the controlling terminal closing.
            // setsid(2) returns -1 on error; we do not
            // recover from EINTR here, but a hard error
            // would abort the child before exec which is
            // loud enough to surface the bug.
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn().with_context(|| format!("spawn {:?}", bin))?;
    let pid = child.id();
    drop(child);

    for _ in 0..40 {
        if ipc_reachable() {
            renderer.write_human(format!("forge-daemon started (pid {})", pid))?;
            renderer.write(&serde_json::json!({"started": true, "pid": pid}))?;
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    Err(anyhow::anyhow!("daemon did not open IPC pipe within 6s"))
}

pub async fn stop(renderer: &Renderer) -> Result<()> {
    if !ipc_reachable() {
        renderer.write_human("forge-daemon: not running")?;
        renderer.write(&serde_json::json!({"stopped": false, "reason": "not running"}))?;
        return Ok(());
    }
    // Preferred path: ask the daemon to flush state and exit
    // cleanly via IpcRequest::DaemonShutdown. The daemon
    // replies with Success *before* tearing down the IPC
    // server, so we get confirmation even if the connection
    // drops immediately after.
    let shutdown_result = ipc_client::call(IpcRequest::DaemonShutdown).await;
    match shutdown_result {
        Ok(IpcResponse::Success) => {
            // Wait briefly for the daemon process to actually
            // exit so subsequent commands don't race against a
            // half-shut-down listener.
            for _ in 0..20 {
                if !ipc_reachable() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            renderer.write_human("forge-daemon stopped")?;
            renderer.write(&serde_json::json!({"stopped": true, "via": "ipc"}))?;
            return Ok(());
        }
        Ok(other) => {
            renderer.write_human(format!(
                "forge-daemon shutdown returned unexpected response {:?}; falling back to forced kill",
                other
            ))?;
        }
        Err(e) => {
            renderer.write_human(format!(
                "forge-daemon IPC shutdown failed: {}; falling back to forced kill",
                e
            ))?;
        }
    }
    // Fallback path: the daemon refused or we could not
    // reach it. Use a forced kill as a last resort.
    let bin_name = if cfg!(windows) {
        "forge-daemon.exe"
    } else {
        "forge-daemon"
    };
    let status = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/F", "/IM", bin_name])
            .status()
    } else {
        Command::new("pkill").arg("-f").arg(bin_name).status()
    };
    match status {
        Ok(s) if s.success() => {
            renderer.write_human("forge-daemon stopped (forced)")?;
            renderer.write(&serde_json::json!({"stopped": true, "via": "forced"}))?;
            Ok(())
        }
        Ok(s) => {
            renderer.write_human(format!("stop returned {}", s))?;
            Err(anyhow::anyhow!("daemon stop failed"))
        }
        Err(e) => Err(anyhow::anyhow!(e)),
    }
}

pub async fn ping(renderer: &Renderer) -> Result<()> {
    let resp = ipc_client::call(IpcRequest::DaemonPing)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::Pong { started_at_ms } => {
            renderer.write_human(format!(
                "forge-daemon: alive (started at {} ms since epoch)",
                started_at_ms
            ))?;
            renderer.write(&serde_json::json!({
                "alive": true,
                "started_at_ms": started_at_ms,
            }))?;
            Ok(())
        }
        IpcResponse::Error { message } => Err(anyhow::anyhow!(message)),
        _ => Err(anyhow::anyhow!("unexpected response to DaemonPing")),
    }
}

pub async fn status(renderer: &Renderer) -> Result<()> {
    if !ipc_reachable() {
        renderer.write_human("forge-daemon: not running")?;
        return Err(anyhow::anyhow!("daemon not reachable"));
    }
    let resp = ipc_client::call(IpcRequest::GetFullState)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match resp {
        IpcResponse::FullState(f) => {
            renderer.write_human("forge-daemon: running")?;
            renderer.write_human(format!("workspaces: {}", f.workspaces.len()))?;
            renderer.write_human(format!("sessions:   {}", f.sessions.len()))?;
            renderer.write_human(format!("accounts:   {}", f.accounts.len()))?;
            renderer.write(&serde_json::json!({
                "running": true,
                "workspaces": f.workspaces.len(),
                "sessions": f.sessions.len(),
                "accounts": f.accounts.len(),
            }))?;
            Ok(())
        }
        _ => Err(anyhow::anyhow!("unexpected response")),
    }
}

fn ipc_reachable() -> bool {
    use forge_shared::ipc::transport::resolve_pipe_name;
    let addr = resolve_pipe_name();
    ipc_probe_sync(&addr)
}

#[cfg(windows)]
fn ipc_probe_sync(addr: &str) -> bool {
    use tokio::net::windows::named_pipe::ClientOptions;
    ClientOptions::new().open(addr).is_ok()
}

#[cfg(unix)]
fn ipc_probe_sync(addr: &str) -> bool {
    // Cheap probe: the socket file existing on disk strongly suggests
    // the daemon is up. Connecting would block, which is the wrong
    // tradeoff for a sync `reachable` check used by the CLI subcommand
    // before spawning the daemon.
    std::path::Path::new(addr).exists()
}

fn locate_daemon_binary() -> Option<PathBuf> {
    let bin = if cfg!(windows) {
        "forge-daemon.exe"
    } else {
        "forge-daemon"
    };
    let cwd = std::env::current_dir().ok()?;
    let direct = cwd.join("target").join("debug").join(bin);
    if direct.exists() {
        return Some(direct);
    }
    let mut cur: Option<&std::path::Path> = Some(cwd.as_path());
    for _ in 0..6 {
        let p = cur?;
        let candidate = p.join("target").join("debug").join(bin);
        if candidate.exists() {
            return Some(candidate);
        }
        cur = p.parent();
    }
    None
}
