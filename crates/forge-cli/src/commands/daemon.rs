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

pub async fn start(renderer: &Renderer) -> Result<()> {
    let bin = locate_daemon_binary().context("could not locate forge-daemon binary")?;

    if ipc_reachable() {
        renderer.write_human("forge-daemon already running")?;
        return Ok(());
    }

    let _ = std::fs::create_dir_all(data_dir());
    let child = Command::new(&bin)
        .env("FORGE_DATA_DIR", data_dir())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("spawn {:?}", bin))?;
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
            renderer.write_human("forge-daemon stopped")?;
            renderer.write(&serde_json::json!({"stopped": true}))?;
            Ok(())
        }
        Ok(s) => {
            renderer.write_human(format!("stop returned {}", s))?;
            Err(anyhow::anyhow!("daemon stop failed"))
        }
        Err(e) => Err(anyhow::anyhow!(e)),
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
    use tokio::net::windows::named_pipe::ClientOptions;
    let pipe = std::env::var("FORGE_PIPE_NAME")
        .unwrap_or_else(|_| ipc_client::DEFAULT_PIPE.to_string());
    ClientOptions::new().open(&pipe).is_ok()
}

fn locate_daemon_binary() -> Option<PathBuf> {
    let bin = if cfg!(windows) { "forge-daemon.exe" } else { "forge-daemon" };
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